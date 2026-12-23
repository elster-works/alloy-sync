//! Every transfer in one list, with whatever each row still lets you do.
use super::clips::{amount, clip_time, clip_url, edited_title};
use super::icons::{ARROW, SEARCH};
use super::primitives::{ButtonStyle, INSET, flex, scroll_list, txt};
use super::{Palette, name};
use crate::{
    State,
    activity::{Entry, Outcome, Stage, Tab},
    recent,
};
use rune::{El, col, el, icon, row};

/// Column widths, shared by the labels and the rows under them.
const STATUS: f32 = 128.;
const SIZE: f32 = 64.;
const WHEN: f32 = 84.;
const ACTIONS: f32 = 132.;

/// The columns that fit next to a readable name.
#[derive(Clone, Copy)]
struct Columns {
    picture: bool,
    status: bool,
    size: bool,
    when: bool,
}

impl State {
    fn nothing_active(&self) -> (&'static str, String) {
        let query = self.filter.query.text.trim();
        if self.sign_in.is_some() {
            ("Waiting for sign-in", String::new())
        } else if self.can_reconnect() {
            ("Sign in to see activity", String::new())
        } else if !query.is_empty() {
            ("No matches", format!("Nothing here matches “{query}”."))
        } else {
            match self.filter.tab {
                Tab::All => (
                    "Nothing yet",
                    "Recordings show up here once they start to upload.".into(),
                ),
                Tab::Progress => ("Nothing in progress", String::new()),
                Tab::Failed => ("Nothing failed", String::new()),
                Tab::Done => ("Nothing done yet", String::new()),
            }
        }
    }
}

impl Palette {
    pub(super) fn activity(&self, s: &State) -> El {
        let (rows, pages) = s.visible_activity();
        let page = col()
            .key("activity")
            .grow(1.)
            .min_h(0.)
            .gap(12.)
            .child(self.activity_tools(s));
        if rows.is_empty() {
            let (title, detail) = s.nothing_active();
            return page.child(self.empty(title, &detail));
        }
        let columns = Columns {
            picture: self.viewport.0 >= 440.,
            status: self.viewport.0 >= 560.,
            size: self.viewport.0 >= 860.,
            when: self.viewport.0 >= 660.,
        };
        // The same boxes as a row, so every label sits on its column.
        let mut face = row()
            .grow(1.)
            .min_w(0.)
            .px(INSET)
            .gap(12.)
            .center_y()
            .child(self.column("Recording").grow(1.));
        if columns.when {
            face = face.child(self.column("Updated").w(WHEN));
        }
        if columns.size {
            face = face.child(self.column("Size").w(SIZE).align(rune::Align::End));
        }
        let mut labels = row().h(32.).px(4.).gap(12. - INSET).center_y().child(face);
        if columns.status {
            labels = labels.child(self.column("Status").w(STATUS).px(INSET));
        }
        labels = labels.child(el().w(ACTIONS));
        let mut block = vec![labels];
        block.extend(
            rows.iter()
                .enumerate()
                .map(|(i, entry)| self.activity_row(s, i, entry, columns)),
        );
        let at = s.filter.page.min(pages - 1);
        let mut list = scroll_list(format!("activity-{at}"))
            .gap(8.)
            .pb(24.)
            .child(self.block(block));
        if pages > 1 {
            list = list.child(row().child(flex()).child(self.pager(
                at,
                pages,
                State::show_activity_page,
            )));
        }
        page.child(list)
    }

    fn activity_tools(&self, s: &State) -> El {
        let counts = s.tab_counts();
        let mut tabs = row().center_y().ml(-INSET);
        for ((tab, key, title), count) in Tab::ALL.into_iter().zip(counts) {
            tabs = tabs.child(self.activity_tab(s, tab, key, title, count));
        }
        let search = row()
            .child(
                self.field(
                    "activity-search",
                    "Search activity",
                    "Search recordings",
                    &s.filter.query,
                    |s| &mut s.filter.query,
                    |_, _| {},
                )
                .h(32.)
                .padding(7.)
                .pl(32.),
            )
            .child(
                el().absolute(10., 8.)
                    .child(icon(&SEARCH, 16.).color(self.faint)),
            );
        let retry = (s.connected && counts[2] > 1).then(|| {
            self.button("retry-all", "Retry all", ButtonStyle::Secondary, |s, _| {
                s.retry_all()
            })
        });
        if self.viewport.0 < 660. {
            let mut line = row().center_y().gap(8.).child(search.grow(1.).min_w(0.));
            if let Some(retry) = retry {
                line = line.child(retry);
            }
            return col().gap(8.).child(tabs).child(line);
        }
        let mut line = row().center_y().gap(8.).child(tabs).child(flex());
        if let Some(retry) = retry {
            line = line.child(retry);
        }
        line.child(search.w(220.))
    }

