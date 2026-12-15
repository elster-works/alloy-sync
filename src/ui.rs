use super::*;
use rune::{
    Color, Cx, El, Icon, ScrollSpec, TextStyle, col, el, icon, oklch, row, text, text_input,
};
use std::path::Path;

static LOGO: Icon = Icon::svg("alloy", include_str!("../assets/logo.svg"));
macro_rules! glyph{($id:ident,$path:literal)=>{static $id:Icon=Icon{name:stringify!($id),view:24.,body:concat!(r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d=""#,$path,r#""/>"#)};}}
glyph!(
    FOLDER,
    "M2 7V5Q2 3 4 3H9L12 6H20Q22 6 22 8V18Q22 20 20 20H4Q2 20 2 18ZM2 9H22"
);
glyph!(HISTORY, "M3 11A9 9 0 1 1 5 18M3 5V11H9M12 7V12L16 14");
glyph!(
    SERVER,
    "M4 3H20Q22 3 22 5V9Q22 11 20 11H4Q2 11 2 9V5Q2 3 4 3ZM4 14H20Q22 14 22 16V19Q22 21 20 21H4Q2 21 2 19V16Q2 14 4 14ZM6 7H7M6 17.5H7"
);
glyph!(EXPAND, "M3 9V3H9M15 3H21V9M21 15V21H15M9 21H3V15");
glyph!(MINI, "M3 9H9V3M15 3V9H21M21 15H15V21M9 21V15H3");
glyph!(CLOSE, "M5 5L19 19M19 5L5 19");
glyph!(
    LOGOUT,
    "M10 4H5Q3 4 3 6V18Q3 20 5 20H10M9 12H21M16 7L21 12L16 17"
);
glyph!(
    BROWSER,
    "M4 4H20Q22 4 22 6V18Q22 20 20 20H4Q2 20 2 18V6Q2 4 4 4ZM2 9H22M6 6.5H6.1M9 6.5H9.1M10 14L12 16L16 12"
);
glyph!(
    CLIP,
    "M4 4H20Q22 4 22 6V18Q22 20 20 20H4Q2 20 2 18V6Q2 4 4 4ZM10 9L15 12L10 15Z"
);
glyph!(LEFT, "M15 5L8 12L15 19");
glyph!(RIGHT, "M9 5L16 12L9 19");
glyph!(UPLOAD, "M12 16V3M6 9L12 3L18 9M4 15V20H20V15");
glyph!(PLUS, "M5 12H19M12 5V19");
glyph!(ARROW, "M5 19L19 5M6 5H19V18");
glyph!(DOWN, "M6 9L12 15L18 9");
glyph!(
    TRASH,
    "M3 6H21M9 6V3H15V6M5 6L6 21H18L19 6M10 10V17M14 10V17"
);
glyph!(PAUSE, "M8 5V19M16 5V19");
glyph!(PLAY, "M6 4L19 12L6 20Z");
fn gray(l: f32) -> Color {
    oklch(l, 0.008, 285.)
}
fn txt(t: impl Into<String>, size: f32, weight: f32, c: Color) -> El {
    text(t.into()).font(TextStyle::new(size, weight)).color(c)
}
fn flex() -> El {
    el().grow(1.)
}
fn name(p: &Path) -> String {
    p.file_name()
        .unwrap_or(p.as_os_str())
        .to_string_lossy()
        .into_owned()
}
fn clip_title(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    if let Some((title, stamp)) = stem.rsplit_once(" - ")
        && !title.is_empty()
        && stamp.len() == 19
        && stamp.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 | 13 | 16 => b == b'-',
            10 => b == b' ',
            _ => b.is_ascii_digit(),
        })
    {
        return title.to_owned();
    }
    stem.into_owned()
}

fn recent_title(path: &Path, clip: Option<&recent::Clip>) -> String {
    // Shorten the automatic recorder title only. Keep an owner's edits verbatim.
    match clip {
        Some(clip)
            if !clip.title.trim().is_empty() && path.file_stem() != Some(clip.title.as_ref()) =>
        {
            clip.title.clone()
        }
        _ => clip_title(path),
    }
}

fn recent_url(
    origin: &str,
    row: &recent::Remote,
    meta: Option<&recent::Metadata>,
) -> Option<String> {
    if meta.is_some_and(|m| m.unavailable) {
        return None;
    }
    let slug = match meta.and_then(|m| m.clip.as_ref()) {
        Some(clip) => clip.game_ref.as_ref().map(|g| g.slug.as_str()),
        None => row.slug.as_deref(),
    };
    let mut url = reqwest::Url::parse(origin).ok()?;
    url.path_segments_mut().ok()?.clear().extend([
        "games",
        slug.unwrap_or("uncategorised"),
        "clips",
        &row.id,
    ]);
    Some(url.into())
}

fn amount(bytes: u64) -> String {
    match bytes {
        0 => "0 MB".into(),
        1..1_000_000 => format!("{} KB", bytes.div_ceil(1000)),
        1_000_000..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{:.2} GB", bytes as f64 / 1e9),
    }
}

fn status(s: &State) -> &'static str {
    if s.busy {
        "Waiting for browser"
    } else if !s.connected {
        "Not connected"
    } else if let Some(progress) = &s.progress {
        progress.phase.label()
    } else if !s.lib.rules.values().any(|r| r.enabled) {
        "No folders enabled"
    } else if !s.lib.running || !s.lib.has_active_folder() {
        "Sync paused"
    } else if !s.error.is_empty() {
        "Needs attention"
    } else {
        "Watching folders"
    }
}
fn hostname(origin: &str) -> &str {
    origin
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_end_matches('/')
}
fn choose(s: &mut State, _: &mut Tx) {
    if let Some(worker) = s.worker.clone() {
        std::thread::spawn(move || {
            if let Some(p) = rfd::FileDialog::new()
                .set_title("Choose your recording folder")
                .pick_folder()
            {
                worker.send(Command::Root(p))
            }
        });
    }
}
fn connect(s: &mut State, _: &mut Tx) {
    if s.busy {
        return;
    }
    s.busy = true;
    s.login_error = None;
    s.error.clear();
    s.send(Command::Connect(s.url.text.clone()));
}
fn search_games(s: &mut State, _: &mut Tx) {
    if s.connected && s.picker.is_some() && !s.games.searching {
        s.games.search(&s.query.text, true);
    }
}
struct Palette {
    background: Color,
    surface: Color,
    popup: Color,
    input: Color,
    button: Color,
    border: Color,
    strong: Color,
    hover: Color,
    fg: Color,
    secondary: Color,
    muted: Color,
    accent: Color,
    accent_hover: Color,
    on_accent: Color,
    track: Color,
    paused: Color,
    shadow: Color,
    success: Color,
    danger: Color,
    warning: Color,
}
pub fn compact(s: &State, cx: &mut Cx<State>) -> El {
    Palette::new(s.appearance, cx.system_dark()).compact(s)
}
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    Palette::new(s.appearance, cx.system_dark()).full(s)
}
impl Palette {
    fn new(scheme: ColorScheme, system_dark: bool) -> Self {
        let dark = match scheme {
            ColorScheme::System => system_dark,
            ColorScheme::Dark => true,
            ColorScheme::Light => false,
        };
        let pick = |night, day| if dark { night } else { day };
        Self {
            background: pick(gray(0.135), oklch(0.99, 0.002, 285.)),
            surface: pick(gray(0.16), oklch(0.975, 0.003, 285.)),
            popup: pick(gray(0.20), Color::WHITE),
            input: pick(gray(0.20), gray(0.96)),
            button: pick(gray(0.25), gray(0.93)),
            border: pick(gray(0.27), gray(0.90)),
            strong: pick(gray(0.32), gray(0.84)),
            hover: pick(gray(0.29), gray(0.90)),
            fg: pick(gray(0.96), gray(0.20)),
            secondary: pick(gray(0.81), gray(0.4)),
            muted: pick(gray(0.74), gray(0.49)),
            accent: pick(oklch(0.76, 0.13, 293.), oklch(0.5, 0.17, 290.)),
            accent_hover: pick(oklch(0.82, 0.11, 293.), oklch(0.44, 0.16, 290.)),
            on_accent: pick(gray(0.14), Color::WHITE),
            track: pick(gray(0.36), gray(0.7)),
            paused: pick(gray(0.62), gray(0.55)),
            shadow: pick(gray(0.).alpha(0.42), gray(0.).alpha(0.14)),
            success: pick(oklch(0.8, 0.14, 155.), oklch(0.56, 0.15, 155.)),
            danger: pick(oklch(0.76, 0.15, 24.), oklch(0.48, 0.18, 24.)),
            warning: pick(oklch(0.82, 0.11, 50.), oklch(0.48, 0.13, 50.)),
        }
    }
    fn label(&self, t: impl Into<String>) -> El {
        txt(t, 13., 500., self.fg)
    }
    fn hint(&self, t: impl Into<String>) -> El {
        txt(t, 13., 400., self.muted)
    }
    fn line(&self) -> El {
        el().h(1.).w_full().fill(self.border)
    }
    fn action(
        &self,
        key: impl Into<String>,
        title: &str,
        f: impl Fn(&mut State, &mut Tx) + 'static,
    ) -> El {
        row()
            .key(key.into())
            .label(title)
            .role("button")
            .focusable(true)
            .center_y()
            .gap(9.)
            .radius(8.)
            .px(12.)
            .h(36.)
            .hover(self.hover)
            .on_press(f)
    }
    fn button(
        &self,
        key: &str,
        title: &str,
        primary: bool,
        ic: &'static Icon,
        f: impl Fn(&mut State, &mut Tx) + 'static,
    ) -> El {
        let c = if primary { self.on_accent } else { self.fg };
        self.action(key, title, f)
            .center()
            .fill(if primary { self.accent } else { self.button })
            .hover(if primary {
                self.accent_hover
            } else {
                self.strong
            })
            .child(icon(ic, 16.).color(c))
            .child(txt(title, 13., 600., c))
    }
    fn brand(&self) -> El {
        // Match AlloyLogo's 28px web header mark and -0.035em tracking.
        let wordmark = TextStyle::new(20., 800.)
            .variations("'wdth' 125")
            .tracking(-0.7)
            .lh(28.);
        row()
            .center_y()
            .gap(8.)
            .child(icon(&LOGO, 28.).color(self.accent))
            .child(text("sync").font(wordmark).color(self.fg))
    }
    fn control(&self, s: &State) -> El {
        let (title, ic) = if !s.connected {
            ("Connect to Alloy", &SERVER)
        } else if !s.lib.rules.values().any(|r| r.enabled) {
            ("Choose folders", &FOLDER)
        } else if !s.lib.has_active_folder() {
            ("Manage folders", &FOLDER)
        } else if s.lib.running {
            ("Pause sync", &PAUSE)
        } else {
            ("Resume sync", &PLAY)
        };
        self.button("control", title, !s.lib.running, ic, State::toggle)
    }
    fn nav(&self, s: &State, page: Page, id: &str, title: &str, ic: &'static Icon) -> El {
        let selected = s.page == page;
        let c = if selected {
            self.accent
        } else {
            self.secondary
        };
        self.action(id, title, move |s, _| s.navigate(page))
            .fill(if selected {
                self.accent.alpha(0.12)
            } else {
                self.surface
            })
            .child(icon(ic, 17.).color(c))
            .child(txt(title, 13., 500., c))
    }
    fn toolbar(&self, s: &State) -> El {
        let mut bar = row()
            .key("toolbar")
            .center_y()
            .px(24.)
            .h(66.)
            .gap(6.)
            .fill(self.surface)
            .child(self.brand())
            .child(el().w(20.))
            .child(self.nav(s, Page::Folders, "folders", "Folders", &FOLDER))
            .child(self.nav(s, Page::Recent, "recent", "Recent clips", &HISTORY))
            .child(flex());
        if s.connected && s.lib.has_active_folder() {
            bar = bar.child(self.control(s));
        }
        bar.child(self.account_button(s))
    }
    fn account_button(&self, s: &State) -> El {
        let title = if s.busy {
            "Signing in…"
        } else if s.connected {
            hostname(&s.lib.instance)
        } else {
            "Connect to Alloy"
        };
        let mut trigger = self
            .action("connection", title, |s, tx| {
                s.account_open = true;
                if !s.busy && !s.connected {
                    tx.focus("url", false);
                }
            })
            .expanded(s.account_open)
            .has_popup(rune::HasPopup::Dialog)
            .controls("account")
            .max_w(204.)
            .min_w(0.)
            .px(10.)
            .gap(8.)
            .fill(if s.account_open {
                self.button
            } else {
                self.surface
            });
        if s.connected || s.busy {
            trigger = trigger.child(el().size(7., 7.).radius(4.).fill(if s.busy {
                self.accent
            } else {
                self.success
            }));
        } else {
            trigger = trigger.child(icon(&SERVER, 16.).color(self.accent));
        }
        trigger
            .child(
                txt(
                    title,
                    13.,
                    500.,
                    if s.connected { self.fg } else { self.accent },
                )
                .min_w(0.)
                .elide_middle(),
            )
            .child(icon(&DOWN, 14.).color(self.muted))
    }
    fn folders(&self, s: &State) -> El {
        if s.lib.roots.is_empty() {
            return col()
                .key("empty")
                .grow(1.)
                .center()
                .gap(20.)
                .child(icon(&FOLDER, 48.).color(self.accent))
                .child(
                    self.button("choose", "Choose recording folder", true, &PLUS, choose)
                        .h(40.),
                );
        }
        let mut list = col()
            .key("tree")
            .grow(1.)
            .min_h(0.)
            .scroll(ScrollSpec::default());
        let mut i = 0;
        for (index, root) in s.lib.roots.iter().enumerate() {
            let paused = s.lib.paused.contains(root);
            let path = root.clone();
            let remove = root.clone();
            let (title, symbol) = if paused {
                ("Resume folder", &PLAY)
            } else {
                ("Pause folder", &PAUSE)
            };
            let mut group = col()
                .border(1., self.border)
                .radius(12.)
                .fill(self.surface)
                .child(
                    row()
                        .center_y()
                        .min_h(70.)
                        .px(16.)
                        .gap(10.)
                        .child(
                            el().size(38., 38.)
                                .center()
                                .radius(10.)
                                .fill(self.accent.alpha(0.12))
                                .child(icon(&FOLDER, 21.).color(self.accent)),
                        )
                        .child(
                            col()
                                .grow(1.)
                                .min_w(0.)
                                .gap(4.)
                                .child(txt(name(root), 15., 600., self.fg).elide_middle())
                                .child(
                                    self.hint(root.parent().unwrap_or(root).display().to_string())
                                        .elide_middle(),
                                ),
                        )
                        .child(
                            self.action(format!("pause-{index}"), title, move |s, _| {
                                s.send(Command::Pause(path.clone(), !paused))
                            })
                            .child(icon(symbol, 16.).color(if paused {
                                self.accent
                            } else {
                                self.muted
                            }))
                            .child(txt(
                                title,
                                13.,
                                500.,
                                if paused { self.accent } else { self.fg },
                            )),
                        )
                        .child(
                            self.action(
                                format!("remove-{index}"),
                                "Remove folder from Sync",
                                move |s, _| s.removing = Some(remove.clone()),
                            )
                            .px(9.)
                            .child(icon(&TRASH, 17.).color(self.muted)),
                        ),
                );
            for (p, n) in s
                .folders
                .range(root.clone()..)
                .take_while(|(p, _)| p.starts_with(root))
            {
                let depth = p.strip_prefix(root).unwrap().components().count();
                let rule = s.lib.rules.get(p).cloned().unwrap_or_default();
                let on = rule.enabled;
                let path = p.clone();
                let game = rule
                    .game
                    .map(|g| g.name)
                    .unwrap_or_else(|| "Link game".into());
                let pick = self
                    .action(format!("game-{i}"), &game, move |s, _| {
                        s.picker = Some(path.clone());
                        s.games.reset();
                        s.query = TextEdit::new(name(&path));
                    })
                    .w(170.)
                    .px(8.)
                    .child(
                        txt(
                            game,
                            13.,
                            500.,
                            if on && !paused {
                                self.accent
                            } else {
                                self.muted
                            },
                        )
                        .grow(1.)
                        .min_w(0.)
                        .single_line(),
                    )
                    .child(icon(&DOWN, 14.).color(self.muted));
                let path = p.clone();
                let toggle = el()
                    .key(format!("toggle-{i}"))
                    .role("switch")
                    .label(format!("Sync {}", name(p)))
                    .checked(on)
                    .focusable(true)
                    .size(36., 21.)
                    .radius(11.)
                    .fill(if on && paused {
                        self.paused
                    } else if on {
                        self.accent
                    } else {
                        self.track
                    })
                    .hover_brightness(1.15)
                    .on_press(move |s: &mut State| s.send(Command::Toggle(path.clone())))
                    .child(
                        el().size(15., 15.)
                            .radius(8.)
                            .fill(if on { self.on_accent } else { Color::WHITE })
                            .absolute(if on { 18. } else { 3. }, 3.),
                    );
                let count = format!("{n} {}", if *n == 1 { "clip" } else { "clips" });
                let path = p.clone();
                let mut folder = self
                    .action(
                        format!("browse-{i}"),
                        &format!("Browse {}", name(p)),
                        move |s, _| {
                            s.browse(Some(path.clone()), 0);
                        },
                    )
                    .grow(1.)
                    .min_w(0.)
                    .center_y()
                    .gap(10.)
                    .pl(12. + (depth.saturating_sub(1).min(5) * 16) as f32)
                    .child(icon(if depth == 0 { &CLIP } else { &FOLDER }, 17.).color(
                        if on && !paused {
                            self.accent
                        } else {
                            self.muted
                        },
                    ));
                if depth == 0 {
                    folder = folder.child(
                        self.label(format!("{count} in this folder"))
                            .min_w(0.)
                            .single_line(),
                    );
                } else {
                    folder = folder
                        .child(
                            self.label(name(p))
                                .min_w(0.)
                                .shrink_by(1.)
                                .truncate_middle(),
                        )
                        .child(self.hint(count));
                }
                folder = folder.child(icon(&RIGHT, 14.).color(self.muted));
                let entry = row()
                    .min_h(50.)
                    .pl(6.)
                    .pr(18.)
                    .gap(18.)
                    .center_y()
                    .child(folder);
                group = group
                    .child(self.line())
                    .child(entry.child(pick).child(toggle));
                i += 1;
            }
            list = list.child(group).child(el().min_h(16.));
        }
        col()
            .key("library")
            .grow(1.)
            .min_h(0.)
            .gap(16.)
            .child(
                row()
                    .center_y()
                    .child(txt("Recording folders", 20., 600., self.fg))
                    .child(flex())
                    .child(self.button("choose", "Add folder", false, &PLUS, choose)),
            )
            .child(list)
    }
    fn recordings(&self, s: &State, folder: &Path) -> El {
        let count = s.folder_files().len();
        let path = folder.to_owned();
        let mut header = row()
            .gap(10.)
            .center_y()
            .child(
                self.action("back-folders", "Back to folders", |s, _| s.browse(None, 0))
                    .child(icon(&LEFT, 18.).color(self.fg)),
            )
            .child(
                txt(name(folder), 20., 600., self.fg)
                    .min_w(0.)
                    .shrink_by(1.)
                    .truncate_middle(),
            )
            .child(self.hint(format!(
                "{count} {}",
                if count == 1 { "clip" } else { "clips" }
            )))
            .child(flex());
        if count > files::PAGE_SIZE {
            let page = s.file_page;
            let pages = count.div_ceil(files::PAGE_SIZE);
            for (key, title, symbol, target) in [
                ("prev", "Previous page", &LEFT, page.checked_sub(1)),
                (
                    "next",
                    "Next page",
                    &RIGHT,
                    (page + 1 < pages).then_some(page + 1),
                ),
            ] {
                header = header.child(if let Some(page) = target {
                    self.action(key, title, move |s, _| s.browse(s.folder.clone(), page))
                        .child(icon(symbol, 16.).color(self.fg))
                } else {
                    el().w(40.)
                        .center()
                        .child(icon(symbol, 16.).color(self.track))
                });
                if key == "prev" {
                    header = header.child(self.hint(format!("{} / {pages}", page + 1)));
                }
            }
        }
        header = header.child(self.button(
            "open-folder",
            "Open folder",
            false,
            &FOLDER,
            move |s, tx| {
                if tx.open_path(&path).is_err() {
                    s.error = "Unable to open folder".into();
                }
            },
        ));
        let mut list = col()
            .key(format!("files-{}", s.file_page))
            .grow(1.)
            .min_h(0.)
            .scroll(ScrollSpec::default());
        if count == 0 {
            list = list
                .center()
                .gap(12.)
                .child(icon(&CLIP, 32.).color(self.muted))
                .child(self.hint("No recordings in this folder"));
        }
        for (i, file) in s.visible_files().iter().enumerate() {
            if i > 0 {
                list = list.child(self.line());
            }
            let filename = name(&file.path);
            let path = file.path.clone();
            let remote = file.remote.as_ref();
            let meta = remote.and_then(|r| s.metadata.get(&r.id));
            let clip = meta.and_then(|m| m.clip.as_ref());
            let mut detail = amount(file.stamp.size);
            if let Some(clip) = clip
                && !clip.title.trim().is_empty()
                && file.path.file_stem() != Some(clip.title.as_ref())
            {
                detail.push_str(" · ");
                detail.push_str(&clip.title);
            }
            let local = self
                .action(
                    format!("file-{i}"),
                    &format!("Play {filename}"),
                    move |s, tx| {
                        if tx.open_path(&path).is_err() {
                            s.error = "Unable to open recording".into();
                        }
                    },
                )
                .grow(1.)
                .min_w(0.)
                .shrink_by(1.)
                .min_h(76.)
                .gap(12.)
                .child(self.thumbnail(s, &file.path, Some(file.stamp), false))
                .child(
                    col()
                        .grow(1.)
                        .shrink_by(1.)
                        .min_w(0.)
                        .gap(5.)
                        .child(self.label(filename).truncate_middle())
                        .child(txt(detail, 12., 400., self.muted).truncate()),
                );
            let mut entry = row().min_h(80.).gap(16.).pr(12.).center_y().child(local);
            if let Some(job) = &s.progress
                && job.path == file.path
            {
                entry = entry.child(txt(job.phase.label(), 13., 500., self.accent));
            } else if let Some(remote) = remote {
                if meta.is_some_and(|m| m.unavailable) {
                    if s.reuploads.contains(&remote.id) {
                        entry = entry.child(self.hint("Queued"));
                    } else {
                        entry = entry.child(self.hint("Deleted"));
                        if s.connected {
                            entry = entry.child(self.reupload(i, &file.path, &remote.id));
                        }
                    }
                } else if let Some(url) = recent_url(&s.lib.instance, remote, meta) {
                    let color = match clip {
                        Some(c) if c.status == recent::Status::Failed => self.danger,
                        Some(c) if c.processing() => self.accent,
                        _ => self.muted,
                    };
                    entry = entry
                        .child(txt(
                            clip.map_or("Synced", recent::Clip::label),
                            13.,
                            400.,
                            color,
                        ))
                        .child(
                            self.action(format!("remote-{i}"), "Open on Alloy", move |s, tx| {
                                if tx.open_url(&url).is_err() {
                                    s.error = "Unable to open Alloy".into();
                                }
                            })
                            .w(134.)
                            .center()
                            .child(txt("Open on Alloy", 13., 500., self.accent))
                            .child(icon(&ARROW, 15.).color(self.accent)),
                        );
                }
            } else {
                entry = entry.child(self.hint("Local only"));
            }
            list = list.child(entry);
        }
        col()
            .key("recordings")
            .grow(1.)
            .min_h(0.)
            .gap(12.)
            .child(header)
            .child(list)
    }

