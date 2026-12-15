#![forbid(unsafe_code)]
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod api;
mod files;
mod games;
mod library;
mod recent;
mod transfer;
mod ui;
mod worker;
use library::*;
use rune::{
    App, AppSpec, ColorScheme, TextEdit, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, Tx,
};
#[cfg(debug_assertions)]
use std::time::SystemTime;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};
use worker::{Command, Worker};

const FULL: (f32, f32) = (950., 640.);
const SMALL: (f32, f32) = (374., 392.);
const ID: &str = "app.alloy.Sync";
#[derive(Default, Copy, Clone, PartialEq)]
enum Page {
    #[default]
    Folders,
    Recent,
}
#[derive(Default)]
struct State {
    appearance: ColorScheme,
    worker: Option<Worker>,
    app: Option<rune::AppHandle<State>>,
    popup: Option<rune::WindowHandle>,
    lib: Library,
    connected: bool,
    folders: BTreeMap<PathBuf, usize>,
    files: files::Index,
    folder: Option<PathBuf>,
    file_page: usize,
    reuploads: BTreeSet<String>,
    previews: Option<files::Previews>,
    recent: Vec<recent::Recent>,
    monitor: Option<recent::Monitor>,
    metadata: recent::Cache,
    progress: Option<transfer::Progress>,
    images: Option<rune::ImageCache>,
    frames: BTreeMap<PathBuf, (Stamp, rune::Image)>,
    error: String,
    compact: bool,
    page: Page,
    removing: Option<PathBuf>,
    picker: Option<PathBuf>,
    games: games::Picker,
    query: TextEdit,
    url: TextEdit,
    busy: bool,
    account_open: bool,
    login_error: Option<String>,
}
fn appearance_path() -> Option<PathBuf> {
    Some(
        directories::ProjectDirs::from("", "Alloy", "Alloy Sync")?
            .config_dir()
            .join("appearance"),
    )
}

fn saved_appearance() -> ColorScheme {
    match appearance_path()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .as_deref()
        .map(str::trim)
    {
        Some("light") => ColorScheme::Light,
        Some("dark") => ColorScheme::Dark,
        _ => ColorScheme::System,
    }
}

impl State {
    fn set_appearance(&mut self, scheme: ColorScheme, tx: &mut Tx) {
        self.appearance = scheme;
        tx.set_color_scheme(scheme);
        if let Some(app) = &self.app {
            app.set_color_scheme(scheme);
            let value = match scheme {
                ColorScheme::Light => "light",
                ColorScheme::Dark => "dark",
                ColorScheme::System => "system",
            };
            let saved = appearance_path().and_then(|path| {
                std::fs::create_dir_all(path.parent()?).ok()?;
                std::fs::write(path, value).ok()
            });
            if saved.is_none() {
                self.error = "Unable to save appearance".into();
            }
        }
    }

