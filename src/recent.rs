//! Read-only Alloy metadata for recent and browsed clips. The upload worker owns the
//! durable library. A separate reader keeps the UI live even during a long PUT.
use crate::{
    State,
    api::{Api, SessionExpired},
    library::{Library, Record, Stamp},
    worker::Command,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant, SystemTime},
};

pub const LIMIT: usize = 20;
pub const TRAY_LIMIT: usize = 3;

pub struct Recent {
    pub synced: SystemTime,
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

pub fn latest(lib: &Library) -> Vec<Recent> {
    let mut rows: Vec<_> = lib
        .uploads
        .iter()
        .filter_map(|(path, r)| Some((r.synced?, path, r)))
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.0));
    let mut seen = HashSet::new();
    rows.into_iter()
        .filter(|(_, _, r)| seen.insert(&r.id))
        .take(LIMIT)
        .map(|(synced, path, r)| Recent {
            synced,
            path: path.clone(),
            stamp: r.stamp,
            remote: r.into(),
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
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Privacy {
    Private,
    Unlisted,
    Public,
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
    pub game_ref: Option<GameRef>,
    pub game: Option<String>,
    pub status: Status,
    pub privacy: Privacy,
    #[serde(default)]
    pub encode_active: bool,
    pub failure_reason: Option<String>,
}

impl Clip {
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
            _ => match self.privacy {
                Privacy::Private => "Private",
                Privacy::Unlisted => "Unlisted",
                Privacy::Public => "Published",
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
    Found(Clip, Option<String>),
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
                    clip: Some(clip),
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

enum Request {
    Track(Vec<String>),
    Refresh(String),
    Open(Vec<String>),
}

pub struct Monitor {
    tx: Arc<mpsc::Sender<Request>>,
    tracked: Vec<String>,
}
impl Monitor {
    pub fn open<'a>(&self, visible: impl Iterator<Item = &'a Remote>) {
        let ids = visible.map(|r| r.id.clone()).collect();
        let _ = self.tx.send(Request::Open(ids));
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
        loop {
            let mut opened = Vec::new();
            match rx.recv_timeout(Duration::from_secs(10)) {
                Ok(Request::Track(next)) => ids = next,
                Ok(Request::Open(visible)) => opened = visible,
                Ok(Request::Refresh(id)) => {
                    schedule.remove(&id);
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            if Instant::now() < retry_at {
                continue;
            }
            schedule.retain(|id, _| ids.contains(id));
            let mut changed = false;
            cache.retain(|id, _| {
                let keep = ids.contains(id);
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
                        app.update(move |s, _| {
                            if session.upgrade().is_some() {
                                s.send(Command::Expired);
                            }
                        });
                        return;
                    }
                    Err(e) if e.is::<reqwest::Error>() => {
                        // One outage should not cause twenty sequential timeouts.
                        entry.checked = None;
                        retry_at = Instant::now() + Duration::from_secs(30);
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
    fn edits_and_disappearance_do_not_change_upload_history() {
        let mut lib = Library::default();
        let mut schedule = Schedule::default();
        let now = SystemTime::now();
        for n in 0..24 {
            lib.uploads.insert(
                format!("/game/{n}.mp4").into(),
                Record {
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
        let rows = latest(&lib);
        assert_eq!(rows.len(), LIMIT);
        assert_eq!(rows[0].path, PathBuf::from("/game/0.mp4"));
        assert_eq!(rows[1].remote.id, "1");
        let mut clip = info();
        let cache = &mut lib.metadata;
        assert!(schedule.apply(
            cache,
            "0",
            Response::Found(clip.clone(), Some("tag".into()))
        ));
        assert!(!schedule.apply(cache, "0", Response::Unchanged));
        clip.privacy = Privacy::Unlisted;
        clip.title = "Renamed".into();
        assert!(schedule.apply(cache, "0", Response::Found(clip.clone(), None)));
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
        assert_eq!(latest(&saved)[0].synced, now);
        assert!(schedule.apply(&mut saved.metadata, "0", Response::Found(clip, None)));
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
