use super::clips::{clip_time, clip_url, recent_title};
use super::icons::{ARROW, CLIP};
use super::primitives::{scroll_list, txt};
use super::{Palette, name};
use crate::{State, recent};
use rune::{El, col, icon, row};
use time::OffsetDateTime;

impl Palette {
    pub(super) fn recent(&self, s: &State, compact: bool) -> El {
        let mut list = scroll_list("history");
        let mut rows = s.recent_rows(compact).peekable();
        if rows.peek().is_none() && s.progress.is_none() {
            if compact && s.sign_in.is_some() {
                return list;
            }
            return list.center().child(self.empty(
                &CLIP,
                if s.sign_in.is_some() {
                    "Waiting for sign-in"
                } else if s.can_reconnect() {
                    "Sign in to see recent clips"
                } else if s.recent.is_empty() {
                    "No clips synced yet"
                } else {
                    "No recent clips"
                },
            ));
        }
        let now = OffsetDateTime::now_utc();
        while let Some((i, item)) = rows.next() {
            let meta = s.metadata.get(&item.remote.id);
            let clip = meta.and_then(|m| m.clip.as_ref());
            let posted = clip.and_then(recent::Clip::posted_at).or(item.posted_at);
            let time = clip_time(posted.unwrap_or_else(|| item.synced.into()), now, compact);
            let title = recent_title(&item.path, clip);
            let game = match clip {
                Some(c) => c.game_name().unwrap_or_default().to_owned(),
                None => item.path.parent().map(name).unwrap_or_default(),
            };
            let local = s.has_local_file(item);
            let remote_only = !local
                && clip.is_some_and(|c| c.status == recent::Status::Ready)
                && !meta.is_some_and(|m| m.unavailable);
            let (status, color) = if remote_only {
                ("On Alloy only", self.muted)
            } else {
                self.clip_status(meta)
            };
            // The compact row has room for a status and a complete date.
            // Leave game names and failure details to the full window.
            let subtitle = match clip {
                _ if compact => "",
                Some(c)
                    if c.status == recent::Status::Failed
                        && !meta.is_some_and(|m| m.unavailable) =>
                {
                    c.failure_reason.as_deref().unwrap_or(&game)
                }
                _ => &game,
            };
            let detail = self.clip_detail(&title, subtitle);
            let detail = detail.child(txt(status, 12., 400., color)).child(txt(
                if !compact && posted.is_none() && status != "Synced" {
                    if time == "Just now" {
                        " · Synced just now".to_owned()
                    } else {
                        format!(" · Synced {time}")
                    }
                } else {
                    format!(" · {time}")
                },
                12.,
                400.,
                self.muted,
            ));
            let url = clip_url(&s.lib.instance, &item.remote, meta);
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
                if !compact && s.connected && remote_only && s.lib.downloads.is_some() {
                    entry = row()
                        .min_h(76.)
                        .gap(16.)
                        .pr(12.)
                        .center_y()
                        .child(entry.grow(1.).min_w(0.).shrink_by(1.))
                        .child(self.restore(s, i, &item.remote.id));
                }
            } else if !compact && s.connected && meta.is_some_and(|m| m.unavailable) && local {
                entry = entry.child(if s.reuploads.contains(&item.remote.id) {
                    self.pending(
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
}
