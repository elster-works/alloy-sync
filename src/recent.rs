//! Read-only Funkbild metadata for recent and browsed clips. The upload worker owns the
//! durable library. A separate reader keeps the UI live even during a long PUT.
use crate::{
    State,
    api::{Api, RateLimited, SessionExpired, StorageUsage},
    library::{Library, Record, Scan, Stamp},
    worker::Command,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant, SystemTime},
};
use time::OffsetDateTime;

pub const LIMIT: usize = 20;
pub const TRAY_LIMIT: usize = 3;

pub struct Recent {
    pub synced: SystemTime,
    pub posted_at: Option<OffsetDateTime>,
    pub path: PathBuf,
    pub stamp: Stamp,
    pub remote: Remote,
}

pub struct Remote {
    pub id: String,
    pub slug: Option<String>,
}

impl From<&Record> for Remote {
    fn from(record: &Record) -> Self {
        Self {
            id: record.id.clone(),
            slug: record.slug.clone(),
        }
    }
}

pub fn latest(lib: &Library, scan: &Scan) -> Vec<Recent> {
    let mut rows: Vec<_> = lib
        .uploads
        .iter()
        .filter_map(|(path, r)| Some((r.synced?, path, r)))
        .collect();
    // Rank before applying the limit. Restoring an old recording must not
    // bump a more recent clip out of the tray or the full list.
    rows.sort_by_key(|&(synced, _, r)| {
        std::cmp::Reverse((r.posted_at.unwrap_or_else(|| synced.into()), synced))
    });
    // Keep the most recent date, but use an actual surviving copy for the
    // preview and Re-upload if a newer duplicate has since been removed.
    let mut local = BTreeMap::new();
    for &(_, path, record) in &rows {
        if scan.matches(path, record) {
            local.entry(&record.id).or_insert((path, record));
        }
    }
    let mut seen = HashSet::new();
    let (mut visible, mut hidden) = (0, 0);
    rows.into_iter()
        .filter(|(_, _, r)| seen.insert(&r.id))
        .filter_map(|(synced, path, r)| {
            let copy = local.get(&r.id).copied();
            // Continue to recheck recently missing pairs in case access returns,
            // without spending visible slots on them.
            let count = if copy.is_none() && lib.metadata.get(&r.id).is_some_and(|m| m.unavailable)
            {
                &mut hidden
            } else {
                &mut visible
            };
            *count += 1;
            let posted_at = r.posted_at;
            let (path, r) = copy.unwrap_or((path, r));
            (*count <= LIMIT).then(|| Recent {
                synced,
                posted_at,
                path: path.clone(),
                stamp: r.stamp,
                remote: r.into(),
            })
        })
        .collect()
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pending,
    Processing,
    Failed,
    Ready,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Privacy {
    Private,
    Unlisted,
    Public,
    #[serde(other)]
    Unknown,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct GameRef {
    pub name: String,
    pub slug: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Clip {
    pub title: String,
    #[serde(default, with = "time::serde::rfc3339::option")]
    created_at: Option<OffsetDateTime>,
    #[serde(default, with = "time::serde::rfc3339::option")]
    published_at: Option<OffsetDateTime>,
    pub game_id: Option<String>,
    pub game_ref: Option<GameRef>,
    pub game: Option<String>,
    pub status: Status,
    pub privacy: Privacy,
    #[serde(default)]
    pub encode_active: bool,
    pub failure_reason: Option<String>,
}

impl Clip {
    /// Match Funkbild's listing date, which is independent of edits and downloads.
    pub fn posted_at(&self) -> Option<OffsetDateTime> {
        self.published_at.or(self.created_at)
    }

    pub fn processing(&self) -> bool {
        matches!(self.status, Status::Pending | Status::Processing) || self.encode_active
    }
    pub fn game_name(&self) -> Option<&str> {
        self.game_ref
            .as_ref()
            .map(|g| g.name.as_str())
            .or(self.game.as_deref())
    }
    pub fn label(&self) -> &'static str {
        match self.status {
            Status::Failed => "Processing failed",
            _ if self.processing() => "Processing",
            Status::Unknown => "Synced",
            _ => match self.privacy {
                Privacy::Private => "Private",
                Privacy::Unlisted => "Unlisted",
                Privacy::Public => "Published",
                Privacy::Unknown => "Synced",
            },
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Metadata {
    pub clip: Option<Clip>,
    pub unavailable: bool,
}
pub type Cache = BTreeMap<String, Metadata>;

pub enum Response {
    Unchanged,
    Missing,
    Found(Box<Clip>, Option<String>),
}

// Keep validators and scheduling data in memory. A new session always
// revalidates the cached rows, even if the previous session ended offline.
#[derive(Default)]
struct Schedule {
    etag: Option<String>,
    checked: Option<Instant>,
}

impl Schedule {
    fn apply(&mut self, cache: &mut Cache, id: &str, response: Response) -> bool {
        let value = match response {
            Response::Unchanged => return false,
            Response::Missing => {
                self.etag = None;
                Metadata {
                    clip: cache.get(id).and_then(|m| m.clip.clone()),
                    unavailable: true,
                }
            }
            Response::Found(clip, tag) => {
                self.etag = tag;
                Metadata {
                    clip: Some(*clip),
                    unavailable: false,
                }
            }
        };
        if cache.get(id) == Some(&value) {
            return false;
        }
        cache.insert(id.to_owned(), value);
        true
    }

    fn due(&self, now: Instant, meta: Option<&Metadata>, opened: bool) -> bool {
        let interval = if opened {
            5
        } else if meta
            .is_some_and(|m| !m.unavailable && m.clip.as_ref().is_some_and(Clip::processing))
        {
            10
        } else {
            300
        };
        self.checked
            .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(interval))
    }
}

#[derive(Default)]
pub enum Storage {
    #[default]
    Loading,
    Usage(StorageUsage),
    Unavailable,
}

enum Request {
    Track(Vec<String>),
    Refresh(String),
    Open(Vec<String>),
    Storage,
}

pub struct Monitor {
    tx: Arc<mpsc::Sender<Request>>,
    tracked: Vec<String>,
}
impl Monitor {
    pub fn storage(&self) {
        let _ = self.tx.send(Request::Storage);
    }
    pub fn open(&self, visible: impl Iterator<Item = String>) {
        let _ = self.tx.send(Request::Open(visible.collect()));
    }
    pub fn refresh(&self, id: String) {
        let _ = self.tx.send(Request::Refresh(id));
    }
    pub fn track(&mut self, ids: Vec<String>) {
        if self.tracked != ids {
            self.tracked = ids;
            let _ = self.tx.send(Request::Track(self.tracked.clone()));
        }
    }
}

pub fn start(api: Api, app: rune::AppHandle<State>, mut cache: Cache) -> mpsc::Receiver<Cache> {
    let (tx, rx) = mpsc::channel();
    let (persist, snapshots) = mpsc::channel();
    // Only the active account's monitor owns this sender. When it drops,
    // old responses (including a late 401) cannot affect a new session.
    let tx = Arc::new(tx);
    let session = Arc::downgrade(&tx);
    let initial = cache.clone();
    app.update(move |s, _| {
        s.metadata = initial;
        s.monitor = Some(Monitor {
            tx,
            tracked: Vec::new(),
        });
    });
    std::thread::spawn(move || {
        let mut ids = Vec::new();
        let mut schedule = BTreeMap::<String, Schedule>::new();
        let mut retry_at = Instant::now();
        let mut storage_requested = false;
        let expire = || {
            let session = session.clone();
            app.update(move |s, _| {
                if session.upgrade().is_some() {
                    s.send(Command::Expired);
                }
            });
        };
        let backoff = |e: &anyhow::Error| {
            Instant::now()
                + e.downcast_ref::<RateLimited>()
                    .map_or(Duration::from_secs(30), |limit| limit.0)
        };
        loop {
            let mut opened = Vec::new();
            match rx.recv_timeout(Duration::from_secs(10)) {
                Ok(Request::Track(next)) => ids = next,
                Ok(Request::Open(visible)) => opened = visible,
                Ok(Request::Storage) => storage_requested = true,
                Ok(Request::Refresh(id)) => {
                    schedule.remove(&id);
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            if Instant::now() < retry_at {
                continue;
            }
            if storage_requested {
                storage_requested = false;
                let storage = match api.storage() {
                    Ok(usage) => Storage::Usage(usage),
                    Err(e) if e.is::<SessionExpired>() => {
                        expire();
                        return;
                    }
                    Err(e) => {
                        if crate::api::transient(&e) {
                            retry_at = backoff(&e);
                        }
                        Storage::Unavailable
                    }
                };
                let session = session.clone();
                app.update(move |s, _| {
                    if session.upgrade().is_some() {
                        s.storage = storage;
                    }
                });
                if Instant::now() < retry_at {
                    continue;
                }
            }
            schedule.retain(|id, _| ids.contains(id));
            let mut changed = false;
            cache.retain(|id, meta| {
                let keep = meta.unavailable || ids.contains(id);
                changed |= !keep;
                keep
            });
            for id in &ids {
                if session.upgrade().is_none() {
                    return;
                }
                let entry = schedule.entry(id.clone()).or_default();
                if !entry.due(Instant::now(), cache.get(id), opened.contains(id)) {
                    continue;
                }
                let result = api.clip(id, entry.etag.as_deref());
                entry.checked = Some(Instant::now());
                match result {
                    Ok(response) => changed |= entry.apply(&mut cache, id, response),
                    Err(e) if e.is::<SessionExpired>() => {
                        expire();
                        return;
                    }
                    Err(e) if crate::api::transient(&e) => {
                        // One outage should not cause twenty sequential timeouts.
                        entry.checked = None;
                        retry_at = backoff(&e);
                        break;
                    }
                    // A malformed response for one clip shouldn't hide other edits.
                    Err(_) => {}
                }
            }
            if changed {
                if persist.send(cache.clone()).is_err() {
                    return;
                }
                let next = cache.clone();
                let session = session.clone();
                app.update(move |s, _| {
                    if session.upgrade().is_some() {
                        s.metadata = next;
                        s.update_missing_copies();
                    }
                });
            }
        }
    });
    snapshots
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{Record, Stamp};

    fn info() -> Clip {
        serde_json::from_value(serde_json::json!({
            "title": "New title", "privacy": "private", "status": "ready",
            "gameRef": {"name": "Game", "slug": "game"}
        }))
        .unwrap()
    }

    #[test]
    fn clip_date_prefers_publication_then_creation_and_ignores_edits() {
        use time::macros::datetime;
        let legacy = info();
        assert_eq!(legacy.posted_at(), None);
        let mut data = serde_json::to_value(legacy).unwrap();
        data["createdAt"] = "2021-10-14T12:00:00Z".into();
        data["updatedAt"] = "2026-10-14T12:00:00Z".into();
        let draft: Clip = serde_json::from_value(data.clone()).unwrap();
        assert_eq!(draft.posted_at(), Some(datetime!(2021-10-14 12:00 UTC)));
        data["publishedAt"] = "2022-03-31T14:00:00.123+02:00".into();
        let published: Clip = serde_json::from_value(data).unwrap();
        assert_eq!(
            published.posted_at(),
            Some(datetime!(2022-03-31 12:00:00.123 UTC))
        );
    }

    #[test]
    fn restored_clips_keep_their_order_across_restarts_and_metadata_eviction() {
        use time::macros::datetime;
        let mut lib = Library::default();
        let now = SystemTime::now();
        let stamp = Stamp {
            size: 12,
            modified: now,
        };
        // The newest download is an old clip. Sorting by transfer time
        // would push clip LIMIT off the first page.
        for i in 0..=LIMIT {
            let mut r = Record::fresh(stamp);
            r.id = i.to_string();
            r.synced = Some(now - Duration::from_secs(i as u64));
            lib.uploads.insert(format!("/game/{i}.mp4").into(), r);
        }
        let old = datetime!(2022-03-31 12:00 UTC);
        let lookup = |id: &str| (id == "0").then_some(old);
        assert!(lib.update_clip_dates(lookup));
        assert!(!lib.update_clip_dates(lookup));
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("library.json");
        lib.save(&file).unwrap();
        let mut saved = Library::load(&file).unwrap();
        let rows = latest(&saved, &Scan::default());
        assert_eq!(rows.len(), LIMIT);
        assert_eq!(rows[0].remote.id, "1");
        assert_eq!(rows.last().unwrap().remote.id, LIMIT.to_string());
        // A later publication changes its position without another transfer.
        let mut published = info();
        published.created_at = Some(old);
        published.published_at = Some(now.into());
        let mut cache = Cache::new();
        cache.insert(
            "0".into(),
            Metadata {
                clip: Some(published),
                unavailable: false,
            },
        );
        saved.update_metadata(cache);
        let rows = latest(&saved, &Scan::default());
        assert_eq!(rows[0].remote.id, "0");
        assert_eq!(rows[0].posted_at, Some(now.into()));
        assert_eq!(rows[0].synced, now);
        // An unrelated monitor refresh must not undo newer owner-list dates.
        let next = OffsetDateTime::from(now) + Duration::from_secs(60);
        assert!(saved.update_clip_dates(|id| (id == "0").then_some(next)));
        let mut cache = saved.metadata.clone();
        cache.insert("1".into(), Metadata::default());
        saved.update_metadata(cache);
        assert_eq!(latest(&saved, &Scan::default())[0].posted_at, Some(next));
    }

    #[test]
    fn a_missing_duplicate_uses_the_surviving_copy_and_hidden_pairs_do_not_displace_rows() {
        let now = SystemTime::now();
        let stamp = Stamp {
            size: 16,
            modified: now,
        };
        let mut lib = Library::default();
        let mut scan = Scan::default();
        for n in 0..50 {
            let path = PathBuf::from(format!("/clips/{n}.mp4"));
            let mut r = Record::fresh(stamp);
            r.synced = Some(now - Duration::from_secs(n));
            r.id = n.to_string();
            if n < 25 {
                lib.metadata.insert(
                    r.id.clone(),
                    Metadata {
                        clip: None,
                        unavailable: true,
                    },
                );
            }
            lib.uploads.insert(path, r);
        }
        let mut older = lib.uploads[&PathBuf::from("/clips/0.mp4")].clone();
        older.synced = Some(now - Duration::from_secs(60));
        let local = PathBuf::from("/clips/copy.mp4");
        lib.uploads.insert(local.clone(), older);
        scan.clips.insert(local.clone(), stamp);
        let rows = latest(&lib, &scan);
        assert_eq!(rows[0].path, local);
        assert_eq!(rows[0].synced, now);
        assert_eq!(
            rows.iter()
                .filter(|r| r.path == local || !lib.metadata.contains_key(&r.remote.id))
                .count(),
            LIMIT
        );
        assert!(rows.len() <= LIMIT * 2);
    }

    #[test]
    fn new_status_and_privacy_values_keep_the_clip_available() {
        for (status, privacy) in [("archived", "private"), ("ready", "team")] {
            let clip: Clip = serde_json::from_value(serde_json::json!({
                "title":"Highlight", "status":status, "privacy":privacy, "newField":true
            }))
            .unwrap();
            assert_eq!(clip.label(), "Synced");
            assert_eq!(clip.title, "Highlight");
        }
    }

    #[test]
    fn edits_and_disappearance_do_not_change_upload_history() {
        let mut lib = Library::default();
        let mut schedule = Schedule::default();
        let now = SystemTime::now();
        for n in 0..24 {
            lib.uploads.insert(
                format!("/game/{n}.mp4").into(),
                Record {
                    original: None,
                    posted_at: None,
                    synced: Some(now - Duration::from_secs(n)),
                    id: n.saturating_sub(1).to_string(),
                    stamp: Stamp {
                        size: n,
                        modified: now,
                    },
                    chunk: 0,
                    sent: n,
                    slug: Some(format!("old-slug-{n}")),
                    dedup_key: None,
                },
            );
        }
        let rows = latest(&lib, &Scan::default());
        assert_eq!(rows.len(), LIMIT);
        assert_eq!(rows[0].path, PathBuf::from("/game/0.mp4"));
        assert_eq!(rows[1].remote.id, "1");
        let mut clip = info();
        let cache = &mut lib.metadata;
        assert!(schedule.apply(
            cache,
            "0",
            Response::Found(Box::new(clip.clone()), Some("tag".into()))
        ));
        assert!(!schedule.apply(cache, "0", Response::Unchanged));
        clip.privacy = Privacy::Unlisted;
        clip.title = "Renamed".into();
        assert!(schedule.apply(cache, "0", Response::Found(Box::new(clip.clone()), None)));
        assert_eq!(cache["0"].clip.as_ref().unwrap().label(), "Unlisted");
        assert!(schedule.apply(cache, "0", Response::Missing));
        assert!(schedule.etag.is_none());
        assert!(cache["0"].unavailable);
        assert_eq!(cache["0"].clip.as_ref().unwrap().title, "Renamed");
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("library.json");
        lib.save(&file).unwrap();
        let mut saved = Library::load(&file).unwrap();
        assert_eq!(saved.metadata, lib.metadata);
        assert_eq!(latest(&saved, &Scan::default())[0].synced, now);
        assert!(schedule.apply(
            &mut saved.metadata,
            "0",
            Response::Found(Box::new(clip), None)
        ));
        assert!(!saved.metadata["0"].unavailable);
    }

    #[test]
    fn processing_refreshes_faster_and_manual_opens_are_throttled() {
        let now = Instant::now();
        let mut schedule = Schedule::default();
        let mut meta = Metadata {
            clip: Some(info()),
            unavailable: false,
        };
        assert!(schedule.due(now, Some(&meta), false));
        schedule.checked = Some(now);
        assert!(!schedule.due(now, Some(&meta), true));
        let next = now + Duration::from_secs(10);
        assert!(!schedule.due(next, Some(&meta), false));
        assert!(schedule.due(next, Some(&meta), true));
        assert!(schedule.due(now + Duration::from_secs(300), Some(&meta), false));
        meta.clip.as_mut().unwrap().encode_active = true;
        assert!(schedule.due(next, Some(&meta), false));
        meta.unavailable = true;
        assert!(!schedule.due(next, Some(&meta), false));
    }
}
