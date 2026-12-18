use super::Palette;
use super::clips::{amount, clip_time, clip_url};
use super::icons::{ARROW, BROWSER, CLIP, DOWNLOAD, FOLDER, RIGHT, SYNC, UPLOAD};
use super::primitives::{ButtonStyle, PAGE_GAP, SLOT, flex, scroll_list, txt};
use crate::{Command, Page, State, api, files, recent};
use rune::{El, Tx, col, el, icon, row};
use std::path::{Path, PathBuf};

fn choose(s: &mut State, _: &mut Tx) {
    let Some(app) = s.app.clone() else { return };
    let account = s.lib.account.clone();
    let instance = s.lib.instance.clone();
    std::thread::spawn(move || {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Choose a folder for Alloy originals")
            .pick_folder()
        {
            app.update(move |s, _| {
                if s.page == Page::TwoWay
                    && s.connected
                    && s.lib.account == account
                    && s.lib.instance == instance
                    && s.sign_in.is_none()
                {
                    s.download_target = Some(path);
                    s.error.clear();
                }
            });
        }
    });
}

fn configure(s: &mut State, folder: Option<PathBuf>) {
    if !s.connected || s.sign_in.is_some() {
        return;
    }
    s.error.clear();
    if s.lib.downloads.is_some() != folder.is_some() {
        s.sign_in = Some(api::SignIn::Checking);
    }
    s.send(Command::Downloads(folder));
}

impl Palette {
    pub(super) fn setup_downloads(&self) -> El {
        self.action("two-way", "Set up two-way sync", |s, _| {
            s.navigate(Page::TwoWay)
        })
        .child(icon(&SYNC, 17.).color(self.accent))
        .child(txt("Two-way sync", 13., 500., self.accent))
    }