    fn reupload(&self, i: usize, path: &Path, id: &str) -> El {
        let path = path.to_owned();
        let id = id.to_owned();
        self.button(
            &format!("reupload-{i}"),
            "Re-upload",
            false,
            &UPLOAD,
            move |s, _| {
                if s.connected
                    && s.metadata.get(&id).is_some_and(|m| m.unavailable)
                    && !s.reuploads.contains(&id)
                {
                    if let Some(worker) = &s.worker {
                        worker.reupload(path.clone(), id.clone());
                    }
                    s.reuploads.insert(id.clone());
                }
            },
        )
        .w(134.)
    }

    fn remove_panel(&self, path: &Path, index: usize) -> El {
        let root = path.to_owned();
        let red = self.danger;
        col()
            .key("remove-panel")
            .role("dialog")
            .label("Remove folder from Sync")
            .anchored_fit(
                format!("remove-{index}"),
                rune::Side::Bottom,
                rune::Align::End,
                6.,
            )
            .modal(true, |s: &mut State| s.removing = None)
            .radius(12.)
            .border(1., self.strong)
            .fill(self.popup)
            .shadow(8., 24., self.shadow)
            .w(322.)
            .padding(16.)
            .gap(10.)
            .child(
                txt(
                    format!("Remove {} from Sync?", name(path)),
                    15.,
                    600.,
                    self.fg,
                )
                .elide_middle(),
            )
            .child(self.hint("Local files and uploaded clips will stay in place."))
            .child(
                row()
                    .gap(6.)
                    .child(flex())
                    .child(
                        self.action("keep", "Cancel", |s, _| s.removing = None)
                            .child(self.label("Cancel")),
                    )
                    .child(
                        self.action("confirm-remove", "Remove", move |s, _| {
                            s.removing = None;
                            s.send(Command::Remove(root.clone()));
                        })
                        .fill(red.alpha(0.14))
                        .child(txt("Remove", 13., 600., red)),
                    ),
            )
    }
    fn recent(&self, s: &State, compact: bool) -> El {
        let mut list = col()
            .key("history")
            .grow(1.)
            .min_h(0.)
            .scroll(ScrollSpec::default());
        let mut rows = s.recent_rows(compact).peekable();
        if rows.peek().is_none() && s.progress.is_none() {
            return list
                .center()
                .gap(12.)
                .child(icon(&CLIP, 32.).color(self.muted))
                .child(self.hint(if s.recent.is_empty() {
                    "No clips synced yet"
                } else {
                    "No recent clips"
                }));
        }
        while let Some((i, item)) = rows.next() {
            let age = item.synced.elapsed().unwrap_or_default().as_secs() / 60;
            let time = match age {
                0 => "Just now".into(),
                1..60 => format!("{age}m ago"),
                60..1440 => format!("{}h ago", age / 60),
                _ => format!("{}d ago", age / 1440),
            };
            let time = if compact {
                time.trim_end_matches(" ago")
            } else {
                &time
            };
            let meta = s.metadata.get(&item.remote.id);
            let clip = meta.and_then(|m| m.clip.as_ref());
            let title = recent_title(&item.path, clip);
            let game = match clip {
                Some(c) => c.game_name().unwrap_or_default().to_owned(),
                None => item.path.parent().map(name).unwrap_or_default(),
            };
            let (status, color) = match clip {
                _ if meta.is_some_and(|m| m.unavailable) => ("Deleted", self.muted),
                Some(c) if c.status == recent::Status::Failed => (c.label(), self.danger),
                Some(c) if c.processing() => (c.label(), self.accent),
                Some(c) => (c.label(), self.muted),
                None => ("Synced", self.muted),
            };
            let mut detail = row().min_w(0.).center_y();
            let subtitle = match clip {
                Some(c)
                    if c.status == recent::Status::Failed
                        && !meta.is_some_and(|m| m.unavailable) =>
                {
                    if compact {
                        ""
                    } else {
                        c.failure_reason.as_deref().unwrap_or(&game)
                    }
                }
                _ => &game,
            };
            let marks = ['™', '®', '©'];
            if !subtitle.is_empty()
                && !subtitle
                    .trim_end_matches(marks)
                    .eq_ignore_ascii_case(title.trim_end_matches(marks))
            {
                detail = detail
                    .child(txt(subtitle, 12., 400., self.muted).min_w(0.).truncate())
                    .child(txt(" · ", 12., 400., self.muted));
            }
            detail = detail.child(txt(status, 12., 400., color)).child(txt(
                format!(" · {time}"),
                12.,
                400.,
                self.muted,
            ));
            let url = recent_url(&s.lib.instance, &item.remote, meta);
            let can_open = url.is_some();
            let mut entry = if let Some(url) = url {
                self.action(format!("clip-{i}"), &title, move |_, tx| {
                    let _ = tx.open_url(&url);
                })
            } else {
                row().center_y().px(12.)
            };
            entry = entry
                .min_h(if compact { 56. } else { 76. })
                .gap(12.)
                .child(self.thumbnail(s, &item.path, Some(item.stamp), compact))
                .child(
                    col()
                        .grow(1.)
                        .shrink_by(1.)
                        .min_w(0.)
                        .gap(4.)
                        .child(self.label(title).truncate())
                        .child(detail),
                );
            if can_open {
                entry = entry.child(icon(&ARROW, 15.).color(self.muted));
            } else if !compact
                && s.connected
                && meta.is_some_and(|m| m.unavailable)
                && s.has_local_file(item)
            {
                entry = entry.child(if s.reuploads.contains(&item.remote.id) {
                    self.hint(
                        if s.progress.as_ref().is_some_and(|job| job.path == item.path) {
                            "Re-uploading"
                        } else {
                            "Queued"
                        },
                    )
                } else {
                    self.reupload(i, &item.path, &item.remote.id)
                });
            }
            list = list.child(entry);
            if rows.peek().is_some() {
                list = list.child(self.line());
            }
        }
        list
    }
    fn field(&self, s: &State, search: bool) -> El {
        let input = text_input(
            if search { &s.query } else { &s.url },
            TextStyle::new(14., 400.),
        )
        .key(if search { "query" } else { "url" })
        .label(if search { "Game name" } else { "Alloy address" })
        .placeholder(
            if search {
                "Game name"
            } else {
                "https://alloy.example.com"
            },
            self.muted,
        )
        .color(self.fg)
        .on_edit(move |s: &mut State| if search { &mut s.query } else { &mut s.url })
        .on_submit(move |s: &mut State, tx| {
            if search {
                search_games(s, tx)
            } else {
                connect(s, tx)
            }
        });
        row()
            .center_y()
            .grow(1.)
            .min_w(0.)
            .h(41.)
            .px(12.)
            .radius(8.)
            .border(1., self.strong)
            .fill(self.input)
            .child(input.grow(1.).min_w(0.))
    }
    fn appearance(&self, s: &State) -> El {
        let mut choices = row()
            .role("radiogroup")
            .label("Appearance")
            .gap(3.)
            .padding(3.)
            .radius(9.)
            .fill(self.background);
        for (scheme, title, key) in [
            (ColorScheme::System, "System", "theme-system"),
            (ColorScheme::Light, "Light", "theme-light"),
            (ColorScheme::Dark, "Dark", "theme-dark"),
        ] {
            let active = s.appearance == scheme;
            choices = choices.child(
                self.action(key, title, move |s, tx| s.set_appearance(scheme, tx))
                    .role("radio")
                    .checked(active)
                    .grow(1.)
                    .center()
                    .h(30.)
                    .px(8.)
                    .fill(if active {
                        self.accent.alpha(0.12)
                    } else {
                        self.background
                    })
                    .child(txt(
                        title,
                        12.,
                        500.,
                        if active { self.accent } else { self.secondary },
                    )),
            );
        }
        choices
    }
    fn account_panel(&self, s: &State) -> El {
        let panel = col()
            .key("account")
            .role("dialog")
            .label("Alloy account")
            .anchored_fit("connection", rune::Side::Bottom, rune::Align::End, 8.)
            .modal(true, |s: &mut State| s.account_open = false)
            .radius(12.)
            .border(1., self.strong)
            .fill(self.popup)
            .shadow(8., 24., self.shadow);
        if s.busy {
            return panel.w(336.).padding(14.).child(
                row()
                    .center_y()
                    .gap(10.)
                    .child(icon(&BROWSER, 23.).color(self.accent))
                    .child(
                        col()
                            .gap(4.)
                            .grow(1.)
                            .min_w(0.)
                            .child(self.label("Approve in your browser"))
                            .child(self.hint(hostname(&s.url.text)).elide_middle()),
                    )
                    .child(
                        self.action("cancel", "Cancel sign-in", |s, _| s.send(Command::Cancel))
                            .px(8.)
                            .child(self.hint("Cancel")),
                    ),
            );
        }
        if s.connected {
            let url = s.lib.instance.clone();
            return panel
                .w(242.)
                .padding(5.)
                .gap(2.)
                .child(
                    self.action("open-alloy", "Open Alloy", move |s, tx| {
                        s.account_open = false;
                        if tx.open_url(&url).is_err() {
                            s.error = "Could not open Alloy in your browser".into();
                        }
                    })
                    .child(icon(&ARROW, 16.).color(self.muted))
                    .child(self.label("Open Alloy")),
                )
                .child(
                    self.action("disconnect", "Sign out", |s, _| {
                        s.account_open = false;
                        s.send(Command::Disconnect);
                    })
                    .child(icon(&LOGOUT, 16.).color(self.muted))
                    .child(self.label("Sign out")),
                )
                .child(self.line())
                .child(self.appearance(s));
        }
        let mut form = panel
            .w(336.)
            .padding(16.)
            .gap(12.)
            .child(self.label("Server address"))
            .child(row().child(self.field(s, false)));
        if let Some(message) = &s.login_error {
            form = form.child(txt(message, 13., 400., self.warning).wrap());
        }
        form.child(self.button("login", "Sign in with browser", true, &ARROW, connect))
            .child(self.line())
            .child(self.appearance(s))
    }
    fn picker(&self, s: &State, p: &Path) -> El {
        let mut c = col()
            .key("picker")
            .grow(1.)
            .min_h(0.)
            .gap(14.)
            .child(txt(format!("Game for {}", name(p)), 18., 600., self.fg).single_line());
        if s.games.resolving {
            return c.child(self.hint("Linking game…"));
        }
        if s.connected {
            c = c.child(
                row().center_y().gap(12.).child(self.field(s, true)).child(
                    self.button("search", "Search", true, &ARROW, search_games)
                        .h(41.),
                ),
            );
        }
        let mut results = col()
            .key("results")
            .grow(1.)
            .min_h(0.)
            .scroll(ScrollSpec::default());
        if !s.connected {
            results = results.child(self.button(
                "signin",
                "Connect to search games",
                false,
                &SERVER,
                |s, tx| {
                    s.account_open = true;
                    tx.focus("url", false);
                },
            ))
        }
        if s.games.searching {
            results = results.child(self.hint("Searching…"));
        } else if let Some(message) = s.games.results.warning {
            results = results.child(txt(message, 13., 400., self.warning));
        } else if s.connected && !s.query.text.trim().is_empty() && s.games.results.hits.is_empty()
        {
            results = results.child(self.hint("No matching games"));
        }
        for (i, hit) in s
            .games
            .results
            .hits
            .iter()
            .take(s.games.visible)
            .enumerate()
        {
            use games::GameId;
            let game = hit.clone();
            let path = p.to_owned();
            let mut item = self
                .action(format!("result-{i}"), &hit.name, move |s, _| {
                    match &game.id {
                        GameId::Local(id) => {
                            s.send(Command::Link(
                                path.clone(),
                                Some(Game {
                                    id: id.clone(),
                                    name: game.name.clone(),
                                }),
                            ));
                            s.picker = None;
                        }
                        GameId::SteamGridDb(id) => s.games.resolve(*id),
                    }
                })
                .child(self.label(&hit.name).min_w(0.).single_line());
            if let Some(year) = hit.release_date.as_deref().and_then(|d| d.get(..4)) {
                item = item.child(self.hint(year));
            }
            if matches!(hit.id, GameId::SteamGridDb(_)) {
                item = item.child(flex()).child(self.hint("SteamGridDB"));
            }
            results = results.child(item);
        }
        if s.games.results.hits.len() > s.games.visible {
            results = results.child(
                self.action("more-games", "Show more", |s, _| s.games.visible += 6)
                    .child(self.hint("Show more")),
            );
        }
        let mut actions =
            row()
                .gap(12.)
                .child(self.button("back", "Cancel", false, &CLOSE, |s, _| s.picker = None));
        if s.lib.rules.get(p).is_some_and(|r| r.game.is_some()) {
            let path = p.to_owned();
            actions =
                actions.child(
                    self.button("unlink", "Remove link", false, &MINI, move |s, _| {
                        s.send(Command::Link(path.clone(), None));
                        s.picker = None;
                    }),
                );
        }
        c.child(results).child(actions)
    }
    fn thumbnail(&self, s: &State, path: &Path, expected: Option<Stamp>, compact: bool) -> El {
        let w = if compact { 72. } else { 104. };
        let frame = el()
            .size(w, w * 9. / 16.)
            .radius(6.)
            .fill(self.accent.alpha(0.1))
            .center();
        if let Some((stamp, image)) = s.frames.get(path)
            && expected.is_none_or(|s| s == *stamp)
        {
            frame.pixels_fit(image.pixels(), rune::SurfaceFit::Fill)
        } else {
            frame.child(icon(&CLIP, 20.).color(self.accent))
        }
    }

