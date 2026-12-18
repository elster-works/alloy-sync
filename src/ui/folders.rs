use super::icons::{CLIP, DOWN, FOLDER, PAUSE, PLAY, PLUS, RIGHT, TRASH};
use super::primitives::{ButtonStyle, PAGE_GAP, flex, scroll_list, txt};
use super::{Palette, name};
use crate::{Command, State};
use rune::{El, TextEdit, Tx, col, el, icon, row};
use std::path::Path;

fn choose(s: &mut State, _: &mut Tx) {
    if let Some(worker) = s.worker.clone() {
        std::thread::spawn(move || {
            if let Some(p) = rfd::FileDialog::new()
                .set_title("Choose your recording folder")
                .pick_folder()
            {
                worker.send(Command::Root(p))
            }
        });
    }
}

impl Palette {
    pub(super) fn folders(&self, s: &State) -> El {
        if s.lib.roots.is_empty() && s.lib.downloads.is_none() {
            let mut empty = col()
                .key("empty")
                .grow(1.)
                .center()
                .gap(16.)
                .child(icon(&FOLDER, 40.).color(self.accent))
                .child(
                    self.hint(
                        "Choose a folder, then turn on uploads to send MP4s as private drafts.",
                    )
                    .wrap(),
                )
                .child(
                    self.button(
                        "choose",
                        "Choose recording folder",
                        ButtonStyle::Primary,
                        &PLUS,
                        choose,
                    )
                    .h(40.),
                );
            if s.connected {
                empty = empty.child(self.setup_downloads());
            }
            return empty;
        }
        let mut list = scroll_list("tree").gap(PAGE_GAP);
        if let Some(dir) = &s.lib.downloads {
            list = list.child(self.download_folder(s, dir).key("downloads-folder"));
        }
        let mut i = 0;
        for (index, root) in s.lib.roots.iter().enumerate() {
            let paused = s.lib.paused.contains(root);
            let path = root.clone();
            let remove = root.clone();
            let (title, symbol) = if paused {
                ("Resume folder", &PLAY)
            } else {
                ("Pause folder", &PAUSE)
            };
            let mut title_line = row()
                .center_y()
                .gap(8.)
                .child(txt(name(root), 15., 600., self.fg).min_w(0.).elide_middle());
            if paused {
                title_line = title_line.child(self.badge("Paused"));
            }
            let mut group = col()
                .border(1., self.border)
                .radius(12.)
                .fill(self.surface)
                .child(
                    row()
                        .center_y()
                        .min_h(70.)
                        .pl(16.)
                        .pr(12.)
                        .gap(10.)
                        .child(
                            el().size(38., 38.)
                                .center()
                                .radius(10.)
                                .fill(self.accent.alpha(0.12))
                                .child(icon(&FOLDER, 21.).color(self.accent)),
                        )
                        .child(
                            col().grow(1.).min_w(0.).gap(4.).child(title_line).child(
                                self.hint(root.parent().unwrap_or(root).display().to_string())
                                    .elide_middle(),
                            ),
                        )
                        .child(
                            self.action(format!("pause-{index}"), title, move |s, _| {
                                s.send(Command::Pause(path.clone(), !paused))
                            })
                            .child(icon(symbol, 16.).color(if paused {
                                self.accent
                            } else {
                                self.muted
                            }))
                            .child(txt(
                                title,
                                13.,
                                500.,
                                if paused { self.accent } else { self.fg },
                            )),
                        )
                        .child(self.ghost_icon(
                            format!("remove-{index}"),
                            "Remove folder from Sync",
                            &TRASH,
                            17.,
                            move |s, _| s.removing = Some(remove.clone()),
                        )),
                );
            for (p, n) in s
                .folders
                .range(root.clone()..)
                .take_while(|(p, _)| p.starts_with(root))
            {
                group = group
                    .child(self.line())
                    .child(self.folder_row(s, root, p, *n, i));
                i += 1;
            }
            list = list.child(group.key(format!("root-{}", root.display())));
        }
        let mut header = row()
            .center_y()
            .gap(10.)
            .child(self.heading(if s.lib.downloads.is_some() {
                "Sync folders"
            } else {
                "Recording folders"
            }))
            .child(flex());
        if s.connected && s.lib.downloads.is_none() {
            header = header.child(self.setup_downloads());
        }
        col()
            .key("library")
            .grow(1.)
            .min_h(0.)
            .gap(PAGE_GAP)
            .child(header.child(self.button(
                "choose",
                "Add folder",
                ButtonStyle::Secondary,
                &PLUS,
                choose,
            )))
            .child(list)
    }

