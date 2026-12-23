//! Two-way sync: consent, the download folder, and clips to restore.
use super::clips::{amount, clip_time, clip_url};
use super::icons::RIGHT;
use super::primitives::{
    ButtonStyle, FORM, INSET, PAGE_GAP, SLOT, counted, flex, scroll_list, txt,
};
use super::{Palette, name, place};
use crate::{Command, Page, State, api, files, recent};
use rune::{El, Tx, col, el, icon, row};
use std::path::{Path, PathBuf};

fn choose(s: &mut State, _: &mut Tx) {
    let Some(app) = s.app.clone() else { return };
    let account = s.lib.account.clone();
    let instance = s.lib.instance.clone();
    std::thread::spawn(move || {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Choose a folder for Funkbild originals")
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

/// Column widths of the restore list.
const POSTED: f32 = 110.;
const SIZE: f32 = 80.;

impl Palette {
    pub(super) fn offer_downloads(&self) -> El {
        self.block([row()
            .min_h(56.)
            .pl(4. + INSET)
            .pr(12.)
            .py(10.)
            .gap(16.)
            .center_y()
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .gap(3.)
                    .child(self.label("Two-way sync"))
                    .child(
                        self.small("Also download your clips from Funkbild to this computer.")
                            .wrap(),
                    ),
            )
            .child(
                self.button("two-way", "Set up", ButtonStyle::Secondary, |s, _| {
                    s.navigate(Page::TwoWay)
                }),
            )])
    }

    pub(super) fn download_folder(&self, s: &State, dir: &Path) -> El {
        let mut heading = self.folder_heading(&name(dir), dir.parent().unwrap_or(dir));
        let entry = |title: El, count: Option<usize>| {
            let mut entry = row().child(title.grow(1.).min_w(0.).truncate());
            if let Some(count) = count {
                entry = entry.child(txt(count.to_string(), 13., 400., self.muted));
            }
            entry.gap(12.)
        };
        let fit = |row: El| row.h(44.).px(4. + INSET).radius(0.).center_y();
        // A saved destination remains visible while reconnecting. Never
        // present a stale count or offer Restore without the read grant.
        if !s.connected {
            let waiting = s.sign_in.is_some() || s.lib.signed_in;
            let state = if waiting {
                "Connecting to Funkbild"
            } else {
                "Sign in to resume"
            };
            return col()
                .gap(6.)
                .child(heading)
                .child(self.block([fit(entry(self.hint(state), None))]));
        }
        heading = heading.child(flex()).child(
            self.button("manage-downloads", "Manage", ButtonStyle::Quiet, |s, _| {
                s.navigate(Page::TwoWay)
            })
            .label("Manage two-way sync"),
        );
        let path = dir.to_owned();
        let link = |key: &str, title: &str, count: usize, go: Box<dyn Fn(&mut State)>| {
            fit(self
                .action(key, title, move |s, _| go(s))
                .gap(12.)
                .child(entry(self.label(title), Some(count)).grow(1.).min_w(0.))
                .child(icon(&RIGHT, 14.).color(self.faint)))
        };
        let mut rows = vec![link(
            "browse-downloads",
            "Downloaded clips",
            s.files.get(dir).map_or(0, Vec::len),
            Box::new(move |s| s.browse(Some(path.clone()), 0)),
        )];
        if s.pending_downloads > 0 {
            // Nothing to open here. Keep the number in line with the others.
            rows.push(
                fit(entry(
                    self.hint("Waiting to download"),
                    Some(s.pending_downloads),
                ))
                .child(el().w(14.)),
            );
        }
        if !s.server_only.is_empty() {
            rows.push(link(
                "server-only",
                "Only on Funkbild",
                s.server_only.len(),
                Box::new(|s| s.navigate(Page::ServerOnly)),
            ));
        }
        col().gap(6.).child(heading).child(self.block(rows))
    }

    fn back_heading(&self, title: &str) -> El {
        self.back_heading_to("back-folders", title, |s, _| s.navigate(Page::Folders))
    }

    pub(super) fn two_way(&self, s: &State) -> El {
        let enabled = s.lib.downloads.is_some();
        let target = s.download_target.as_ref().or(s.lib.downloads.as_ref());
        let mut heading = self.back_heading("Two-way sync");
        if enabled {
            heading = heading.child(self.badge("On"));
        }
        let mut destination = row()
            .min_h(56.)
            .pl(14.)
            .pr(12.)
            .py(10.)
            .gap(16.)
            .center_y()
            .child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .gap(3.)
                    .child(self.label("Download folder"))
                    .child(
                        self.small(match target {
                            Some(dir) => place(dir),
                            None => "Must be outside your recording folders".into(),
                        })
                        .truncate_middle(),
                    ),
            );
        if s.connected && s.sign_in.is_none() {
            destination = destination.child(self.button(
                "choose-downloads",
                if target.is_some() {
                    "Change"
                } else {
                    "Choose folder"
                },
                if target.is_some() {
                    ButtonStyle::Secondary
                } else {
                    ButtonStyle::Primary
                },
                choose,
            ));
        }
        let mut form = scroll_list("setup-body")
            .max_w(FORM)
            .gap(PAGE_GAP)
            .pb(24.)
            .child(
                self.prose(
                    "Your clips on Funkbild download to this computer as MP4 originals. That includes private clips, and footage you trimmed away. Recordings keep uploading as private drafts.",
                ),
            )
            .child(self.block([destination]))
            .child(
                self.prose(
                    "Deleting a clip in one place keeps the copy in the other. You can restore or re-upload it later.",
                ),
            );
        if !s.error.is_empty() {
            // Keep the reason for the failure just above the retry action.
            form = form.child(self.notice("error", &s.error));
        }
        // While the browser has the approval, the bar shows it and can cancel.
        if s.sign_in.is_none() {
            form = form.child(self.two_way_action(s, enabled));
        }
        col()
            .key("two-way-setup")
            .grow(1.)
            .min_h(0.)
            .gap(PAGE_GAP)
            .child(heading)
            .child(form)
    }

    fn two_way_action(&self, s: &State, enabled: bool) -> El {
        let stacked = self.viewport.0 < 500.;
        let line = if stacked {
            col().items_start().gap(8.)
        } else {
            row().center_y().gap(14.)
        };
        let note = |t: &str| {
            let text = self.small(t).min_w(0.).shrink().wrap();
            if stacked { text } else { text.grow(1.) }
        };
        if !s.connected {
            return line.child(self.button(
                "connect-sync",
                "Sign in to set up",
                ButtonStyle::Primary,
                |s, _| s.account_open = true,
            ));
        }
        if let Some(folder) = s.download_target.clone() {
            let (title, detail) = if enabled {
                ("Save folder", "Earlier downloads stay where they are.")
            } else {
                (
                    "Turn on two-way sync",
                    "Your browser asks you to let this computer read your clips.",
                )
            };
            return line
                .child(self.button(
                    "enable-downloads",
                    title,
                    ButtonStyle::Primary,
                    move |s, _| configure(s, Some(folder.clone())),
                ))
                .child(note(detail));
        }
        if !enabled {
            return line;
        }
        line.child(self.button(
            "disable-downloads",
            "Turn off two-way sync",
            ButtonStyle::Secondary,
            |s, _| configure(s, None),
        ))
        .child(note(
            "Your browser asks you to approve uploads only. Downloaded clips stay here.",
        ))
    }

    pub(super) fn restore(&self, s: &State, i: usize, id: &str) -> El {
        if s.restores.contains(id) {
            let active = matches!(s.progress.as_ref().map(|p| p.phase),
                Some(crate::transfer::Phase::Downloading(active)) if active.to_string() == id);
            return self.pending(if active { "Restoring" } else { "Queued" });
        }
        let id = id.to_owned();
        self.button(
            format!("restore-{i}"),
            "Restore",
            ButtonStyle::Secondary,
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
    }

    pub(super) fn server_only(&self, s: &State) -> El {
        let count = s.server_only.len();
        let pages = count.div_ceil(files::PAGE_SIZE);
        let page = s.restore_page.min(pages.saturating_sub(1));
        let header = self.back_heading("Only on Funkbild");
        if count == 0 {
            let mut empty = col().grow(1.).center().gap(20.).child(
                self.empty(
                    "Nothing to restore",
                    "This computer has every clip that Funkbild has.",
                )
                .grow(0.),
            );
            if let Some(dir) = s.lib.downloads.clone() {
                empty = empty.child(self.button(
                    "show-downloads",
                    "Show downloaded clips",
                    ButtonStyle::Secondary,
                    move |s, _| {
                        s.navigate(Page::Folders);
                        s.browse(Some(dir.clone()), 0);
                    },
                ));
            }
            return col().grow(1.).min_h(0.).child(header).child(empty);
        }
        let header = if pages > 1 {
            let pager = self.pager(page, pages, State::show_restore_page);
            if self.viewport.0 < 480. {
                col()
                    .gap(8.)
                    .child(header)
                    .child(row().justify_end().child(pager))
            } else {
                header.child(flex()).child(pager)
            }
        } else {
            header
        };
        let show_size = self.viewport.0 >= 660.;
        let show_posted = self.viewport.0 >= 540.;
        let slot = if self.viewport.0 < 500. { 92. } else { SLOT };
        let now = time::OffsetDateTime::now_utc();
        let mut labels = row()
            .h(32.)
            .pl(14.)
            .pr(12.)
            .gap(16.)
            .center_y()
            .child(self.column("Clip").grow(1.));
        if show_posted {
            labels = labels.child(self.column("Posted").w(POSTED));
        }
        if show_size {
            labels = labels.child(self.column("Size").w(SIZE).align(rune::Align::End));
        }
        labels = labels.child(el().w(slot));
        let mut rows = vec![labels];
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
            let mut words = col()
                .grow(1.)
                .min_w(0.)
                .gap(3.)
                .child(self.label(&clip.title).truncate());
            if let Some(game) = clip.game_name() {
                words = words.child(self.small(game).truncate());
            }
            let mut entry = self
                .action(
                    format!("original-{i}"),
                    &format!("Open {} on Funkbild", clip.title),
                    move |s, tx| {
                        if tx.open_url(&url).is_err() {
                            s.error = "Unable to open Funkbild".into();
                        }
                    },
                )
                .grow(1.)
                .min_w(0.)
                .h(48.)
                .gap(16.)
                .child(words);
            if show_posted {
                let posted = clip
                    .posted_at()
                    .or_else(|| source.clip.posted_at())
                    .map(|when| clip_time(when, now))
                    .unwrap_or_default();
                entry = entry.child(txt(posted, 13., 400., self.muted).w(POSTED));
            }
            if show_size {
                entry = entry.child(
                    txt(amount(source.size), 13., 400., self.muted)
                        .w(SIZE)
                        .align(rune::Align::End),
                );
            }
            rows.push(
                row()
                    .h(56.)
                    .pl(4.)
                    .pr(12.)
                    .gap(16. - INSET)
                    .center_y()
                    .child(entry)
                    .child(row().w(slot).justify_end().child(self.restore(s, i, &id))),
            );
        }
        col()
            .grow(1.)
            .min_h(0.)
            .gap(PAGE_GAP)
            .child(header)
            .child(self.prose(format!(
                "{} missing from this computer. Restore puts the original in your download folder.",
                counted(count, "clip is", "clips are")
            )))
            .child(
                scroll_list(format!("restore-list-{page}"))
                    .pb(24.)
                    .child(self.block(rows)),
            )
    }
}
