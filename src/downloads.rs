//! Reconcile the account's ready videos with this device's transfer history.
//! A missing local copy is different from a clip never seen on this device.
use crate::{
    api::{Api, Original, RateLimited, SessionExpired},
    library::{Library, Record, Scan, stamp},
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    io::{ErrorKind, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use time::OffsetDateTime;
use uuid::Uuid;

type Watermark = (OffsetDateTime, String);
const POLL: Duration = Duration::from_secs(30);
const FULL_SCAN: Duration = Duration::from_secs(30 * 60);
const RETRY: Duration = Duration::from_secs(60);

/// All of this state belongs to a single approved account and destination.
/// A session or folder change discards pending work, never the saved pairs.
#[derive(Default)]
pub struct Incoming {
    pub catalogue: Catalogue,
    pub error: String,
    pub pending: usize,
    limited_until: Option<Instant>,
    retry_list: Option<Instant>,
    pub failed: HashMap<String, Failure>,
}

/// A download that didn't work and gets another try on its own.
pub struct Failure {
    pub reason: String,
    /// The connection is to blame, not this clip.
    pub waiting: bool,
    at: Instant,
}

impl Incoming {
    pub fn limited(&self) -> bool {
        self.limited_until.is_some_and(|t| t > Instant::now())
    }

    pub fn resume(&mut self) {
        self.failed.clear();
        self.retry_list = None;
        if !self.limited() {
            self.error.clear();
        }
    }

    /// Fetch metadata on startup even while paused, so old missing originals
    /// can be restored individually. Only enqueue files while running.
    pub fn plan(
        &mut self,
        api: &Api,
        lib: &Library,
        upload_sizes: &HashSet<u64>,
        cancelled: impl Fn() -> bool,
    ) -> Result<VecDeque<String>> {
        if lib.downloads.is_none()
            || self.limited()
            || self.retry_list.is_some_and(|t| t > Instant::now())
        {
            return Ok(VecDeque::new());
        }
        if self.catalogue.due() && (lib.running || self.catalogue.checked.is_none()) {
            match self.catalogue.refresh(api, &lib.account, &cancelled) {
                Ok(()) => {
                    self.retry_list = None;
                    if self.failed.is_empty() {
                        self.error.clear();
                    }
                }
                Err(e) if e.is::<SessionExpired>() => return Err(e),
                Err(e) => {
                    if let Some(rate) = e.downcast_ref::<RateLimited>() {
                        self.limited_until = Some(Instant::now() + rate.0);
                    } else if !cancelled() {
                        self.retry_list = Some(Instant::now() + RETRY);
                    }
                    if !cancelled() {
                        self.error = format!("Couldn’t check Funkbild for clips. {e}");
                    }
                    return Ok(VecDeque::new());
                }
            }
        }
        let pending = self.catalogue.pending(lib);
        self.pending = pending.len();
        if !lib.running {
            return Ok(VecDeque::new());
        }
        Ok(pending
            .into_iter()
            // Prioritize local files of the same size, including those waiting
            // for a second scan. Only Funkbild's SHA-256 deduplication can match
            // the pair. If it returns another ID, download on the next scan.
            .filter(|id| !upload_sizes.contains(&self.catalogue.items[id].size))
            .map(|id| id.to_string())
            .filter(|id| self.failed.get(id).is_none_or(|f| f.at.elapsed() >= RETRY))
            .collect())
    }

    pub fn transferred(&mut self, id: &str, manual: bool) {
        if !manual {
            self.pending = self.pending.saturating_sub(1);
        }
        self.failed.remove(id);
        if self.failed.is_empty() {
            self.error.clear();
        }
    }

    pub fn failure(&mut self, id: &str, manual: bool, e: &anyhow::Error) {
        if let Some(rate) = e.downcast_ref::<RateLimited>() {
            self.limited_until = Some(Instant::now() + rate.0);
            self.error = rate.to_string();
        } else if crate::api::not_found(e) {
            self.catalogue.forget(id);
            self.transferred(id, manual);
            if manual {
                self.error = "That original is unavailable on Funkbild.".into();
            }
        } else if manual {
            self.error = format!("Couldn’t download the original. {}", crate::api::reason(e));
        } else {
            // Activity lists it, so it needs no banner.
            self.failed.insert(
                id.to_owned(),
                Failure {
                    reason: crate::api::reason(e),
                    waiting: e.is::<reqwest::Error>(),
                    at: Instant::now(),
                },
            );
        }
    }
}

#[derive(Default)]
pub struct Catalogue {
    items: BTreeMap<Uuid, Original>,
    refreshed: HashSet<Uuid>,
    newest: Option<Watermark>,
    checked: Option<Instant>,
    full: Option<Instant>,
}

impl Catalogue {
    pub fn due(&self) -> bool {
        self.checked.is_none_or(|t| t.elapsed() >= POLL)
    }

    pub fn refresh(&mut self, api: &Api, account: &str, cancel: impl Fn() -> bool) -> Result<()> {
        // Use the server's timestamps (inclusive), never the computer clock.
        // A periodic full pass catches removals and concurrent page insertions.
        let since = self
            .full
            .filter(|t| t.elapsed() < FULL_SCAN)
            .and(self.newest.as_ref())
            .map(|(_, raw)| raw.as_str());
        let mut newest = since.and(self.newest.clone());
        let mut batch = BTreeMap::new();
        let mut cursors = HashSet::new();
        let mut cursor = None;
        loop {
            ensure!(!cancel(), "Sync interrupted");
            let page = api.originals(account, since, cursor.as_deref())?;
            if page.newest > newest {
                newest = page.newest;
            }
            batch.extend(page.items.into_iter().map(|item| (item.id, item)));
            let Some(next) = page.next else { break };
            ensure!(
                !next.is_empty() && cursors.insert(next.clone()),
                "Invalid Funkbild clip cursor"
            );
            cursor = Some(next);
        }
        // Never advance the checkpoint or discard older entries on a failed page.
        ensure!(!cancel(), "Sync interrupted");
        if since.is_none() {
            self.items.clear();
            self.full = Some(Instant::now());
        }
        self.refreshed.extend(batch.keys().copied());
        self.items.append(&mut batch);
        self.newest = newest;
        self.checked = Some(Instant::now());
        Ok(())
    }

    /// Also update clips outside Recent when a previously synced draft gets
    /// published. Don't overwrite a newer metadata poll with an old listing.
    pub fn apply_dates(&mut self, lib: &mut Library) -> bool {
        let refreshed = std::mem::take(&mut self.refreshed);
        !refreshed.is_empty()
            && lib.update_clip_dates(|id| {
                let id = refreshed.get(&Uuid::parse_str(id).ok()?)?;
                self.get(id)?.clip.posted_at()
            })
    }

    pub fn pending(&self, lib: &Library) -> Vec<Uuid> {
        let known: HashSet<_> = lib
            .uploads
            .values()
            .map(|r| r.id.as_str())
            .chain(lib.retired.iter().map(String::as_str))
            .collect();
        let mut pending: Vec<_> = self
            .items
            .values()
            .filter(|source| !known.contains(source.id.to_string().as_str()))
            .collect();
        pending.sort_by_key(|source| std::cmp::Reverse(source.updated));
        pending.into_iter().map(|source| source.id).collect()
    }

    pub fn get(&self, id: &Uuid) -> Option<&Original> {
        self.items.get(id)
    }

    pub fn forget(&mut self, id: &str) {
        if let Ok(id) = Uuid::parse_str(id) {
            self.items.remove(&id);
        }
    }

    /// Keep a restore action for older missing recordings beyond the recent 20.
    pub fn missing(&self, lib: &Library, scan: &Scan) -> Vec<Original> {
        let mut missing: HashSet<_> = lib.retired.iter().map(String::as_str).collect();
        missing.extend(
            lib.uploads
                .values()
                .filter(|r| r.synced.is_some())
                .map(|r| r.id.as_str()),
        );
        for (path, record) in &lib.uploads {
            if scan.matches(path, record) {
                missing.remove(record.id.as_str());
            }
        }
        let mut rows: Vec<_> = missing
            .into_iter()
            .filter(|id| !lib.metadata.get(*id).is_some_and(|m| m.unavailable))
            .filter_map(|id| self.items.get(&Uuid::parse_str(id).ok()?).cloned())
            .collect();
        rows.sort_by_cached_key(|r| (r.clip.title.to_lowercase(), r.id));
        rows
    }
}

// One flat, portable filename. Never accept path components, an extension or a
// Content-Disposition filename from the server. Keep enough space for suffixes.
pub fn filename(original: &Original, n: u32) -> String {
    let mut name = String::new();
    for ch in original.clip.title.chars() {
        if name.len() >= 140 {
            break;
        }
        if ch.is_alphanumeric() || " -_()[]".contains(ch) {
            name.push(ch);
        } else if !name.ends_with(' ') {
            name.push(' ');
        }
    }
    let mut title = name.trim();
    if title.is_empty() {
        title = "Clip"
    }
    let suffix = if n == 1 {
        String::new()
    } else {
        format!(" ({n})")
    };
    format!("{title} [{:08x}]{suffix}.mp4", original.id.as_fields().0)
}

/// Recover a completed placement if Sync stopped before saving library.json.
/// A name or byte count alone is never proof of a matching recording.
fn same_file(tmp: &mut std::fs::File, destination: &Path) -> Result<bool> {
    let Ok(info) = stamp(destination) else {
        return Ok(false);
    };
    if tmp.metadata()?.len() != info.size {
        return Ok(false);
    }
    tmp.seek(SeekFrom::Start(0))?;
    let mut existing = std::fs::File::open(destination)?;
    let (mut a, mut b) = (vec![0; 128 * 1024], vec![0; 128 * 1024]);
    loop {
        let n = tmp.read(&mut a)?;
        if n == 0 {
            return Ok(stamp(destination).ok() == Some(info));
        }
        existing.read_exact(&mut b[..n])?;
        if a[..n] != b[..n] {
            return Ok(false);
        }
    }
}

pub fn save(
    api: &Api,
    lib: &Library,
    original: &Original,
    mut progress: impl FnMut(&Path, u64, f64) -> Result<()>,
) -> Result<(PathBuf, Record)> {
    let dir = lib
        .downloads
        .as_ref()
        .context("Choose a Funkbild download folder")?;
    lib.check_downloads(dir)?;
    ensure!(
        fs2::available_space(dir)? >= original.size.saturating_add(100 * 1024 * 1024),
        "Not enough space in the Funkbild download folder"
    );
    let mut tmp = tempfile::Builder::new()
        .prefix(".funkbild-")
        .suffix(".part")
        .tempfile_in(dir)
        .context("Cannot write to the Funkbild download folder")?;
    let label = dir.join(filename(original, 1));
    api.download(original, tmp.as_file_mut(), |done, rate| {
        progress(&label, done, rate)
    })?;
    tmp.as_file().sync_all()?;
    ensure!(
        tmp.as_file().metadata()?.len() == original.size,
        "Incomplete original"
    );
    let mut n = 1;
    let path = loop {
        lib.check_downloads(dir)?;
        progress(&label, original.size, 0.)?;
        let path = dir.join(filename(original, n));
        match tmp.persist_noclobber(&path) {
            Ok(_) => break path,
            Err(e) if e.error.kind() == ErrorKind::AlreadyExists => {
                tmp = e.file;
                if lib
                    .uploads
                    .get(&path)
                    .is_none_or(|r| r.id == original.id.to_string())
                    && same_file(tmp.as_file_mut(), &path)?
                {
                    break path;
                }
                n += 1;
                ensure!(n <= 100, "Too many recordings share the same filename");
            }
            Err(e) => return Err(e.error).context("Couldn’t save the original"),
        }
    };
    let record = Record {
        posted_at: original.clip.posted_at(),
        original: Some((&original.clip).into()),
        stamp: stamp(&path)?,
        id: original.id.to_string(),
        slug: original
            .clip
            .game_ref
            .as_ref()
            .map(|game| game.slug.clone()),
        synced: None,
        chunk: 0,
        sent: original.size,
        dedup_key: None,
    };
    Ok((path, record))
}