    fn folder_row(&self, s: &State, root: &Path, p: &Path, n: usize, i: usize) -> El {
        let paused = s.lib.paused.contains(root);
        let depth = p.strip_prefix(root).unwrap().components().count();
        let rule = s.lib.rules.get(p).cloned().unwrap_or_default();
        let on = rule.enabled;
        let color = if on && !paused {
            self.accent
        } else {
            self.muted
        };
        let path = p.to_owned();
        let game = rule
            .game
            .map(|g| g.name)
            .unwrap_or_else(|| "Link game".into());
        let pick = self
            .action(format!("game-{i}"), &game, move |s, _| {
                s.picker = Some(path.clone());
                s.games.reset();
                s.query = TextEdit::new(name(&path));
            })
            .w(170.)
            .px(8.)
            .child(txt(game, 13., 500., color).grow(1.).min_w(0.).single_line())
            .child(icon(&DOWN, 14.).color(self.muted));
        let path = p.to_owned();
        let toggle = self.switch(
            format!("toggle-{i}"),
            format!("Sync {}", name(p)),
            on,
            paused,
            move |s| s.send(Command::Toggle(path.clone())),
        );
        let count = format!("{n} {}", if n == 1 { "clip" } else { "clips" });
        let path = p.to_owned();
        let mut folder = self
            .action(
                format!("browse-{i}"),
                &format!("Browse {}", name(p)),
                move |s, _| {
                    s.browse(Some(path.clone()), 0);
                },
            )
            .grow(1.)
            .min_w(0.)
            .center_y()
            .gap(10.)
            .pl(12. + (depth.saturating_sub(1).min(5) * 16) as f32)
            .child(icon(if depth == 0 { &CLIP } else { &FOLDER }, 17.).color(color));
        if depth == 0 {
            folder = folder.child(
                self.label(format!("{count} in this folder"))
                    .min_w(0.)
                    .single_line(),
            );
        } else {
            folder = folder
                .child(
                    self.label(name(p))
                        .min_w(0.)
                        .shrink_by(1.)
                        .truncate_middle(),
                )
                .child(self.hint(count));
        }
        folder = folder.child(icon(&RIGHT, 14.).color(self.muted));
        let entry = row()
            .min_h(50.)
            .pl(6.)
            .pr(18.)
            .gap(18.)
            .center_y()
            .child(folder);
        entry.child(pick).child(toggle)
    }

    pub(super) fn remove_panel(&self, path: &Path, index: usize) -> El {
        let root = path.to_owned();
        let red = self.danger;
        self.dialog("remove-panel", "Remove folder from Sync")
            .anchored_fit(
                format!("remove-{index}"),
                rune::Side::Bottom,
                rune::Align::End,
                6.,
            )
            .modal(true, |s: &mut State| s.removing = None)
            .w(322.)
            .padding(16.)
            .gap(10.)
            .child(
                txt(
                    format!("Remove {} from Sync?", name(path)),
                    15.,
                    600.,
                    self.fg,
                )
                .elide_middle(),
            )
            .child(self.hint("Local files and uploaded clips will stay in place."))
            .child(
                row()
                    .gap(6.)
                    .child(flex())
                    .child(
                        self.action("keep", "Cancel", |s, _| s.removing = None)
                            .child(self.label("Cancel")),
                    )
                    .child(
                        self.action("confirm-remove", "Remove", move |s, _| {
                            s.removing = None;
                            s.send(Command::Remove(root.clone()));
                        })
                        .fill(red.alpha(0.14))
                        .child(txt("Remove", 13., 600., red)),
                    ),
            )
    }
}
