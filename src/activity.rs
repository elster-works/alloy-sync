//! One row for every recording Sync has moved, will move or couldn't move.
//! The worker writes the list. A long transfer can keep it busy, so actions
//! change the rows right away and the worker catches up.
use crate::{
    Page, State,
    downloads::{self, Incoming},
    library::{Library, Scan, Stamp},
    recent::Remote,
    transfer::{Phase, Progress},
};
use rune::TextEdit;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

pub const PAGE_SIZE: usize = 20;
/// How long a dropped connection or a busy server gets to recover.
pub const RETRY: Duration = Duration::from_secs(60);
/// A recording Funkbild turned down rarely fares better a minute later.
const REJECTED_RETRY: Duration = Duration::from_secs(15 * 60);

/// Why an automatic upload didn't work, and when it gets another try.
pub struct Failure {
    stamp: Stamp,
    at: SystemTime,
    reason: String,
    /// The connection is to blame, not this recording.
    waiting: bool,
    retry: Instant,
}

/// What the worker remembers about uploads between scans.
#[derive(Default)]
pub struct Uploads {
    failed: HashMap<PathBuf, Failure>,
    /// Recordings that changed since the previous scan.
    unsettled: HashSet<PathBuf>,
    /// Requests made since sync was last paused. They don't wait for play.
    urgent: HashSet<PathBuf>,
}

impl Uploads {
    pub fn fail(&mut self, path: PathBuf, stamp: Stamp, e: &anyhow::Error) {
        let waiting = e.is::<reqwest::Error>();
        self.failed.insert(
            path,
            Failure {
                stamp,
                at: SystemTime::now(),
                reason: crate::api::reason(e),
                waiting,
                retry: Instant::now() + if waiting { RETRY } else { REJECTED_RETRY },
            },
        );
    }

    pub fn failing(&self, path: &Path) -> bool {
        self.failed.contains_key(path)
    }

    pub fn request(&mut self, path: PathBuf) {
        self.failed.remove(&path);
        self.urgent.insert(path);
    }

    pub fn forget(&mut self, path: &Path) {
        self.failed.remove(path);
        self.urgent.remove(path);
    }

    /// Play gives everything another try. Pause also holds explicit requests.
    pub fn run(&mut self, on: bool) {
        if on {
            self.failed.clear();
        } else {
            self.urgent.clear();
        }
    }

    pub fn observe(&mut self, next: &Scan, previous: &Scan) {
        self.unsettled = next
            .clips
            .iter()
            .filter(|(p, stamp)| previous.clips.get(*p) != Some(*stamp))
            .map(|(p, _)| p.clone())
            .collect();
        // A recording that changed or disappeared starts over.
        self.failed
            .retain(|p, failure| next.clips.get(p) == Some(&failure.stamp));
    }

