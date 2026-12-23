use crate::recent;
use crate::transfer::{self, Event, Progress};
use crate::{
    State,
    activity::{self, Uploads},
    api::{Access, Api, RateLimited, SessionExpired},
    downloads::{self, Incoming},
    library::*,
};
use anyhow::{Context, Result, ensure};
use rune::AppHandle;
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

pub enum Command {
    Connect(String, Access),
    Downloads(Option<PathBuf>),
    Disconnect,
    Root(PathBuf),
    Remove(PathBuf),
    Pause(PathBuf, bool),
    Toggle(PathBuf),
    Link(PathBuf, Option<Game>),
    Expired,
    Running(bool),
    /// Skip the recording that is uploading right now.
    Stop(PathBuf),
    Cancel,
}
enum Request {
    Control(Command),
    Reupload(PathBuf, String),
    Restore(String),
    Upload(Vec<PathBuf>),
    Skip(PathBuf),
}
enum Job {
    Upload(PathBuf, Option<String>),
    Download { id: String, manual: bool },
}

#[derive(Default)]
struct Queue {
    uploads: VecDeque<PathBuf>,
    downloads: VecDeque<String>,
    prefer_download: bool,
}

impl Queue {
    fn is_empty(&self) -> bool {
        self.uploads.is_empty() && self.downloads.is_empty()
    }

    fn clear(&mut self) {
        self.uploads.clear();
        self.downloads.clear();
    }

    // Keep alternating even if every file takes longer than one scan cycle.
    fn next(&mut self) -> Option<Job> {
        if self.uploads.is_empty() || (self.prefer_download && !self.downloads.is_empty()) {
            self.prefer_download = false;
            Some(Job::Download {
                id: self.downloads.pop_front()?,
                manual: false,
            })
        } else {
            self.prefer_download = true;
            Some(Job::Upload(self.uploads.pop_front()?, None))
        }
    }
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
    pub fn restore(&self, id: String) {
        let _ = self.tx.send(Request::Restore(id));
    }
    /// Queue recordings regardless of their folder's switch.
    pub fn upload(&self, paths: Vec<PathBuf>) {
        let _ = self.tx.send(Request::Upload(paths));
    }
    pub fn skip(&self, path: PathBuf, running: bool) {
        if running {
            self.send(Command::Stop(path));
        } else {
            let _ = self.tx.send(Request::Skip(path));
        }
    }
    pub fn start(app: AppHandle<State>) -> Self {
        let (tx, rx) = mpsc::channel();
        let version = Arc::new(AtomicU64::new(0));
        let v = version.clone();
        std::thread::spawn(move || {
            let result = data_dir().and_then(|dir| run(&app, rx, v, &dir, None));
            if let Err(e) = result {
                app.update(move |s, _| {
                    s.error = format!("Sync stopped. {e}");
                    s.worker = None;
                    s.connected = false;
                    s.reuploads.clear();
                    s.restores.clear();
                    s.sign_in = None;
                    s.progress = None;
                });
            }
        });
        Self { tx, version }
    }
}
const INTERVAL: Duration = Duration::from_secs(10);
const UNREACHABLE: &str = "Cannot reach Funkbild. Retrying…";
const RATE_LIMIT_RETRY: &str = "Funkbild is limiting requests. Sync will retry automatically.";
fn data_dir() -> Result<PathBuf> {
    Ok(
        directories::ProjectDirs::from("", "Funkbild", "Funkbild Sync")
            .context("Cannot locate app data")?
            .data_local_dir()
            .to_owned(),
    )
}

