use super::clips::{amount, clip_url, edited_title};
use super::icons::{ARROW, CLIP, FOLDER};
use super::primitives::{ButtonStyle, PAGE_GAP, SLOT, flex, scroll_list, txt};
use super::{Palette, name};
use crate::{State, files};
use rune::{El, col, icon, row};
use std::path::Path;

impl Palette {
    pub(super) fn recordings(&self, s: &State, folder: &Path) -> El {
        let count = s.folder_files().len();
        let path = folder.to_owned();
        let mut header = self
            .back_heading_to("back-folders", name(folder), |s, _| s.browse(None, 0))
            .child(self.hint(format!(
                "{count} {}",
                if count == 1 { "clip" } else { "clips" }
            )))
            .child(flex());
        if count > files::PAGE_SIZE {
            header = header.child(self.pager(
                s.file_page,
                count.div_ceil(files::PAGE_SIZE),
                |s, page| s.browse(s.folder.clone(), page),
            ));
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
                .child(self.empty(&CLIP, "No recordings in this folder"));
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
            let active = s.progress.as_ref().filter(|job| job.path == file.path);
            let missing = remote.is_some() && meta.is_some_and(|m| m.unavailable);
            // The status reads like Recent clips. Actions keep the trailing slot.
            let (status, color) = if let Some(job) = active {
                (job.phase.label(), self.accent)
            } else if remote.is_some() {
                self.clip_status(meta)
            } else if !s.can_reconnect() && s.sign_in.is_none() {
                ("Local only", self.muted)
            } else {
                ("", self.muted)
            };
            let mut detail = row().min_w(0.).center_y().child(txt(
                amount(file.stamp.size),
                12.,
                400.,
                self.muted,
            ));
            if !status.is_empty() {
                detail = detail
                    .child(txt(" · ", 12., 400., self.muted))
                    .child(txt(status, 12., 400., color));
            }
            if let Some(title) = edited_title(&file.path, clip) {
                detail = detail.child(txt(" · ", 12., 400., self.muted)).child(
                    txt(title, 12., 400., self.muted)
                        .min_w(0.)
                        .shrink_by(1.)
                        .truncate(),
                );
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
                        .child(detail),
                );
            let mut entry = row().min_h(80.).gap(16.).pr(12.).center_y().child(local);
            if active.is_none()
                && let Some(remote) = remote
            {
                if missing {
                    if s.reuploads.contains(&remote.id) {
                        entry = entry.child(self.pending("Queued"));
                    } else if s.connected {
                        entry = entry.child(self.reupload(i, &file.path, &remote.id));
                    }
                } else if let Some(url) = clip_url(&s.lib.instance, remote, meta) {
                    entry = entry.child(
                        self.action(format!("remote-{i}"), "Open on Alloy", move |s, tx| {
                            if tx.open_url(&url).is_err() {
                                s.error = "Unable to open Alloy".into();
                            }
                        })
                        .w(SLOT)
                        .center()
                        .child(txt("Open on Alloy", 13., 500., self.accent))
                        .child(icon(&ARROW, 15.).color(self.accent)),
                    );
                }
            }
            list = list.child(entry);
        }
        col()
            .key("recordings")
            .grow(1.)
            .min_h(0.)
            .gap(PAGE_GAP)
            .child(header)
            .child(list)
    }
}
