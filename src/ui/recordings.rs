//! The recordings in one folder.
use super::clips::{amount, clip_time, clip_url, edited_title};
use super::primitives::{ButtonStyle, INSET, PAGE_GAP, SLOT, counted, flex, scroll_list, txt};
use super::{Palette, name};
use crate::{
    State,
    activity::{Outcome, Stage},
    files,
};
use rune::{El, col, row};
use std::path::Path;

/// Column widths, shared by the labels and the rows under them.
const RECORDED: f32 = 92.;
const SIZE: f32 = 64.;

/// Upload history belongs to an account, so nobody knows it while signed out.
fn unknown(s: &State) -> bool {
    s.can_reconnect() || s.sign_in.is_some()
}

impl Palette {
    pub(super) fn recordings(&self, s: &State, folder: &Path) -> El {
        let count = s.folder_files().len();
        let path = folder.to_owned();
        let heading = self.back_heading_to("back-folders", name(folder), |s, _| s.browse(None, 0));
        let open_folder = self.button(
            "open-folder",
            "Open folder",
            ButtonStyle::Secondary,
            move |s, tx| {
                if tx.open_path(&path).is_err() {
                    s.error = "Unable to open folder".into();
                }
            },
        );
        let pager = (count > files::PAGE_SIZE).then(|| {
            self.pager(s.file_page, count.div_ceil(files::PAGE_SIZE), |s, page| {
                s.browse(s.folder.clone(), page)
            })
        });
        let header = if let Some(pager) = pager {
            if self.viewport.0 < 520. {
                col().gap(8.).child(heading).child(
                    row()
                        .center_y()
                        .gap(8.)
                        .child(pager.ml(-9.))
                        .child(flex())
                        .child(open_folder),
                )
            } else {
                heading.child(flex()).child(pager).child(open_folder)
            }
        } else {
            heading.child(flex()).child(open_folder)
        };
        let mut page = col()
            .key("recordings")
            .grow(1.)
            .min_h(0.)
            .gap(PAGE_GAP)
            .child(header);
        let left = if s.connected { s.left_here().len() } else { 0 };
        if left > 0 {
            page = page.child(
                row()
                    .center_y()
                    .gap(12.)
                    .child(
                        self.hint(format!(
                            "{} on Funkbild.",
                            counted(left, "recording isn’t", "recordings aren’t")
                        ))
                        .grow(1.)
                        .min_w(0.)
                        .truncate(),
                    )
                    .child(self.button(
                        "upload-all",
                        "Upload all",
                        ButtonStyle::Secondary,
                        |s, _| s.uploading_all = true,
                    )),
            );
        }
        if count == 0 {
            return page.child(self.empty(
                "No recordings here",
                "MP4 files show up once your recorder saves them to this folder.",
            ));
        }
        let show_size = self.viewport.0 >= 660.;
        let show_recorded = self.viewport.0 >= 560.;
        let slot = if self.viewport.0 < 500. { 108. } else { SLOT };
        let status = if unknown(s) { "" } else { "On Funkbild" };
        let mut labels = row()
            .h(32.)
            .px(4.)
            .gap(12.)
            .center_y()
            .child(self.column("Recording").pl(INSET).grow(1.));
        if show_recorded {
            labels = labels.child(self.column("Recorded").w(RECORDED));
        }
        if show_size {
            labels = labels.child(self.column("Size").w(SIZE).align(rune::Align::End));
        }
        labels = labels.child(self.column(status).w(slot).pl(INSET));
        let mut rows = vec![labels];
        rows.extend(
            s.visible_files()
                .iter()
                .enumerate()
                .map(|(i, file)| self.recording(s, i, file, show_recorded, show_size, slot)),
        );
        page.child(
            scroll_list(format!("files-{}", s.file_page))
                .pb(24.)
                .child(self.block(rows)),
        )
    }