/// `api` is only set by tests, which have no keyring to restore a session from.
fn run(
    app: &AppHandle<State>,
    rx: mpsc::Receiver<Request>,
    version: Arc<AtomicU64>,
    dir: &Path,
    mut api: Option<Api>,
) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    let lock = std::fs::File::create(dir.join("lock"))?;
    fs2::FileExt::try_lock_exclusive(&lock).context("Another sync worker is running")?;
    let path = dir.join("library.json");
    let mut lib = Library::load(&path)?;
    let mut error = String::new();
    let mut restore_pending = lib.signed_in && api.is_none();
    let mut scan = Scan::default();
    let mut deadline = Instant::now();
    let mut retry_restore = deadline;
    let mut retry_uploads = deadline;
    let mut incoming = Incoming::default();
    let mut queue = Queue::default();
    let mut uploads = Uploads::default();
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
            Ok(Request::Reupload(path, id)) => Some(Job::Upload(path, Some(id))),
            Ok(Request::Restore(id)) => Some(Job::Download { id, manual: true }),
            Ok(Request::Upload(paths)) => {
                for p in paths {
                    if lib.request(p.clone(), &scan) {
                        uploads.request(p);
                    }
                }
                // Someone who asks again knows that the connection is back.
                if error == UNREACHABLE {
                    retry_uploads = Instant::now();
                    error.clear();
                }
                lib.save(&path)?;
                deadline = Instant::now();
                None
            }
            Ok(Request::Skip(p)) => {
                queue.uploads.retain(|queued| *queued != p);
                uploads.forget(&p);
                lib.skip(p, &scan);
                lib.stop_if_empty();
                lib.save(&path)?;
                None
            }
            Ok(Request::Control(cmd)) => {
                generation += 1;
                let interrupted = || version.load(Ordering::SeqCst) != generation;
                queue.clear();
                error.clear();
                let signing_in = matches!(cmd, Command::Connect(..));
                if matches!(
                    cmd,
                    Command::Connect(..)
                        | Command::Downloads(_)
                        | Command::Running(true)
                        | Command::Stop(_)
                ) {
                    deadline = Instant::now();
                }
                files_changed |= matches!(
                    cmd,
                    Command::Connect(..)
                        | Command::Remove(_)
                        | Command::Root(_)
                        | Command::Downloads(_)
                );
                let result = (|| -> Result<()> {
                    match cmd {
                        Command::Connect(url, access) => {
                            let two_way = access == Access::TwoWay;
                            ensure!(
                                !two_way || access == Access::for_sign_in(&url, &lib),
                                "Turn on two-way sync after signing in to this server."
                            );
                            restore_pending = false;
                            lib.running = false;
                            lib.save(&path)?;
                            let (a, user) = Api::login(
                                &url,
                                access,
                                two_way.then_some(lib.account.as_str()),
                                interrupted,
                                |phase| {
                                    app.update(move |s, _| s.sign_in = Some(phase));
                                },
                            )?;
                            if !lib.account.is_empty()
                                && (lib.account != user.id || lib.instance != a.origin)
                            {
                                lib.rules.clear();
                                lib.uploads.clear();
                                lib.retired.clear();
                                lib.skipped.clear();
                                lib.requested.clear();
                                lib.metadata.clear();
                            }
                            if !two_way {
                                lib.downloads = None;
                            }
                            incoming = Incoming::default();
                            snapshots = None;
                            uploads.run(true);
                            retry_uploads = Instant::now();
                            lib.instance = a.origin.clone();
                            lib.account = user.id;
                            lib.signed_in = true;
                            app.update(move |s, _| s.username = user.username);
                            crate::games::start(a.clone(), app.clone());
                            api = Some(a);
                        }
                        Command::Downloads(selected) => {
                            ensure!(api.is_some(), "Sign in to Funkbild first");
                            let folder = selected
                                .map(|p| p.canonicalize())
                                .transpose()
                                .context("Cannot open the selected download folder")?;
                            if let Some(dir) = &folder {
                                lib.check_downloads(dir)?;
                                tempfile::NamedTempFile::new_in(dir)
                                    .context("Cannot write to the selected folder")?;
                            }
                            let changing_access = folder.is_some() != lib.downloads.is_some();
                            let mut previous = None;
                            if changing_access {
                                let (next, user) = Api::login(
                                    &lib.instance,
                                    Access::for_downloads(folder.is_some()),
                                    Some(&lib.account),
                                    interrupted,
                                    |phase| app.update(move |s, _| s.sign_in = Some(phase)),
                                )
                                .map_err(|why| {
                                    let mode = if folder.is_some() {
                                        "Upload-only"
                                    } else {
                                        "Two-way"
                                    };
                                    anyhow::anyhow!(
                                        "{}. {mode} access is unchanged.",
                                        why.to_string().trim_end_matches('.')
                                    )
                                })?;
                                previous = api.replace(next.clone());
                                snapshots = None;
                                app.update(move |s, _| {
                                    s.monitor = None;
                                    s.username = user.username;
                                });
                                crate::games::start(next, app.clone());
                            }
                            if let Some(dir) = &lib.downloads {
                                scan.clips.retain(|p, _| !p.starts_with(dir));
                            }
                            lib.downloads = folder;
                            lib.stop_if_empty();
                            lib.save(&path)?;
                            incoming = Incoming::default();
                            app.update(|s, _| s.navigate(crate::Page::Folders));
                            if let Some(old) = previous
                                && old.disconnect(&lib.account).is_err()
                            {
                                error = "Sync mode changed. Check the old device session in Funkbild’s security settings.".into();
                            }
                        }
                        Command::Disconnect | Command::Expired => {
                            restore_pending = false;
                            lib.end_session();
                            if matches!(cmd, Command::Disconnect) {
                                lib.downloads = None;
                            }
                            incoming = Incoming::default();
                            lib.save(&path)?;
                            if let Some(a) = api.take()
                                && matches!(cmd, Command::Disconnect)
                            {
                                a.disconnect(&lib.account).context(
                                    "Check device sessions in Funkbild to confirm sign-out",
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
                            ensure!(!on || api.is_some(), "Sign in to Funkbild first");
                            lib.running = on;
                            if on {
                                incoming.resume();
                            }
                            uploads.run(on);
                        }
                        Command::Toggle(p) => {
                            // The last scan can be seconds old. Look again, so a
                            // recording that just finished isn't taken for a new one.
                            let on = lib.rules.get(&p).is_some_and(|rule| rule.enabled);
                            let current = if on {
                                Scan::default()
                            } else {
                                Scan::read(&p).context("Cannot read this folder")?
                            };
                            lib.toggle(p.clone());
                            lib.keep_existing(&p, &current);
                        }
                        Command::Stop(p) => {
                            uploads.forget(&p);
                            lib.skip(p, &scan);
                            lib.stop_if_empty();
                        }
                        Command::Link(p, g) => {
                            if scan.folders.contains_key(&p) {
                                lib.rules.entry(p).or_default().game = g;
                            }
                        }
                        Command::Cancel => {}
                    }
                    Ok(())
                })();
                if let Err(e) = result {
                    if !signing_in && !interrupted() {
                        error = e.to_string()
                    } else if !interrupted() {
                        let message = e.to_string();
                        app.update(move |s, _| {
                            s.login_error = Some(message);
                            s.account_open = true;
                        });
                    }
                }
                lib.save(&path)?;
                app.update(|s, _| {
                    s.sign_in = None;
                    s.progress = None
                });
                None
            }
            Err(mpsc::RecvTimeoutError::Timeout)
                if queue.is_empty() || Instant::now() >= deadline =>
            {
                if restore_pending && Instant::now() >= retry_restore {
                    restore_pending = false;
                    match Api::restore(
                        &lib.instance,
                        &lib.account,
                        Access::for_downloads(lib.downloads.is_some()),
                    ) {
                        Ok((a, user)) => {
                            app.update(move |s, _| s.username = user.username);
                            crate::games::start(a.clone(), app.clone());
                            api = Some(a);
                            error.clear();
                        }
                        Err(e) if crate::api::transient(&e) => {
                            // A startup network outage must not discard a saved session.
                            restore_pending = true;
                            if let Some(limit) = e.downcast_ref::<RateLimited>() {
                                retry_restore = Instant::now() + limit.0;
                                error = RATE_LIMIT_RETRY.into();
                            } else {
                                error = UNREACHABLE.into();
                            }
                        }
                        Err(e) if e.is::<crate::api::SessionExpired>() => {
                            // Stop retrying a rejected credential, including on restart.
                            lib.end_session();
                            lib.save(&path)?;
                            error.clear();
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
                if lib.prune(&next) {
                    lib.save(&path)?;
                }
                uploads.observe(&next, &scan);
                queue.clear();
                if let Err(e) = next.include_downloads(&lib) {
                    incoming.error = e.to_string();
                } else if lib.downloads.is_some()
                    && let Some(a) = api.as_ref()
                {
                    let interrupted = || version.load(Ordering::SeqCst) != generation;
                    let mut upload_sizes = std::collections::HashSet::new();
                    if lib.running && Instant::now() >= retry_uploads {
                        upload_sizes.extend(
                            next.awaiting_upload(&lib)
                                .filter(|(path, _)| !uploads.failing(path))
                                .map(|(_, stamp)| stamp.size),
                        );
                    }
                    match incoming.plan(a, &lib, &upload_sizes, interrupted) {
                        Ok(downloads) => {
                            queue.downloads = downloads;
                            if incoming.catalogue.apply_dates(&mut lib) {
                                lib.save(&path)?;
                            }
                        }
                        Err(e) if e.is::<SessionExpired>() => {
                            lib.end_session();
                            api = None;
                            incoming = Incoming::default();
                            lib.save(&path)?;
                        }
                        Err(e) => return Err(e),
                    }
                }
                if api.is_some() && Instant::now() >= retry_uploads {
                    queue.uploads = next.ready(&scan, &lib).into();
                    queue.uploads.retain(|p| uploads.due(p, lib.running));
                    // Nothing is left to retry, so the notice has served its purpose.
                    if queue.uploads.is_empty()
                        && !restore_pending
                        && (error == UNREACHABLE || error == RATE_LIMIT_RETRY)
                    {
                        error.clear();
                    }
                }
                files_changed |= next.clips != scan.clips;
                scan = next;
                deadline = Instant::now() + INTERVAL;
                None
            }
            Err(mpsc::RecvTimeoutError::Timeout) => queue.next(),
        };
        if let Some(Job::Upload(p, replace)) = job {
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            let result = (|| -> Result<Record> {
                let api = api.as_ref().context("Sign in to Funkbild first")?;
                ensure!(
                    Instant::now() >= retry_uploads,
                    "Funkbild isn’t taking uploads right now. Try again in a minute."
                );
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
                    let mut replacement =
                        api.replacement(id, previous.context("Upload history changed")?, stamp)?;
                    if replacement.original.is_some()
                        && let Some(clip) = lib.metadata.get(id).and_then(|m| m.clip.as_ref())
                    {
                        replacement.original = Some(clip.into());
                    }
                    replacement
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
                            let known = s
                                .frames
                                .get(&path)
                                .is_some_and(|(saved, _)| *saved == stamp);
                            if let Some(cache) = s.images.as_ref().filter(|_| !known) {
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
                        lib.track(p.clone(), rec.clone());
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
                    lib.stop_if_empty();
                    if let Some(id) = &replace {
                        incoming.catalogue.forget(id);
                    }
                    files_changed = true;
                    lib.save(&path)?;
                    uploads.forget(&p);
                    error.clear();
                }
                Err(e) => {
                    if let Some(limit) = e.downcast_ref::<RateLimited>() {
                        // Funkbild limits clip creation across the whole account.
                        retry_uploads = Instant::now() + limit.0;
                        queue.uploads.clear();
                    }
                    if e.is::<crate::api::SessionExpired>() {
                        queue.clear();
                        lib.end_session();
                        api = None;
                        error.clear();
                        lib.save(&path)?;
                    } else if version.load(Ordering::SeqCst) == generation {
                        if replace.is_some() {
                            // The tray only has two lines. Keep the reason visible
                            // even when a recorder generates a very long filename.
                            error = format!("{} · {name}", crate::api::reason(&e));
                        } else if e.is::<RateLimited>() {
                            error = RATE_LIMIT_RETRY.into();
                        } else if crate::api::unreachable(&e) {
                            // Don't work through the whole queue without a connection.
                            retry_uploads = Instant::now() + activity::RETRY;
                            queue.uploads.clear();
                            error = UNREACHABLE.into();
                        } else if let Some(&stamp) = scan.clips.get(&p) {
                            // Activity gives the reason, so it needs no banner.
                            uploads.fail(p, stamp, &e);
                        }
                    }
                }
            }
            app.update(move |s, _| {
                s.progress = None;
                if s.account_open
                    && let Some(monitor) = &s.monitor
                {
                    monitor.storage();
                }
                if let Some(id) = replace {
                    s.reuploads.remove(&id);
                    if refresh && let Some(monitor) = &s.monitor {
                        monitor.refresh(id);
                    }
                }
            });
        } else if let Some(Job::Download { id, manual }) = job {
            // The queue may predate a completed, deduplicated upload.
            if !manual && (lib.uploads.values().any(|r| r.id == id) || lib.retired.contains(&id)) {
                incoming.transferred(&id, false);
                continue;
            }
            let interrupted = || version.load(Ordering::SeqCst) != generation;
            let result = (|| -> Result<_> {
                ensure!(!interrupted(), "Sync interrupted");
                let api = api.as_ref().context("Sign in to Funkbild first")?;
                ensure!(!incoming.limited(), "Funkbild downloads will retry shortly");
                let source = if manual {
                    ensure!(
                        !lib.uploads
                            .iter()
                            .any(|(p, r)| r.id == id && scan.matches(p, r)),
                        "A local copy already exists"
                    );
                    api.original(&lib.account, &id)?
                } else {
                    incoming
                        .catalogue
                        .get(&uuid::Uuid::parse_str(&id)?)
                        .context("This clip is no longer available")?
                        .clone()
                };
                let total = source.size;
                let phase = transfer::Phase::Downloading(source.id);
                downloads::save(api, &lib, &source, |p, done, rate| {
                    ensure!(!interrupted(), "Sync interrupted");
                    let path = p.to_owned();
                    app.update(move |s, _| {
                        s.progress = Some(Progress {
                            path,
                            total,
                            done,
                            rate,
                            phase,
                        })
                    });
                    Ok(())
                })
            })();
            let refresh = result.is_err();
            match result {
                Ok((p, record)) => {
                    scan.clips.insert(p.clone(), record.stamp);
                    lib.finish(p, record, None);
                    lib.save(&path)?;
                    incoming.transferred(&id, manual);
                    files_changed = true;
                }
                Err(e) if e.is::<SessionExpired>() => {
                    queue.clear();
                    lib.end_session();
                    api = None;
                    incoming = Incoming::default();
                    lib.save(&path)?;
                }
                Err(e) if !interrupted() => {
                    incoming.failure(&id, manual, &e);
                    if incoming.limited() {
                        queue.downloads.clear();
                    }
                }
                Err(_) => {}
            }
            app.update(move |s, _| {
                s.progress = None;
                s.restores.remove(&id);
                if refresh && let Some(monitor) = &s.monitor {
                    monitor.refresh(id);
                }
            });
        }
        let folders = scan.folders.clone();
        let skipped = scan.skipped;
        if let Some(a) = &api {
            let rx = snapshots
                .get_or_insert_with(|| recent::start(a.clone(), app.clone(), lib.metadata.clone()));
            if let Some(cache) = rx.try_iter().last() {
                lib.update_metadata(cache);
                lib.save(&path)?;
            }
        } else {
            snapshots = None;
        }
        let show_history = api.is_some() || restore_pending;
        let recent = if show_history {
            recent::latest(&lib, &scan)
        } else {
            Vec::new()
        };
        let activity = if show_history {
            activity::log(&lib, &scan, &uploads, &incoming)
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
            requested: lib.requested.clone(),
            running: lib.running,
            instance: lib.instance.clone(),
            account: lib.account.clone(),
            signed_in: lib.signed_in,
            downloads: lib.downloads.clone(),
            ..Library::default()
        };
        if api.is_none() {
            snapshot.running = false;
        }
        let connected = api.is_some();
        let server_only = if connected && lib.downloads.is_some() {
            incoming.catalogue.missing(&lib, &scan)
        } else {
            Vec::new()
        };
        let pending_downloads = incoming.pending;
        let message = if error.is_empty() && connected && !incoming.error.is_empty() {
            incoming.error.clone()
        } else if error.is_empty() && skipped > 0 {
            format!("{skipped} entries could not be read")
        } else {
            error.clone()
        };
        app.update(move |s, _| {
            if s.lib.instance != snapshot.instance {
                s.url = rune::TextEdit::new(&snapshot.instance);
            }
            if !connected
                && (matches!(s.page, crate::Page::ServerOnly | crate::Page::TwoWay)
                    || (s.folder.is_some() && s.folder == s.lib.downloads))
            {
                s.navigate(crate::Page::Folders);
            }
            s.lib = snapshot;
            if s.connected != connected {
                s.account_open = false;
            }
            if !connected && s.games.sender.take().is_some() {
                s.games.reset();
            }
            if !connected {
                s.username.clear();
                s.restores.clear();
                s.reuploads.clear();
                s.storage = recent::Storage::default();
                s.monitor = None;
                if !show_history {
                    s.metadata.clear();
                }
            }
            s.connected = connected;
            s.server_only = server_only;
            s.pending_downloads = pending_downloads;
            s.folders = folders;
            if let Some(files) = files {
                s.files = files;
            }
            s.recent = recent;
            s.activity = activity;
            s.track_files();
            s.error = message;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slow_transfers_alternate_even_when_each_scan_rebuilds_the_queue() {
        let mut jobs = Queue::default();
        for n in 0..4 {
            jobs.clear();
            jobs.uploads.push_back("local.mp4".into());
            jobs.downloads.push_back("remote".into());
            if n % 2 == 0 {
                assert!(matches!(jobs.next(), Some(Job::Upload(_, None))));
            } else {
                assert!(matches!(
                    jobs.next(),
                    Some(Job::Download { manual: false, .. })
                ));
            }
        }
        assert!(matches!(jobs.next(), Some(Job::Upload(_, None))));
        assert!(jobs.next().is_none());
        jobs.downloads.extend(["a".into(), "b".into()]);
        assert!(matches!(jobs.next(), Some(Job::Download {id, ..}) if id == "a"));
        assert!(matches!(jobs.next(), Some(Job::Download {id, ..}) if id == "b"));
        assert!(jobs.is_empty());
    }

    /// Answers like Funkbild and remembers the titles it was asked to store.
    fn funkbild(server: tiny_http::Server, asked: mpsc::Sender<String>, full: Arc<AtomicU64>) {
        let mut titles = std::collections::HashMap::<String, String>::new();
        for mut req in server.incoming_requests() {
            let url = req.url().to_owned();
            let id = url.split('/').nth(4).unwrap_or_default().to_owned();
            let clip = |id: &str| {
                serde_json::json!({"id": id, "title": "Clip", "privacy": "private",
                    "status": "ready", "publishedAt": null})
            };
            let mut code = 200;
            let body = if url == "/api/v1/clips" {
                let mut body = String::new();
                req.as_reader().read_to_string(&mut body).unwrap();
                let body: serde_json::Value = serde_json::from_str(&body).unwrap();
                let title = body["title"].as_str().unwrap().to_owned();
                asked.send(title.clone()).unwrap();
                if title == "huge" && full.load(Ordering::SeqCst) == 1 {
                    code = 413;
                    serde_json::json!({"error": {"code": "storage_quota_exceeded"}})
                } else {
                    let id = body["clientClipId"].as_str().unwrap().to_owned();
                    titles.insert(id.clone(), title);
                    serde_json::json!({"clipId": id, "status": "pending",
                        "ticket": {"chunkSizeBytes": 4, "uploadedParts": []}})
                }
            } else {
                if titles.get(&id).is_some_and(|t| t == "long") && url.contains("/parts/") {
                    asked.send("part".into()).unwrap();
                    std::thread::sleep(Duration::from_millis(150));
                }
                clip(&id)
            };
            let _ = req
                .respond(tiny_http::Response::from_string(body.to_string()).with_status_code(code));
        }
    }

    #[test]
    fn uploads_follow_explicit_choices_over_the_folder_switch() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = tmp.path().canonicalize()?;
        let root = base.join("Clips");
        std::fs::create_dir(&root)?;
        let clip = |name: &str| root.join(name).with_extension("mp4");
        std::fs::write(clip("old"), "old recording")?;
        let mut lib = Library {
            instance: "https://funkbild.example".into(),
            signed_in: true,
            ..Library::default()
        };
        lib.add(root.clone())?;
        lib.save(&base.join("library.json"))?;

        let (api, server) = crate::api::tests::test_api();
        let (asked, titles) = mpsc::channel();
        let full = Arc::new(AtomicU64::new(1));
        let quota = full.clone();
        std::thread::spawn(move || funkbild(server, asked, quota));
        let app = rune::App::new(rune::AppSpec::new(
            "Test",
            (1., 1.),
            State::default,
            crate::ui::view,
        ));
        let (tx, rx) = mpsc::channel();
        let version = Arc::new(AtomicU64::new(0));
        let worker = Worker {
            tx,
            version: version.clone(),
        };
        let handle = app.handle();
        let dir = base.clone();
        let running = std::thread::spawn(move || run(&handle, rx, version, &dir, Some(api)));
        let next = || titles.recv_timeout(Duration::from_secs(10)).unwrap();
        let quiet = || titles.recv_timeout(Duration::from_millis(700)).is_err();
        // The worker saves before its next step, so wait for the file.
        let saved = |check: &dyn Fn(&Library) -> bool| {
            for _ in 0..200 {
                if Library::load(&base.join("library.json")).is_ok_and(|lib| check(&lib)) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            panic!("The library never reached the expected state");
        };
        let done = |name: &str| {
            let path = clip(name);
            saved(&|lib| lib.uploads.get(&path).is_some_and(|r| r.synced.is_some()));
        };
        // Pressing play scans right away. A recording has to look the same twice.
        let scan_twice = || {
            worker.send(Command::Running(true));
            std::thread::sleep(Duration::from_millis(150));
            worker.send(Command::Running(true));
        };

        // Only what gets recorded after the switch goes up by itself.
        worker.send(Command::Running(false));
        worker.send(Command::Toggle(root.clone()));
        scan_twice();
        assert!(quiet());
        std::fs::write(clip("new"), "new recording")?;
        scan_twice();
        assert_eq!(next(), "new");
        done("new");
        assert!(quiet());

        // An explicit upload goes ahead while sync is paused.
        worker.send(Command::Running(false));
        worker.upload(vec![clip("old")]);
        assert_eq!(next(), "old");
        done("old");
        saved(&|lib| lib.requested.is_empty() && lib.skipped.is_empty() && !lib.running);

        // One rejected recording neither repeats nor holds up the others.
        std::fs::write(clip("small"), "small")?;
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(clip("huge"), "huge recording")?;
        scan_twice();
        let mut order = [next(), next()];
        order.sort();
        assert_eq!(order, ["huge", "small"]);
        done("small");
        assert!(quiet());
        full.store(0, Ordering::SeqCst);
        worker.upload(vec![clip("huge")]);
        assert_eq!(next(), "huge");
        done("huge");

        // Stop leaves the recording alone, and Upload carries on later.
        std::fs::write(clip("long"), "0123456789012345678901234567890123456789")?;
        scan_twice();
        assert_eq!((next(), next()), ("long".into(), "part".into()));
        worker.skip(clip("long"), true);
        saved(&|lib| lib.skipped.contains_key(&clip("long")));
        while titles.recv_timeout(Duration::from_millis(500)).is_ok() {}
        scan_twice();
        assert!(quiet());
        let sent = Library::load(&base.join("library.json"))?.uploads[&clip("long")].sent;
        assert!(sent > 0 && sent < 40, "Sent {sent}");
        worker.upload(vec![clip("long")]);
        assert_eq!(next(), "long");
        done("long");
        drop(worker);
        running.join().unwrap()
    }
}
