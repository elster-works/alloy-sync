//! Main window and compact tray composition.
mod account;
mod activity;
mod clips;
mod downloads;
mod folders;
mod history;
mod icons;
mod picker;
mod primitives;
mod recordings;
mod theme;

use crate::{Command, Page, State, api};
use icons::{BROWSER, CLOSE, EXPAND, FOLDER, HISTORY, LOGO, PAUSE, PLAY, SERVER};
use primitives::{ButtonStyle, flex, txt};
use rune::{Cx, El, Icon, TextStyle, col, el, icon, row, text};
use std::path::Path;
use theme::Palette;

pub fn compact(s: &State, cx: &mut Cx<State>) -> El {
    Palette::new(s.appearance, cx.system_dark()).compact(s)
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    Palette::new(s.appearance, cx.system_dark()).full(s)
}

fn name(p: &Path) -> String {
    p.file_name()
        .unwrap_or(p.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn status(s: &State) -> &'static str {
    if let Some(progress) = &s.progress {
        progress.phase.label()
    } else if !s.lib.running {
        "Auto-sync paused"
    } else if !s.error.is_empty() {
        "Needs attention"
    } else if s.lib.downloads.is_some() {
        "Two-way sync"
    } else {
        "Watching folders"
    }
}
impl Palette {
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

    fn approval(&self, phase: api::SignIn) -> El {
        row()
            .gap(10.)
            .center_y()
            .child(icon(&BROWSER, 20.).color(self.accent))
            .child(self.label(phase.label()))
            .child(flex())
            .child(
                self.action("cancel-access", "Cancel sign-in", |s, _| {
                    s.send(Command::Cancel)
                })
                .child(self.label("Cancel")),
            )
    }

    fn control(&self, s: &State) -> El {
        let (title, ic) = if !s.connected {
            ("Connect to Alloy", &SERVER)
        } else if !s.lib.has_folders() {
            ("Choose folders", &FOLDER)
        } else if !s.lib.has_active_folder() {
            ("Manage folders", &FOLDER)
        } else if s.lib.running {
            ("Pause auto-sync", &PAUSE)
        } else {
            ("Resume auto-sync", &PLAY)
        };
        self.button(
            "control",
            title,
            if s.lib.running {
                ButtonStyle::Secondary
            } else {
                ButtonStyle::Primary
            },
            ic,
            State::toggle,
        )
    }

    fn nav(&self, s: &State, page: Page, id: &str, title: &str, ic: &'static Icon) -> El {
        let selected = s.page == page
            || (page == Page::Folders && matches!(s.page, Page::TwoWay | Page::OnAlloy));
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
        if s.can_reconnect() && !s.account_open {
            bar = bar.child(self.reconnect(false));
        } else if s.connected && s.sign_in.is_none() && s.lib.has_active_folder() {
            bar = bar.child(self.control(s));
        }
        bar.child(self.account_button(s))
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
                row()
                    .center_y()
                    .child(self.brand())
                    .child(flex())
                    .child(self.ghost_icon(
                        "dismiss",
                        "Close compact view",
                        &CLOSE,
                        16.,
                        |_, tx| tx.close_window(),
                    )),
            );

        let panel = if let Some(phase) = s.sign_in {
            panel.child(self.approval(phase))
        } else if s.can_reconnect() {
            panel.child(self.reconnect_tray(s))
        } else if s.connected && s.lib.has_active_folder() {
            panel.child(
                row()
                    .gap(8.)
                    .center_y()
                    .child(el().size(7., 7.).radius(4.).fill(if !s.lib.running {
                        self.muted
                    } else if s.error.is_empty() || s.progress.is_some() {
                        self.success
                    } else {
                        self.warning
                    }))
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
            ButtonStyle::Secondary,
            &EXPAND,
            |s, _| s.show_full(),
        ))
    }

    fn full(&self, s: &State) -> El {
        if s.compact {
            return self.compact(s);
        }
        // On first launch the sign-in form takes the place of the folder
        // invitation, so even a failed sign-in has room at minimum size.
        let onboarding = s.account_open
            && !s.connected
            && s.page == Page::Folders
            && s.lib.roots.is_empty()
            && s.lib.downloads.is_none();
        let body = if onboarding {
            col().grow(1.).center().child(self.account_panel(s, true))
        } else if let Some(p) = &s.picker {
            self.picker(s, p)
        } else if let Some(folder) = &s.folder {
            self.recordings(s, folder)
        } else {
            match s.page {
                Page::Folders => self.folders(s),
                Page::Recent => self.recent(s, false),
                Page::TwoWay => self.two_way(s),
                Page::OnAlloy => self.on_alloy(s),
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
        if s.account_open && !onboarding {
            root.child(self.account_panel(s, false).anchored_fit(
                "connection",
                rune::Side::Bottom,
                rune::Align::End,
                8.,
            ))
        } else if let Some(p) = &s.removing
            && let Some(index) = s.lib.roots.iter().position(|r| r == p)
        {
            root.child(self.remove_panel(p, index))
        } else {
            root
        }
    }
}