    pub fn due(&self, path: &Path, running: bool) -> bool {
        (running || self.urgent.contains(path))
            && self
                .failed
                .get(path)
                .is_none_or(|failure| failure.retry <= Instant::now())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Waiting its turn, or for the reason given.
    Queued(Option<String>),
    Failed(String),
    Skipped,
    Done,
}

pub struct Entry {
    pub path: PathBuf,
    pub stamp: Stamp,
    /// When it last changed. Queued transfers have nothing to report yet.
    pub at: Option<SystemTime>,
    /// The clip on Funkbild. An upload only gets one once it finishes.
    pub remote: Option<Remote>,
    pub download: bool,
    pub outcome: Outcome,
}

/// Problems first, then what's coming up, then history with the latest on top.
pub fn log(lib: &Library, scan: &Scan, uploads: &Uploads, incoming: &Incoming) -> Vec<Entry> {
    let mut failed = Vec::new();
    let mut queued = Vec::new();
    let mut place = |entry: Entry| match entry.outcome {
        Outcome::Failed(_) => failed.push(entry),
        _ => queued.push(entry),
    };
    let mut waiting: Vec<_> = scan
        .awaiting_upload(lib)
        .filter(|(p, _)| !uploads.unsettled.contains(*p))
        .collect();
    waiting.sort_by_key(|(_, stamp)| std::cmp::Reverse(stamp.modified));
    let current: HashSet<_> = waiting.iter().map(|(p, _)| *p).collect();
    for (path, stamp) in waiting.iter().copied() {
        let failure = uploads.failed.get(path);
        place(Entry {
            path: path.clone(),
            stamp: *stamp,
            at: failure.map(|f| f.at),
            remote: None,
            download: false,
            outcome: match failure {
                Some(f) if !f.waiting => Outcome::Failed(f.reason.clone()),
                other => Outcome::Queued(other.map(|f| f.reason.clone())),
            },
        });
    }
    if let Some(dir) = &lib.downloads {
        for id in incoming.catalogue.pending(lib) {
            let Some(source) = incoming.catalogue.get(&id) else {
                continue;
            };
            let id = id.to_string();
            let failure = incoming.failed.get(&id);
            place(Entry {
                path: dir.join(downloads::filename(source, 1)),
                stamp: Stamp {
                    size: source.size,
                    modified: SystemTime::UNIX_EPOCH,
                },
                at: None,
                remote: Some(Remote {
                    id,
                    slug: source.clip.game_ref.as_ref().map(|g| g.slug.clone()),
                }),
                download: true,
                outcome: match failure {
                    Some(f) if !f.waiting => Outcome::Failed(f.reason.clone()),
                    other => Outcome::Queued(other.map(|f| f.reason.clone())),
                },
            });
        }
    }
    let mut history: Vec<_> = lib
        .uploads
        .iter()
        .filter(|(p, r)| r.synced.is_some() && !current.contains(p))
        .map(|(path, r)| Entry {
            path: path.clone(),
            stamp: r.stamp,
            at: r.synced,
            remote: Some(r.into()),
            // Only uploads get hashed. Downloads keep their title instead.
            download: r.original.is_some() && r.dedup_key.is_none(),
            outcome: Outcome::Done,
        })
        .chain(
            lib.skipped
                .iter()
                .filter(|(p, skip)| !skip.existing && scan.clips.get(*p) == Some(&skip.stamp))
                .map(|(path, skip)| Entry {
                    path: path.clone(),
                    stamp: skip.stamp,
                    at: Some(skip.at),
                    remote: None,
                    download: false,
                    outcome: Outcome::Skipped,
                }),
        )
        .collect();
    history.sort_by_key(|entry| std::cmp::Reverse(entry.at));
    failed.append(&mut queued);
    failed.append(&mut history);
    failed
}

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Tab {
    #[default]
    All,
    Progress,
    Failed,
    Done,
}

impl Tab {
    pub const ALL: [(Self, &'static str, &'static str); 4] = [
        (Self::All, "tab-all", "All"),
        (Self::Progress, "tab-progress", "In progress"),
        (Self::Failed, "tab-failed", "Failed"),
        (Self::Done, "tab-done", "Done"),
    ];
}

/// How the Activity page is filtered.
#[derive(Default)]
pub struct Filter {
    pub tab: Tab,
    pub query: TextEdit,
    pub page: usize,
    applied: String,
}

/// Where a row stands, including what only the window knows so far.
#[derive(Clone, Copy, PartialEq)]
pub enum Stage {
    Running(Phase),
    /// Stopped by hand. The part on its way still has to finish.
    Stopping,
    Queued,
    Failed,
    Skipped,
    Done,
}

impl State {
    pub fn stage(&self, entry: &Entry) -> Stage {
        let id = entry.remote.as_ref().map(|r| r.id.as_str());
        let reupload = id.is_some_and(|id| self.reuploads.contains(id));
        let running = self.progress.as_ref().filter(|p| match p.phase {
            Phase::Downloading(clip) => id == Some(clip.to_string().as_str()),
            _ => p.path == entry.path && (entry.outcome != Outcome::Done || reupload),
        });
        match (running, &entry.outcome) {
            (Some(_), Outcome::Skipped) => Stage::Stopping,
            (Some(p), _) => Stage::Running(p.phase),
            _ if reupload || id.is_some_and(|id| self.restores.contains(id)) => Stage::Queued,
            (None, Outcome::Queued(_)) => Stage::Queued,
            (None, Outcome::Failed(_)) => Stage::Failed,
            (None, Outcome::Skipped) => Stage::Skipped,
            (None, Outcome::Done) => Stage::Done,
        }
    }

    fn in_tab(&self, entry: &Entry, tab: Tab) -> bool {
        match self.stage(entry) {
            _ if tab == Tab::All => true,
            Stage::Running(_) | Stage::Stopping | Stage::Queued => tab == Tab::Progress,
            Stage::Failed => tab == Tab::Failed,
            Stage::Skipped | Stage::Done => tab == Tab::Done,
        }
    }

