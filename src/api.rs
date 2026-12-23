//! Funkbild V1 requests shared by the worker and background readers.
mod device;
mod download;
pub use device::{Access, SignIn};
pub use download::Original;

use crate::library::{Game, Record, Stamp, stamp};
use crate::transfer::{self, Event, Phase, Report};
use anyhow::{Context, Result, bail, ensure};
use base64::Engine;
use reqwest::{
    StatusCode,
    blocking::{Client, RequestBuilder, Response},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    io::Read,
    path::Path,
    time::{Duration, Instant},
};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageUsage {
    pub used_bytes: u64,
    // Only an explicit null means unlimited. Reject a missing or invalid field.
    #[serde(deserialize_with = "serde::Deserialize::deserialize")]
    pub quota_bytes: Option<u64>,
}

#[derive(Clone)]
pub struct Api {
    client: Client,
    pub origin: String,
    token: String,
    access: Access,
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
        f.write_str("Funkbild couldn’t verify this sign-in. Please try again.")
    }
}
impl std::error::Error for SessionExpired {}

#[derive(Debug)]
pub struct RateLimited(pub Duration);

impl std::fmt::Display for RateLimited {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Funkbild is limiting requests. Try again in {}s.",
            self.0.as_secs()
        )
    }
}
impl std::error::Error for RateLimited {}

#[derive(Debug)]
struct Rejection {
    status: StatusCode,
    code: String,
    details: Value,
}

impl Rejection {
    fn may_be_preview(&self) -> bool {
        match (self.status.as_u16(), self.code.as_str()) {
            (400, "validation_failed") => self.details["issues"]
                .as_array()
                .is_some_and(|issues| issues.iter().any(|issue| issue["path"] == "previewJpeg")),
            (400 | 413 | 422, "") | (413, "payload_too_large") => true,
            _ => false,
        }
    }
}

impl std::fmt::Display for Rejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (self.status.as_u16(), self.code.as_str()) {
            (413, "storage_quota_exceeded") => {
                f.write_str("Not enough space on Funkbild")?;
                if let (Some(used), Some(quota)) = (
                    self.details["usedBytes"].as_u64(),
                    self.details["quotaBytes"].as_u64(),
                ) {
                    write!(
                        f,
                        " ({} of {} used)",
                        transfer::storage_size(used),
                        transfer::storage_size(quota)
                    )?;
                }
                f.write_str(". Free up space or contact an admin.")
            }
            (413, _) => f.write_str("The upload exceeds the server's request size limit."),
            (403, _) => f.write_str("Access denied. Check your Funkbild account permissions."),
            (409, "dedup_key_conflict") => {
                f.write_str("Funkbild has a different recording with the same upload key.")
            }
            (409, "account_deletion_in_progress") => {
                f.write_str("This Funkbild account is being deleted.")
            }
            _ => write!(f, "Funkbild returned {}", self.status),
        }
    }
}
impl std::error::Error for Rejection {}

fn checked(r: Response) -> Result<Response> {
    let status = r.status();
    if status.is_success() {
        return Ok(r);
    }
    // Keep reqwest's error in the chain for transient failures during restore.
    match status.as_u16() {
        401 => return Err(SessionExpired.into()),
        429 => {
            let seconds = r
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(60)
                .max(1);
            r.error_for_status_ref()
                .context(RateLimited(Duration::from_secs(seconds.into())))?;
        }
        507 => {
            r.error_for_status_ref()
                .context("The Funkbild server is out of disk space.")?;
        }
        500..=599 => {
            r.error_for_status_ref()
                .context("Funkbild is temporarily unavailable.")?;
        }
        _ => {}
    }
    let body: Value = serde_json::from_reader(r.take(64 * 1024)).unwrap_or_default();
    Err(Rejection {
        status,
        code: body["error"]["code"].as_str().unwrap_or_default().into(),
        details: body["error"]["details"].clone(),
    }
    .into())
}
fn get_json(req: RequestBuilder) -> Result<Value> {
    read_json(req.send()?)
}
fn read_json(response: Response) -> Result<Value> {
    const LIMIT: usize = 1024 * 1024;
    let mut body = Vec::new();
    checked(response)?
        .take(LIMIT as u64 + 1)
        .read_to_end(&mut body)
        .context("Connection to Funkbild interrupted")?;
    ensure!(body.len() <= LIMIT, "Response from Funkbild is too large");
    serde_json::from_slice(&body).context("Unexpected response from Funkbild")
}
pub fn transient(e: &anyhow::Error) -> bool {
    // Blocking reqwest exposes a connection dropped mid-body as an I/O error.
    e.is::<reqwest::Error>() || e.is::<std::io::Error>()
}
/// Nothing answered, so every other request would fail the same way.
pub fn unreachable(e: &anyhow::Error) -> bool {
    e.downcast_ref::<reqwest::Error>()
        .is_some_and(reqwest::Error::is_connect)
}
/// What went wrong, without the request details `reqwest` puts in its errors.
pub fn reason(e: &anyhow::Error) -> String {
    let text = e.to_string();
    match e.downcast_ref::<reqwest::Error>() {
        Some(request) if request.to_string() == text => {
            "The connection to Funkbild dropped.".into()
        }
        _ => text,
    }
}
pub fn not_found(e: &anyhow::Error) -> bool {
    e.downcast_ref::<Rejection>()
        .is_some_and(|r| r.status == StatusCode::NOT_FOUND)
}

