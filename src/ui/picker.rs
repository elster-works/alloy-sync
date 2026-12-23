//! Search for the game a folder's clips belong to.
use super::icons::{CHECK, SEARCH};
use super::primitives::{ButtonStyle, FORM, PAGE_GAP, flex, scroll_list, txt};
use super::{Palette, name};
use crate::{Command, Game, State, games};
use rune::{El, Tx, col, el, icon, row};
use std::path::Path;

fn search_games(s: &mut State, _: &mut Tx) {
    if s.connected && s.picker.is_some() && !s.games.searching {
        s.games.search(&s.query.text, true);
    }
}

impl Palette {
    pub(super) fn picker(&self, s: &State, p: &Path) -> El {
        let mut page = col()
            .key("picker")
            .grow(1.)
            .min_h(0.)
            .max_w(FORM)
            .gap(PAGE_GAP);
        let linked = s.lib.rules.get(p).and_then(|rule| rule.game.as_ref());
        let mut header = self
            .back_heading_to("back", format!("Game for {}", name(p)), |s, _| {
                s.picker = None
            })
            .child(flex());
        if !s.games.resolving && linked.is_some() {
            let path = p.to_owned();
            header = header.child(self.button(
                "unlink",
                "Clear game",
                ButtonStyle::Secondary,
                move |s, _| {
                    s.send(Command::Link(path.clone(), None));
                    s.picker = None;
                },
            ));
        }
        page = page.child(header);
        if s.games.resolving {
            return page.child(self.hint("Adding the game to Funkbild"));
        }
        if !s.connected {
            return page.child(
                self.button(
                    "signin",
                    "Sign in to search games",
                    ButtonStyle::Primary,
                    |s, tx| {
                        s.account_open = true;
                        tx.focus("url", false);
                    },
                )
                .self_start(),
            );
        }
        page = page.child(
            row()
                .child(
                    self.field(
                        "query",
                        "Game name",
                        "Search for a game",
                        &s.query,
                        |s| &mut s.query,
                        search_games,
                    )
                    .pl(36.),
                )
                .child(
                    el().absolute(12., 12.)
                        .child(icon(&SEARCH, 16.).color(self.faint)),
                ),
        );
        let results = scroll_list("results").pb(24.);
        if s.games.searching {
            return page.child(results.child(self.hint("Searching")));
        }
        if let Some(message) = s.games.results.warning {
            return page.child(results.child(self.notice("search-warning", message)));
        }
        let hits = &s.games.results.hits;
        if hits.is_empty() {
            return page.child(if s.query.text.trim().is_empty() {
                results
            } else {
                results.child(self.hint("No game with that name. Try fewer words."))
            });
        }
        let mut rows: Vec<El> = hits
            .iter()
            .take(s.games.visible)
            .enumerate()
            .map(|(i, hit)| {
                use games::GameId;
                let game = hit.clone();
                let path = p.to_owned();
                let mut item = self
                    .action(format!("result-{i}"), &hit.name, move |s, _| {
                        match &game.id {
                            GameId::Local(id) => {
                                s.send(Command::Link(
                                    path.clone(),
                                    Some(Game {
                                        id: id.clone(),
                                        name: game.name.clone(),
                                    }),
                                ));
                                s.picker = None;
                            }
                            GameId::SteamGridDb(id) => s.games.resolve(*id),
                        }
                    })
                    .h(44.)
                    .px(14.)
                    .radius(0.)
                    .child(self.label(&hit.name).min_w(0.).truncate());
                if let Some(year) = hit.release_date.as_deref().and_then(|d| d.get(..4)) {
                    item = item.child(txt(year, 13., 400., self.faint));
                }
                item = item.child(flex());
                match &hit.id {
                    GameId::SteamGridDb(_) => item.child(self.small("From SteamGridDB")),
                    GameId::Local(id) if linked.is_some_and(|game| game.id == *id) => {
                        item.child(icon(&CHECK, 16.).color(self.fg))
                    }
                    GameId::Local(_) => item,
                }
            })
            .collect();
        if hits.len() > s.games.visible {
            rows.push(
                self.action("more-games", "Show more", |s, _| s.games.visible += 6)
                    .h(44.)
                    .px(14.)
                    .radius(0.)
                    .child(txt("Show more", 13., 600., self.muted)),
            );
        }
        page.child(results.child(self.block(rows)))
    }
}
