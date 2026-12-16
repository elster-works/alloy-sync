use super::clips::{amount, clip_url, edited_title};
use super::icons::{ARROW, CLIP, FOLDER, LEFT, RIGHT};
use super::primitives::{ButtonStyle, flex, scroll_list, txt};
use super::{Palette, name};
use crate::{State, files};
use rune::{El, col, el, icon, row};
use std::path::Path;

impl Palette {
    pub(super) fn recordings(&self, s: &State, folder: &Path) -> El {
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
            ButtonStyle::Secondary,
            &FOLDER,
            move |s, tx| {
                if tx.open_path(&path).is_err() {
                    s.error = "Unable to open folder".into();
                }
            },
        ));
        let mut list = scroll_list(format!("files-{}", s.file_page));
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
            if let Some(title) = edited_title(&file.path, clip) {
                detail.push_str(" · ");
                detail.push_str(title);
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
                } else if let Some(url) = clip_url(&s.lib.instance, remote, meta) {
                    let (status, color) = self.clip_status(meta);
                    entry = entry.child(txt(status, 13., 400., color)).child(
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
}
