use crate::{State, api::Api, library::Game, worker::Command};
use anyhow::{Result, ensure};
use serde::Deserialize;
use std::{collections::HashSet, sync::mpsc, time::Duration};

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum GameId {
    Local(String),
    SteamGridDb(u32),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub id: GameId,
    pub name: String,
    pub release_date: Option<String>,
    steamgriddb_id: Option<u32>,
    verified: Option<bool>,
    types: Option<Vec<String>>,
}

fn normalized(name: &str) -> String {
    let folded: String = icu_normalizer::DecomposingNormalizer::new_nfkd()
        .normalize_iter(name.chars().filter(|c| !matches!(c, '™' | '®' | '©')))
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .collect();
    folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

impl Hit {
    fn rank(&self, query: &str) -> i32 {
        let name = normalized(&self.name);
        let score = if name == query {
            1000
        } else if name.starts_with(query) {
            600
        } else if name.contains(query) {
            250
        } else {
            0
        };
        if matches!(self.id, GameId::Local(_)) {
            return score + 140;
        }
        let has = |kind: &str| {
            self.types
                .iter()
                .flatten()
                .any(|t| t.eq_ignore_ascii_case(kind))
        };
        score + 80 * i32::from(self.verified.unwrap_or(false)) + 40 * i32::from(has("game"))
            - 160 * i32::from(has("dlc") || has("demo") || has("mod"))
    }
}

#[derive(Default)]
pub struct Results {
    pub hits: Vec<Hit>,
    pub warning: Option<&'static str>,
}

impl Results {
    pub fn merge(query: &str, local: Result<Vec<Hit>>, catalog: Result<Vec<Hit>>) -> Result<Self> {
        for failure in [local.as_ref().err(), catalog.as_ref().err()]
            .into_iter()
            .flatten()
        {
            if failure.is::<crate::api::SessionExpired>() {
                return Err(crate::api::SessionExpired.into());
            }
        }
        let warning = match (local.is_err(), catalog.is_err()) {
            (false, false) => None,
            (true, false) => Some("Couldn’t load local games"),
            (false, true) => Some("Couldn’t reach SteamGridDB"),
            (true, true) => Some("Couldn’t search games"),
        };
        let mut hits = local.unwrap_or_default();
        let mut known: HashSet<_> = hits.iter().filter_map(|g| g.steamgriddb_id).collect();
        hits.extend(
            catalog
                .unwrap_or_default()
                .into_iter()
                .filter(|g| match g.id {
                    GameId::SteamGridDb(id) => known.insert(id),
                    GameId::Local(_) => false,
                }),
        );
        let query = normalized(query);
        hits.sort_by_cached_key(|g| std::cmp::Reverse(g.rank(&query)));
        Ok(Self { hits, warning })
    }
}

pub enum Request {
    Search(String),
    Resolve(u32),
}

#[derive(Default)]
pub struct Picker {
    pub sender: Option<mpsc::Sender<(u64, Request)>>,
    last: Option<String>,
    serial: u64,
    pub results: Results,
    pub searching: bool,
    pub resolving: bool,
    pub visible: usize,
}

impl Picker {
    pub fn reset(&mut self) {
        self.serial += 1;
        self.visible = 6;
        self.last = None;
        self.results = Results::default();
        self.searching = false;
        self.resolving = false;
    }
    fn send(&mut self, request: Request) {
        self.serial += 1;
        if !self
            .sender
            .as_ref()
            .is_some_and(|tx| tx.send((self.serial, request)).is_ok())
        {
            self.searching = false;
            self.resolving = false;
            self.results.warning = Some("Game search is unavailable");
        }
    }
    pub fn search(&mut self, query: &str, force: bool) -> bool {
        let query = query.trim();
        if self.resolving || (!force && self.last.as_deref() == Some(query)) {
            return false;
        }
        let cancel_pending = self.searching && query.is_empty();
        self.reset();
        self.last = Some(query.to_owned());
        if !query.is_empty() || cancel_pending {
            self.searching = !query.is_empty();
            self.send(Request::Search(query.to_owned()));
        }
        true
    }
    pub fn resolve(&mut self, id: u32) {
        self.resolving = true;
        self.send(Request::Resolve(id));
    }
}

fn next_request(rx: &mpsc::Receiver<(u64, Request)>) -> Option<(u64, Request)> {
    let mut job = rx.recv().ok()?;
    while matches!(job.1, Request::Search(_)) {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(next) => job = next,
            Err(mpsc::RecvTimeoutError::Disconnected) => return None,
            Err(mpsc::RecvTimeoutError::Timeout) => break,
        }
    }
    Some(job)
}