impl Api {
    fn url(&self, path: &str) -> String {
        format!("{}/api/v1{path}", self.origin)
    }
    fn get(&self, path: &str) -> RequestBuilder {
        self.client.get(self.url(path)).bearer_auth(&self.token)
    }
    fn post(&self, path: &str) -> RequestBuilder {
        self.client.post(self.url(path)).bearer_auth(&self.token)
    }
    pub fn storage(&self) -> Result<StorageUsage> {
        let usage = get_json(self.get("/me/storage").timeout(Duration::from_secs(8)))?;
        Ok(serde_json::from_value(usage)?)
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
            "This clip is still on Funkbild"
        );
        let mut next = Record::fresh(stamp);
        next.dedup_key.clone_from(&previous.dedup_key);
        next.original.clone_from(&previous.original);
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
        let submit = |body: &Value| get_json(self.post("/clips").json(body));
        let mut result = submit(&metadata);
        // A server or proxy rejecting the optional image should never block
        // the recording. Keep both idempotency keys intact on the retry.
        if result.as_ref().is_err_and(|e| {
            e.downcast_ref::<Rejection>()
                .is_some_and(Rejection::may_be_preview)
        }) && metadata
            .as_object_mut()
            .and_then(|m| m.remove("previewJpeg"))
            .is_some()
        {
            result = submit(&metadata);
        }
        // A quota change at finalize can leave a failed clip holding our ID.
        // Only replace the ID after verifying that failure. The content key
        // still protects retries if a response was lost.
        if let Err(e) = &result
            && let Some(rejection) = e.downcast_ref::<Rejection>()
            && rejection.status == StatusCode::CONFLICT
            && rejection.code == "clip_id_conflict"
            && let Some(id) = metadata["clientClipId"].as_str()
            && metadata["dedupKey"].is_string()
        {
            let previous = get_json(self.get(&format!("/clips/{id}")))?;
            if previous["id"] == id && previous["status"] == "failed" {
                metadata["clientClipId"] = Uuid::new_v4().to_string().into();
                return submit(&metadata);
            }
        }
        result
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
                let clip = read_json(response)?;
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
        let mut metadata = json!({
            "clientClipId": record.id,
            "dedupKey": record.dedup_key,
            "title": record.original.as_ref().map(|source| source.title.clone()).unwrap_or_else(|| upload_title(path)),
            "contentType": "video/mp4",
            "sizeBytes": size,
            "privacy": "private",
            "gameId": game.map(|g| &g.id).or_else(|| record.original.as_ref().and_then(|source| source.game_id.as_ref())),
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
            _ => bail!("Unexpected Funkbild upload status"),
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
            read_json(response)?
        };
        confirm(record, &clip)
    }
}
fn upload_title(path: &Path) -> String {
    // Funkbild measures the title in UTF-16 code units, including emoji.
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let stem = stem.trim();
    if stem.is_empty() {
        return "Recording".into();
    }
    let mut length = 0;
    stem.chars()
        .take_while(|c| {
            length += c.len_utf16();
            length <= 100
        })
        .collect()
}
fn confirm(record: &mut Record, clip: &Value) -> Result<()> {
    ensure!(
        clip["id"] == record.id
            && clip["privacy"] == "private"
            && clip.get("publishedAt") == Some(&Value::Null)
            && matches!(clip["status"].as_str(), Some("processing" | "ready")),
        "Could not confirm private upload"
    );
    record.sent = record.stamp.size;
    record.slug = clip["gameRef"]["slug"].as_str().map(str::to_owned);
    // Confirmed uploads are unpublished private drafts.
    record.posted_at = clip["createdAt"].as_str().and_then(|raw| {
        time::OffsetDateTime::parse(raw, &time::format_description::well_known::Rfc3339).ok()
    });
    Ok(())
}
#[cfg(test)]
pub mod tests {
    use super::device::origin;
    use super::*;
    use std::sync::Arc;
    pub fn test_api() -> (Api, tiny_http::Server) {
        let fixture = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let api = Api {
            client: client().unwrap(),
            access: Access::Upload,
            origin: format!("http://{}", fixture.server_addr()),
            token: "scoped-token".into(),
        };
        (api, fixture)
    }

