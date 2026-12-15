use crate::library::{Game, Record, Stamp, stamp};
use crate::transfer::{self, Event, Phase, Report};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::{
    Url,
    blocking::{Client, RequestBuilder, Response},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::Path,
    time::{Duration, Instant},
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

const SCOPE: &str = "upload_draft";
const SESSION: &str = "/auth/device/session";

#[derive(Clone)]
pub struct Api {
    client: Client,
    pub origin: String,
    token: String,
}
fn origin(input: &str) -> Result<String> {
    let url = Url::parse(input.trim()).context("Enter the full Alloy URL including https://")?;
    ensure!(
        url.path() == "/"
            && url.username().is_empty()
            && url.password().is_none()
            && url.query().is_none()
            && url.fragment().is_none(),
        "Enter only the Alloy server address"
    );
    ensure!(
        url.scheme() == "https"
            || (url.scheme() == "http"
                && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))),
        "Use HTTPS for remote Alloy servers"
    );
    Ok(url.origin().ascii_serialization())
}
fn client() -> Result<Client> {
    Ok(Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(120))
        .build()?)
}
#[derive(Debug)]
pub struct SessionExpired;
impl std::fmt::Display for SessionExpired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Session expired. Sign in again.")
    }
}
impl std::error::Error for SessionExpired {}

