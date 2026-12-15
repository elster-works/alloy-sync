use crate::recent;
use crate::transfer::{self, Event, Progress};
use crate::{State, api::Api, library::*};
use anyhow::{Context, Result, ensure};
use rune::AppHandle;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

pub enum Command {
    Connect(String),
    Disconnect,
    Root(PathBuf),
    Remove(PathBuf),
    Pause(PathBuf, bool),
    Toggle(PathBuf),
    Link(PathBuf, Option<Game>),
    Expired,
    Running(bool),
    Cancel,
}
enum Request {
    Control(Command),
    Reupload(PathBuf, String),
}

#[derive(Clone)]
pub struct Worker {
    tx: mpsc::Sender<Request>,
    version: Arc<AtomicU64>,
}
impl Worker {
    pub fn send(&self, c: Command) {
        self.version.fetch_add(1, Ordering::SeqCst);
        let _ = self.tx.send(Request::Control(c));
    }
    // A one-off upload waits its turn instead of interrupting another transfer.
    pub fn reupload(&self, path: PathBuf, id: String) {
        let _ = self.tx.send(Request::Reupload(path, id));
    }
    pub fn start(app: AppHandle<State>) -> Self {
        let (tx, rx) = mpsc::channel();
        let version = Arc::new(AtomicU64::new(0));
        let v = version.clone();
        std::thread::spawn(move || {
            if let Err(e) = run(&app, rx, v) {
                app.update(move |s, _| {
                    s.error = format!("Sync stopped. {e}");
                    s.worker = None;
                    s.connected = false;
                    s.reuploads.clear();
                    s.progress = None;
                });
            }
        });
        Self { tx, version }
    }
}
const INTERVAL: Duration = Duration::from_secs(10);
fn run(app: &AppHandle<State>, rx: mpsc::Receiver<Request>, version: Arc<AtomicU64>) -> Result<()> {
    let dir = directories::ProjectDirs::from("", "Alloy", "Alloy Sync")
        .context("Cannot locate app data")?
        .data_local_dir()
        .to_owned();
    std::fs::create_dir_all(&dir)?;
    let lock = std::fs::File::create(dir.join("lock"))?;
    fs2::FileExt::try_lock_exclusive(&lock).context("Another sync worker is running")?;
    let path = dir.join("library.json");
    let mut lib = Library::load(&path)?;
    let mut api = None;
    let mut error = String::new();
    let mut restore_pending = lib.signed_in;
    let mut scan = Scan::default();
    let mut deadline = Instant::now();
    let mut queue = std::collections::VecDeque::new();
    let mut failed = std::collections::HashMap::new();
    let mut generation = 0;
    let mut files_changed = true;
    let mut had_history = false;
    let mut snapshots: Option<mpsc::Receiver<recent::Cache>> = None;
    let initial = lib.metadata.clone();
    if lib.signed_in {
        app.update(move |s, _| s.metadata = initial);
    }
    loop {
        let wait = if queue.is_empty() {
            deadline.saturating_duration_since(Instant::now())
        } else {
            Duration::ZERO
        };
        let job = match rx.recv_timeout(wait) {
            Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            Ok(Request::Reupload(path, id)) => Some((path, Some(id))),
            Ok(Request::Control(cmd)) => {
                generation += 1;
                let interrupted = || version.load(Ordering::SeqCst) != generation;
                queue.clear();
                error.clear();
                let signing_in = matches!(cmd, Command::Connect(_));
                files_changed |= matches!(
                    cmd,
                    Command::Connect(_) | Command::Remove(_) | Command::Root(_)
                );
                let result = (|| -> Result<()> {
                    match cmd {
                        Command::Connect(url) => {
                            restore_pending = false;
                            lib.running = false;
                            lib.save(&path)?;
                            let (a, id) = Api::login(&url, interrupted)?;
                            if !lib.account.is_empty()
                                && (lib.account != id || lib.instance != a.origin)
                            {
                                lib.rules.clear();
                                lib.uploads.clear();
                                lib.metadata.clear();
                            }
                            snapshots = None;
                            lib.instance = a.origin.clone();
                            lib.account = id;
                            lib.signed_in = true;
                            crate::games::start(a.clone(), app.clone());
                            api = Some(a);
                        }
                        Command::Disconnect => {
                            restore_pending = false;
                            lib.signed_in = false;
                            lib.running = false;
                            lib.save(&path)?;
                            if let Some(a) = api.take() {
                                a.disconnect(&lib.account).context(
                                    "Check device sessions in Alloy to confirm sign-out",
                                )?;
                            }
                        }
                        Command::Root(p) => {
                            let root = p.canonicalize()?;
                            lib.check_root(&root)?;
                            let added = Scan::read(&root)?;
                            lib.add(root)?;
                            scan.merge(added);
                        }
                        Command::Remove(p) => {
                            lib.remove(&p);
                            scan.folders.retain(|dir, _| !dir.starts_with(&p));
                            scan.clips.retain(|file, _| !file.starts_with(&p));
                        }
                        Command::Pause(p, paused) => lib.pause(p, paused),
                        Command::Running(on) => {
                            ensure!(!on || api.is_some(), "Sign in to Alloy first");
                            lib.running = on;
                            failed.clear();
                        }
                        Command::Toggle(p) => lib.toggle(p),
                        Command::Link(p, g) => {
                            if scan.folders.contains_key(&p) {
                                lib.rules.entry(p).or_default().game = g;
                            }
                        }
                        Command::Expired => return Err(crate::api::SessionExpired.into()),
                        Command::Cancel => {}
                    }
                    Ok(())
                })();
                if let Err(e) = result {
                    if e.is::<crate::api::SessionExpired>() {
                        lib.signed_in = false;
                        lib.running = false;
                        api = None;
                    }
                    if signing_in && !interrupted() {
                        let message = e.to_string();
                        app.update(move |s, _| {
                            s.login_error = Some(message);
                            s.account_open = true;
                        });
                    } else {
                        error = e.to_string()
                    }
                }
                lib.save(&path)?;
                app.update(|s, _| {
                    s.busy = false;
                    s.progress = None
                });
                None
            }
            Err(mpsc::RecvTimeoutError::Timeout) if queue.is_empty() => {
                if restore_pending {
                    restore_pending = false;
                    match Api::restore(&lib.instance, &lib.account) {
                        Ok(a) => {
                            crate::games::start(a.clone(), app.clone());
                            api = Some(a);
                            error.clear();
                        }
                        Err(e) if e.is::<reqwest::Error>() => {
                            // A startup network outage must not discard a saved session.
                            restore_pending = true;
                            error = "Cannot reach Alloy. Retrying…".into();
                        }
                        Err(e) => {
                            lib.running = false;
                            error = e.to_string();
                        }
                    }
                }
                let mut next = Scan::default();
                if error.starts_with("Cannot scan") {
                    error.clear();
                }
                for root in &lib.roots {
                    match Scan::read(root) {
                        Ok(part) => next.merge(part),
                        Err(e) => error = format!("Cannot scan {}. {e}", root.display()),
                    }
                }
                if lib.running && api.is_some() {
                    queue = next.ready(&scan, &lib).into();
                }
                files_changed |= next.clips != scan.clips;
                scan = next;
                deadline = Instant::now() + INTERVAL;
                None
            }
            Err(mpsc::RecvTimeoutError::Timeout) => queue.pop_front().map(|p| (p, None)),
        };
        if let Some((p, replace)) = job {
            if replace.is_none()
                && failed
                    .get(&p)
                    .is_some_and(|t: &Instant| t.elapsed() < Duration::from_secs(60))
            {
                continue;
            }
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            let result = (|| -> Result<Record> {
                let api = api.as_ref().context("Sign in to Alloy first")?;
                let stamp = *scan
                    .clips
                    .get(&p)
                    .context("Recording no longer in this folder")?;
                let previous = lib.uploads.get(&p);
                let mut record = if let Some(id) = &replace {
                    ensure!(
                        version.load(Ordering::SeqCst) == generation,
                        "Sync interrupted"
                    );
                    api.replacement(id, previous.context("Upload history changed")?, stamp)?
                } else {
                    previous
                        .filter(|r| r.stamp == stamp)
                        .cloned()
                        .unwrap_or_else(|| Record::fresh(stamp))
                };
                let game = lib
                    .rules
                    .get(p.parent().unwrap())
                    .and_then(|rule| rule.game.clone());
                let handle = app.clone();
                let file = p.clone();
                let report: transfer::Report = Arc::new(move |event| {
                    let path = file.clone();
                    handle.update(move |s, _| match event {
                        Event::Frame(bytes) => {
                            if let Some(cache) = &s.images {
                                s.frames.insert(path, (stamp, cache.load(bytes)));
                            }
                        }
                        Event::Update(phase, done, rate) => {
                            s.progress = Some(Progress {
                                path,
                                total: stamp.size,
                                phase,
                                done,
                                rate,
                            })
                        }
                    });
                });
                api.upload(&p, &mut record, game.as_ref(), report, |rec, _| {
                    // Keep the deletion marker until success. A failed manual
                    // attempt must never turn into an automatic upload.
                    if replace.is_none() && lib.uploads.get(&p) != Some(rec) {
                        lib.uploads.insert(p.clone(), rec.clone());
                        lib.save(&path)?;
                    }
                    ensure!(
                        version.load(Ordering::SeqCst) == generation,
                        "Sync interrupted"
                    );
                    Ok(())
                })?;
                Ok(record)
            })();
            let refresh = result.is_err();
            match result {
                Ok(record) => {
                    lib.finish(p.clone(), record, replace.as_deref());
                    files_changed = true;
                    lib.save(&path)?;
                    failed.remove(&p);
                    if failed.is_empty() {
                        error.clear()
                    }
                }
                Err(e) => {
                    if e.is::<crate::api::SessionExpired>() {
                        queue.clear();
                        lib.signed_in = false;
                        lib.running = false;
                        api = None;
                        lib.save(&path)?;
                    }
                    if version.load(Ordering::SeqCst) == generation {
                        error = format!("{name} · {e}");
                        if replace.is_none() {
                            failed.insert(p, Instant::now());
                        }
                    }
                }
            }
            app.update(move |s, _| {
                s.progress = None;
                if let Some(id) = replace {
                    s.reuploads.remove(&id);
                    if refresh && let Some(monitor) = &s.monitor {
                        monitor.refresh(id);
                    }
                }
            });
        }
        let folders = scan.folders.clone();
        let skipped = scan.skipped;
        if let Some(a) = &api {
            let rx = snapshots
                .get_or_insert_with(|| recent::start(a.clone(), app.clone(), lib.metadata.clone()));
            if let Some(cache) = rx.try_iter().last() {
                lib.metadata = cache;
                lib.save(&path)?;
            }
        } else {
            snapshots = None;
        }
        let show_history = api.is_some() || restore_pending;
        let recent = if show_history {
            recent::latest(&lib)
        } else {
            Vec::new()
        };
        let files = (files_changed || show_history != had_history)
            .then(|| crate::files::index(&scan, show_history.then_some(&lib)));
        had_history = show_history;
        files_changed = false;
        let mut snapshot = Library {
            roots: lib.roots.clone(),
            paused: lib.paused.clone(),
            rules: lib.rules.clone(),
            running: lib.running,
            instance: lib.instance.clone(),
            account: lib.account.clone(),
            ..Library::default()
        };
        if api.is_none() {
            snapshot.running = false;
        }
        let connected = api.is_some();
        let message = if error.is_empty() && skipped > 0 {
            format!("{skipped} entries could not be read")
        } else {
            error.clone()
        };
        app.update(move |s, _| {
            if s.lib.instance != snapshot.instance {
                s.url = rune::TextEdit::new(&snapshot.instance);
            }
            s.lib = snapshot;
            if s.connected != connected {
                s.account_open = false;
            }
            if !connected && s.games.sender.take().is_some() {
                s.games.reset();
            }
            if !connected {
                s.monitor = None;
                if !show_history {
                    s.metadata.clear();
                }
            }
            s.connected = connected;
            s.folders = folders;
            if let Some(files) = files {
                s.files = files;
            }
            s.recent = recent;
            s.track_files();
            s.error = message;
        });
    }
}
