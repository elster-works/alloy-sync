use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Game {
    pub id: String,
    pub name: String,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Rule {
    pub enabled: bool,
    pub game: Option<Game>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Library {
    #[serde(alias = "root", deserialize_with = "read_roots")]
    pub roots: BTreeSet<PathBuf>,
    #[serde(default)]
    pub paused: BTreeSet<PathBuf>,
    pub rules: BTreeMap<PathBuf, Rule>,
    pub running: bool,
    pub instance: String,
    pub account: String,
    pub signed_in: bool,
    /// Two-way sync is opt-in. Older libraries stay upload-only.
    #[serde(default)]
    pub downloads: Option<PathBuf>,
    /// Completed transfers in either direction and pending upload checkpoints.
    /// Keep the original JSON key so existing devices keep their history.
    pub uploads: BTreeMap<PathBuf, Record>,
    /// A recorder can reuse a path for a different clip. Remember the former
    /// ID so an incremental or full listing can't recreate a removed original.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub retired: BTreeSet<String>,
    /// Recordings that stay off Funkbild until someone uploads them by hand.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub skipped: BTreeMap<PathBuf, Skip>,
    /// Recordings to upload whether or not their folder does.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub requested: BTreeSet<PathBuf>,
    #[serde(default)]
    pub metadata: crate::recent::Cache,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Skip {
    pub stamp: Stamp,
    pub at: SystemTime,
    /// It was in the folder before Upload was turned on. Nobody chose to
    /// skip it, so it has no place in Activity.
    #[serde(default)]
    pub existing: bool,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct OriginalInfo {
    pub title: String,
    pub game_id: Option<String>,
}

impl From<&crate::recent::Clip> for OriginalInfo {
    fn from(clip: &crate::recent::Clip) -> Self {
        Self {
            title: clip.title.clone(),
            game_id: clip.game_id.clone(),
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    /// Retain the listing date even after the metadata cache evicts this clip.
    #[serde(
        default,
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub posted_at: Option<time::OffsetDateTime>,
    /// The download filename has a local collision-avoidance suffix. Preserve
    /// the actual title and game for an explicit Re-upload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<OriginalInfo>,
    #[serde(default)]
    pub dedup_key: Option<String>,
    pub chunk: u64,
    pub sent: u64,
    pub slug: Option<String>,
    pub stamp: Stamp,
    pub id: String,
    pub synced: Option<SystemTime>,
}
impl Record {
    pub fn fresh(stamp: Stamp) -> Self {
        Self {
            stamp,
            posted_at: None,
            original: None,
            id: uuid::Uuid::new_v4().to_string(),
            slug: None,
            synced: None,
            dedup_key: None,
            chunk: 0,
            sent: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    pub modified: SystemTime,
    pub size: u64,
}

pub fn stamp(path: &Path) -> Result<Stamp> {
    let meta = path.symlink_metadata()?;
    ensure!(meta.is_file(), "Recording is no longer a regular file");
    Ok(Stamp {
        modified: meta.modified()?,
        size: meta.len(),
    })
}
fn read_roots<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeSet<PathBuf>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Roots {
        Legacy(PathBuf),
        Multiple(BTreeSet<PathBuf>),
    }
    Ok(match Roots::deserialize(d)? {
        Roots::Legacy(p) => [p]
            .into_iter()
            .filter(|p| !p.as_os_str().is_empty())
            .collect(),
        Roots::Multiple(paths) => paths,
    })
}

impl Library {
    // Keep the server, account, folder rules and checkpoints for a later sign-in.
    pub fn end_session(&mut self) {
        self.signed_in = false;
        self.running = false;
    }

    fn outside_roots(&self, root: &Path) -> Result<()> {
        ensure!(
            !self
                .roots
                .iter()
                .any(|r| r.starts_with(root) || root.starts_with(r)),
            "This folder overlaps an existing recording folder"
        );
        Ok(())
    }
    pub fn check_root(&self, root: &Path) -> Result<()> {
        self.outside_roots(root)?;
        ensure!(
            self.downloads
                .as_ref()
                .is_none_or(|dir| !root.starts_with(dir) && !dir.starts_with(root)),
            "Choose a recording folder separate from Funkbild downloads"
        );
        Ok(())
    }

    pub fn check_downloads(&self, dir: &Path) -> Result<()> {
        ensure!(
            dir.is_absolute() && dir.canonicalize().as_deref().ok() == Some(dir) && dir.is_dir(),
            "The Funkbild download folder is unavailable. Reconnect it or choose another folder."
        );
        self.outside_roots(dir).map_err(|_| {
            anyhow::anyhow!("Choose a download folder separate from your recording folders")
        })
    }
    pub fn add(&mut self, root: PathBuf) -> Result<()> {
        self.check_root(&root)?;
        self.roots.insert(root);
        Ok(())
    }
    pub fn remove(&mut self, root: &Path) {
        if self.roots.remove(root) {
            self.paused.remove(root);
            self.rules.retain(|p, _| !p.starts_with(root));
            self.skipped.retain(|p, _| !p.starts_with(root));
            self.requested.retain(|p| !p.starts_with(root));
            self.stop_if_empty();
        }
    }
    pub fn pause(&mut self, root: PathBuf, paused: bool) {
        if paused && self.roots.contains(&root) {
            self.paused.insert(root);
        } else {
            self.paused.remove(&root);
        }
    }
    pub fn toggle(&mut self, p: PathBuf) {
        if self.roots.iter().any(|r| p.starts_with(r)) {
            let rule = self.rules.entry(p).or_default();
            rule.enabled = !rule.enabled;
            self.stop_if_empty();
        }
    }
    /// Turning a folder on uploads what gets recorded from then on. Years of
    /// older recordings only follow when someone asks for them.
    pub fn keep_existing(&mut self, dir: &Path, scan: &Scan) {
        self.skipped
            .retain(|p, skip| !skip.existing || p.parent() != Some(dir));
        if !self.rules.get(dir).is_some_and(|r| r.enabled) {
            return;
        }
        for (path, &stamp) in &scan.clips {
            if path.parent() == Some(dir)
                && !self.synced(path, stamp)
                && !self.requested.contains(path)
                && self.skipped.get(path).is_none_or(|s| s.stamp != stamp)
            {
                let at = SystemTime::now();
                self.skipped.insert(
                    path.clone(),
                    Skip {
                        stamp,
                        at,
                        existing: true,
                    },
                );
            }
        }
    }

    /// Upload one recording, even from a folder that is off or paused.
    pub fn request(&mut self, path: PathBuf, scan: &Scan) -> bool {
        let Some(&stamp) = scan.clips.get(&path) else {
            return false;
        };
        if self.synced(&path, stamp) || !self.roots.iter().any(|r| path.starts_with(r)) {
            return false;
        }
        self.skipped.remove(&path);
        self.requested.insert(path);
        true
    }

    /// Leave a recording alone. Parts that already arrived stay checkpointed,
    /// so a later upload carries on from there.
    pub fn skip(&mut self, path: PathBuf, scan: &Scan) {
        self.requested.remove(&path);
        if let Some(&stamp) = scan.clips.get(&path)
            && !self.synced(&path, stamp)
        {
            let at = SystemTime::now();
            self.skipped.insert(
                path,
                Skip {
                    stamp,
                    at,
                    existing: false,
                },
            );
        }
    }

    /// Forget choices about recordings that are gone. A folder on a drive that
    /// is disconnected keeps them.
    pub fn prune(&mut self, scan: &Scan) -> bool {
        let count = self.skipped.len() + self.requested.len();
        let roots = &self.roots;
        let kept = |p: &Path| {
            scan.clips.contains_key(p)
                || !p
                    .ancestors()
                    .any(|dir| roots.contains(dir) && scan.folders.contains_key(dir))
        };
        self.skipped.retain(|p, _| kept(p));
        self.requested.retain(|p| kept(p));
        count != self.skipped.len() + self.requested.len()
    }

    pub fn synced(&self, path: &Path, stamp: Stamp) -> bool {
        self.uploads
            .get(path)
            .is_some_and(|r| r.stamp == stamp && r.synced.is_some())
    }

    /// Whether this version of a recording should go to Funkbild.
    fn wants(&self, path: &Path, stamp: Stamp) -> bool {
        !self.synced(path, stamp)
            && (self.requested.contains(path)
                || self.active(path.parent().unwrap())
                    && self.skipped.get(path).is_none_or(|s| s.stamp != stamp))
    }

    pub fn stop_if_empty(&mut self) {
        if !self.has_folders() {
            self.running = false;
        }
    }
    pub fn has_folders(&self) -> bool {
        self.downloads.is_some()
            || !self.requested.is_empty()
            || self.rules.values().any(|r| r.enabled)
    }
    pub fn has_active_folder(&self) -> bool {
        self.downloads.is_some()
            || !self.requested.is_empty()
            || self.rules.keys().any(|dir| self.active(dir))
    }
    pub fn active(&self, dir: &Path) -> bool {
        !self
            .downloads
            .as_ref()
            .is_some_and(|folder| dir.starts_with(folder))
            && self.rules.get(dir).is_some_and(|r| r.enabled)
            && dir
                .ancestors()
                .any(|p| self.roots.contains(p) && !self.paused.contains(p))
    }

    pub fn track(&mut self, path: PathBuf, record: Record) {
        if let Some(old) = self.uploads.get(&path)
            && old.synced.is_some()
            && old.id != record.id
        {
            self.retired.insert(old.id.clone());
        }
        self.uploads.insert(path, record);
    }

    pub fn update_clip_dates(
        &mut self,
        lookup: impl Fn(&str) -> Option<time::OffsetDateTime>,
    ) -> bool {
        let mut changed = false;
        for record in self.uploads.values_mut().filter(|r| r.synced.is_some()) {
            if let Some(date) = lookup(&record.id)
                && record.posted_at != Some(date)
            {
                record.posted_at = Some(date);
                changed = true;
            }
        }
        changed
    }

    pub fn update_metadata(&mut self, cache: crate::recent::Cache) {
        // The monitor sends whole snapshots. An unchanged entry can be
        // older than a publication we just learned of via the owner list.
        let previous = std::mem::take(&mut self.metadata);
        self.update_clip_dates(|id| {
            let date = cache.get(id)?.clip.as_ref()?.posted_at()?;
            let before = previous.get(id).and_then(|m| m.clip.as_ref()?.posted_at());
            (before != Some(date)).then_some(date)
        });
        self.metadata = cache;
    }

    pub fn finish(&mut self, path: PathBuf, mut record: Record, replaced: Option<&str>) {
        // Copies and renames deduplicated to the same draft should follow its replacement.
        if let Some(id) = replaced {
            for other in self
                .uploads
                .values_mut()
                .filter(|r| r.synced.is_some() && r.id == id)
            {
                other.id.clone_from(&record.id);
                other.slug.clone_from(&record.slug);
                other.posted_at = record.posted_at;
            }
        }
        record.synced = Some(SystemTime::now());
        self.skipped.remove(&path);
        self.requested.remove(&path);
        self.track(path, record);
    }

    pub fn load(path: &Path) -> Result<Self> {
        match fs::read(path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes).context("Cannot read saved library")?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        let tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        serde_json::to_writer(tmp.as_file(), self)?;
        tmp.as_file().sync_all()?;
        tmp.persist(path)?;
        Ok(())
    }
}
#[derive(Default)]
pub struct Scan {
    pub folders: BTreeMap<PathBuf, usize>,
    pub clips: BTreeMap<PathBuf, Stamp>,
    pub skipped: usize,
}
impl Scan {
    // Only track files that Sync placed in the destination. An unrelated MP4
    // in the same folder is neither an upload candidate nor a synced copy.
    pub fn include_downloads(&mut self, lib: &Library) -> Result<()> {
        let Some(dir) = &lib.downloads else {
            return Ok(());
        };
        lib.check_downloads(dir)?;
        for (path, record) in lib
            .uploads
            .range(dir.clone()..)
            .take_while(|(path, _)| path.starts_with(dir))
        {
            if path.parent() == Some(dir)
                && record.synced.is_some()
                && stamp(path).ok() == Some(record.stamp)
            {
                self.clips.insert(path.clone(), record.stamp);
            }
        }
        Ok(())
    }

    pub fn matches(&self, path: &Path, record: &Record) -> bool {
        record.synced.is_some() && self.clips.get(path) == Some(&record.stamp)
    }

    pub fn merge(&mut self, mut other: Self) {
        self.folders.append(&mut other.folders);
        self.clips.append(&mut other.clips);
        self.skipped += other.skipped;
    }

    pub fn read(root: &Path) -> Result<Self> {
        let mut scan = Self::default();
        ensure!(
            root.is_absolute() && root.canonicalize()? == root,
            "Choose the recording folder again"
        );
        let mut dirs = vec![root.to_owned()];
        while let Some(dir) = dirs.pop() {
            let entries = match fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(e) if dir == root => return Err(e.into()),
                Err(_) => {
                    scan.skipped += 1;
                    continue;
                }
            };
            let mut count = 0;
            for entry in entries {
                let Ok(entry) = entry else {
                    scan.skipped += 1;
                    continue;
                };
                let path = entry.path();
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    scan.skipped += 1;
                    continue;
                };
                if name.starts_with('.') {
                    continue;
                }
                let Ok(kind) = entry.file_type() else {
                    scan.skipped += 1;
                    continue;
                };
                if kind.is_dir() {
                    dirs.push(path)
                } else if kind.is_file()
                    && path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("mp4"))
                    && let Ok(s) = stamp(&path)
                    && s.size > 0
                {
                    scan.clips.insert(path, s);
                    count += 1;
                }
            }
            scan.folders.insert(dir, count);
        }
        Ok(scan)
    }
    pub fn awaiting_upload<'a>(
        &'a self,
        lib: &'a Library,
    ) -> impl Iterator<Item = (&'a PathBuf, &'a Stamp)> {
        self.clips.iter().filter(|(p, s)| lib.wants(p, **s))
    }

    /// Recordings that stopped growing, newest first. What someone just
    /// recorded goes out ahead of a backlog.
    pub fn ready(&self, old: &Self, lib: &Library) -> Vec<PathBuf> {
        let mut ready: Vec<_> = self
            .awaiting_upload(lib)
            .filter(|(p, s)| old.clips.get(*p) == Some(*s))
            .collect();
        ready.sort_by_key(|(_, s)| std::cmp::Reverse(s.modified));
        ready.into_iter().map(|(p, _)| p.clone()).collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destinations_and_recording_roots_never_overlap_in_either_direction() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = tmp.path().canonicalize()?;
        let root = base.join("Recordings");
        let downloads = base.join("Funkbild");
        fs::create_dir_all(root.join("Game"))?;
        fs::create_dir_all(downloads.join("Game"))?;
        let mut lib = Library::default();
        lib.add(root.clone())?;
        for dir in [base.clone(), root.clone(), root.join("Game")] {
            assert!(lib.check_downloads(&dir).is_err());
        }
        assert!(lib.check_downloads(&downloads).is_ok());
        lib.downloads = Some(downloads.clone());
        lib.running = true;
        lib.remove(&root);
        assert!(lib.running && lib.has_active_folder());
        for dir in [base.clone(), downloads.clone(), downloads.join("Game")] {
            assert!(lib.add(dir).is_err());
        }
        let unrelated = downloads.join("Other.mp4");
        fs::write(&unrelated, b"not a transfer")?;
        let mut scan = Scan::default();
        scan.include_downloads(&lib)?;
        assert!(scan.clips.is_empty());
        assert!(lib.check_downloads(&unrelated).is_err());
        #[cfg(unix)]
        {
            let link = base.join("link");
            std::os::unix::fs::symlink(&root, &link)?;
            assert!(lib.check_downloads(&link).is_err());
        }
        Ok(())
    }

    #[test]
    fn reusing_a_path_does_not_make_its_previous_clip_new_again() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let db = tmp.path().join("library.json");
        let path = tmp.path().join("Replay.mp4");
        fs::write(&path, "first")?;
        let mut lib = Library::default();
        let first = Record::fresh(stamp(&path)?);
        let first_id = first.id.clone();
        lib.finish(path.clone(), first, None);
        fs::write(&path, "second")?;
        let second = Record::fresh(stamp(&path)?);
        lib.track(path, second);
        lib.save(&db)?;
        let saved = Library::load(&db)?;
        assert!(saved.retired.contains(&first_id));
        assert_eq!(saved.uploads.len(), 1);
        Ok(())
    }

    #[test]
    fn ending_a_session_keeps_folder_settings_and_upload_history_on_restart() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("Clips");
        let file = root.join("Replay.mp4");
        fs::create_dir(&root)?;
        fs::write(&file, b"recording")?;
        let mut lib = Library {
            instance: "https://funkbild.example".into(),
            account: "original-account".into(),
            signed_in: true,
            running: true,
            ..Library::default()
        };
        lib.add(root.clone())?;
        lib.toggle(root.clone());
        let mut record = Record::fresh(stamp(&file)?);
        record.synced = Some(SystemTime::now());
        lib.uploads.insert(file.clone(), record.clone());

        lib.end_session();
        let path = tmp.path().join("library.json");
        lib.save(&path)?;
        let saved = Library::load(&path)?;
        assert!(!saved.running && !saved.signed_in);
        assert_eq!(saved.instance, lib.instance);
        assert_eq!(saved.account, lib.account);
        assert!(saved.roots.contains(&root) && saved.rules[&root].enabled);
        assert!(saved.uploads.get(&file) == Some(&record));
        Ok(())
    }

    #[test]
    fn turning_a_folder_on_leaves_older_recordings_until_someone_asks() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?.join("Clips");
        fs::create_dir(&root)?;
        let [old, fresh, unsure] =
            ["old", "fresh", "unsure"].map(|n| root.join(n).with_extension("mp4"));
        fs::write(&old, "old")?;
        fs::write(&unsure, "still recor")?;
        let mut lib = Library::default();
        lib.add(root.clone())?;
        let before = Scan::read(&root)?;
        lib.toggle(root.clone());
        lib.keep_existing(&root, &before);
        assert!(before.ready(&before, &lib).is_empty());

        // A recording in progress counts as new once it finishes.
        fs::write(&fresh, "fresh")?;
        fs::write(&unsure, "still recording")?;
        let scan = Scan::read(&root)?;
        let ready: BTreeSet<_> = scan.ready(&scan, &lib).into_iter().collect();
        assert_eq!(ready, [fresh.clone(), unsure.clone()].into());

        // Explicit choices survive a restart and win over the folder's switch.
        assert!(lib.request(old.clone(), &scan));
        lib.skip(fresh.clone(), &scan);
        lib.toggle(root.clone());
        lib.keep_existing(&root, &scan);
        let db = tmp.path().join("library.json");
        lib.save(&db)?;
        let mut lib = Library::load(&db)?;
        assert_eq!(scan.ready(&scan, &lib), std::slice::from_ref(&old));
        assert!(lib.has_active_folder());
        lib.toggle(root.clone());
        lib.keep_existing(&root, &scan);
        assert_eq!(scan.ready(&scan, &lib), std::slice::from_ref(&old));
        assert!(!lib.skipped[&fresh].existing && lib.skipped[&unsure].existing);

        lib.finish(old.clone(), Record::fresh(stamp(&old)?), None);
        assert!(lib.requested.is_empty() && scan.ready(&scan, &lib).is_empty());
        assert!(!lib.request(old, &scan));
        assert!(!lib.request(tmp.path().join("elsewhere.mp4"), &scan));

        // An unplugged drive keeps the choice. A deleted recording drops it.
        assert!(!lib.prune(&Scan::default()));
        fs::remove_file(&fresh)?;
        assert!(lib.prune(&Scan::read(&root)?));
        assert!(!lib.skipped.contains_key(&fresh));
        Ok(())
    }

    #[test]
    fn migrate_pause_and_remove_independent_roots() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path().canonicalize().unwrap();
        let path = base.join("library.json");
        let a = base.join("Medal");
        let b = base.join("Medal 2");
        let dir = a.join("Game");
        fs::create_dir_all(&dir).unwrap();
        fs::create_dir(&b).unwrap();
        let clip = dir.join("a.mp4");
        let other = b.join("b.mp4");
        fs::write(&clip, "clip").unwrap();
        fs::write(&other, "other").unwrap();
        let mut legacy = serde_json::to_value(Library::default()).unwrap();
        legacy.as_object_mut().unwrap().remove("roots");
        legacy.as_object_mut().unwrap().remove("paused");
        legacy.as_object_mut().unwrap().remove("downloads");
        legacy["root"] = serde_json::json!(a);
        fs::write(&path, legacy.to_string()).unwrap();
        let mut lib = Library::load(&path).unwrap();
        assert!(lib.downloads.is_none() && lib.retired.is_empty());
        assert!(lib.roots.contains(&a));
        assert!(lib.add(dir.clone()).is_err());
        assert!(lib.add(base.clone()).is_err());
        lib.toggle(dir.clone());
        lib.rules.get_mut(&dir).unwrap().game = Some(Game {
            id: "1".into(),
            name: "Game".into(),
        });
        lib.running = true;
        lib.add(b.clone()).unwrap();
        let mut scan = Scan::read(&a).unwrap();
        scan.merge(Scan::read(&b).unwrap());
        assert_eq!(scan.ready(&scan, &lib), vec![clip.clone()]);
        lib.toggle(b.clone());
        lib.pause(a.clone(), true);
        lib.save(&path).unwrap();
        let mut lib = Library::load(&path).unwrap();
        assert_eq!(scan.ready(&scan, &lib), vec![other.clone()]);
        assert!(lib.running);
        lib.pause(a.clone(), false);
        assert!(lib.rules[&dir].game.is_some());
        assert_eq!(scan.ready(&scan, &lib).len(), 2);
        lib.remove(&a);
        assert!(!lib.rules.contains_key(&dir));
        assert!(lib.running && clip.exists());
        assert_eq!(scan.ready(&scan, &lib), vec![other]);
        lib.remove(&b);
        assert!(!lib.running);
    }
    #[test]
    fn only_stable_enabled_unsynced_files() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let folder = root.join("Game");
        fs::create_dir(&folder).unwrap();
        let p = folder.join("round.MP4");
        for name in [
            "other.mp4",
            "Game/demo.mov",
            "Game/.tmp.mp4",
            "Game/round.MP4",
        ] {
            fs::write(root.join(name), "clip").unwrap()
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&root, folder.join("loop")).unwrap();
        let mut lib = Library {
            roots: [root.clone()].into(),
            ..Library::default()
        };
        let first = Scan::read(&root).unwrap();
        assert_eq!(first.clips.len(), 2);
        assert!(first.ready(&first, &lib).is_empty());
        lib.rules.entry(folder).or_default().enabled = true;
        fs::write(&p, "longer").unwrap();
        let next = Scan::read(&root).unwrap();
        assert!(next.ready(&first, &lib).is_empty());
        assert_eq!(next.ready(&next, &lib), vec![p.clone()]);
        lib.uploads.insert(
            p.clone(),
            Record {
                posted_at: None,
                original: None,
                slug: None,
                dedup_key: None,
                chunk: 0,
                sent: 0,
                stamp: next.clips[&p],
                id: "123".into(),
                synced: Some(SystemTime::now()),
            },
        );
        let path = root.join("state.json");
        lib.remove(&root);
        lib.add(root.clone()).unwrap();
        lib.toggle(root.join("Game"));
        assert!(lib.has_active_folder());
        lib.save(&path).unwrap();
        assert!(next.ready(&next, &Library::load(&path).unwrap()).is_empty());
    }
}
