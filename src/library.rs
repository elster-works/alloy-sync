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
    pub uploads: BTreeMap<PathBuf, Record>,
    #[serde(default)]
    pub metadata: crate::recent::Cache,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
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
    pub fn check_root(&self, root: &Path) -> Result<()> {
        ensure!(
            !self
                .roots
                .iter()
                .any(|r| r.starts_with(root) || root.starts_with(r)),
            "This folder overlaps an existing recording folder"
        );
        Ok(())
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
    fn stop_if_empty(&mut self) {
        if !self.rules.values().any(|r| r.enabled) {
            self.running = false;
        }
    }
    pub fn has_active_folder(&self) -> bool {
        self.rules.keys().any(|dir| self.active(dir))
    }
    pub fn active(&self, dir: &Path) -> bool {
        self.rules.get(dir).is_some_and(|r| r.enabled)
            && dir
                .ancestors()
                .any(|p| self.roots.contains(p) && !self.paused.contains(p))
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
            }
        }
        record.synced = Some(SystemTime::now());
        self.uploads.insert(path, record);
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
    pub fn ready(&self, old: &Self, lib: &Library) -> Vec<PathBuf> {
        self.clips
            .iter()
            .filter(|(p, s)| {
                old.clips.get(*p) == Some(*s)
                    && lib.active(p.parent().unwrap())
                    && !lib
                        .uploads
                        .get(*p)
                        .is_some_and(|r| r.stamp == **s && r.synced.is_some())
            })
            .map(|(p, _)| p.clone())
            .collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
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
        legacy["root"] = serde_json::json!(a);
        fs::write(&path, legacy.to_string()).unwrap();
        let mut lib = Library::load(&path).unwrap();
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