    pub(super) fn download_folder(&self, s: &State, dir: &Path) -> El {
        let mut title = row()
            .gap(9.)
            .center_y()
            .child(txt("From Alloy", 15., 600., self.fg));
        let (entry, ink) = if s.connected {
            let count = s.files.get(dir).map_or(0, Vec::len);
            let mut detail = format!("{count} {}", if count == 1 { "clip" } else { "clips" });
            if s.pending_downloads > 0 {
                detail.push_str(&format!(" · {} to download", s.pending_downloads));
            }
            title = title
                .child(self.hint(detail).min_w(0.).truncate())
                .child(icon(&RIGHT, 14.).color(self.muted));
            let path = dir.to_owned();
            (
                self.action(
                    "browse-downloads",
                    "Browse downloaded clips",
                    move |s, _| {
                        s.browse(Some(path.clone()), 0);
                    },
                ),
                self.accent,
            )
        } else {
            // A saved destination remains visible while reconnecting. Never
            // present a stale count or offer Restore without the read grant.
            title = title.child(self.badge(if s.sign_in.is_some() || s.lib.signed_in {
                "Connecting…"
            } else {
                "Sign in to resume"
            }));
            (row().center_y(), self.muted)
        };
        let mut line = row().min_h(70.).pl(10.).pr(12.).center_y().gap(6.).child(
            entry
                .grow(1.)
                .min_w(0.)
                .shrink_by(1.)
                .h(58.)
                .gap(10.)
                .px(6.)
                .child(
                    el().size(38., 38.)
                        .center()
                        .radius(10.)
                        .fill(ink.alpha(0.12))
                        .child(icon(&DOWNLOAD, 21.).color(ink)),
                )
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .gap(4.)
                        .child(title)
                        .child(self.hint(dir.display().to_string()).elide_middle()),
                ),
        );
        if s.connected && !s.on_alloy.is_empty() {
            let count = s.on_alloy.len();
            line = line.child(
                self.action("on-alloy", "Restore missing recordings", |s, _| {
                    s.navigate(Page::OnAlloy)
                })
                .child(txt(
                    format!("On Alloy only ({count})"),
                    13.,
                    500.,
                    self.accent,
                )),
            );
        }
        if s.connected {
            line = line.child(
                self.action("manage-downloads", "Manage two-way sync", |s, _| {
                    s.navigate(Page::TwoWay)
                })
                .child(icon(&SYNC, 16.).color(self.muted))
                .child(self.label("Manage")),
            );
        }
        line.border(1., self.border).radius(12.).fill(self.surface)
    }

    fn back_heading(&self, title: &str) -> El {
        self.back_heading_to("back-folders", title, |s, _| s.navigate(Page::Folders))
    }

    pub(super) fn two_way(&self, s: &State) -> El {
        let enabled = s.lib.downloads.is_some();
        let target = s.download_target.as_ref().or(s.lib.downloads.as_ref());
        let mut heading = self.back_heading("Two-way sync");
        if enabled {
            heading = heading.child(self.badge("Enabled"));
        }
        let mut screen = col()
            .key("two-way-setup")
            .grow(1.)
            .min_h(0.)
            .gap(PAGE_GAP)
            .child(heading);
        let mut body = scroll_list("setup-body").gap(20.);
        for (symbol, heading, detail) in [
            (
                &UPLOAD,
                "To Alloy",
                "MP4s in enabled recording folders upload as private drafts.",
            ),
            (
                &DOWNLOAD,
                "From Alloy",
                "Download all your unsynced MP4 originals, including private clips and footage outside trims.",
            ),
        ] {
            body = body.child(
                row()
                    .gap(16.)
                    .px(12.)
                    .center_y()
                    .child(icon(symbol, 22.).color(self.accent))
                    .child(
                        col()
                            .min_w(0.)
                            .grow(1.)
                            .gap(4.)
                            .child(txt(heading, 14., 600., self.fg))
                            .child(self.hint(detail).wrap()),
                    ),
            );
        }
        let mut destination = row()
            .min_h(70.)
            .border(1., self.border)
            .radius(12.)
            .fill(self.surface)
            .center_y()
            .px(14.)
            .gap(12.)
            .child(icon(&FOLDER, 19.).color(self.muted))
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .gap(4.)
                    .child(self.label("Download folder"))
                    .child(
                        self.hint(target.map(|p| p.display().to_string()).unwrap_or_else(|| {
                            "Choose a folder outside your recording folders.".into()
                        }))
                        .elide_middle(),
                    ),
            );
        if s.connected && s.sign_in.is_none() {
            destination = destination.child(self.button(
                "choose-downloads",
                if target.is_some() {
                    "Change folder"
                } else {
                    "Choose folder"
                },
                if enabled || target.is_some() {
                    ButtonStyle::Secondary
                } else {
                    ButtonStyle::Primary
                },
                &FOLDER,
                choose,
            ));
        }
        body = body.child(destination).child(self.hint(
            "Removing a clip on one side keeps the other copy. Use Restore or Re-upload to bring it back.").wrap());
        screen = screen.child(body);
        if !s.error.is_empty() {
            // Keep the reason for the failure just above the retry action.
            screen = screen.child(self.notice("error", &s.error));
        }
        if let Some(phase) = s.sign_in {
            screen = screen.child(self.approval(phase));
        } else if !s.connected {
            screen = screen.child(self.button(
                "connect-sync",
                "Connect to Alloy",
                ButtonStyle::Primary,
                &BROWSER,
                |s, _| s.account_open = true,
            ));
        } else {
            let mut actions = row().center_y().gap(12.);
            if enabled && s.download_target.is_none() {
                actions = actions
                    .child(
                        self.hint("Approve draft-only access in your browser to stop downloads.")
                            .min_w(0.)
                            .wrap(),
                    )
                    .child(flex())
                    .child(self.button(
                        "disable-downloads",
                        "Switch to upload only",
                        ButtonStyle::Secondary,
                        &UPLOAD,
                        |s, _| configure(s, None),
                    ));
            } else if let Some(folder) = s.download_target.clone() {
                let (title, hint) = if enabled {
                    (
                        "Save folder",
                        "Existing downloads will stay in their current folder.",
                    )
                } else {
                    (
                        "Enable two-way sync",
                        "Approve read access and private draft uploads in your browser.",
                    )
                };
                actions = actions
                    .child(self.hint(hint).min_w(0.).wrap())
                    .child(flex())
                    .child(self.button(
                        "enable-downloads",
                        title,
                        ButtonStyle::Primary,
                        &SYNC,
                        move |s, _| configure(s, Some(folder.clone())),
                    ));
            }
            screen = screen.child(actions);
        }
        screen
    }

    pub(super) fn restore(&self, s: &State, i: usize, id: &str) -> El {
        if s.restores.contains(id) {
            let active = matches!(s.progress.as_ref().map(|p| p.phase),
                Some(crate::transfer::Phase::Downloading(active)) if active.to_string() == id);
            return self.pending(if active { "Restoring" } else { "Queued" });
        }
        let id = id.to_owned();
        self.button(
            &format!("restore-{i}"),
            "Restore",
            ButtonStyle::Secondary,
            &DOWNLOAD,
            move |s, _| {
                if s.connected
                    && s.lib.downloads.is_some()
                    && s.restores.insert(id.clone())
                    && let Some(worker) = &s.worker
                {
                    worker.restore(id.clone());
                }
            },
        )
        .w(SLOT)
    }

    pub(super) fn on_alloy(&self, s: &State) -> El {
        let count = s.on_alloy.len();
        let pages = count.div_ceil(files::PAGE_SIZE);
        let page = s.restore_page.min(pages.saturating_sub(1));
        let mut header = self.back_heading("On Alloy only");
        if count == 0 {
            let mut empty = col().grow(1.).center().gap(16.).child(
                self.empty(&CLIP, "No missing recordings to restore")
                    .grow(0.),
            );
            if let Some(dir) = s.lib.downloads.clone() {
                empty = empty.child(self.button(
                    "show-downloads",
                    "View downloads",
                    ButtonStyle::Secondary,
                    &FOLDER,
                    move |s, _| {
                        s.navigate(Page::Folders);
                        s.browse(Some(dir.clone()), 0);
                    },
                ));
            }
            return col().grow(1.).min_h(0.).child(header).child(empty);
        }
        header = header
            .child(self.hint(format!(
                "{count} {}",
                if count == 1 { "clip" } else { "clips" }
            )))
            .child(flex());
        if pages > 1 {
            header = header.child(self.pager(page, pages, State::show_restore_page));
        }
        let mut list = scroll_list(format!("restore-list-{page}"));
        let now = time::OffsetDateTime::now_utc();
        for (i, source) in s.visible_originals().iter().enumerate() {
            let id = source.id.to_string();
            let meta = s.metadata.get(&id);
            let remote = recent::Remote {
                id: id.clone(),
                slug: source.clip.game_ref.as_ref().map(|g| g.slug.clone()),
            };
            let Some(url) = clip_url(&s.lib.instance, &remote, meta) else {
                continue;
            };
            let clip = meta.and_then(|m| m.clip.as_ref()).unwrap_or(&source.clip);
            let title = &clip.title;
            let mut info = format!("{} · {}", clip.label(), amount(source.size));
            if let Some(when) = clip.posted_at().or_else(|| source.clip.posted_at()) {
                info.push_str(" · ");
                info.push_str(&clip_time(when, now, false));
            }
            let detail = self
                .clip_detail(title, clip.game_name().unwrap_or_default())
                .child(txt(info, 12., 400., self.muted));
            let entry = self
                .action(
                    format!("alloy-{i}"),
                    &format!("Open {title} on Alloy"),
                    move |s, tx| {
                        if tx.open_url(&url).is_err() {
                            s.error = "Unable to open Alloy".into();
                        }
                    },
                )
                .grow(1.)
                .min_w(0.)
                .shrink_by(1.)
                .h(64.)
                .child(
                    col()
                        .min_w(0.)
                        .grow(1.)
                        .gap(4.)
                        .child(self.label(title).truncate())
                        .child(detail),
                )
                .child(icon(&ARROW, 16.).color(self.muted));
            if i > 0 {
                list = list.child(self.line());
            }
            list = list.child(
                row()
                    .min_h(72.)
                    .center_y()
                    .gap(16.)
                    .pr(12.)
                    .child(entry)
                    .child(self.restore(s, i, &id)),
            );
        }
        col()
            .grow(1.)
            .min_h(0.)
            .gap(PAGE_GAP)
            .child(header)
            .child(
                self.hint(
                    "Restore an original to your download folder. Existing files stay in place.",
                )
                .wrap(),
            )
            .child(list)
    }
}
