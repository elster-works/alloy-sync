//! Recording folders and the choices made for each of them.
use super::primitives::{ButtonStyle, INSET, counted, flex, scroll_list, txt};
use super::{Palette, name, place};
use crate::{Command, State};
use rune::{El, TextEdit, Tx, col, el, row};
use std::path::Path;

/// Column widths, shared by the labels and the rows under them.
const COUNT: f32 = 64.;
const GAME: f32 = 190.;
const UPLOAD: f32 = 56.;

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
    /// A folder's name and location, with its actions at the end.
    pub(super) fn folder_heading(&self, title: &str, path: &Path) -> El {
        let name = txt(title, 15., 600., self.fg).min_w(0.).truncate_middle();
        let location = self
            .small(format!("in {}", place(path)))
            .min_w(0.)
            .shrink_by(4.)
            .truncate_middle();
        let heading = row().items_center().gap(8.).min_h(32.);
        if self.viewport.0 < 560. {
            heading.child(col().min_w(0.).shrink().gap(2.).child(name).child(location))
        } else {
            heading.child(name).child(location)
        }
    }

    pub(super) fn column(&self, title: &str) -> El {
        txt(title, 12., 500., self.faint)
    }

    pub(super) fn folders(&self, s: &State) -> El {
        if s.lib.roots.is_empty() && s.lib.downloads.is_none() {
            return self.no_folders(s);
        }
        let mut list = scroll_list("tree").gap(24.).pb(24.);
        if let Some(dir) = &s.lib.downloads {
            list = list.child(self.download_folder(s, dir).key("downloads-folder"));
        }
        let mut i = 0;
        for (index, root) in s.lib.roots.iter().enumerate() {
            let paused = s.lib.paused.contains(root);
            let path = root.clone();
            let remove = root.clone();
            let mut heading = self.folder_heading(&name(root), root.parent().unwrap_or(root));
            if paused {
                heading = heading.child(self.badge("Paused"));
            }
            let (action, title, style) = if paused {
                ("Resume", "Resume folder", ButtonStyle::Secondary)
            } else {
                ("Pause", "Pause folder", ButtonStyle::Quiet)
            };
            heading = heading
                .child(flex())
                .child(
                    self.button(format!("pause-{index}"), action, style, move |s, _| {
                        s.send(Command::Pause(path.clone(), !paused))
                    })
                    .label(title),
                )
                .child(
                    self.button(
                        format!("remove-{index}"),
                        "Remove",
                        ButtonStyle::Quiet,
                        move |s, _| s.removing = Some(remove.clone()),
                    )
                    .label("Remove folder from Sync"),
                );
            let stacked = self.viewport.0 < 500.;
            let (count_w, game_w) = if self.viewport.0 < 640. {
                (48., 140.)
            } else {
                (COUNT, GAME)
            };
            let labels = if stacked {
                row()
                    .h(32.)
                    .px(4.)
                    .gap(4.)
                    .center_y()
                    .child(self.column("Folder").pl(INSET).grow(1.))
                    .child(self.column("Upload").w(UPLOAD).align(rune::Align::Center))
            } else {
                row()
                    .h(32.)
                    .px(4.)
                    .gap(4.)
                    .center_y()
                    .child(self.column("Folder").pl(INSET).grow(1.))
                    .child(
                        self.column("Clips")
                            .w(count_w + INSET)
                            .pr(INSET)
                            .align(rune::Align::End),
                    )
                    .child(self.column("Game").w(game_w).pl(INSET))
                    .child(self.column("Upload").w(UPLOAD).align(rune::Align::Center))
            };
            let mut rows = vec![labels];
            for (p, n) in s
                .folders
                .range(root.clone()..)
                .take_while(|(p, _)| p.starts_with(root))
            {
                rows.push(self.folder_row(s, root, p, *n, i, stacked, count_w, game_w));
                i += 1;
            }
            list = list.child(
                col()
                    .key(format!("root-{}", root.display()))
                    .gap(6.)
                    .child(heading)
                    .child(self.block(rows)),
            );
        }
        if s.connected && s.lib.downloads.is_none() {
            list = list.child(self.offer_downloads());
        }
        let coverage = if self.viewport.0 < 480. {
            self.hint(self.coverage(s))
                .grow(1.)
                .min_w(0.)
                .shrink()
                .wrap()
        } else {
            self.hint(self.coverage(s)).grow(1.).min_w(0.).truncate()
        };
        col()
            .key("library")
            .grow(1.)
            .min_h(0.)
            .gap(12.)
            .child(row().center_y().gap(12.).child(coverage).child(self.button(
                "choose",
                "Add folder",
                ButtonStyle::Secondary,
                choose,
            )))
            .child(list)
    }

    /// Says what the Upload switches do, in terms of what they're set to.
    fn coverage(&self, s: &State) -> String {
        let dirs = || {
            s.folders
                .keys()
                .filter(|dir| s.lib.roots.iter().any(|r| dir.starts_with(r)))
        };
        let on = dirs()
            .filter(|dir| s.lib.rules.get(*dir).is_some_and(|rule| rule.enabled))
            .count();
        match (on, dirs().count()) {
            (0, 0) => "Add a folder with recordings to upload from it.".into(),
            (0, _) => "Turn on Upload for the folders you want on Funkbild.".into(),
            (on, all) => format!(
                "{on} of {} upload new recordings as private drafts. Open a folder to upload older ones.",
                counted(all, "folder", "folders")
            ),
        }
    }

    fn no_folders(&self, s: &State) -> El {
        let mut choices = if self.viewport.0 < 420. {
            col().w_full().max_w(240.).gap(8.)
        } else {
            row().gap(8.)
        }
        .child(self.button(
            "choose",
            "Choose recording folder",
            ButtonStyle::Primary,
            choose,
        ));
        if s.connected {
            choices = choices.child(self.button(
                "two-way",
                "Only download clips",
                ButtonStyle::Secondary,
                |s, _| s.navigate(crate::Page::TwoWay),
            ));
        }
        col().key("empty").grow(1.).center().gap(20.).child(
            self.empty(
                "Where do your recordings go?",
                "Choose the folder your recorder saves to. Nothing uploads until you turn on Upload for a folder inside it.",
            )
            .grow(0.),
        ).child(choices)
    }

    #[allow(clippy::too_many_arguments)]
    fn folder_row(
        &self,
        s: &State,
        root: &Path,
        p: &Path,
        n: usize,
        i: usize,
        stacked: bool,
        count_w: f32,
        game_w: f32,
    ) -> El {
        let paused = s.lib.paused.contains(root);
        let depth = p.strip_prefix(root).unwrap().components().count();
        let rule = s.lib.rules.get(p).cloned().unwrap_or_default();
        let on = rule.enabled;
        // Folders that upload read darker than the ones that don't.
        let ink = if on && !paused { self.fg } else { self.muted };
        let title = if depth == 0 {
            format!("Directly in {}", name(root))
        } else {
            name(p)
        };
        let indent = INSET + (depth.saturating_sub(1).min(if stacked { 3 } else { 5 }) * 16) as f32;
        let path = p.to_owned();
        let folder = self
            .action(
                format!("browse-{i}"),
                &format!("Browse {}", name(p)),
                move |s, _| s.browse(Some(path.clone()), 0),
            )
            .pl(indent)
            .child(
                txt(title, 13., 500., ink)
                    .grow(1.)
                    .min_w(0.)
                    .truncate_middle(),
            );
        let path = p.to_owned();
        let (game, color) = match rule.game {
            Some(game) => (game.name, ink),
            None => ("Choose game".into(), self.faint),
        };
        let pick = self.action(
            format!("game-{i}"),
            &format!("Game: {game}"),
            move |s, _| {
                s.picker = Some(path.clone());
                s.games.reset();
                s.query = TextEdit::new(name(&path));
            },
        );
        let path = p.to_owned();
        let toggle = self.switch(
            format!("toggle-{i}"),
            format!("Upload from {}", name(p)),
            on,
            paused,
            move |s| s.send(Command::Toggle(path.clone())),
        );
        if stacked {
            let folder = folder
                .h(28.)
                .child(txt(n.to_string(), 12., 400., self.faint));
            let pick = pick
                .h(26.)
                .pl(indent)
                .child(txt(game, 12., 400., color).grow(1.).min_w(0.).truncate());
            return row()
                .min_h(60.)
                .px(4.)
                .gap(4.)
                .center_y()
                .child(
                    col()
                        .grow(1.)
                        .min_w(0.)
                        .py(4.)
                        .gap(2.)
                        .child(folder)
                        .child(pick),
                )
                .child(el().w(UPLOAD).center().child(toggle));
        }
        let folder = folder.grow(1.).min_w(0.).h(36.).child(
            txt(n.to_string(), 13., 400., self.muted)
                .w(count_w)
                .align(rune::Align::End),
        );
        let pick = pick
            .w(game_w)
            .h(36.)
            .child(txt(game, 13., 500., color).grow(1.).min_w(0.).truncate());
        row()
            .h(44.)
            .px(4.)
            .gap(4.)
            .center_y()
            .child(folder)
            .child(pick)
            .child(el().w(UPLOAD).center().child(toggle))
    }

    pub(super) fn remove_panel(&self, path: &Path, index: usize) -> El {
        let root = path.to_owned();
        self.dialog("remove-panel", "Remove folder from Sync")
            .anchored_fit(
                format!("remove-{index}"),
                rune::Side::Bottom,
                rune::Align::End,
                6.,
            )
            .modal(true, |s: &mut State| s.removing = None)
            .w((self.viewport.0 - 24.).clamp(240., 322.))
            .padding(16.)
            .gap(6.)
            .child(
                txt(
                    format!("Remove {} from Sync?", name(path)),
                    15.,
                    600.,
                    self.fg,
                )
                .truncate_middle(),
            )
            .child(
                self.prose(
                    "Your recordings stay in the folder and uploaded clips stay on Funkbild.",
                ),
            )
            .child(
                row()
                    .mt(10.)
                    .gap(8.)
                    .justify_end()
                    .child(self.button("keep", "Cancel", ButtonStyle::Quiet, |s, _| {
                        s.removing = None
                    }))
                    .child(self.button(
                        "confirm-remove",
                        "Remove",
                        ButtonStyle::Danger,
                        move |s, _| {
                            s.removing = None;
                            s.send(Command::Remove(root.clone()));
                        },
                    )),
            )
    }
}