    /// The clip's title, the filename or the folder may match.
    fn found(&self, entry: &Entry, query: &str) -> bool {
        let has = |text: &str| text.to_lowercase().contains(query);
        query.is_empty()
            || entry
                .path
                .file_stem()
                .is_some_and(|n| has(&n.to_string_lossy()))
            || entry
                .path
                .parent()
                .and_then(Path::file_name)
                .is_some_and(|n| has(&n.to_string_lossy()))
            || entry
                .remote
                .as_ref()
                .and_then(|r| self.metadata.get(&r.id)?.clip.as_ref())
                .is_some_and(|clip| has(&clip.title))
    }

    pub fn failures(&self) -> usize {
        self.activity
            .iter()
            .filter(|e| self.stage(e) == Stage::Failed)
            .count()
    }

    pub fn tab_counts(&self) -> [usize; 4] {
        let mut counts = [0; 4];
        for entry in &self.activity {
            for (n, (tab, ..)) in counts.iter_mut().zip(Tab::ALL) {
                *n += usize::from(self.in_tab(entry, tab));
            }
        }
        counts
    }

    pub fn filtered_activity(&self) -> Vec<&Entry> {
        let query = self.filter.query.text.trim().to_lowercase();
        self.activity
            .iter()
            .filter(|e| self.in_tab(e, self.filter.tab) && self.found(e, &query))
            .collect()
    }

    /// The rows on the current page, and how many pages there are.
    pub fn visible_activity(&self) -> (Vec<&Entry>, usize) {
        let mut rows = self.filtered_activity();
        let pages = rows.len().div_ceil(PAGE_SIZE).max(1);
        rows.drain(..self.filter.page.min(pages - 1) * PAGE_SIZE);
        rows.truncate(PAGE_SIZE);
        (rows, pages)
    }

    pub fn show_tab(&mut self, tab: Tab) {
        self.filter.tab = tab;
        self.show_activity_page(0);
    }

    pub fn show_activity_page(&mut self, page: usize) {
        self.filter.page = page;
        self.track_files();
        self.refresh_page();
    }

    /// Typing has no callback of its own. A new search starts on page one.
    pub fn follow_search(&mut self) -> bool {
        if self.page != Page::Activity || self.filter.applied == self.filter.query.text {
            return false;
        }
        self.filter.applied.clone_from(&self.filter.query.text);
        self.show_activity_page(0);
        true
    }

    /// The row for a recording that isn't on Funkbild yet.
    pub fn upload_entry(&self, path: &Path) -> Option<&Entry> {
        self.activity
            .iter()
            .find(|e| e.path == path && e.outcome != Outcome::Done)
    }

    /// Recordings in the open folder that nothing will upload on its own.
    pub fn left_here(&self) -> Vec<(PathBuf, u64)> {
        let handled: HashSet<_> = self
            .activity
            .iter()
            .filter(|e| !matches!(e.outcome, Outcome::Done | Outcome::Skipped))
            .map(|e| &e.path)
            .collect();
        self.folder_files()
            .iter()
            .filter(|f| f.remote.is_none() && !handled.contains(&f.path))
            .map(|f| (f.path.clone(), f.stamp.size))
            .collect()
    }

    pub fn upload(&mut self, paths: Vec<PathBuf>) {
        if !self.connected || paths.is_empty() {
            return;
        }
        let mut new: BTreeSet<_> = paths.iter().cloned().collect();
        for entry in self.activity.iter_mut().filter(|e| !e.download) {
            if new.remove(&entry.path) {
                entry.outcome = Outcome::Queued(None);
                entry.at = None;
                entry.remote = None;
            }
        }
        for path in new {
            let Some(file) = path
                .parent()
                .and_then(|dir| self.files.get(dir))
                .and_then(|files| files.iter().find(|f| f.path == path))
            else {
                continue;
            };
            self.activity.push(Entry {
                stamp: file.stamp,
                path,
                at: None,
                remote: None,
                download: false,
                outcome: Outcome::Queued(None),
            });
        }
        if let Some(worker) = &self.worker {
            worker.upload(paths);
        }
    }

    pub fn skip(&mut self, path: &Path) {
        if let Some(entry) = self
            .activity
            .iter_mut()
            .find(|e| e.path == path && !e.download && e.outcome != Outcome::Done)
        {
            entry.outcome = Outcome::Skipped;
            entry.at = Some(SystemTime::now());
        }
        let sending = |p: &Progress| p.path == path && !matches!(p.phase, Phase::Downloading(_));
        let running = self.progress.as_ref().is_some_and(sending);
        if let Some(worker) = &self.worker {
            worker.skip(path.to_owned(), running);
        }
    }

    pub fn retry(&mut self, path: &Path, clip: Option<&str>) {
        match clip {
            Some(id) => self.restore_clip(id),
            None => self.upload(vec![path.to_owned()]),
        }
    }

