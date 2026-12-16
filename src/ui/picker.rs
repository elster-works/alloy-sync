use super::icons::{ARROW, CLOSE, MINI, SERVER};
use super::primitives::{ButtonStyle, flex, scroll_list, txt};
use super::{Palette, name};
use crate::{Command, Game, State, games};
use rune::{El, Tx, col, row};
use std::path::Path;

fn search_games(s: &mut State, _: &mut Tx) {
    if s.connected && s.picker.is_some() && !s.games.searching {
        s.games.search(&s.query.text, true);
    }
}

impl Palette {
    pub(super) fn picker(&self, s: &State, p: &Path) -> El {
        let mut c = col()
            .key("picker")
            .grow(1.)
            .min_h(0.)
            .gap(14.)
            .child(txt(format!("Game for {}", name(p)), 18., 600., self.fg).single_line());
        if s.games.resolving {
            return c.child(self.hint("Linking game…"));
        }
        if s.connected {
            c = c.child(
                row()
                    .center_y()
                    .gap(12.)
                    .child(self.field(
                        "query",
                        "Game name",
                        "Game name",
                        &s.query,
                        |s| &mut s.query,
                        search_games,
                    ))
                    .child(
                        self.button(
                            "search",
                            "Search",
                            ButtonStyle::Primary,
                            &ARROW,
                            search_games,
                        )
                        .h(41.),
                    ),
            );
        }
        let mut results = scroll_list("results");
        if !s.connected {
            results = results.child(self.button(
                "signin",
                "Connect to search games",
                ButtonStyle::Secondary,
                &SERVER,
                |s, tx| {
                    s.account_open = true;
                    tx.focus("url", false);
                },
            ))
        }
        if s.games.searching {
            results = results.child(self.hint("Searching…"));
        } else if let Some(message) = s.games.results.warning {
            results = results.child(txt(message, 13., 400., self.warning));
        } else if s.connected && !s.query.text.trim().is_empty() && s.games.results.hits.is_empty()
        {
            results = results.child(self.hint("No matching games"));
        }
        for (i, hit) in s
            .games
            .results
            .hits
            .iter()
            .take(s.games.visible)
            .enumerate()
        {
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
                .child(self.label(&hit.name).min_w(0.).single_line());
            if let Some(year) = hit.release_date.as_deref().and_then(|d| d.get(..4)) {
                item = item.child(self.hint(year));
            }
            if matches!(hit.id, GameId::SteamGridDb(_)) {
                item = item.child(flex()).child(self.hint("SteamGridDB"));
            }
            results = results.child(item);
        }
        if s.games.results.hits.len() > s.games.visible {
            results = results.child(
                self.action("more-games", "Show more", |s, _| s.games.visible += 6)
                    .child(self.hint("Show more")),
            );
        }
        let mut actions = row().gap(12.).child(self.button(
            "back",
            "Cancel",
            ButtonStyle::Secondary,
            &CLOSE,
            |s, _| s.picker = None,
        ));
        if s.lib.rules.get(p).is_some_and(|r| r.game.is_some()) {
            let path = p.to_owned();
            actions = actions.child(self.button(
                "unlink",
                "Remove link",
                ButtonStyle::Secondary,
                &MINI,
                move |s, _| {
                    s.send(Command::Link(path.clone(), None));
                    s.picker = None;
                },
            ));
        }
        c.child(results).child(actions)
    }
}
