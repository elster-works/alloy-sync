//! Recent clips: a grid of pictures in the window, a short list in the tray.
use super::clips::{clip_time, clip_url, recent_title};
use super::icons::{CHECK, LINK};
use super::primitives::{flex, scroll_list, txt};
use super::{Palette, name};
use crate::{State, recent};
use rune::{El, col, el, row};
use time::OffsetDateTime;

/// Narrowest card. The grid adds a column whenever one more fits.
const CARD: f32 = 250.;

struct Entry<'a> {
    i: usize,
    item: &'a recent::Recent,
    title: String,
    game: String,
    /// Where the clip stands on Funkbild.
    status: Option<&'static str>,
    failure: Option<&'a str>,
    when: String,
    url: Option<String>,
    /// The recording is on Funkbild and not on this computer.
    remote_only: bool,
    /// The recording is on this computer and not on Funkbild.
    local_only: bool,
}

impl State {
    fn entries(&self, compact: bool) -> Vec<Entry<'_>> {
        let now = OffsetDateTime::now_utc();
        self.recent_rows(compact)
            .map(|(i, item)| {
                let meta = self.metadata.get(&item.remote.id);
                let clip = meta.and_then(|m| m.clip.as_ref());
                let missing = meta.is_some_and(|m| m.unavailable);
                let local = self.has_local_file(item);
                let posted = clip.and_then(recent::Clip::posted_at).or(item.posted_at);
                let when = clip_time(posted.unwrap_or_else(|| item.synced.into()), now);
                Entry {
                    i,
                    item,
                    title: recent_title(&item.path, clip),
                    game: match clip {
                        Some(c) => c.game_name().unwrap_or_default().to_owned(),
                        None => item.path.parent().map(name).unwrap_or_default(),
                    },
                    status: Palette::clip_status(meta),
                    failure: clip
                        .filter(|c| c.status == recent::Status::Failed && !missing)
                        .map(|c| c.failure_reason.as_deref().unwrap_or("Processing failed")),
                    when,
                    url: clip_url(&self.lib.instance, &item.remote, meta),
                    remote_only: !local
                        && !missing
                        && clip.is_some_and(|c| c.status == recent::Status::Ready),
                    local_only: local && missing,
                }
            })
            .collect()
    }

    fn nothing_recent(&self) -> (&'static str, &'static str) {
        if self.sign_in.is_some() {
            ("Waiting for sign-in", "")
        } else if self.can_reconnect() {
            ("Sign in to see recent clips", "")
        } else if self.recent.is_empty() {
            ("No clips yet", "Clips show up here once they upload.")
        } else {
            (
                "No recent clips",
                "The clips you synced are gone from Funkbild and from this computer.",
            )
        }
    }
}

impl Palette {
    pub(super) fn recent_grid(&self, s: &State) -> El {
        let entries = s.entries(false);
        let list = scroll_list("history");
        if entries.is_empty() {
            let (title, detail) = s.nothing_recent();
            return list.center().child(self.empty(title, detail));
        }
        list.child(
            el().auto_fit_columns(CARD)
                .gaps(24., 16.)
                .pb(24.)
                .children(entries.iter().map(|entry| self.card(s, entry))),
        )
    }