    fn send(&mut self, c: Command) {
        if let Some(worker) = &self.worker {
            worker.send(c)
        } else if cfg!(debug_assertions) && self.app.is_none() {
            match c {
                Command::Toggle(p) => self.lib.toggle(p),
                Command::Pause(p, on) => self.lib.pause(p, on),
                Command::Remove(p) => {
                    self.lib.remove(&p);
                    self.folders.retain(|dir, _| !dir.starts_with(&p));
                }
                Command::Running(on) => self.lib.running = on,
                Command::Cancel => self.busy = false,
                Command::Link(p, g) => self.lib.rules.entry(p).or_default().game = g,
                _ => {}
            }
        }
    }
    fn recent_rows(&self, compact: bool) -> impl Iterator<Item = (usize, &recent::Recent)> {
        self.recent
            .iter()
            .enumerate()
            .filter(move |(_, item)| {
                !compact
                    || !self
                        .metadata
                        .get(&item.remote.id)
                        .is_some_and(|m| m.unavailable)
            })
            .take(if compact {
                recent::TRAY_LIMIT
            } else {
                recent::LIMIT
            })
    }
    fn show_popup(&mut self, token: Option<String>) {
        let Some(app) = &self.app else {
            self.compact = true;
            return;
        };
        if let Some(window) = self.popup.take() {
            window.close();
            return;
        }
        if let Some(monitor) = &self.monitor {
            monitor.open(self.recent_rows(true).map(|(_, r)| &r.remote));
        }
        let options = rune::WindowOptions::default()
            .borderless(true)
            .always_on_top(true)
            .resizable(false)
            .min_size(SMALL)
            .max_size(SMALL);
        let spec =
            rune::SharedWindowSpec::new("controls", "Alloy Sync controls", SMALL, ui::compact)
                .options(options)
                // Focus may move to another surface while the primary window hides.
                // Keep compact mode open until an explicit dismissal.
                .on_key(|_, event, tx| {
                    if event.key == rune::Key::Escape {
                        tx.close_window();
                        return true;
                    }
                    false
                })
                .on_close(|s, _| s.popup = None)
                .on_open_failed(|s, why, _| {
                    s.error = format!("Cannot open tray controls. {why}");
                    if let Some(app) = &s.app {
                        app.open()
                    }
                });
        let window = app.open_shared_window(spec);
        window.place(
            rune::DisplayTarget::UnderPointer,
            rune::OverlayPlacement::AtPointer {
                offset: (-SMALL.0 / 2., 12.),
            },
        );
        if let Some(token) = token {
            window.activate(token)
        } else {
            window.focus()
        }
        self.popup = Some(window);
    }
    fn show_full(&mut self) {
        self.compact = false;
        self.refresh_page();
        if let Some(popup) = self.popup.take() {
            popup.close()
        }
        if let Some(app) = &self.app {
            app.open()
        }
    }
    fn navigate(&mut self, page: Page) {
        self.account_open = false;
        self.removing = None;
        self.page = page;
        self.browse(None, 0);
        self.picker = None;
    }
    fn toggle(&mut self, _: &mut Tx) {
        if !self.connected || !self.lib.has_active_folder() {
            self.show_full();
            if self.connected {
                self.navigate(Page::Folders);
            } else {
                self.account_open = true;
            }
        } else {
            self.send(Command::Running(!self.lib.running))
        }
    }
}

#[cfg(debug_assertions)]
fn sample(s: &mut State) {
    s.connected = true;
    s.lib.running = true;
    s.lib.instance = "https://alloy.example".into();
    let root = PathBuf::from("/home/player/Videos/ShadowPlay");
    s.lib.add(root.clone()).unwrap();
    for (name, count, on) in [
        ("", 0, false),
        ("Apex Legends", 18, true),
        ("Counter-Strike 2", 36, true),
        ("Desktop", 3, false),
        ("Elden Ring", 12, true),
        ("Rocket League", 7, false),
    ] {
        let p = root.join(name);
        s.folders.insert(p.clone(), count);
        s.lib.rules.insert(
            p,
            Rule {
                enabled: on,
                game: on.then(|| Game {
                    id: "game".into(),
                    name: name.into(),
                }),
            },
        );
    }
    for (i, name) in [
        "Counter-Strike 2/Overtime on Mirage.mp4",
        "Apex Legends/Ranked match.mp4",
        "Elden Ring/First clear.mp4",
    ]
    .iter()
    .enumerate()
    {
        s.recent.push(recent::Recent {
            synced: SystemTime::now() - std::time::Duration::from_secs((i as u64 + 1) * 360),
            path: root.join(name),
            stamp: Stamp {
                size: 400_000_000,
                modified: SystemTime::now(),
            },
            remote: recent::Remote {
                id: i.to_string(),
                slug: None,
            },
        });
    }
}