    fn upload(&self, s: &State, p: &transfer::Progress, compact: bool) -> El {
        use transfer::Phase;
        let fraction = (p.done as f64 / p.total.max(1) as f64).clamp(0., 1.) as f32;
        let detail = match p.phase {
            Phase::Preparing => amount(p.total),
            Phase::Finalizing => "Waiting for Alloy".to_owned(),
            _ => format!("{} / {}", amount(p.done), amount(p.total)),
        };
        let mut title = row().center_y().gap(8.).child(
            self.label(clip_title(&p.path))
                .grow(1.)
                .min_w(0.)
                .truncate(),
        );
        if matches!(p.phase, Phase::Checking | Phase::Uploading) {
            title = title.child(txt(
                format!(
                    "{}%",
                    (fraction * 100.)
                        .round()
                        .min(if p.done < p.total { 99. } else { 100. }) as u32
                ),
                13.,
                600.,
                self.accent,
            ));
        }
        let mut info = row().center_y().gap(6.);
        if !compact {
            info = info
                .child(self.label(p.phase.label()))
                .child(self.hint("·"));
        }
        info = info
            .child(txt(detail, 12., 400., self.muted).min_w(0.).truncate())
            .child(flex());
        if p.rate > 0. && p.done < p.total {
            let secs = ((p.total - p.done) as f64 / p.rate).ceil() as u64;
            let eta = if secs < 60 {
                format!("{secs}s")
            } else {
                format!("{}m {}s", secs / 60, secs % 60)
            };
            let speed = format!("{:.1} MB/s", p.rate / 1e6);
            info = info.child(txt(
                if compact {
                    speed
                } else {
                    format!("{speed} · ~{eta} left")
                },
                12.,
                400.,
                self.muted,
            ));
        }
        let mut details = col().min_w(0.).grow(1.).shrink_by(1.).gap(6.).child(title);
        if p.phase != Phase::Preparing {
            details = details.child(
                el().w_full()
                    .h(5.)
                    .radius(3.)
                    .fill(self.border)
                    .child(el().w_frac(fraction).h(5.).radius(3.).fill(self.accent)),
            );
        }
        row()
            .key("upload")
            .px(12.)
            .center_y()
            .gap(12.)
            .child(self.thumbnail(s, &p.path, None, compact))
            .child(details.child(info))
    }

