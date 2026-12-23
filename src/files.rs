//! Local recordings are browsable independently of sync rules. Only the current
//! page and recent history need server metadata and decoded frames.
use crate::{
    Page, State, activity,
    library::{Library, Scan, Stamp},
    recent::Remote,
    transfer,
};
use std::{collections::BTreeMap, path::PathBuf, sync::mpsc};

pub const PAGE_SIZE: usize = 20;
pub struct Recording {
    pub path: PathBuf,
    pub stamp: Stamp,
    pub remote: Option<Remote>,
}
pub type Index = BTreeMap<PathBuf, Vec<Recording>>;

pub fn index(scan: &Scan, history: Option<&Library>) -> Index {
    let mut files = Index::new();
    for (path, &stamp) in &scan.clips {
        let remote = history
            .and_then(|lib| lib.uploads.get(path))
            .filter(|r| r.stamp == stamp && r.synced.is_some())
            .map(Remote::from);
        files
            .entry(path.parent().unwrap().to_owned())
            .or_default()
            .push(Recording {
                path: path.clone(),
                stamp,
                remote,
            });
    }
    for rows in files.values_mut() {
        rows.sort_by_key(|r| std::cmp::Reverse(r.stamp.modified));
    }
    files
}

impl State {
    pub fn folder_files(&self) -> &[Recording] {
        self.folder
            .as_ref()
            .and_then(|dir| self.files.get(dir))
            .map_or(&[], Vec::as_slice)
    }

    pub fn visible_files(&self) -> &[Recording] {
        let rows = self.folder_files();
        let start = (self.file_page * PAGE_SIZE).min(rows.len());
        &rows[start..(start + PAGE_SIZE).min(rows.len())]
    }

    pub fn visible_originals(&self) -> &[crate::api::Original] {
        let start = (self.restore_page * PAGE_SIZE).min(self.server_only.len());
        &self.server_only[start..(start + PAGE_SIZE).min(self.server_only.len())]
    }

    pub fn show_restore_page(&mut self, page: usize) {
        self.restore_page = page;
        self.track_files();
        self.refresh_page();
    }

    // Hide a second deletion as soon as the monitor confirms it, including
    // for older clips outside Recent. A long transfer may be blocking a scan.
    pub fn update_missing_copies(&mut self) {
        let count = self.server_only.len();
        self.server_only.retain(|source| {
            !self
                .metadata
                .get(&source.id.to_string())
                .is_some_and(|m| m.unavailable)
        });
        if self.server_only.len() != count {
            self.track_files();
        }
    }

    pub fn browse(&mut self, folder: Option<PathBuf>, page: usize) {
        self.folder = folder;
        self.uploading_all = false;
        self.file_page = page;
        self.track_files();
        self.refresh_page();
    }

    pub fn refresh_page(&self) {
        let Some(monitor) = &self.monitor else { return };
        if self.folder.is_some() {
            monitor.open(
                self.visible_files()
                    .iter()
                    .filter_map(|file| Some(file.remote.as_ref()?.id.clone())),
            );
        } else if self.page == Page::Recent {
            monitor.open(self.recent.iter().map(|r| r.remote.id.clone()));
        } else if self.page == Page::Activity {
            monitor.open(
                self.visible_activity()
                    .0
                    .iter()
                    .filter_map(|e| Some(e.remote.as_ref()?.id.clone())),
            );
        } else if self.page == Page::ServerOnly {
            monitor.open(self.visible_originals().iter().map(|r| r.id.to_string()));
        }
    }

    pub fn has_local_file(&self, item: &crate::recent::Recent) -> bool {
        item.path
            .parent()
            .and_then(|dir| self.files.get(dir))
            .is_some_and(|files| {
                files.iter().any(|file| {
                    file.path == item.path
                        && file
                            .remote
                            .as_ref()
                            .is_some_and(|remote| remote.id == item.remote.id)
                })
            })
    }

    /// This version of a recording is still on this computer.
    pub fn has_file(&self, path: &std::path::Path, stamp: Stamp) -> bool {
        path.parent()
            .and_then(|dir| self.files.get(dir))
            .is_some_and(|files| files.iter().any(|f| f.path == path && f.stamp == stamp))
    }