    pub fn retry_all(&mut self) {
        let (downloads, uploads): (Vec<_>, Vec<_>) = self
            .activity
            .iter()
            .filter(|e| self.stage(e) == Stage::Failed)
            .partition(|e| e.download);
        let uploads = uploads.iter().map(|e| e.path.clone()).collect();
        let ids: Vec<_> = downloads
            .iter()
            .filter_map(|e| Some(e.remote.as_ref()?.id.clone()))
            .collect();
        self.upload(uploads);
        for id in ids {
            self.restore_clip(&id);
        }
    }

    pub fn restore_clip(&mut self, id: &str) {
        if self.connected
            && self.lib.downloads.is_some()
            && self.restores.insert(id.to_owned())
            && let Some(worker) = &self.worker
        {
            worker.restore(id.to_owned());
        }
    }

    pub fn copy_link(&mut self, id: &str, url: &str, tx: &mut rune::Tx) {
        tx.copy(url);
        self.copied = Some(id.to_owned());
        if let Some(app) = self.app.clone() {
            let id = id.to_owned();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(2));
                app.update(move |s, _| {
                    if s.copied.as_ref() == Some(&id) {
                        s.copied = None;
                    }
                });
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::Record;
    use anyhow::Result;

    #[test]
    fn rows_follow_a_recording_from_queue_to_done() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?.join("Clips");
        std::fs::create_dir(&root)?;
        let path = root.join("round.mp4");
        std::fs::write(&path, "round")?;
        let mut lib = Library::default();
        lib.add(root.clone())?;
        lib.toggle(root.clone());
        let scan = Scan::read(&root)?;
        let mut uploads = Uploads::default();
        let incoming = Incoming::default();
        let outcome = |lib: &Library, uploads: &Uploads| {
            log(lib, &scan, uploads, &incoming)
                .pop()
                .map(|entry| entry.outcome)
        };
        // The recorder may still be writing on the first look.
        uploads.observe(&scan, &Scan::default());
        assert_eq!(outcome(&lib, &uploads), None);
        uploads.observe(&scan, &scan);
        assert_eq!(outcome(&lib, &uploads), Some(Outcome::Queued(None)));
        assert!(uploads.due(&path, true) && !uploads.due(&path, false));

        let stamp = scan.clips[&path];
        uploads.fail(path.clone(), stamp, &anyhow::anyhow!("Not enough space"));
        assert_eq!(
            outcome(&lib, &uploads),
            Some(Outcome::Failed("Not enough space".into()))
        );
        assert!(!uploads.due(&path, true));

        // Asking again works even while sync is paused, until the next pause.
        uploads.request(path.clone());
        assert!(uploads.due(&path, false));
        uploads.run(false);
        assert!(!uploads.due(&path, false) && uploads.due(&path, true));

        lib.skip(path.clone(), &scan);
        assert_eq!(outcome(&lib, &uploads), Some(Outcome::Skipped));
        lib.finish(path.clone(), Record::fresh(stamp), None);
        assert_eq!(outcome(&lib, &uploads), Some(Outcome::Done));
        assert_eq!(log(&lib, &scan, &uploads, &incoming).len(), 1);
        Ok(())
    }

    #[test]
    fn a_changed_recording_drops_its_failure() {
        let stamp = |size| Stamp {
            size,
            modified: SystemTime::UNIX_EPOCH,
        };
        let path = PathBuf::from("/clips/round.mp4");
        let mut scan = Scan::default();
        scan.clips.insert(path.clone(), stamp(1));
        let mut uploads = Uploads::default();
        uploads.fail(path.clone(), stamp(1), &anyhow::anyhow!("no"));
        uploads.observe(&scan, &scan);
        assert!(uploads.failing(&path));
        scan.clips.insert(path.clone(), stamp(2));
        uploads.observe(&scan, &scan);
        assert!(!uploads.failing(&path));
    }

    #[test]
    fn recordings_from_before_a_folder_was_on_stay_out_of_activity() {
        let dir = PathBuf::from("/clips");
        let mut scan = Scan::default();
        scan.clips.insert(
            dir.join("old.mp4"),
            Stamp {
                size: 1,
                modified: SystemTime::UNIX_EPOCH,
            },
        );
        let mut lib = Library::default();
        lib.roots.insert(dir.clone());
        lib.toggle(dir.clone());
        lib.keep_existing(&dir, &scan);
        let rows = log(&lib, &scan, &Uploads::default(), &Incoming::default());
        assert!(rows.is_empty() && lib.skipped.len() == 1);
    }
}