    fn with_activity(&self, mut content: El, s: &State, compact: bool) -> El {
        if let Some(progress) = &s.progress {
            if !compact {
                content = content.child(self.line());
            }
            content = content.child(self.upload(s, progress, compact));
        }
        if !s.error.is_empty() {
            content = content.child(
                txt(&s.error, 13., 500., self.warning)
                    .key("error")
                    .wrap()
                    .max_lines(2),
            );
        }
        content
    }

    fn compact(&self, s: &State) -> El {
        let panel = col()
            .w_full()
            .h_full()
            .fill(self.surface)
            .px(18.)
            .py(14.)
            .gap(12.)
            .child(
                row().center_y().child(self.brand()).child(flex()).child(
                    self.action("dismiss", "Close compact view", |_, tx| tx.close_window())
                        .child(icon(&CLOSE, 16.).color(self.muted)),
                ),
            );

        let panel = if s.connected && s.lib.has_active_folder() {
            panel.child(
                row()
                    .gap(8.)
                    .center_y()
                    .child(el().size(7., 7.).radius(4.).fill(
                        if s.lib.running && s.lib.has_active_folder() {
                            self.success
                        } else {
                            self.muted
                        },
                    ))
                    .child(self.label(status(s)))
                    .child(flex())
                    .child(self.control(s)),
            )
        } else {
            panel.child(self.control(s))
        };
        let mut panel = self.with_activity(panel, s, true);
        if s.recent_rows(true).next().is_some() {
            panel = panel.child(self.line()).child(self.label("Recent clips"));
        }
        panel.child(self.recent(s, true)).child(self.button(
            "full",
            "Open full view",
            false,
            &EXPAND,
            |s, _| s.show_full(),
        ))
    }