    pub fn track_files(&mut self) {
        self.file_page = self
            .file_page
            .min(self.folder_files().len().saturating_sub(1) / PAGE_SIZE);
        let mut ids: Vec<_> = self.recent.iter().map(|r| r.remote.id.clone()).collect();
        self.restore_page = self
            .restore_page
            .min(self.server_only.len().saturating_sub(1) / PAGE_SIZE);
        if self.page == Page::ServerOnly {
            for source in self.visible_originals() {
                let id = source.id.to_string();
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
        }
        let mut wanted = BTreeMap::new();
        for file in self.visible_files() {
            if let Some(remote) = &file.remote
                && !ids.contains(&remote.id)
            {
                ids.push(remote.id.clone());
            }
            wanted.insert(file.path.clone(), file.stamp);
        }
        if self.page == Page::Activity && self.folder.is_none() {
            for entry in self.visible_activity().0 {
                match &entry.remote {
                    // Funkbild answers for finished clips. A queued download
                    // brings its details along once it's here.
                    Some(remote) if entry.outcome == activity::Outcome::Done => {
                        if !ids.contains(&remote.id) {
                            ids.push(remote.id.clone());
                        }
                    }
                    Some(_) => continue,
                    None => {}
                }
                wanted.entry(entry.path.clone()).or_insert(entry.stamp);
            }
        }
        for item in self.recent.iter().filter(|item| self.has_local_file(item)) {
            wanted.entry(item.path.clone()).or_insert(item.stamp);
        }
        if let Some(monitor) = &mut self.monitor {
            monitor.track(ids);
        }
        self.frames.retain(|p, (stamp, _)| {
            self.progress.as_ref().is_some_and(|job| &job.path == p) || wanted.get(p) == Some(stamp)
        });
        if let Some(previews) = &mut self.previews
            && previews.wanted != wanted
        {
            previews.wanted = wanted;
            let missing = previews
                .wanted
                .iter()
                .filter(|(p, stamp)| {
                    // An upload leaves its small preview here. Replace it with a sharp one.
                    self.frames.get(*p).is_none_or(|(saved, image)| {
                        saved != *stamp || image.pixels().size().0 < transfer::THUMBNAIL
                    })
                })
                .map(|(p, &stamp)| (p.clone(), stamp))
                .collect();
            let _ = previews.tx.send(missing);
        }
    }
}

type Frames = BTreeMap<PathBuf, Stamp>;
pub struct Previews {
    wanted: Frames,
    tx: mpsc::Sender<Frames>,
}
impl Previews {
    pub fn start(app: rune::AppHandle<State>) -> Self {
        let (tx, rx) = mpsc::channel::<Frames>();
        std::thread::spawn(move || {
            // A single decoder drops obsolete work when the user changes pages.
            while let Ok(mut pending) = rx.recv() {
                while let Some((path, expected)) = pending.pop_first() {
                    if let Some(next) = rx.try_iter().last() {
                        pending = next;
                        continue;
                    }
                    if path.canonicalize().ok().as_ref() != Some(&path)
                        || crate::stamp(&path).ok() != Some(expected)
                    {
                        continue;
                    }
                    if let Some(bytes) = transfer::thumbnail(&path) {
                        app.update(move |s, _| {
                            if let Some(cache) = &s.images
                                && s.previews.as_ref().and_then(|p| p.wanted.get(&path))
                                    == Some(&expected)
                            {
                                s.frames.insert(path, (expected, cache.load(bytes)));
                            }
                        });
                    }
                }
            }
        });
        Self {
            wanted: Frames::new(),
            tx,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Record;
    use std::time::{Duration, SystemTime};

    #[test]
    fn index_only_links_completed_versions_and_keeps_each_folder_separate() {
        let folder = PathBuf::from("/game");
        let nested = folder.join("Replay");
        let older = Stamp {
            size: 15,
            modified: SystemTime::now(),
        };
        let newer = Stamp {
            size: 20,
            modified: older.modified + Duration::from_secs(60),
        };
        let mut scan = Scan::default();
        let mut lib = Library::default();
        for (path, observed) in [
            (folder.join("round.mp4"), older),
            (folder.join("replaced.mp4"), newer),
            (nested.join("partial.mp4"), older),
        ] {
            scan.clips.insert(path.clone(), observed);
            let record = Record::fresh(older);
            if path.starts_with(&nested) {
                lib.uploads.insert(path, record);
            } else {
                lib.finish(path, record, None);
            }
        }
        let files = index(&scan, Some(&lib));
        assert_eq!(files[&folder].len(), 2);
        assert_eq!(files[&folder][0].stamp, newer);
        assert!(files[&folder][0].remote.is_none());
        assert!(files[&folder][1].remote.is_some());
        assert!(files[&nested][0].remote.is_none());
        assert!(index(&scan, None)[&folder][1].remote.is_none());
    }
}