    fn activity_tab(&self, s: &State, tab: Tab, key: &str, title: &str, count: usize) -> El {
        let selected = s.filter.tab == tab;
        let mut item = self
            .action(key, title, move |s, _| s.show_tab(tab))
            .a11y_selected(selected)
            .gap(6.)
            .child(txt(
                title,
                13.,
                600.,
                if selected { self.fg } else { self.muted },
            ));
        if count > 0 {
            let ink = if tab == Tab::Failed {
                self.trouble
            } else {
                self.faint
            };
            item = item.child(txt(count.to_string(), 13., 500., ink));
        }
        if selected {
            item = item.child(
                el().pin(Some(INSET), None, Some(INSET), Some(0.))
                    .h(2.)
                    .fill(self.fg),
            );
        }
        item
    }

    fn activity_row(&self, s: &State, i: usize, entry: &Entry, columns: Columns) -> El {
        let stage = s.stage(entry);
        let filename = name(&entry.path);
        let meta = entry
            .remote
            .as_ref()
            .and_then(|remote| s.metadata.get(&remote.id));
        let gone = meta.is_some_and(|m| m.unavailable);
        let clip = meta.and_then(|m| m.clip.as_ref());
        // Only finished transfers have a clip to open.
        let url = entry
            .remote
            .as_ref()
            .filter(|_| entry.outcome == Outcome::Done)
            .and_then(|remote| clip_url(&s.lib.instance, remote, meta));
        let status = match stage {
            Stage::Running(phase) => phase.label(),
            Stage::Stopping => "Stopping",
            Stage::Queued => "Queued",
            Stage::Failed => "Failed",
            Stage::Skipped => "Skipped",
            Stage::Done if gone => "Uploaded",
            Stage::Done => match clip.map(recent::Clip::label) {
                Some(label) if label != "Synced" => label,
                _ if entry.download => "Downloaded",
                _ => "Uploaded",
            },
        };
        // One line for whatever the reader needs most.
        let reason = match &entry.outcome {
            Outcome::Failed(why) if stage == Stage::Failed => Some((why.as_str(), self.trouble)),
            Outcome::Queued(Some(why)) if stage == Stage::Queued => {
                Some((why.as_str(), self.faint))
            }
            Outcome::Done if gone => Some(("No longer on Funkbild", self.faint)),
            _ => None,
        };
        let folder = entry.path.parent().map(name).unwrap_or_default();
        let (detail, ink) = match reason {
            Some(reason) => reason,
            None if !columns.status => (status, self.faint),
            None => (
                edited_title(&entry.path, clip).unwrap_or(&folder),
                self.faint,
            ),
        };
        let title = entry.path.file_stem().unwrap_or_default().to_string_lossy();
        let words = col()
            .grow(1.)
            .min_w(0.)
            .gap(3.)
            .child(
                self.label(title)
                    .truncate_middle()
                    .help_when_truncated(&filename),
            )
            .child(
                txt(detail, 12., 400., ink)
                    .truncate()
                    .help_when_truncated(detail),
            );
        let local = s.has_file(&entry.path, entry.stamp);
        let mut face = if local {
            let path = entry.path.clone();
            self.action(
                format!("activity-file-{i}"),
                &format!("Play {filename}"),
                move |s, tx| {
                    if tx.open_path(&path).is_err() {
                        s.error = "Unable to open recording".into();
                    }
                },
            )
        } else {
            row().center_y().px(INSET)
        }
        .grow(1.)
        .min_w(0.)
        .h(if columns.picture { 56. } else { 48. })
        .gap(12.);
        if columns.picture {
            face = face.child(
                self.picture(s, &entry.path, Some(entry.stamp))
                    .size(64., 36.),
            );
        }
        face = face.child(words);
        if columns.when {
            let when = entry
                .at
                .map(|at| clip_time(at.into(), time::OffsetDateTime::now_utc()))
                .unwrap_or_default();
            face = face.child(txt(when, 13., 400., self.muted).w(WHEN).truncate());
        }
        if columns.size {
            face = face.child(
                txt(amount(entry.stamp.size), 13., 400., self.muted)
                    .w(SIZE)
                    .align(rune::Align::End),
            );
        }
        let mut line = row()
            .h(if columns.picture { 64. } else { 56. })
            .px(4.)
            .gap(12. - INSET)
            .center_y()
            .child(face);
        if columns.status {
            line = line.child(match url.clone() {
                Some(url) => self
                    .open_clip(format!("activity-remote-{i}"), status, url)
                    .w(STATUS),
                None => {
                    let ink = match stage {
                        Stage::Running(_) | Stage::Failed => self.fg,
                        _ => self.muted,
                    };
                    row()
                        .w(STATUS)
                        .px(INSET)
                        .child(txt(status, 13., 500., ink).truncate())
                }
            });
        }
        line.child(
            row()
                .w(ACTIONS)
                .center_y()
                .justify_end()
                .children(self.activity_actions(s, i, entry, stage, url)),
        )
    }