// One search thread per signed-in session. New keystrokes replace queued searches
// without interrupting the upload worker's multipart checkpoints.
pub fn start(api: Api, app: rune::AppHandle<State>) {
    let (tx, rx) = mpsc::channel();
    app.update(move |s, _| {
        s.games.reset();
        s.games.sender = Some(tx);
    });
    std::thread::spawn(move || {
        while let Some((serial, request)) = next_request(&rx) {
            let response = match request {
                Request::Search(q) => api.search_games(&q).map(Reply::Matches),
                Request::Resolve(id) => api.resolve_game(id).map(Reply::Resolved),
            };
            app.update(move |s, _| {
                let Some(path) = s.picker.clone() else { return };
                if serial != s.games.serial || !s.connected {
                    return;
                }
                s.games.searching = false;
                s.games.resolving = false;
                match response {
                    Ok(Reply::Matches(results)) => s.games.results = results,
                    Ok(Reply::Resolved(game)) => {
                        s.send(Command::Link(path, Some(game)));
                        s.picker = None;
                    }
                    Err(e) if e.is::<crate::api::SessionExpired>() => s.send(Command::Expired),
                    Err(_) => s.games.results.warning = Some("Couldn’t add game. Try again."),
                }
            });
        }
    });
}
enum Reply {
    Matches(Results),
    Resolved(Game),
}

pub fn validate_source(hits: Vec<Hit>, local: bool) -> Result<Vec<Hit>> {
    ensure!(
        hits.iter()
            .all(|h| matches!(h.id, GameId::Local(_)) == local),
        "Invalid game search response"
    );
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rapid_typing_coalesces_and_clear_invalidates_old_results() {
        let (tx, rx) = mpsc::channel();
        let mut picker = Picker {
            sender: Some(tx),
            ..Default::default()
        };
        for q in ["Con", "Control", "Control Resonant"] {
            assert!(picker.search(q, false));
        }
        assert!(!picker.search("Control Resonant", false));
        let (serial, Request::Search(q)) = next_request(&rx).unwrap() else {
            panic!()
        };
        assert_eq!(q, "Control Resonant");
        assert_eq!(serial, picker.serial);
        picker.search("", false);
        assert_ne!(serial, picker.serial);
        assert!(!picker.searching);
        assert!(matches!(rx.try_recv(),Ok((_,Request::Search(q))) if q.is_empty()));
    }

    #[test]
    fn exact_matches_win_and_local_games_replace_catalog_duplicates() {
        let local = serde_json::from_value(json!([
            {"id":"local","name":"Control Ultimate Edition","steamgriddbId":28601}
        ]))
        .unwrap();
        let catalog = serde_json::from_value(json!([
            {"id":28601,"name":"Control Ultimate Edition"},
            {"id":123,"name":"CONTROL Resonant Demo","types":["demo"]},
            {"id":5512140,"name":"CONTROL Resonant","types":null,"verified":null}
        ]))
        .unwrap();
        let results = Results::merge("control resonant", Ok(local), Ok(catalog)).unwrap();
        assert_eq!(results.hits.len(), 3);
        assert!(matches!(results.hits[0].id, GameId::SteamGridDb(5512140)));
        assert!(
            results
                .hits
                .iter()
                .any(|g| matches!(g.id, GameId::Local(_)))
        );
        assert_eq!(normalized("Pokémon®: X"), "pokemon x");
    }

    #[test]
    fn local_search_survives_catalog_outages_but_not_expired_sessions() {
        let local = serde_json::from_value(json!([{"id":"local","name":"Valorant"}])).unwrap();
        let results =
            Results::merge("Valorant", Ok(local), Err(anyhow::anyhow!("offline"))).unwrap();
        assert_eq!(results.hits.len(), 1);
        assert!(results.warning.is_some());
        assert!(Results::merge("q", Ok(vec![]), Err(crate::api::SessionExpired.into())).is_err());
    }
}
