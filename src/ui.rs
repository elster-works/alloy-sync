//! Main window and compact tray composition.
mod account;
mod activity;
mod bar;
mod brand;
mod clips;
mod downloads;
mod folders;
mod history;
mod icons;
mod picker;
mod primitives;
mod recordings;
mod theme;

use crate::{Page, State};
use icons::{CLOSE, EXPAND};
use primitives::{flex, txt};
use rune::{Cx, El, col, el, row};
use std::path::Path;
use theme::Palette;

/// Height of the header, which is also the macOS titlebar.
pub const HEADER: f32 = 56.;
/// The header, the page and the bar share one centered column.
const COLUMN: f32 = 1040.;
const MARGIN: f32 = 28.;
/// Below this width the header has no room to spell out failures.
const INLINE_FAILURES: f32 = 600.;

pub fn compact(s: &State, cx: &mut Cx<State>) -> El {
    let palette = Palette::new(s.appearance, cx.system_dark(), cx.window_size());
    cx.focus_ring(2., 2., palette.fg);
    palette.compact(s)
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let palette = Palette::new(s.appearance, cx.system_dark(), cx.window_size());
    cx.focus_ring(2., 2., palette.fg);
    if s.compact {
        return palette.compact(s);
    }
    let chrome = cx.chrome_insets();
    let margin = palette.margin();
    let column = ((palette.viewport.0 - COLUMN) / 2.).max(0.);
    // Clear the traffic lights where they sit on the header.
    let lead = if chrome.height > 0. {
        (chrome.leading + 12. - column).max(margin)
    } else {
        margin
    };
    let first_run = s.first_run();
    let compact_brand = !first_run && palette.viewport.0 - lead < 460.;
    let header = row()
        .key("toolbar")
        .w_full()
        .max_w(COLUMN)
        .h(HEADER)
        .pl(lead)
        .pr(margin)
        .center_y()
        .child(if compact_brand {
            palette.mark(26.)
        } else {
            palette.logo(26.)
        });
    let band = |header: El| {
        let band = col().w_full().items_center().child(header);
        if chrome.height > 0. {
            band.window_drag()
        } else {
            band
        }
    };
    if first_run {
        palette.welcome(s, band(header))
    } else {
        palette.full(s, band(palette.navigation(s, header, compact_brand)))
    }
}