    fn activity_actions(
        &self,
        s: &State,
        i: usize,
        entry: &Entry,
        stage: Stage,
        url: Option<String>,
    ) -> Vec<El> {
        if !s.connected {
            return Vec::new();
        }
        let path = entry.path.clone();
        let skip = |title: &str| {
            let path = path.clone();
            self.button(
                format!("skip-{i}"),
                title,
                ButtonStyle::Quiet,
                move |s, _| s.skip(&path),
            )
        };
        let again = |title: &str| {
            let path = path.clone();
            let clip = entry.remote.as_ref().map(|r| r.id.clone());
            self.button(
                format!("retry-{i}"),
                title,
                ButtonStyle::Secondary,
                move |s, _| s.retry(&path, clip.as_deref()),
            )
        };
        // Re-uploads and downloads can't be skipped. Pause holds them.
        let skippable = !entry.download && entry.outcome != Outcome::Done;
        match stage {
            Stage::Running(_) if skippable => vec![skip("Stop")],
            Stage::Queued if matches!(entry.outcome, Outcome::Queued(Some(_))) => {
                let mut actions = vec![again("Retry")];
                if skippable {
                    actions.insert(0, skip("Skip"));
                }
                actions
            }
            Stage::Queued if skippable => vec![skip("Skip")],
            Stage::Failed if skippable => vec![skip("Skip"), again("Retry")],
            Stage::Failed => vec![again("Retry")],
            Stage::Skipped => vec![again("Upload")],
            Stage::Done => {
                let Some((remote, url)) = entry.remote.as_ref().zip(url) else {
                    return Vec::new();
                };
                if s.shareable(&remote.id) {
                    vec![self.copy_link(s, format!("copy-{i}"), &remote.id, url)]
                } else if self.viewport.0 < 560. {
                    // The status column holds this link when there's room for it.
                    vec![self.open_clip(format!("activity-remote-{i}"), "Open", url)]
                } else {
                    Vec::new()
                }
            }
            _ => Vec::new(),
        }
    }

    /// A clip's status, which opens it on Funkbild.
    pub(super) fn open_clip(&self, key: String, status: &str, url: String) -> El {
        self.action(key, "Open on Funkbild", move |s, tx| {
            if tx.open_url(&url).is_err() {
                s.error = "Unable to open Funkbild".into();
            }
        })
        .help("Open on Funkbild")
        .gap(4.)
        .child(txt(status, 13., 500., self.fg).min_w(0.).truncate())
        .child(icon(&ARROW, 14.).color(self.faint))
    }

    /// Points to the failures from the tray and from windows too narrow to
    /// mention them in the header.
    pub(super) fn failures(&self, count: usize) -> El {
        row()
            .key("failures")
            .role("status")
            .h(40.)
            .pl(12.)
            .pr(4.)
            .center_y()
            .radius(8.)
            .border(1., self.border)
            .fill(self.surface)
            .child(self.label(super::primitives::counted(
                count,
                "transfer failed",
                "transfers failed",
            )))
            .child(flex())
            .child(
                self.button("review", "Review", ButtonStyle::Quiet, |s, _| {
                    s.navigate(crate::Page::Activity);
                    s.show_tab(Tab::Failed);
                    s.show_full();
                })
                .label("Review failed transfers"),
            )
    }
}