fn checked(r: Response) -> Result<Response> {
    if r.status() == 401 {
        return Err(SessionExpired.into());
    }
    ensure!(r.status().is_success(), "Alloy returned {}", r.status());
    Ok(r)
}
fn get_json(req: RequestBuilder) -> Result<Value> {
    read_json(req.send()?)
}
fn read_json(response: Response) -> Result<Value> {
    let r = checked(response)?;
    serde_json::from_reader(r.take(1024 * 1024))
        .map_err(|_| anyhow::anyhow!("Unexpected response from Alloy"))
}
fn secret() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}
fn callback(target: &str, state: &str) -> Option<String> {
    let query = target.strip_prefix("/callback?")?;
    let url = Url::parse(&format!("http://localhost/?{query}")).ok()?;
    let values = |key: &str| {
        url.query_pairs()
            .filter(|(k, _)| k == key)
            .map(|(_, v)| v.into_owned())
            .collect::<Vec<_>>()
    };
    if values("state") != [state] {
        return None;
    }
    if !values("error").is_empty() {
        return Some(String::new());
    }
    let codes = values("code");
    (codes.len() == 1 && valid_secret(&codes[0])).then(|| codes[0].clone())
}
fn valid_secret(s: &str) -> bool {
    s.len() == 43
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
}
fn entry(origin: &str, account: &str) -> Result<keyring::Entry> {
    Ok(keyring::Entry::new(
        "Alloy Sync",
        &format!("{origin}/{account}"),
    )?)
}
impl Api {
    pub fn restore(server: &str, account: &str) -> Result<Self> {
        let origin = origin(server)?;
        let token = entry(&origin, account)?
            .get_password()
            .context("Unlock the system keyring or sign in again")?;
        ensure!(valid_secret(&token), "Invalid saved session");
        let api = Self {
            client: client()?,
            origin,
            token,
        };
        ensure!(api.account()? == account, "Account changed. Sign in again.");
        Ok(api)
    }
    fn account(&self) -> Result<String> {
        let session = get_json(self.get(SESSION).timeout(Duration::from_secs(10)))?;
        ensure!(
            session["scope"] == SCOPE,
            "Reconnect to Alloy to grant draft-only access."
        );
        Ok(session["user"]["id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .context("Sign in again")?
            .to_owned())
    }
    fn revoke(&self) -> Result<()> {
        let response = self
            .client
            .delete(self.url(SESSION))
            .bearer_auth(&self.token)
            .send()?;
        if response.status() != 401 {
            checked(response)?;
        }
        Ok(())
    }
    pub fn disconnect(&self, account: &str) -> Result<()> {
        let result = self.revoke();
        entry(&self.origin, account)?.delete_credential()?;
        result
    }
    pub fn login(server: &str, cancel: impl Fn() -> bool) -> Result<(Self, String)> {
        let (api, account) = Self::authorize(server, cancel, |url| {
            webbrowser::open(url.as_str()).context("Cannot open the system browser")
        })?;
        if let Err(e) =
            entry(&api.origin, &account).and_then(|store| Ok(store.set_password(&api.token)?))
        {
            let _ = api.revoke();
            return Err(e.context("Cannot save session in system keyring"));
        }
        Ok((api, account))
    }
    fn authorize(
        server: &str,
        cancel: impl Fn() -> bool,
        open: impl FnOnce(&Url) -> Result<()>,
    ) -> Result<(Self, String)> {
        let origin = origin(server)?;
        let listener = tiny_http::Server::http("127.0.0.1:0")
            .map_err(|_| anyhow::anyhow!("Cannot open sign-in callback"))?;
        let host = listener.server_addr().to_string();
        let redirect = format!("http://{host}/callback");
        let state = secret();
        let verifier = secret();
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let mut url = Url::parse(&format!("{origin}/api/v1/auth/device/authorize"))?;
        url.query_pairs_mut()
            .append_pair("redirect_uri", &redirect)
            .append_pair("state", &state)
            .append_pair("scope", SCOPE)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256");
        open(&url)?;
        let start = Instant::now();
        loop {
            ensure!(!cancel(), "Sign-in cancelled");
            ensure!(
                start.elapsed() < Duration::from_secs(300),
                "Sign-in timed out"
            );
            let Some(req) = listener.recv_timeout(Duration::from_millis(200))? else {
                continue;
            };
            let valid = req.method() == &tiny_http::Method::Get
                && req
                    .headers()
                    .iter()
                    .any(|h| h.field.equiv("Host") && h.value.as_str() == host);
            let Some(code) = callback(req.url(), &state).filter(|_| valid) else {
                let _ = req.respond(tiny_http::Response::empty(400));
                continue;
            };
            let _ = req.respond(tiny_http::Response::from_string(
                "Return to Alloy Sync to finish signing in.",
            ));
            ensure!(!code.is_empty(), "Sign-in declined");
            let client = client()?;
            let exchange = json!({
                "code": code,
                "codeVerifier": verifier,
                "redirectUri": redirect,
                "deviceName": "Alloy Sync",
            });
            let result = get_json(
                client
                    .post(format!("{origin}/api/v1/auth/device/token"))
                    .json(&exchange),
            )?;
            let token = result["sessionToken"]
                .as_str()
                .filter(|t| valid_secret(t))
                .context("Invalid Alloy session")?
                .to_owned();
            let api = Self {
                client,
                origin,
                token,
            };
            let validated = (|| -> Result<String> {
                ensure!(
                    result["scope"] == SCOPE,
                    "Alloy must support draft-only device access"
                );
                let expiry = OffsetDateTime::parse(
                    result["expiresAt"].as_str().unwrap_or_default(),
                    &Rfc3339,
                )?;
                ensure!(expiry > OffsetDateTime::now_utc(), "Session expired");
                let account = api.account()?;
                ensure!(!cancel(), "Sign-in cancelled");
                Ok(account)
            })();
            match validated {
                Ok(account) => return Ok((api, account)),
                Err(err) => {
                    let _ = api.revoke();
                    return Err(err);
                }
            }
        }
    }
    fn url(&self, path: &str) -> String {
        format!("{}/api/v1{path}", self.origin)
    }
    fn get(&self, path: &str) -> RequestBuilder {
        self.client.get(self.url(path)).bearer_auth(&self.token)
    }
    fn post(&self, path: &str) -> RequestBuilder {
        self.client.post(self.url(path)).bearer_auth(&self.token)
    }
    pub fn clip(&self, id: &str, etag: Option<&str>) -> Result<crate::recent::Response> {
        use crate::recent::Response;
        use reqwest::header::{ETAG, IF_NONE_MATCH};
        let id = Uuid::parse_str(id)?;
        let mut req = self
            .get(&format!("/clips/{id}"))
            .timeout(Duration::from_secs(8));
        if let Some(tag) = etag {
            req = req.header(IF_NONE_MATCH, tag);
        }
        let response = req.send()?;
        match response.status().as_u16() {
            304 if etag.is_some() => return Ok(Response::Unchanged),
            404 => return Ok(Response::Missing),
            429 | 500..=599 => {
                response.error_for_status_ref()?;
            }
            _ => {}
        }
        let tag = response
            .headers()
            .get(ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let body = read_json(response)?;
        ensure!(body["id"] == id.to_string(), "Unexpected clip ID");
        Ok(Response::Found(serde_json::from_value(body)?, tag))
    }

    pub fn replacement(&self, id: &str, previous: &Record, stamp: Stamp) -> Result<Record> {
        ensure!(
            previous.id == id && previous.synced.is_some() && previous.stamp == stamp,
            "Recording or upload history changed"
        );
        // A cached 404 may be stale. Require a live 404 before creating a new draft.
        ensure!(
            matches!(self.clip(id, None)?, crate::recent::Response::Missing),
            "This clip is still on Alloy"
        );
        let mut next = Record::fresh(stamp);
        next.dedup_key.clone_from(&previous.dedup_key);
        Ok(next)
    }

    pub fn search_games(&self, query: &str) -> Result<crate::games::Results> {
        let q = query.trim();
        if q.is_empty() {
            return Ok(Default::default());
        }
        let search = |path| -> Result<Vec<crate::games::Hit>> {
            let result = get_json(
                self.get(path)
                    .query(&[("q", q)])
                    .timeout(Duration::from_secs(8)),
            )?;
            crate::games::validate_source(
                serde_json::from_value(result["items"].clone())?,
                path == "/games/search",
            )
        };
        std::thread::scope(|scope| {
            let local = scope.spawn(|| search("/games/search"));
            let catalog = search("/games/catalog/search");
            crate::games::Results::merge(
                q,
                local
                    .join()
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("Local search failed"))),
                catalog,
            )
        })
    }
    pub fn resolve_game(&self, id: u32) -> Result<Game> {
        let result = get_json(
            self.post("/games/resolve")
                .json(&json!({"steamgriddbId": id}))
                .timeout(Duration::from_secs(20)),
        )?;
        let game: Game = serde_json::from_value(result)?;
        Uuid::parse_str(&game.id)?;
        Ok(game)
    }
    fn initiate(&self, mut metadata: Value) -> Result<Value> {
        let response = self.post("/clips").json(&metadata).send()?;
        // A server or proxy rejecting the optional image should never block
        // the recording. Keep both idempotency keys intact on the retry.
        if matches!(response.status().as_u16(), 400 | 413 | 422)
            && metadata
                .as_object_mut()
                .and_then(|m| m.remove("previewJpeg"))
                .is_some()
        {
            return get_json(self.post("/clips").json(&metadata));
        }
        read_json(response)
    }