#[cfg(debug_assertions)]
fn sample_transfer(s: &mut State, compact: bool, finished: bool) {
    sample(s);
    s.compact = compact;
    s.recent.clear();
    let path = std::env::var_os("SYNC_PREVIEW_FILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(
                "/home/player/Replay/CONTROL Resonant/CONTROL Resonant - 2026-12-15 15-10-44.mp4",
            )
        });
    let stamp = stamp(&path).unwrap_or(Stamp {
        size: 723_309_834,
        modified: SystemTime::now(),
    });
    if let Some(frame) = transfer::preview(&path) {
        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        let image = cache.load(frame);
        image.wait().expect("Decode recording preview");
        s.frames.insert(path.clone(), (stamp, image));
    }
    if finished {
        s.recent.push(recent::Recent {
            synced: SystemTime::now(),
            path,
            stamp,
            remote: recent::Remote {
                id: "0".into(),
                slug: None,
            },
        });
    } else {
        s.progress = Some(transfer::Progress {
            path,
            total: 723_309_834,
            done: 288_415_232,
            phase: transfer::Phase::Uploading,
            rate: 4_250_000.,
        });
    }
}
#[cfg(debug_assertions)]
fn sample_metadata(s: &mut State, compact: bool) {
    sample(s);
    s.compact = compact;
    s.page = Page::Recent;
    for (i, (title, game, status, privacy)) in [
        ("Overtime on Mirage", "Counter-Strike 2", "ready", "public"),
        (
            "Last squad standing with just one round to spare",
            "Apex Legends",
            "processing",
            "private",
        ),
        (
            "That was close",
            "ELDEN RING Shadow of the Erdtree",
            "failed",
            "private",
        ),
        ("Warmup", "Counter-Strike 2", "ready", "unlisted"),
        ("Old recording", "Rocket League", "ready", "private"),
    ]
    .into_iter()
    .enumerate()
    {
        let id = i.to_string();
        if i >= s.recent.len() {
            s.recent.push(recent::Recent {
                synced: SystemTime::now(),
                path: PathBuf::from(format!("/home/player/{game}/{title}.mp4")),
                stamp: Stamp {
                    size: 400_000_000,
                    modified: SystemTime::now(),
                },
                remote: recent::Remote {
                    id: id.clone(),
                    slug: None,
                },
            });
        }
        let clip = serde_json::from_value(serde_json::json!({
            "title":title,"game":game,"status":status,"privacy":privacy,"failureReason":"Could not decode video"
        })).unwrap();
        s.metadata.insert(
            id,
            recent::Metadata {
                clip: Some(clip),
                unavailable: i == 4,
            },
        );
    }
}
#[cfg(debug_assertions)]
fn sample_files(s: &mut State) {
    sample_metadata(s, false);
    s.page = Page::Folders;
    let folder = s.lib.roots.first().unwrap().join("Counter-Strike 2");
    let rows = s.files.entry(folder.clone()).or_default();
    for i in 0..s.folders[&folder] {
        let (filename, id) = match i {
            0 => ("Counter-Strike 2 - 2026-12-15 17-28-03.mp4".into(),Some("0")),
            1 => ("Counter-Strike 2 - 2026-12-15 16-04-38.mp4".into(),Some("4")),
            2 => ("Warmup.mp4".into(),None),
            3 => ("Counter-Strike 2 - a very long recording name that should still fit in a narrow window - 2026-12-15 15-10-44.mp4".into(),Some("1")),
            _ => (format!("Match {}.mp4", 36-i),None),
        };
        let path = folder.join(filename);
        let stamp = Stamp {
            size: 615_700_000 - i as u64 * 8_000_000,
            modified: SystemTime::now() - std::time::Duration::from_secs(i as u64 * 600),
        };
        if let Some(id) = id
            && let Some(row) = s.recent.iter_mut().find(|r| r.remote.id == id)
        {
            row.path = path.clone();
            row.stamp = stamp;
        }
        rows.push(files::Recording {
            path,
            stamp,
            remote: id.map(|id| recent::Remote {
                id: id.into(),
                slug: Some("counter-strike-2".into()),
            }),
        });
    }
    if let Some(file) = std::env::var_os("SYNC_PREVIEW_FILE")
        && let Some(frame) = transfer::preview(&PathBuf::from(file))
    {
        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        let image = cache.load(frame);
        image.wait().expect("Decode recording preview");
        s.frames
            .insert(rows[0].path.clone(), (rows[0].stamp, image));
    }
    s.browse(Some(folder), 0);
}