fn name(p: &Path) -> String {
    p.file_name()
        .unwrap_or(p.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// A path as people write it, with `~` for the home folder.
fn place(p: &Path) -> String {
    directories::UserDirs::new()
        .and_then(|dirs| {
            let rest = p.strip_prefix(dirs.home_dir()).ok()?;
            Some(Path::new("~").join(rest).display().to_string())
        })
        .unwrap_or_else(|| p.display().to_string())
}

impl State {
    /// Nothing works before the first sign-in, so it gets the whole window.
    fn first_run(&self) -> bool {
        !self.connected
            && !self.lib.signed_in
            && self.lib.instance.is_empty()
            && self.lib.roots.is_empty()
            && self.lib.downloads.is_none()
    }
}

impl Palette {
    pub(super) fn margin(&self) -> f32 {
        if self.viewport.0 < 560. { 16. } else { MARGIN }
    }

    fn nav(&self, s: &State, page: Page, id: &str, title: &str) -> El {
        let selected = s.page == page
            || (page == Page::Folders && matches!(s.page, Page::TwoWay | Page::ServerOnly));
        // On the page itself, the Failed tab says this.
        let failed = if page == Page::Activity && !selected {
            s.failures()
        } else {
            0
        };
        let inset = if self.viewport.0 < 440. { 8. } else { 12. };
        let mut item = row()
            .key(id.to_owned())
            .label(match failed {
                0 => title.to_owned(),
                n => format!("{title}, {n} failed"),
            })
            .role("button")
            .a11y_selected(selected)
            .focusable(true)
            .press_on_return()
            .center()
            .h(HEADER)
            .px(inset)
            .hover_group()
            .on_press(move |s: &mut State| s.navigate(page))
            .child(
                txt(
                    title,
                    13.,
                    600.,
                    if selected { self.fg } else { self.muted },
                )
                .group_color(self.fg),
            );
        if failed > 0 && self.viewport.0 >= INLINE_FAILURES {
            item = item
                .gap(6.)
                .child(txt(format!("{failed} failed"), 13., 500., self.trouble));
        }
        if selected {
            item = item.child(
                el().pin(Some(inset), None, Some(inset), Some(0.))
                    .h(2.)
                    .fill(self.fg),
            );
        }
        item
    }

    fn navigation(&self, s: &State, header: El, compact_brand: bool) -> El {
        let gap = if compact_brand {
            8.
        } else if self.viewport.0 < 560. {
            12.
        } else {
            20.
        };
        header
            .child(el().w(gap))
            .child(self.nav(s, Page::Folders, "folders", "Folders"))
            .child(self.nav(s, Page::Activity, "activity-page", "Activity"))
            .child(self.nav(
                s,
                Page::Recent,
                "recent",
                if self.viewport.0 < 420. {
                    "Recent"
                } else {
                    "Recent clips"
                },
            ))
            .child(flex())
            .child(self.account_button(s))
    }

    fn compact(&self, s: &State) -> El {
        let header = row()
            .h(52.)
            .pl(16.)
            .pr(10.)
            .center_y()
            .child(self.logo(24.))
            .child(flex())
            .child(self.icon_button("full", "Open Funkbild Sync", &EXPAND, |s, _| s.show_full()))
            .child(self.icon_button("dismiss", "Close", &CLOSE, |_, tx| tx.close_window()));
        let mut panel = col()
            .w_full()
            .h_full()
            .fill(self.background)
            .child(header)
            .child(self.recent_list(s));
        if !s.error.is_empty() {
            panel = panel.child(col().px(12.).pb(10.).child(self.notice("error", &s.error)));
        } else if s.failures() > 0 {
            panel = panel.child(col().px(12.).pb(10.).child(self.failures(s.failures())));
        }
        if let Some(bar) = self.bar(s, true) {
            panel = panel.child(bar);
        }
        panel
    }

    fn full(&self, s: &State, header: El) -> El {
        let body = if let Some(p) = &s.picker {
            self.picker(s, p)
        } else if let Some(folder) = &s.folder {
            self.recordings(s, folder)
        } else {
            match s.page {
                Page::Folders => self.folders(s),
                Page::Activity => self.activity(s),
                Page::Recent => self.recent_grid(s),
                Page::TwoWay => self.two_way(s),
                Page::ServerOnly => self.server_only(s),
            }
        };
        let mut content = col()
            .key("content")
            .grow(1.)
            .min_h(0.)
            .w_full()
            .max_w(COLUMN)
            .px(self.margin())
            .pt(if self.viewport.1 < 440. { 14. } else { 20. })
            .gap(12.)
            .child(body);
        // Two-way setup places the notice next to its approval controls.
        if !s.error.is_empty() && s.page != Page::TwoWay {
            content = content.child(col().pb(12.).child(self.notice("error", &s.error)));
        } else if self.viewport.0 < INLINE_FAILURES && s.page != Page::Activity && s.failures() > 0
        {
            content = content.child(col().pb(12.).child(self.failures(s.failures())));
        }
        let mut root = col()
            .w_full()
            .h_full()
            .fill(self.background)
            .child(header)
            .child(self.line())
            .child(col().grow(1.).min_h(0.).items_center().child(content));
        if let Some(bar) = self.bar(s, false) {
            root = root.child(bar);
        }
        if s.account_open {
            root.child(self.account_panel(s))
        } else if s.uploading_all {
            root.child(self.upload_all_panel(s))
        } else if let Some(p) = &s.removing
            && let Some(index) = s.lib.roots.iter().position(|r| r == p)
        {
            root.child(self.remove_panel(p, index))
        } else {
            root
        }
    }
}