    pub(super) fn request(server: &tiny_http::Server) -> tiny_http::Request {
        server
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .expect("missing Funkbild request")
    }

    #[test]
    fn refresh_reads_only_the_requested_clip_and_handles_errors() -> Result<()> {
        use crate::recent::Response;
        let (api, fixture) = test_api();
        let id = Uuid::new_v4();
        let server = std::thread::spawn(move || {
            for code in [200, 304, 404, 503, 200, 401] {
                let req = request(&fixture);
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
                    "title":"Edited on Funkbild", "gameRef":{"name":"New game","slug":"new-game"},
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
        assert_eq!(clip.title, "Edited on Funkbild");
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
    #[ignore = "run with tests/server.sh and the isolated Funkbild test server"]
    fn server_fixture() -> Result<()> {
        let origin = origin(&std::env::var("SYNC_TEST_URL")?)?;
        ensure!(
            origin.starts_with("http://127.0.0.1:"),
            "Fixture must be local"
        );
        let api = Api {
            client: client()?,
            access: Access::Upload,
            origin,
            token: std::env::var("SYNC_TEST_TOKEN")?,
        };
        let path = std::path::PathBuf::from(std::env::var("SYNC_TEST_FILE")?).canonicalize()?;
        let mut r = Record::fresh(stamp(&path)?);
        assert_eq!(
            api.storage()?,
            StorageUsage {
                used_bytes: 0,
                quota_bytes: Some(r.stamp.size)
            }
        );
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
        // Simulate exit after complete, before finalize. Funkbild now returns a null ticket.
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
        let key = r.dedup_key.clone();
        assert_eq!(api.storage()?.used_bytes, r.stamp.size);
        // A lower quota invalidates the reservation at finalize. Resume must
        // use the completed ticket without sending any parts again.
        checked(api.post("/fixture/quota/lower").send()?)?;
        let err = api
            .upload(
                &path,
                &mut r,
                Some(&game),
                Arc::new(|event| {
                    assert!(!matches!(event, Event::Update(Phase::Uploading, ..)));
                }),
                |_, _| Ok(()),
            )
            .unwrap_err();
        assert_eq!(
            err.downcast_ref::<Rejection>().unwrap().code,
            "storage_quota_exceeded"
        );
        assert_eq!(r.id, reserved_id);
        assert_eq!(api.storage()?.used_bytes, 0);
        checked(api.post("/fixture/quota/restore").send()?)?;
        api.upload(&path, &mut r, Some(&game), Arc::new(|_| {}), |_, _| Ok(()))?;
        assert_ne!(r.id, reserved_id);
        assert_eq!(r.dedup_key, key);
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
        assert!(clip.posted_at().is_some());
        assert_eq!(r.posted_at, clip.posted_at());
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
        // A second device should pull the full private original once. The
        // initial uploader must not download another copy of its own work.
        let reader = Api {
            access: Access::TwoWay,
            token: std::env::var("SYNC_TEST_TWO_WAY")?,
            ..api.clone()
        };
        let owner = std::env::var("SYNC_TEST_USER")?;
        assert_eq!(api.get("/me/clips").send()?.status(), StatusCode::FORBIDDEN);
        assert!(reader.originals(&owner, None, None)?.items.is_empty());
        checked(api.post(&format!("/fixture/ready/{id}")).send()?)?;
        let mut catalogue = crate::downloads::Catalogue::default();
        catalogue.refresh(&reader, &owner, || false)?;
        assert!(catalogue.pending(&lib).is_empty());
        let dir = tempfile::tempdir()?;
        let mut second = crate::Library {
            downloads: Some(dir.path().canonicalize()?),
            ..Default::default()
        };
        assert_eq!(catalogue.pending(&second), [Uuid::parse_str(&id)?]);
        let source = reader.original(&owner, &id)?;
        // A ready clip may still be encoding other playback qualities.
        assert_eq!(source.clip.status, crate::recent::Status::Ready);
        assert_eq!(source.clip.privacy, crate::recent::Privacy::Private);
        let (downloaded, received) =
            crate::downloads::save(&reader, &second, &source, |_, _, _| Ok(()))?;
        assert_eq!(received.posted_at, clip.posted_at());
        assert_eq!(std::fs::read(&downloaded)?, std::fs::read(&path)?);
        second.finish(downloaded.clone(), received, None);
        catalogue.refresh(&reader, &owner, || false)?;
        assert!(catalogue.pending(&second).is_empty());
        let mut downloaded_scan = crate::Scan::default();
        downloaded_scan.include_downloads(&second)?;
        assert!(downloaded_scan.ready(&downloaded_scan, &second).is_empty());
        // The isolated fixture simulates an owner deleting the clip in Funkbild.
        checked(api.post(&format!("/fixture/remove/{id}")).send()?)?;
        assert!(crate::api::not_found(
            &reader.original(&owner, &id).unwrap_err()
        ));
        assert_eq!(std::fs::read(&downloaded)?, std::fs::read(&path)?);
        let restore = reader.replacement(&id, &second.uploads[&downloaded], stamp(&downloaded)?)?;
        let metadata = restore
            .original
            .context("Lost original metadata on Re-upload")?;
        assert_eq!(metadata.title, source.clip.title);
        assert_eq!(metadata.game_id.as_deref(), Some(game.id.as_str()));
        assert_ne!(metadata.title, upload_title(&downloaded));
        let scan = crate::Scan::read(path.parent().unwrap())?;
        assert!(scan.ready(&scan, &lib).is_empty());
        let mut replacement = api.replacement(&id, previous, stamp(&copy)?)?;
        assert_ne!(replacement.id, id);
        assert!(replacement.synced.is_none());
        assert_eq!(replacement.sent, 0);
        assert_eq!(replacement.dedup_key, previous.dedup_key);
        checked(api.post("/fixture/quota/lower").send()?)?;
        let err = api
            .upload(
                &copy,
                &mut replacement,
                Some(&game),
                Arc::new(|_| {}),
                |_, _| Ok(()),
            )
            .unwrap_err();
        assert_eq!(
            err.downcast_ref::<Rejection>().unwrap().code,
            "storage_quota_exceeded"
        );
        assert!(scan.ready(&scan, &lib).is_empty());
        assert_eq!(lib.uploads[&copy].id, id);
        checked(api.post("/fixture/quota/restore").send()?)?;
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
        assert_eq!(api.storage()?.used_bytes, stamp(&copy)?.size);
        Ok(())
    }
    #[test]
    fn storage_requires_an_explicit_quota_or_null() {
        let usage = |v| serde_json::from_value::<StorageUsage>(v);
        assert_eq!(
            usage(json!({"usedBytes":7, "quotaBytes":null})).unwrap(),
            StorageUsage {
                used_bytes: 7,
                quota_bytes: None
            }
        );
        assert_eq!(
            usage(json!({"usedBytes":0, "quotaBytes":0}))
                .unwrap()
                .quota_bytes,
            Some(0)
        );
        assert!(usage(json!({"usedBytes":7})).is_err());
        assert!(usage(json!({"usedBytes":-1, "quotaBytes":10})).is_err());
    }

    #[test]
    fn quota_and_unrelated_validation_failures_do_not_resubmit_the_draft() {
        let (api, fixture) = test_api();
        let server = std::thread::spawn(move || {
            for (status, code, details) in [
                (
                    413,
                    "storage_quota_exceeded",
                    json!({"quotaBytes":2048, "usedBytes":1024}),
                ),
                (
                    400,
                    "validation_failed",
                    json!({"issues":[{"path":"gameId"}]}),
                ),
                (
                    400,
                    "validation_failed",
                    json!({"issues":[{"path":"previewJpeg"}]}),
                ),
            ] {
                let mut req = request(&fixture);
                let body: Value = serde_json::from_reader(req.as_reader()).unwrap();
                assert_eq!(body["previewJpeg"], "jpeg");
                let error = json!({"error":{"code":code, "details":details}});
                req.respond(
                    tiny_http::Response::from_string(error.to_string()).with_status_code(status),
                )
                .unwrap();
            }
            let mut req = request(&fixture);
            let body: Value = serde_json::from_reader(req.as_reader()).unwrap();
            assert!(body.get("previewJpeg").is_none());
            req.respond(tiny_http::Response::from_string("{}")).unwrap();
        });
        let attempt = || api.initiate(json!({"previewJpeg":"jpeg"}));
        let quota = attempt().unwrap_err().to_string();
        assert!(quota.contains("1 KiB of 2 KiB used"));
        assert!(attempt().is_err());
        assert!(attempt().is_ok());
        server.join().unwrap();
    }

    #[test]
    fn a_conflicting_active_clip_never_gets_a_second_id() {
        let (api, fixture) = test_api();
        let id = Uuid::new_v4().to_string();
        let metadata = json!({"clientClipId":id, "dedupKey":"key"});
        let server = std::thread::spawn(move || {
            request(&fixture)
                .respond(
                    tiny_http::Response::from_string(r#"{"error":{"code":"clip_id_conflict"}}"#)
                        .with_status_code(409),
                )
                .unwrap();
            let req = request(&fixture);
            assert_eq!(req.url(), format!("/api/v1/clips/{id}"));
            let body = json!({"id":id,"status":"ready"});
            req.respond(tiny_http::Response::from_string(body.to_string()))
                .unwrap();
        });
        let error = api.initiate(metadata).unwrap_err();
        assert_eq!(
            error.downcast_ref::<Rejection>().unwrap().code,
            "clip_id_conflict"
        );
        server.join().unwrap();
    }

    #[test]
    fn throttling_and_server_outages_are_transient_during_restore() {
        let (api, fixture) = test_api();
        let server =
            std::thread::spawn(move || {
                for status in [429, 503, 401] {
                    request(&fixture)
                        .respond(tiny_http::Response::empty(status).with_header(
                            tiny_http::Header::from_bytes("Retry-After", "37").unwrap(),
                        ))
                        .unwrap();
                }
            });
        let err = api.account().unwrap_err();
        assert!(transient(&err));
        assert_eq!(
            err.downcast_ref::<RateLimited>().unwrap().0,
            Duration::from_secs(37)
        );
        assert!(transient(&api.account().unwrap_err()));
        let err = api.account().unwrap_err();
        assert!(!transient(&err) && err.is::<SessionExpired>());
        server.join().unwrap();
    }

    #[test]
    fn dropped_response_body_is_a_transient_error() -> Result<()> {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        let api = Api {
            client: client()?,
            origin: format!("http://{}", listener.local_addr()?),
            access: Access::Upload,
            token: "scoped-token".into(),
        };
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            for line in BufReader::new(&stream).lines() {
                if line.unwrap().is_empty() {
                    break;
                }
            }
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 88\r\n\r\n{\"user\":")
                .unwrap();
        });
        assert!(transient(&api.account().unwrap_err()));
        server.join().unwrap();
        Ok(())
    }

    #[test]
    fn titles_fit_v1_even_at_a_surrogate_pair_boundary() {
        let long = format!("{}💿.mp4", "x".repeat(99));
        assert_eq!(upload_title(Path::new(&long)), "x".repeat(99));
        assert_eq!(
            upload_title(Path::new("  Final round 💿 .mp4")),
            "Final round 💿"
        );
        assert_eq!(upload_title(Path::new("   .mp4")), "Recording");
    }

    #[test]
    fn only_a_confirmed_unpublished_private_draft_completes_the_upload() {
        let mut record = Record::fresh(Stamp {
            size: 12,
            modified: std::time::SystemTime::now(),
        });
        let mut clip = json!({"id": record.id, "status":"ready", "privacy":"private"});
        assert!(confirm(&mut record, &clip).is_err());
        clip["publishedAt"] = Value::Null;
        for (field, value) in [
            ("publishedAt", "2026-01-01T00:00:00Z"),
            ("privacy", "public"),
            ("status", "failed"),
            ("id", "other"),
        ] {
            let mut wrong = clip.clone();
            wrong[field] = value.into();
            assert!(confirm(&mut record, &wrong).is_err());
            assert_eq!(record.sent, 0);
        }
        confirm(&mut record, &clip).unwrap();
        assert_eq!(record.sent, 12);
    }

    #[test]
    fn rejected_preview_retries_same_draft_without_image() -> Result<()> {
        use tiny_http::Response;
        let (api, fixture) = test_api();
        let server = std::thread::spawn(move || {
            for status in [413, 200] {
                let mut req = request(&fixture);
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
        use tiny_http::Response;
        let (api, fixture) = test_api();
        let dir = tempfile::tempdir()?;
        let path = dir.path().canonicalize()?.join("Round.mp4");
        std::fs::write(&path, b"abcdefgh")?;
        let id = Uuid::new_v4().to_string();
        let mut r = Record {
            posted_at: None,
            stamp: stamp(&path)?,
            original: None,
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
                let mut req = request(&fixture);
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
                    req.headers().iter().any(|h| h.field.equiv("Authorization")
                        && h.value.as_str() == "Bearer scoped-token")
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
    #[ignore = "run with tests/server.sh and a temporary browser session"]
    fn device_fixture() -> Result<()> {
        for access in [Access::Upload, Access::TwoWay] {
            approve_device(access, access)?;
        }
        // The Funkbild consent form allows deselecting a requested permission.
        // Never install a partial grant or leave it active on the server.
        let err = approve_device(Access::TwoWay, Access::Upload).unwrap_err();
        ensure!(
            err.to_string().contains("read access"),
            "Unexpected partial consent result: {err}"
        );
        Ok(())
    }

    fn approve_device(access: Access, granted: Access) -> Result<()> {
        let origin = origin(&std::env::var("SYNC_TEST_URL")?)?;
        ensure!(
            origin.starts_with("http://127.0.0.1:"),
            "Fixture must be local"
        );
        let account = std::env::var("SYNC_TEST_USER")?;
        let start = Instant::now();
        let (api, user) = Api::authorize(
            &origin,
            access,
            || start.elapsed() > Duration::from_secs(8),
            |_| {},
            |url| {
                let browser = client()?;
                let start = browser.get(url.clone()).send()?;
                ensure!(start.status() == 302, "Device sign-in failed");
                let confirmation = url.join(start.headers()["Location"].to_str()?)?;
                ensure!(
                    confirmation.path() == "/device/authorize",
                    "Expected device consent"
                );
                let mut params = confirmation.query_pairs().into_owned().collect::<Vec<_>>();
                assert!(params.contains(&("scope".into(), access.permissions().join(" "))));
                assert!(params.contains(&("device_name".into(), "Funkbild Sync".into())));
                params.push(("userId".into(), account.clone()));
                params.push(("decision".into(), "approve".into()));
                for permission in granted.permissions() {
                    params.push(("permission".into(), (*permission).into()));
                }
                let response = browser
                    .post(format!("{origin}/api/v1/auth/device/authorize"))
                    .form(&params)
                    .header("Origin", &origin)
                    .header(
                        reqwest::header::COOKIE,
                        format!("funkbild_session={}", std::env::var("SYNC_TEST_COOKIE")?),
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
        assert_eq!(user.id, account);
        assert_eq!(user.username, std::env::var("SYNC_TEST_USERNAME")?);
        assert!(api.token != std::env::var("SYNC_TEST_COOKIE")?);
        api.revoke()?;
        assert!(api.account().unwrap_err().is::<SessionExpired>());
        Ok(())
    }
}