    fn recording(
        &self,
        s: &State,
        i: usize,
        file: &files::Recording,
        show_recorded: bool,
        show_size: bool,
        slot: f32,
    ) -> El {
        let filename = name(&file.path);
        // Every recording is an MP4, so its name needs no extension.
        let title = file.path.file_stem().unwrap_or_default().to_string_lossy();
        let remote = file.remote.as_ref();
        let meta = remote.and_then(|r| s.metadata.get(&r.id));
        let clip = meta.and_then(|m| m.clip.as_ref());
        let active = s.progress.as_ref().filter(|job| job.path == file.path);
        let missing = remote.is_some() && meta.is_some_and(|m| m.unavailable);
        let mut words = col().grow(1.).min_w(0.).gap(3.).child(
            self.label(title)
                .truncate_middle()
                .help_when_truncated(&filename),
        );
        let entry = s.upload_entry(&file.path);
        let stage = entry.map(|entry| s.stage(entry));
        // The second line only says what the other columns can't.
        if let Some(Outcome::Failed(why)) = entry.map(|e| &e.outcome)
            && stage == Some(Stage::Failed)
        {
            words = words.child(
                txt(why, 12., 400., self.trouble)
                    .truncate()
                    .help_when_truncated(why),
            );
        } else if missing {
            words = words.child(self.small("No longer on Funkbild").truncate());
        } else if let Some(title) = edited_title(&file.path, clip) {
            words = words.child(self.small(title).truncate());
        }
        let show_thumb = self.viewport.0 >= 440.;
        let (thumb_w, thumb_h) = if self.viewport.0 < 560. {
            (64., 36.)
        } else {
            (80., 45.)
        };
        let path = file.path.clone();
        let mut local = self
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
            .h(if show_thumb { 56. } else { 48. })
            .gap(12.);
        if show_thumb {
            local = local.child(
                self.picture(s, &file.path, Some(file.stamp))
                    .size(thumb_w, thumb_h),
            );
        }
        local = local.child(words);
        if show_recorded {
            let recorded = clip_time(file.stamp.modified.into(), time::OffsetDateTime::now_utc());
            local = local.child(txt(recorded, 13., 400., self.muted).w(RECORDED));
        }
        if show_size {
            local = local.child(
                txt(amount(file.stamp.size), 13., 400., self.muted)
                    .w(SIZE)
                    .align(rune::Align::End),
            );
        }
        let words = |t: &str, ink| {
            row()
                .w(slot)
                .pl(INSET)
                .child(txt(t, 13., 500., ink).truncate())
        };
        let state = match remote {
            _ if active.is_some() => words(active.map_or("", |job| job.phase.label()), self.fg),
            None if unknown(s) => words("", self.faint),
            None if stage == Some(Stage::Queued) => row().w(slot).child(self.pending("Queued")),
            None if s.connected => {
                let path = file.path.clone();
                let (title, style) = if stage == Some(Stage::Failed) {
                    ("Retry", ButtonStyle::Secondary)
                } else {
                    ("Upload", ButtonStyle::Quiet)
                };
                row().w(slot).child(self.button(
                    format!("upload-{i}"),
                    title,
                    style,
                    move |s, _| s.upload(vec![path.clone()]),
                ))
            }
            None => words("Not uploaded", self.faint),
            Some(remote) if missing => {
                if s.reuploads.contains(&remote.id) {
                    row().w(slot).child(self.pending("Queued"))
                } else if s.connected {
                    row()
                        .w(slot)
                        .child(self.reupload(i, &file.path, &remote.id))
                } else {
                    words("", self.faint)
                }
            }
            Some(remote) => {
                let status = Palette::clip_status(meta).unwrap_or("Synced");
                match clip_url(&s.lib.instance, remote, meta) {
                    Some(url) => self.open_clip(format!("remote-{i}"), status, url).w(slot),
                    None => words(status, self.muted),
                }
            }
        };
        row()
            .h(if show_thumb { 64. } else { 56. })
            .px(4.)
            .gap(12. - INSET)
            .center_y()
            .child(local)
            .child(state)
    }
    /// A folder can hold years of footage, so say how much before sending it.
    pub(super) fn upload_all_panel(&self, s: &State) -> El {
        let left = s.left_here();
        let size = left.iter().map(|(_, size)| size).sum();
        self.dialog("upload-all-panel", "Upload every recording here")
            .anchored_fit("upload-all", rune::Side::Bottom, rune::Align::End, 6.)
            .modal(true, |s: &mut State| s.uploading_all = false)
            .w((self.viewport.0 - 24.).clamp(240., 322.))
            .padding(16.)
            .gap(6.)
            .child(txt(
                format!("Upload {}?", counted(left.len(), "recording", "recordings")),
                15.,
                600.,
                self.fg,
            ))
            .child(self.prose(format!(
                "{} in total. They arrive as private drafts, after anything you record in the meantime.",
                amount(size)
            )))
            .child(
                row()
                    .mt(10.)
                    .gap(8.)
                    .justify_end()
                    .child(
                        self.button("keep-local", "Cancel", ButtonStyle::Quiet, |s, _| {
                            s.uploading_all = false
                        }),
                    )
                    .child(self.button(
                        "confirm-upload-all",
                        "Upload",
                        ButtonStyle::Primary,
                        |s, _| {
                            s.uploading_all = false;
                            let paths = s.left_here().into_iter().map(|(path, _)| path);
                            s.upload(paths.collect());
                        },
                    )),
            )
    }
}