fn main() {
    rune::set_app_id(ID);
    let headless = std::env::args()
        .skip(1)
        .any(|s| s.starts_with("--") && s != "--tray");
    if !headless && !rune::single_instance(ID) {
        return;
    }
    if !headless
        && let Err(error) = rune::set_app_icon(include_bytes!("../assets/icon.png").as_slice())
    {
        eprintln!("Cannot load app icon: {error}");
    }
    let appearance = if headless {
        ColorScheme::System
    } else {
        saved_appearance()
    };
    let mut app = App::new(AppSpec::<State> {
        setup: Some(|s,wake| s.images = Some(rune::ImageCache::new(wake))),
        poll: Some(|s, _, _| {
            s.connected
                && s.picker.is_some()
                && s.games.sender.is_some()
                && s.games.search(&s.query.text, false)
        }),
        // Fontsource's variable face has "ExtraLight" in its internal family name.
        families: ("Mona Sans ExtraLight, Inter", "ui-monospace"),
        fonts: &[
            include_bytes!("../assets/fonts/mona-sans-latin-standard-normal.ttf"),
            include_bytes!("../assets/fonts/mona-sans-latin-ext-standard-normal.ttf"),
            include_bytes!("../assets/fonts/mona-sans-vietnamese-standard-normal.ttf"),
        ],
        #[cfg(debug_assertions)]
        scenes: &[
            ("folders", sample),
            ("files", sample_files),
            ("recent", |s| sample_metadata(s,false)),
            ("recent-tray", |s| sample_metadata(s,true)),
            ("upload", |s| sample_transfer(s,false,false)),
            ("upload-tray", |s| sample_transfer(s,true,false)),
            ("upload-history", |s| {
                sample_transfer(s,true,false);
                s.recent.push(recent::Recent {
                    synced: SystemTime::now() - std::time::Duration::from_secs(3000),
                    path: "/home/player/Replay/CONTROL Resonant/CONTROL Resonant.mp4".into(),
                    stamp: Stamp {size:400_000_000, modified:SystemTime::now()},
                    remote: recent::Remote {id: "1".into(), slug: None}
                });
            }),
            ("finished-tray", |s| sample_transfer(s,true,true)),
            ("game-search", |s| {
                sample(s);
                s.picker=Some(s.lib.roots.first().unwrap().join("CONTROL Resonant"));
                s.query=TextEdit::new("CONTROL Resonant");
                s.games.reset();
                s.games.results.hits=serde_json::from_value(serde_json::json!([
                    {"id":5512140,"name":"CONTROL Resonant"},
                    {"id":"local","name":"Control","releaseDate":"2019-08-27T00:00:00Z"},
                    {"id":28601,"name":"Control Ultimate Edition","releaseDate":"2020-08-27T00:00:00Z"}
                ])).unwrap();
            }),
            ("light", |s| {
                sample(s);
                s.appearance = ColorScheme::Light;
            }),
            ("light-tray", |s| {
                sample(s);
                s.compact = true;
                s.appearance = ColorScheme::Light;
            }),
            ("light-connect", |s| {
                s.account_open = true;
                s.appearance = ColorScheme::Light;
            }),
            ("light-account", |s| {
                sample(s);
                s.account_open = true;
                s.appearance = ColorScheme::Light;
            }),
            ("single", |s| {
                sample(s);
                s.lib.rules.clear();
                s.lib.running = false;
                s.folders.retain(|dir, _| s.lib.roots.contains(dir));
            }),
            ("removing", |s| {
                sample(s);
                s.removing = s.lib.roots.first().cloned();
            }),
            ("paused", |s| {
                sample(s);
                s.lib.paused = s.lib.roots.clone();
            }),
            ("tray", |s| {
                sample(s);
                s.compact = true
            }),
            ("connect", |s| s.account_open = true),
            ("waiting", |s| {
                s.account_open = true;
                s.busy = true;
                s.url = TextEdit::new("https://clips.example.org");
            }),
            ("connected", |s| {
                sample(s);
                s.account_open = true;
            }),
        ],
        ..AppSpec::new("Alloy Sync", FULL, State::default, ui::view)
    })
    // Navigation and text focus can emit isolated layers before any explicit effect.
    .color_scheme(appearance)
    .prewarm_effects(rune::PrewarmEffects::ISOLATION)
    .window_options(rune::WindowOptions::default().min_size((760., 500.)));
    let mut tray = None;
    if headless {
        app = app.args(std::env::args().skip(1));
    }
    if !headless {
        let handle = app.handle();
        let spec = TraySpec::new(
            ID,
            "Alloy Sync",
            TrayIcon::rgba(32, 32, include_bytes!("../assets/tray.rgba").to_vec()),
        )
        .tooltip("Alloy Sync")
        .menu_on_primary_click(false)
        .menu(vec![
            TrayItem::action("quick", "Sync controls"),
            TrayItem::action("full", "Open Alloy Sync"),
            TrayItem::Separator,
            TrayItem::action("quit", "Quit"),
        ]);
        match Tray::new(spec, move |event| {
            let (small, token) = match event {
                TrayEvent::Activate { token } => (true, token),
                TrayEvent::Menu(id) if id == "quit" => return handle.quit(),
                TrayEvent::Menu(id) => (id == "quick", None),
                TrayEvent::HostChanged(false) => return handle.open(),
                _ => return,
            };
            if small {
                handle.update(move |s, _| s.show_popup(token));
            } else {
                handle.update(|s, _| s.show_full());
            }
        }) {
            Ok(t) => {
                tray = Some(t);
                app = app.keep_running().release_gpu_when_closed();
                if std::env::args().any(|s| s == "--tray") {
                    app = app.windowless()
                }
            }
            Err(e) => eprintln!("Tray unavailable: {e}"),
        }
        let primary = app.handle();
        let worker = Worker::start(primary.clone());
        app.handle().update(move |s, _| {
            s.appearance = appearance;
            s.previews = Some(files::Previews::start(primary.clone()));
            s.app = Some(primary);
            s.worker = Some(worker);
        });
    }
    app.run();
    drop(tray);
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    fn tap(rt: &mut Runtime<State>, key: &str) {
        rt.frame(0.);
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1. / 60.);
    }
    #[test]
    fn catalog_selection_requests_resolution_before_changing_a_link() {
        let mut state = State::default();
        sample(&mut state);
        let (tx, rx) = std::sync::mpsc::channel();
        state.games.sender = Some(tx);
        let mut rt = Runtime::new(
            state,
            ui::view,
            FULL,
            Env {
                system_dark: true,
                scale: 1.,
            },
        );
        tap(&mut rt, "game-2");
        let path = rt.state.picker.clone().unwrap();
        let original = rt.state.lib.rules[&path].game.clone();
        rt.update(|s, _| {
            s.games.results.hits = serde_json::from_value(serde_json::json!([
                {"id":5512140,"name":"CONTROL Resonant"}
            ]))
            .unwrap();
        });
        tap(&mut rt, "result-0");
        assert!(matches!(
            rx.try_recv(),
            Ok((_, games::Request::Resolve(5512140)))
        ));
        assert!(rt.state.games.resolving);
        assert_eq!(rt.state.lib.rules[&path].game, original);
    }

    #[test]
    fn appearance_changes_keep_page_and_sync_state() {
        let mut state = State::default();
        sample(&mut state);
        let mut rt = Runtime::new(
            state,
            ui::view,
            (760., 500.),
            Env {
                system_dark: false,
                scale: 1.,
            },
        );
        tap(&mut rt, "recent");
        tap(&mut rt, "connection");
        for (key, scheme) in [
            ("theme-dark", ColorScheme::Dark),
            ("theme-light", ColorScheme::Light),
            ("theme-system", ColorScheme::System),
        ] {
            tap(&mut rt, key);
            assert_eq!(rt.state.appearance, scheme);
            assert!(rt.state.account_open && rt.state.page == Page::Recent);
            assert!(rt.state.connected && rt.state.lib.running);
        }
    }

    #[test]
    fn account_menu_preserves_the_page_and_pending_approval() {
        let mut rt = Runtime::new(
            State::default(),
            ui::view,
            FULL,
            Env {
                system_dark: true,
                scale: 1.,
            },
        );
        tap(&mut rt, "recent");
        tap(&mut rt, "connection");
        assert!(rt.find("url").is_some());
        rt.state.url = TextEdit::new("https://clips.example.org");
        tap(&mut rt, "login");
        assert!(rt.state.busy);
        assert!(rt.find("cancel").is_some());
        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: Default::default(),
        });
        rt.frame(1. / 60.);
        assert!(!rt.state.account_open);
        assert!(rt.state.busy);
        assert!(rt.state.page == Page::Recent);
        tap(&mut rt, "connection");
        tap(&mut rt, "cancel");
        assert!(!rt.state.busy);
        assert!(rt.find("url").is_some());
        assert_eq!(rt.state.url.text, "https://clips.example.org");
        tap(&mut rt, "folders");
        assert!(!rt.state.account_open);
    }
    #[test]
    fn folder_controls_preserve_choices_and_confirm_removal() {
        let mut s = State::default();
        sample(&mut s);
        let mut rt = Runtime::new(
            s,
            ui::view,
            (760., 500.),
            Env {
                system_dark: true,
                scale: 1.,
            },
        );
        tap(&mut rt, "pause-0");
        assert!(!rt.state.lib.has_active_folder());
        assert!(rt.state.lib.running);
        tap(&mut rt, "pause-0");
        assert!(rt.state.lib.has_active_folder());
        tap(&mut rt, "remove-0");
        tap(&mut rt, "keep");
        assert_eq!(rt.state.lib.roots.len(), 1);
        tap(&mut rt, "remove-0");
        tap(&mut rt, "confirm-remove");
        assert!(rt.state.lib.roots.is_empty());
        assert!(rt.state.folders.is_empty());
        assert!(rt.find("choose").is_some());
        assert_eq!(rt.state.recent.len(), 3);
    }
    #[test]
    fn unavailable_rows_stay_in_history_without_taking_a_tray_slot() {
        let mut state = State::default();
        sample_metadata(&mut state, true);
        state.metadata.get_mut("0").unwrap().unavailable = true;
        assert_eq!(
            state
                .recent_rows(true)
                .map(|(_, r)| r.remote.id.as_str())
                .collect::<Vec<_>>(),
            ["1", "2", "3"]
        );
        assert_eq!(state.recent_rows(false).count(), 5);
        for meta in state.metadata.values_mut() {
            meta.unavailable = true;
        }
        assert_eq!(state.recent_rows(true).count(), 0);
        assert_eq!(state.recent_rows(false).count(), 5);
    }

    #[test]
    fn browse_recordings_open_local_and_remote_and_page_without_enabling_sync() {
        let mut state = State::default();
        sample_files(&mut state);
        let folder = state.folder.clone().unwrap();
        state.lib.running = false;
        state.lib.toggle(folder.clone());
        let mut rt = Runtime::new(
            state,
            ui::view,
            (760., 500.),
            Env {
                system_dark: true,
                scale: 1.,
            },
        );
        tap(&mut rt, "back-folders");
        assert!(rt.state.folder.is_none());
        tap(&mut rt, "browse-2");
        assert_eq!(rt.state.folder.as_ref(), Some(&folder));
        assert_eq!(rt.state.visible_files().len(), files::PAGE_SIZE);
        tap(&mut rt, "file-0");
        assert_eq!(
            rt.take_path_requests()[0].path,
            rt.state.visible_files()[0].path
        );
        assert!(rt.take_url_requests().is_empty());
        tap(&mut rt, "remote-0");
        assert_eq!(
            rt.take_url_requests(),
            ["https://alloy.example/games/uncategorised/clips/0"]
        );
        assert!(rt.take_path_requests().is_empty());
        tap(&mut rt, "open-folder");
        assert_eq!(rt.take_path_requests()[0].path, folder);
        assert!(rt.find("remote-1").is_none());
        assert!(rt.find("reupload-0").is_none());
        assert!(rt.find("remote-2").is_none());
        assert!(rt.find("reupload-2").is_none());
        tap(&mut rt, "next");
        assert_eq!(rt.state.visible_files().len(), 16);
        assert!(rt.find("next").is_none());
        tap(&mut rt, "prev");
        assert_eq!(rt.state.file_page, 0);
        tap(&mut rt, "reupload-1");
        assert!(rt.state.reuploads.contains("4"));
        assert!(rt.find("reupload-1").is_none());
        assert!(!rt.state.lib.running && !rt.state.lib.active(&folder));
        tap(&mut rt, "recent");
        assert!(rt.state.folder.is_none());
        assert!(rt.find("reupload-4").is_none());
    }

    #[test]
    fn recent_reupload_requires_a_matching_file_and_a_connection() {
        let mut state = State::default();
        sample_files(&mut state);
        let folder = state.folder.clone().unwrap();
        state.navigate(Page::Recent);
        let mut rt = Runtime::new(
            state,
            ui::view,
            FULL,
            Env {
                system_dark: false,
                scale: 1.,
            },
        );
        rt.frame(0.);
        assert!(rt.find("reupload-4").is_some());
        rt.update(|s, _| s.connected = false);
        rt.frame(0.);
        assert!(rt.find("reupload-4").is_none());
        rt.update(move |s, _| {
            s.connected = true;
            s.files.get_mut(&folder).unwrap()[1].remote = None;
        });
        rt.frame(0.);
        assert!(rt.find("reupload-4").is_none());
    }

    #[test]
    fn folders_and_tray_share_state() {
        let mut s = State::default();
        sample(&mut s);
        let mut rt = Runtime::new(
            s,
            ui::view,
            FULL,
            Env {
                system_dark: true,
                scale: 1.,
            },
        );
        tap(&mut rt, "toggle-1");
        assert!(
            !rt.state.lib.rules[&rt.state.lib.roots.first().unwrap().join("Apex Legends")].enabled
        );
        tap(&mut rt, "game-2");
        assert!(rt.state.picker.is_some());
        tap(&mut rt, "unlink");
        assert!(
            rt.state.lib.rules[&rt.state.lib.roots.first().unwrap().join("Counter-Strike 2")]
                .game
                .is_none()
        );
        rt.update(|s, _| s.show_popup(None));
        rt.frame(1. / 60.);
        assert!(rt.state.compact);
        assert!(rt.find("dismiss").is_some());
        tap(&mut rt, "control");
        assert!(!rt.state.lib.running);
        tap(&mut rt, "full");
        assert!(!rt.state.compact);
        tap(&mut rt, "recent");
        assert!(rt.find("clip-0").is_some());
        tap(&mut rt, "connection");
        assert!(rt.find("disconnect").is_some());
        assert!(rt.find("open-alloy").is_some());
        rt.key(rune::KeyEvent {
            key: rune::Key::Escape,
            mods: Default::default(),
        });
        rt.frame(1. / 60.);
        assert!(!rt.state.account_open);
        assert!(rt.find("clip-0").is_some());
    }
}
