use super::clips::{clip_url, recent_title};
use super::icons::{ARROW, CLIP};
use super::primitives::{scroll_list, txt};
use super::{Palette, name};
use crate::{State, recent};
use rune::{El, col, icon, row};

impl Palette {
    pub(super) fn recent(&self, s: &State, compact: bool) -> El {
        let mut list = scroll_list("history");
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
            let (status, color) = self.clip_status(meta);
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
}