    fn full(&self, s: &State) -> El {
        if s.compact {
            return self.compact(s);
        }
        let body = if let Some(p) = &s.picker {
            self.picker(s, p)
        } else if let Some(folder) = &s.folder {
            self.recordings(s, folder)
        } else {
            match s.page {
                Page::Folders => self.folders(s),
                Page::Recent => self.recent(s, false),
            }
        };
        let content = col()
            .key("content")
            .grow(1.)
            .min_h(0.)
            .w_full()
            .max_w(1000.)
            .px(28.)
            .py(22.)
            .gap(14.)
            .child(body);
        let root = col()
            .w_full()
            .h_full()
            .fill(self.background)
            .child(self.toolbar(s))
            .child(self.line())
            .child(
                col()
                    .grow(1.)
                    .min_h(0.)
                    .center()
                    .child(self.with_activity(content, s, false)),
            );
        if s.account_open {
            root.child(self.account_panel(s))
        } else if let Some(p) = &s.removing
            && let Some(index) = s.lib.roots.iter().position(|r| r == p)
        {
            root.child(self.remove_panel(p, index))
        } else {
            root
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refreshed_title_and_link_follow_alloy_edits() {
        let path = Path::new("/gaming/Arena - 2026-12-15 15-10-44.mp4");
        let row = recent::Remote {
            id: "clip".into(),
            slug: Some("old".into()),
        };
        let origin = "https://alloy.example";
        let mut meta = recent::Metadata {
            clip: Some(
                serde_json::from_value(serde_json::json!({
                    "title":"Arena - 2026-12-15 15-10-44","status":"ready","privacy":"private",
                    "gameRef":{"name":"New game","slug":"new-game"}
                }))
                .unwrap(),
            ),
            unavailable: false,
        };
        assert_eq!(recent_title(path, meta.clip.as_ref()), "Arena");
        assert_eq!(
            recent_url(origin, &row, None).unwrap(),
            "https://alloy.example/games/old/clips/clip"
        );
        assert_eq!(
            recent_url(origin, &row, Some(&meta)).unwrap(),
            "https://alloy.example/games/new-game/clips/clip"
        );
        let clip = meta.clip.as_mut().unwrap();
        clip.title = "Last round".into();
        clip.game_ref = None;
        assert_eq!(recent_title(path, meta.clip.as_ref()), "Last round");
        assert_eq!(
            recent_url(origin, &row, Some(&meta)).unwrap(),
            "https://alloy.example/games/uncategorised/clips/clip"
        );
        meta.unavailable = true;
        assert!(recent_url(origin, &row, Some(&meta)).is_none());
    }

    #[test]
    fn short_titles_only_drop_recorder_timestamps() {
        assert_eq!(
            clip_title(Path::new("CONTROL Resonant - 2026-12-15 15-10-44.mp4")),
            "CONTROL Resonant"
        );
        assert_eq!(
            clip_title(Path::new("Game - boss fight.v2.mp4")),
            "Game - boss fight.v2"
        );
    }
}