    fn card(&self, s: &State, entry: &Entry) -> El {
        let i = entry.i;
        let id = &entry.item.remote.id;
        let mut picture = self
            .picture(s, &entry.item.path, Some(entry.item.stamp))
            .w_full()
            .aspect_ratio(16. / 9.);
        // Until its details load, a synced clip has nothing to say here.
        if let Some(tag) = entry.status.filter(|status| *status != "Synced") {
            picture = picture.child(
                row()
                    .absolute(8., 8.)
                    .h(20.)
                    .px(6.)
                    .center_y()
                    .radius(6.)
                    .fill(rune::Color::BLACK.alpha(0.72))
                    .child(txt(tag, 12., 600., rune::Color::WHITE)),
            );
        }
        let (subtitle, ink) = match entry.failure {
            Some(reason) => (reason, self.trouble),
            None => (entry.game.as_str(), self.muted),
        };
        let face = col().gap(10.).child(picture).child(
            col()
                .gap(4.)
                .child(txt(&entry.title, 14., 600., self.fg).truncate())
                .child(
                    row()
                        .gap(12.)
                        .child(txt(subtitle, 13., 400., ink).grow(1.).min_w(0.).truncate())
                        .child(txt(&entry.when, 13., 400., self.faint)),
                ),
        );
        let card = col().gap(8.).child(match entry.url.clone() {
            Some(url) => face
                .key(format!("clip-{i}"))
                .label(format!("Open {} on Funkbild", entry.title))
                .role("link")
                .help("Open on Funkbild")
                .radius(6.)
                .focusable(true)
                .press_on_return()
                .hover_brightness(1.06)
                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                    if tx.open_url(&url).is_err() {
                        s.error = "Unable to open Funkbild".into();
                    }
                }),
            None => face,
        });
        if !s.connected {
            return card;
        }
        let share = entry
            .url
            .clone()
            .filter(|_| s.shareable(id))
            .map(|url| self.copy_link(s, format!("copy-{i}"), id, url));
        if entry.remote_only && s.lib.downloads.is_some() {
            card.child(row().gap(4.).child(self.restore(s, i, id)).children(share))
        } else if entry.local_only {
            card.child(if s.reuploads.contains(id) {
                let active = s
                    .progress
                    .as_ref()
                    .is_some_and(|job| job.path == entry.item.path);
                self.pending(if active { "Re-uploading" } else { "Queued" })
                    .self_start()
            } else {
                self.reupload(i, &entry.item.path, id).self_start()
            })
        } else if let Some(share) = share {
            // Hang the text button, so its label starts where the title does.
            card.child(share.self_start().ml(-super::primitives::INSET))
        } else {
            card
        }
    }

    pub(super) fn recent_list(&self, s: &State) -> El {
        let list = scroll_list("history").px(6.);
        let entries = s.entries(true);
        if entries.is_empty() {
            // The bar already says what the sign-in is waiting for.
            if s.sign_in.is_some() {
                return list;
            }
            let (title, detail) = s.nothing_recent();
            return list.center().child(self.empty(title, detail).px(24.));
        }
        // Dates stay in one column when only some clips have a link to copy.
        let links = entries
            .iter()
            .any(|e| e.url.is_some() && s.shareable(&e.item.remote.id));
        list.children(entries.into_iter().map(|entry| {
            let picture = self
                .picture(s, &entry.item.path, Some(entry.item.stamp))
                .size(80., 45.);
            let (status, ink) = match (entry.failure, entry.status) {
                (Some(_), _) => ("Processing failed", self.trouble),
                (None, Some(status)) => (status, self.muted),
                (None, None) => ("Synced", self.muted),
            };
            let id = entry.item.remote.id.clone();
            let share = entry.url.clone().filter(|_| s.shareable(&id)).map(|url| {
                let (title, glyph) = if s.copied.as_ref() == Some(&id) {
                    ("Copied", &CHECK)
                } else {
                    ("Copy link", &LINK)
                };
                self.icon_button(format!("copy-{}", entry.i), title, glyph, move |s, tx| {
                    s.copy_link(&id, &url, tx)
                })
            });
            let frame = match entry.url {
                Some(url) => self.action(
                    format!("clip-{}", entry.i),
                    &format!("Open {} on Funkbild", entry.title),
                    move |s, tx| {
                        if tx.open_url(&url).is_err() {
                            s.error = "Unable to open Funkbild".into();
                        }
                    },
                ),
                None => row().center_y().px(10.),
            };
            let frame = frame.h(61.).gap(12.).child(picture).child(
                col()
                    .grow(1.)
                    .min_w(0.)
                    .gap(4.)
                    .child(self.label(entry.title).truncate())
                    .child(
                        row()
                            .gap(8.)
                            .child(txt(status, 12., 400., ink).min_w(0.).truncate())
                            .child(flex())
                            .child(self.small(entry.when)),
                    ),
            );
            row()
                .center_y()
                .child(frame.grow(1.).min_w(0.))
                .children(share.or_else(|| links.then(|| el().w(32.))))
        }))
    }
}
