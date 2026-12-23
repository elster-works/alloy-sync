#![forbid(unsafe_code)]
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod activity;
mod api;
mod downloads;
mod files;
mod games;
mod library;
mod recent;
#[cfg(debug_assertions)]
mod scenes;
mod transfer;
mod ui;
mod worker;
use library::*;
use rune::{
    App, AppSpec, ColorScheme, TextEdit, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, Tx,
};

use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};
use worker::{Command, Worker};

const FULL: (f32, f32) = (950., 640.);
const MIN: (f32, f32) = (360., 360.);
const SMALL: (f32, f32) = (374., 370.);
const ID: &str = "app.funkbild.Sync";
#[derive(Default, Copy, Clone, PartialEq)]
enum Page {
    #[default]
    Folders,
    Activity,
    Recent,
    TwoWay,
    ServerOnly,
}
#[derive(Default)]
struct State {
    appearance: ColorScheme,
    worker: Option<Worker>,
    app: Option<rune::AppHandle<State>>,
    popup: Option<rune::WindowHandle>,
    lib: Library,
    connected: bool,
    username: String,
    storage: recent::Storage,
    folders: BTreeMap<PathBuf, usize>,
    files: files::Index,
    folder: Option<PathBuf>,
    file_page: usize,
    reuploads: BTreeSet<String>,
    restores: BTreeSet<String>,
    download_target: Option<PathBuf>,
    server_only: Vec<api::Original>,
    pending_downloads: usize,
    restore_page: usize,
    previews: Option<files::Previews>,
    recent: Vec<recent::Recent>,
    activity: Vec<activity::Entry>,
    filter: activity::Filter,
    /// The clip whose link was copied last, while the button says so.
    copied: Option<String>,
    /// Asking before a whole folder uploads.
    uploading_all: bool,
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
    sign_in: Option<api::SignIn>,
    account_open: bool,
    login_error: Option<String>,
}
fn appearance_path() -> Option<PathBuf> {
    Some(
        directories::ProjectDirs::from("", "Funkbild", "Funkbild Sync")?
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
    fn can_reconnect(&self) -> bool {
        !self.connected
            && !self.lib.signed_in
            && self.sign_in.is_none()
            && !self.lib.instance.is_empty()
            && !self.lib.account.is_empty()
    }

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
                Command::Downloads(folder) => {
                    self.lib.downloads = folder;
                    self.lib.stop_if_empty();
                    self.download_target = None;
                    self.sign_in = None;
                    self.navigate(Page::Folders);
                }
                Command::Cancel => self.sign_in = None,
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
                !self
                    .metadata
                    .get(&item.remote.id)
                    .is_some_and(|m| m.unavailable)
                    || (!compact && self.has_local_file(item))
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
            monitor.open(self.recent_rows(true).map(|(_, r)| r.remote.id.clone()));
        }
        let options = rune::WindowOptions::default()
            .borderless(true)
            .always_on_top(true)
            .resizable(false)
            .min_size(SMALL)
            .max_size(SMALL)
            // Rounded like the system's own menu bar popovers. Other desktops keep a plain window.
            .transparent(cfg!(target_os = "macos"))
            .macos(|window| window.shadow(true).corner_radius(12.));
        let spec =
            rune::SharedWindowSpec::new("controls", "Funkbild Sync controls", SMALL, ui::compact)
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
            app.set_dock_icon(true);
            app.open()
        }
    }
    fn navigate(&mut self, page: Page) {
        self.account_open = false;
        self.removing = None;
        self.uploading_all = false;
        self.download_target = None;
        self.restore_page = 0;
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

/// The mark as one tint per frame. macOS colors the menu bar icon by its alpha.
fn menu_bar_icon() -> Result<TrayIcon, rune::TrayError> {
    // Draw each frame in the shade of red that its opacity should become.
    let mark = include_str!("../assets/logo.svg")
        .replace("#5e5e5f", "#660000")
        .replace("currentColor", "#a60000")
        .replace("#fa4337", "#ff0000");
    let draw = |size| {
        let (w, h, mut rgba) = rune::image::svg_rgba(mark.as_bytes(), size)
            .map_err(|error| rune::TrayError::Backend(error.to_string()))?;
        for pixel in rgba.as_chunks_mut::<4>().0 {
            let shade = u16::from(pixel[0]) * u16::from(pixel[3]) / 255;
            *pixel = [0, 0, 0, shade as u8];
        }
        Ok(TrayIcon::rgba(w, h, rgba))
    };
    Ok(draw(20)?
        .with_representation(draw(40)?)
        .point_size(20., 20.)
        .template(true))
}

fn tray_icon() -> Result<TrayIcon, rune::TrayError> {
    if cfg!(target_os = "macos") {
        return menu_bar_icon();
    }
    let base = TrayIcon::from_png(include_bytes!("../assets/tray-32.png"))?;
    let hidpi = TrayIcon::from_png(include_bytes!("../assets/tray-64.png"))?;
    Ok(base.with_representation(hidpi))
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
        setup: Some(|s, wake| s.images = Some(rune::ImageCache::new(wake))),
        poll: Some(|s, _, _| {
            s.follow_search()
                || s.connected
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
        scenes: scenes::SCENES,
        ..AppSpec::new("Funkbild Sync", FULL, State::default, ui::view)
    })
    // Navigation and text focus can emit isolated layers before any explicit effect.
    .color_scheme(appearance)
    .prewarm_effects(rune::PrewarmEffects::ISOLATION)
    .window_options(rune::WindowOptions::default().min_size(MIN));
    if cfg!(target_os = "macos") && !headless {
        // The header holds the traffic lights, so there's no second bar above it.
        app = app.titlebar(rune::Titlebar::new(ui::HEADER));
    }
    let mut tray = None;
    if headless {
        app = app.args(std::env::args().skip(1));
    }
    if !headless {
        match tray_icon().and_then(|icon| {
            let handle = app.handle();
            let spec = TraySpec::new(ID, "Funkbild Sync", icon)
                .tooltip("Funkbild Sync")
                .menu_on_primary_click(false)
                .menu(vec![
                    TrayItem::action("quick", "Sync controls"),
                    TrayItem::action("full", "Open Funkbild Sync"),
                    TrayItem::Separator,
                    TrayItem::action("quit", "Quit"),
                ]);
            Tray::new(spec, move |event| {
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
            })
        }) {
            Ok(t) => {
                tray = Some(t);
                app = app
                    .keep_running()
                    .release_gpu_when_closed()
                    // On macOS only the menu bar icon stays while no window is open.
                    .on_close(|s, _| {
                        if let Some(app) = &s.app {
                            app.set_dock_icon(false);
                        }
                    })
                    .on_reopen(|s, _, _| {
                        s.show_full();
                        true
                    });
                if std::env::args().any(|s| s == "--tray") {
                    app = app.windowless();
                    app.handle().set_dock_icon(false);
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
mod ui_tests;

#[cfg(test)]
mod tests {
    #[test]
    fn embedded_tray_icons_decode() {
        assert!(super::tray_icon().is_ok());
        assert!(super::menu_bar_icon().is_ok());
    }
}