    pub fn upload(
        &self,
        path: &Path,
        record: &mut Record,
        game: Option<&Game>,
        report: Report,
        mut checkpoint: impl FnMut(&Record, u64) -> Result<()>,
    ) -> Result<()> {
        Uuid::parse_str(&record.id)?;
        let size = record.stamp.size;
        let stable = || -> Result<()> {
            ensure!(
                path.canonicalize()? == path && stamp(path)? == record.stamp,
                "Recording changed during upload"
            );
            Ok(())
        };
        stable()?;
        checkpoint(record, record.sent)?;
        report(Event::Update(Phase::Preparing, 0, 0.));
        let preview = transfer::preview(path);
        if let Some(frame) = &preview {
            report(Event::Frame(frame.clone()));
        }
        // A pre-scope checkpoint can predate the server's deduplication index.
        if record.dedup_key.is_none() && record.sent == size {
            let response = self.get(&format!("/clips/{}", record.id)).send()?;
            if response.status() != 404 {
                let clip: Value = checked(response)?.json()?;
                if clip["status"] != "pending" {
                    return confirm(record, &clip);
                }
                checked(
                    self.post(&format!("/clips/{}/upload/complete", record.id))
                        .send()?,
                )?;
                report(Event::Update(Phase::Finalizing, size, 0.));
                return self.finalize(record);
            }
        }
        let mut file = std::fs::File::open(path)?;
        use std::io::{Seek, SeekFrom};
        if record.dedup_key.is_none() {
            report(Event::Update(Phase::Checking, 0, 0.));
            let mut hash = Sha256::new();
            let mut buf = vec![0; 1024 * 1024];
            let mut remaining = size;
            while remaining > 0 {
                let len = remaining.min(buf.len() as u64) as usize;
                file.read_exact(&mut buf[..len])?;
                hash.update(&buf[..len]);
                remaining -= len as u64;
                // Let the worker interrupt long hashes for pause, removal or sign-out.
                if (size - remaining).is_multiple_of(16 * 1024 * 1024) {
                    report(Event::Update(Phase::Checking, size - remaining, 0.));
                    checkpoint(record, 0)?;
                }
            }
            stable()?;
            record.dedup_key = Some(format!("sha256:{:x}", hash.finalize()));
            checkpoint(record, 0)?;
        }
        let title = path
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .trim()
            .chars()
            .take(100)
            .collect::<String>();
        let mut metadata = json!({
            "clientClipId": record.id,
            "dedupKey": record.dedup_key,
            "title": title,
            "contentType": "video/mp4",
            "sizeBytes": size,
            "privacy": "private",
            "gameId": game.map(|g| &g.id),
        });
        if let Some(frame) = preview {
            metadata["previewJpeg"] = base64::engine::general_purpose::STANDARD
                .encode(frame)
                .into();
        }
        stable()?;
        report(Event::Update(Phase::Preparing, 0, 0.));
        let result = self.initiate(metadata)?;
        record.id =
            Uuid::parse_str(result["clipId"].as_str().context("Missing clip ID")?)?.to_string();
        let base = format!("/clips/{}", record.id);
        let ticket = result.get("ticket").context("Missing upload ticket")?;
        match result["status"].as_str() {
            Some("processing" | "ready") => {
                let clip = get_json(self.get(&base))?;
                return confirm(record, &clip);
            }
            Some("pending") if ticket.is_null() => {
                record.sent = size;
                checkpoint(record, size)?;
                report(Event::Update(Phase::Finalizing, size, 0.));
                return self.finalize(record);
            }
            Some("pending") => {}
            _ => bail!("Unexpected Alloy upload status"),
        }
        record.chunk = ticket["chunkSizeBytes"]
            .as_u64()
            .context("Invalid upload ticket")?;
        ensure!(
            (1..=128 * 1024 * 1024).contains(&record.chunk),
            "Unsupported upload chunk size"
        );
        let count = size.div_ceil(record.chunk);
        let uploaded: std::collections::BTreeSet<u64> =
            serde_json::from_value(ticket["uploadedParts"].clone())?;
        let part_size = |part: u64| (size - (part - 1) * record.chunk).min(record.chunk);
        ensure!(
            uploaded.iter().all(|n| (1..=count).contains(n)),
            "Invalid uploaded part number"
        );
        record.sent = uploaded.iter().copied().map(part_size).sum();
        checkpoint(record, record.sent)?;
        let initial = record.sent;
        let start = Instant::now();
        report(Event::Update(Phase::Uploading, initial, 0.));
        for part in (1..=count).filter(|n| !uploaded.contains(n)) {
            stable()?;
            file.seek(SeekFrom::Start((part - 1) * record.chunk))?;
            let len = part_size(part);
            let part_body = transfer::Part::new(
                file.try_clone()?.take(len),
                record.sent,
                initial,
                start,
                report.clone(),
            );
            let response = self
                .client
                .put(self.url(&format!("{base}/upload/parts/{part}")))
                .bearer_auth(&self.token)
                .header("Content-Type", "application/octet-stream")
                .timeout(Duration::from_secs(600))
                .body(reqwest::blocking::Body::sized(part_body, len))
                .send()?;
            checked(response)?;
            record.sent += len;
            let rate = (record.sent - initial) as f64 / start.elapsed().as_secs_f64();
            report(Event::Update(Phase::Uploading, record.sent, rate));
            checkpoint(record, record.sent)?;
        }
        stable()?;
        report(Event::Update(Phase::Finalizing, size, 0.));
        let complete = self.post(&format!("{base}/upload/complete")).send()?;
        checked(complete)?;
        stable()?;
        checkpoint(record, size)?;
        self.finalize(record)
    }
    fn finalize(&self, record: &mut Record) -> Result<()> {
        let base = format!("/clips/{}", record.id);
        let response = self.post(&format!("{base}/finalize")).send()?;
        let clip: Value = if response.status() == 409 {
            get_json(self.get(&base))?
        } else {
            checked(response)?.json()?
        };
        confirm(record, &clip)
    }
}
fn confirm(record: &mut Record, clip: &Value) -> Result<()> {
    ensure!(
        clip["id"] == record.id
            && clip["privacy"] == "private"
            && clip["publishedAt"].is_null()
            && matches!(clip["status"].as_str(), Some("processing" | "ready")),
        "Could not confirm private upload"
    );
    record.sent = record.stamp.size;
    record.slug = clip["gameRef"]["slug"].as_str().map(str::to_owned);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    #[test]
    fn reject_full_access_device_session() {
        let fixture = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let api = Api {
            client: client().unwrap(),
            origin: format!("http://{}", fixture.server_addr()),
            token: "test".into(),
        };
        let server = std::thread::spawn(move || {
            let req = fixture
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            assert_eq!(req.url(), "/api/v1/auth/device/session");
            let body = json!({"user":{"id":"account"},"scope":"full"});
            req.respond(tiny_http::Response::from_string(body.to_string()))
                .unwrap();
        });
        assert!(
            api.account()
                .unwrap_err()
                .to_string()
                .contains("draft-only")
        );
        server.join().unwrap();
    }

    #[test]
    fn refresh_reads_only_the_requested_clip_and_handles_errors() -> Result<()> {
        use crate::recent::Response;
        let fixture = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let api = Api {
            client: client()?,
            origin: format!("http://{}", fixture.server_addr()),
            token: "scoped-token".into(),
        };
        let id = Uuid::new_v4();
        let server = std::thread::spawn(move || {
            for code in [200, 304, 404, 503, 200, 401] {
                let req = fixture
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap()
                    .unwrap();
                assert_eq!(req.url(), format!("/api/v1/clips/{id}"));
                assert_eq!(req.method().as_str(), "GET");
                let header = |name| {
                    req.headers()
                        .iter()
                        .find(|h| h.field.equiv(name))
                        .map(|h| h.value.as_str())
                };
                assert_eq!(header("Authorization"), Some("Bearer scoped-token"));
                let tag = r#"W/"v2""#;
                if code == 304 {
                    assert_eq!(header("If-None-Match"), Some(tag));
                }
                let body = json!({
                    "id": if header("If-None-Match").is_some() {Uuid::nil()} else {id}.to_string(),
                    "title":"Edited on Alloy", "gameRef":{"name":"New game","slug":"new-game"},
                    "privacy":"public", "status":"ready"
                });
                req.respond(
                    tiny_http::Response::from_string(body.to_string())
                        .with_status_code(code)
                        .with_header(tiny_http::Header::from_bytes("ETag", tag).unwrap()),
                )
                .unwrap();
            }
        });
        let id = id.to_string();
        let Response::Found(clip, Some(tag)) = api.clip(&id, None)? else {
            panic!("expected a clip")
        };
        assert_eq!(clip.label(), "Published");
        assert_eq!(clip.title, "Edited on Alloy");
        assert_eq!(clip.game_name(), Some("New game"));
        assert!(matches!(api.clip(&id, Some(&tag))?, Response::Unchanged));
        assert!(matches!(api.clip(&id, Some(&tag))?, Response::Missing));
        assert!(api.clip(&id, None).is_err());
        assert!(api.clip(&id, Some(&tag)).is_err());
        assert!(api.clip(&id, None).err().unwrap().is::<SessionExpired>());
        server.join().unwrap();
        Ok(())
    }

    #[test]
    fn validate_callback() {
        let code = "a".repeat(43);
        assert_eq!(
            callback(&format!("/callback?code={code}&state=x"), "x"),
            Some(code.clone())
        );
        assert!(callback(&format!("/callback?code={code}&state=y"), "x").is_none());
        assert!(callback(&format!("/callback?code={code}&state=x&state=y"), "x").is_none());
        assert!(origin("http://alloy.example").is_err());
        assert!(origin("https://user@alloy.example").is_err());
        assert_eq!(
            origin("https://alloy.example/").unwrap(),
            "https://alloy.example"
        );
    }

    #[test]
    #[ignore = "run with tests/alloy.sh and the isolated Alloy test server"]
    fn alloy_fixture() -> Result<()> {
        let origin = origin(&std::env::var("SYNC_TEST_URL")?)?;
        ensure!(
            origin.starts_with("http://127.0.0.1:"),
            "Fixture must be local"
        );
        let api = Api {
            client: client()?,
            origin,
            token: std::env::var("SYNC_TEST_TOKEN")?,
        };
        let path = std::path::PathBuf::from(std::env::var("SYNC_TEST_FILE")?).canonicalize()?;
        let mut r = Record::fresh(stamp(&path)?);
        use crate::games::GameId;
        let results = api.search_games("CONTROL Resonant")?;
        assert!(results.warning.is_none());
        assert_eq!(results.hits.len(), 1);
        let GameId::SteamGridDb(id) = results.hits[0].id else {
            panic!("Expected a catalog result")
        };
        assert_eq!(id, 5512140);
        let game = api.resolve_game(id)?;
        assert_eq!(game.name, "CONTROL Resonant");
        let matches = api.search_games("CONTROL Resonant")?;
        assert!(matches.warning.is_none());
        assert_eq!(matches.hits.len(), 1);
        assert!(matches!(matches.hits[0].id,GameId::Local(ref id) if id == &game.id));
        // Simulate exit after complete, before finalize. Alloy now returns a null ticket.
        let mut full_checkpoints = 0;
        let (events, updates) = std::sync::mpsc::channel();
        let interrupted = api.upload(
            &path,
            &mut r,
            Some(&game),
            Arc::new(move |e| events.send(e).unwrap()),
            |rec, sent| {
                if sent == rec.stamp.size {
                    full_checkpoints += 1;
                    ensure!(full_checkpoints < 2, "Interrupted before finalize");
                }
                Ok(())
            },
        );
        assert_eq!(
            interrupted.unwrap_err().to_string(),
            "Interrupted before finalize"
        );
        let mut phases = Vec::new();
        let mut frame = false;
        for event in updates.try_iter() {
            match event {
                Event::Frame(bytes) => frame = bytes.starts_with(&[0xff, 0xd8]),
                Event::Update(phase, _, _) => phases.push(phase),
            }
        }
        assert!(frame);
        assert!(phases.contains(&Phase::Checking) && phases.contains(&Phase::Uploading));
        assert_eq!(phases.last(), Some(&Phase::Finalizing));
        let reserved_id = r.id.clone();
        api.upload(&path, &mut r, Some(&game), Arc::new(|_| {}), |_, _| Ok(()))?;
        assert_eq!(r.id, reserved_id);
        assert_eq!(r.slug.as_deref(), Some("control-resonant"));
        assert_eq!(r.sent, r.stamp.size);
        let id = r.id.clone();
        let copy = path.with_file_name("renamed.mp4");
        std::fs::copy(&path, &copy)?;
        r.id = Uuid::new_v4().to_string();
        r.stamp = stamp(&copy)?;
        r.sent = 0;
        r.chunk = 0;
        r.dedup_key = None;
        api.upload(&copy, &mut r, None, Arc::new(|_| {}), |_, _| Ok(()))?;
        assert_eq!(r.id, id);
        assert_eq!(r.slug.as_deref(), Some("control-resonant"));
        assert_eq!(r.sent, r.stamp.size);
        use crate::recent::Response;
        let Response::Found(clip, Some(etag)) = api.clip(&id, None)? else {
            panic!("expected clip metadata and ETag")
        };
        assert_eq!(clip.game_name(), Some("CONTROL Resonant"));
        assert_eq!(clip.label(), "Processing");
        assert!(matches!(api.clip(&id, Some(&etag))?, Response::Unchanged));

        let mut lib = crate::Library::default();
        lib.add(path.parent().unwrap().to_owned())?;
        lib.toggle(path.parent().unwrap().to_owned());
        let mut original = r.clone();
        original.stamp = stamp(&path)?;
        lib.finish(path.clone(), original, None);
        lib.finish(copy.clone(), r, None);
        let previous = &lib.uploads[&copy];
        assert!(api.replacement(&id, previous, stamp(&copy)?).is_err());
        // The isolated fixture simulates an owner deleting the clip in Alloy.
        checked(api.post(&format!("/fixture/remove/{id}")).send()?)?;
        let scan = crate::Scan::read(path.parent().unwrap())?;
        assert!(scan.ready(&scan, &lib).is_empty());
        let mut replacement = api.replacement(&id, previous, stamp(&copy)?)?;
        assert_ne!(replacement.id, id);
        assert!(replacement.synced.is_none());
        assert_eq!(replacement.sent, 0);
        assert_eq!(replacement.dedup_key, previous.dedup_key);
        api.upload(
            &copy,
            &mut replacement,
            Some(&game),
            Arc::new(|_| {}),
            |_, _| Ok(()),
        )?;
        assert_ne!(replacement.id, id);
        let new_id = replacement.id.clone();
        lib.finish(copy.clone(), replacement, Some(&id));
        assert_eq!(lib.uploads[&path].id, new_id);
        assert_eq!(lib.uploads[&copy].id, new_id);
        assert!(scan.ready(&scan, &lib).is_empty());
        assert!(matches!(api.clip(&id, None)?, Response::Missing));
        assert!(matches!(api.clip(&new_id, None)?, Response::Found(..)));
        Ok(())
    }
    #[test]
    fn rejected_preview_retries_same_draft_without_image() -> Result<()> {
        use tiny_http::{Response, Server};
        let fixture = Server::http("127.0.0.1:0").unwrap();
        let api = Api {
            client: client()?,
            origin: format!("http://{}", fixture.server_addr()),
            token: "test".into(),
        };
        let server = std::thread::spawn(move || {
            for status in [413, 200] {
                let mut req = fixture
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap()
                    .unwrap();
                let mut body: Value = serde_json::from_reader(req.as_reader()).unwrap();
                assert_eq!(
                    body.as_object_mut().unwrap().remove("previewJpeg"),
                    (status == 413).then(|| json!("jpeg"))
                );
                assert_eq!(
                    body,
                    json!({"clientClipId":"draft","dedupKey":"key","privacy":"private"})
                );
                req.respond(Response::from_string("{}").with_status_code(status))
                    .unwrap();
            }
        });
        api.initiate(json!({"clientClipId":"draft","dedupKey":"key","privacy":"private","previewJpeg":"jpeg"}))?;
        server.join().unwrap();
        Ok(())
    }
    #[test]
    fn multipart_resume_sends_only_missing_parts() -> Result<()> {
        use tiny_http::{Response, Server};
        let fixture = Server::http("127.0.0.1:0").unwrap();
        let api = Api {
            client: client()?,
            origin: format!("http://{}", fixture.server_addr()),
            token: "test".into(),
        };
        let dir = tempfile::tempdir()?;
        let path = dir.path().canonicalize()?.join("Round.mp4");
        std::fs::write(&path, b"abcdefgh")?;
        let id = Uuid::new_v4().to_string();
        let mut r = Record {
            stamp: stamp(&path)?,
            id: id.clone(),
            slug: None,
            synced: None,
            dedup_key: None,
            chunk: 0,
            sent: 0,
        };
        let server = std::thread::spawn(move || {
            for (i, (method, suffix)) in [
                ("POST", ""),
                ("PUT", "/upload/parts/1"),
                ("POST", ""),
                ("PUT", "/upload/parts/2"),
                ("POST", "/upload/complete"),
                ("POST", "/finalize"),
            ]
            .into_iter()
            .enumerate()
            {
                let mut req = fixture
                    .recv_timeout(Duration::from_secs(5))
                    .unwrap()
                    .unwrap();
                assert_eq!(req.method().as_str(), method);
                assert_eq!(
                    req.url(),
                    if suffix.is_empty() {
                        "/api/v1/clips".to_string()
                    } else {
                        format!("/api/v1/clips/{id}{suffix}")
                    }
                );
                assert!(
                    req.headers().iter().any(
                        |h| h.field.equiv("Authorization") && h.value.as_str() == "Bearer test"
                    )
                );
                let mut bytes = String::new();
                req.as_reader().read_to_string(&mut bytes).unwrap();
                let reply = match i {
                    0 | 2 => {
                        let body: Value = serde_json::from_str(&bytes).unwrap();
                        assert_eq!(body["privacy"], "private");
                        assert_eq!(body["gameId"], "game");
                        assert_eq!(body["clientClipId"], id);
                        assert_eq!(
                            body["dedupKey"],
                            format!("sha256:{:x}", Sha256::digest(b"abcdefgh"))
                        );
                        let parts = if i == 0 { vec![] } else { vec![1, 3] };
                        json!({"clipId":id,"status":"pending","ticket":{"chunkSizeBytes":3,"uploadedParts":parts}})
                    }
                    1 | 3 => {
                        assert_eq!(bytes, if i == 1 { "abc" } else { "def" });
                        Value::Null
                    }
                    5 => {
                        json!({"id":id,"privacy":"private","status":"processing","publishedAt":null,"gameRef":{"slug":"example"}})
                    }
                    _ => Value::Null,
                };
                req.respond(Response::from_string(reply.to_string()))
                    .unwrap();
            }
        });
        let game = Game {
            id: "game".into(),
            name: "Example".into(),
        };
        let result = api.upload(&path, &mut r, Some(&game), Arc::new(|_| {}), |_, sent| {
            ensure!(sent == 0, "Paused");
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(r.sent, 3);
        api.upload(&path, &mut r, Some(&game), Arc::new(|_| {}), |_, _| Ok(()))?;
        server.join().unwrap();
        assert_eq!(r.slug.as_deref(), Some("example"));
        assert_eq!(r.sent, 8);
        Ok(())
    }

    #[test]
    #[ignore = "run with tests/alloy.sh and a temporary browser session"]
    fn device_fixture() -> Result<()> {
        let origin = origin(&std::env::var("SYNC_TEST_URL")?)?;
        ensure!(
            origin.starts_with("http://127.0.0.1:"),
            "Fixture must be local"
        );
        let account = std::env::var("SYNC_TEST_USER")?;
        let start = Instant::now();
        let (api, id) = Api::authorize(
            &origin,
            || start.elapsed() > Duration::from_secs(8),
            |url| {
                let browser = client()?;
                let mut params = url.query_pairs().into_owned().collect::<Vec<_>>();
                params.push(("userId".into(), account.clone()));
                params.push(("decision".into(), "approve".into()));
                let response = browser
                    .post(format!("{origin}/api/v1/auth/device/authorize"))
                    .form(&params)
                    .header("Origin", &origin)
                    .header(
                        reqwest::header::COOKIE,
                        format!("alloy_session={}", std::env::var("SYNC_TEST_COOKIE")?),
                    )
                    .send()?;
                ensure!(response.status() == 302, "Consent failed");
                let location = response.headers()["Location"].to_str()?.to_owned();
                ensure!(
                    location.starts_with("http://127.0.0.1:"),
                    "Expected loopback"
                );
                std::thread::spawn(move || browser.get(location).send());
                Ok(())
            },
        )?;
        assert_eq!(id, account);
        assert!(api.token != std::env::var("SYNC_TEST_COOKIE")?);
        api.revoke()?;
        assert!(api.account().unwrap_err().is::<SessionExpired>());
        Ok(())
    }
}
