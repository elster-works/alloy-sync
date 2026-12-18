use super::*;
use crate::{
    api::{
        RateLimited, SessionExpired,
        tests::{request, test_api},
    },
    downloads::{self, Catalogue, Incoming},
    library::{Library, Scan},
};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader};
use tiny_http::{Header, Response};

const OWNER: &str = "d71f0000-0000-4000-8000-000000000001";
const ID: &str = "d71f0000-0000-4000-8000-000000000002";
const FIRST: &str = "2026-12-01T10:12:34.120Z";
const LATER: &str = "2026-12-01T10:15:00Z";

fn item(id: &str, updated: &str) -> Value {
    json!({
        "id":id, "authorId":OWNER, "mediaKind":"video", "sourceContentType":"video/mp4",
        "sourceSizeBytes":8, "status":"ready", "privacy":"private", "title":"Last round",
        "createdAt":"2021-10-14T12:00:00Z", "publishedAt":null,
        "gameRef":{"name":"Control","slug":"control"}, "updatedAt":updated,
    })
}

fn source() -> Original {
    serde_json::from_value::<Item>(item(ID, FIRST))
        .unwrap()
        .original(OWNER)
        .unwrap()
        .unwrap()
}

fn fixture() -> (Api, tiny_http::Server) {
    let (mut api, server) = test_api();
    api.access = Access::TwoWay;
    (api, server)
}

fn send_page(server: &tiny_http::Server, cursor: Option<&str>, since: Option<&str>, data: Value) {
    let r = request(server);
    let url = reqwest::Url::parse(&format!("http://localhost{}", r.url())).unwrap();
    assert_eq!(url.path(), "/api/v1/me/clips");
    assert!(
        r.headers()
            .iter()
            .any(|h| h.field.equiv("Authorization") && h.value.as_str() == "Bearer scoped-token")
    );
    let q: std::collections::BTreeMap<_, _> = url.query_pairs().collect();
    assert_eq!(q["status"], "ready");
    assert_eq!(q["media"], "video");
    assert_eq!(q.get("cursor").map(|s| s.as_ref()), cursor);
    assert_eq!(q.get("updatedSince").map(|s| s.as_ref()), since);
    r.respond(Response::from_string(data.to_string())).unwrap();
}

fn mp4(body: &[u8]) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_data(body).with_header(Header::from_bytes("Content-Type", "video/mp4").unwrap())
}

#[test]
fn upload_only_cannot_list_or_download_and_restores_require_the_owner() -> Result<()> {
    let (api, server) = test_api();
    assert!(api.originals(OWNER, None, None).is_err());
    assert!(api.original(OWNER, ID).is_err());
    assert!(
        api.download(&source(), &mut Vec::new(), |_, _| Ok(()))
            .is_err()
    );
    assert!(server.try_recv()?.is_none());
    let (api, server) = fixture();
    let thread = std::thread::spawn(move || {
        for (key, value) in [
            ("authorId", json!(ID)),
            ("id", json!(OWNER)),
            ("status", json!("pending")),
            ("mediaKind", json!("image")),
            ("sourceContentType", json!("text/html")),
            ("sourceSizeBytes", json!(0)),
        ] {
            let req = request(&server);
            assert_eq!(req.url(), format!("/api/v1/clips/{ID}"));
            let mut original = item(ID, FIRST);
            original[key] = value;
            req.respond(Response::from_string(original.to_string()))
                .unwrap();
        }
    });
    for _ in 0..6 {
        assert!(api.original(OWNER, ID).is_err());
    }
    thread.join().unwrap();
    Ok(())
}

#[test]
fn catalogue_uses_all_pages_and_does_not_advance_after_bad_pages() -> Result<()> {
    let (api, server) = fixture();
    let other = Uuid::new_v4().to_string();
    let thread = std::thread::spawn(move || {
        send_page(
            &server,
            None,
            None,
            json!({"items":[item(ID, FIRST)],"nextCursor":"abc/+ ="}),
        );
        send_page(
            &server,
            Some("abc/+ ="),
            None,
            json!({"items":[item(&other, LATER)],"nextCursor":null}),
        );
        let mut bad = item(ID, "2026-12-02T00:00:00Z");
        bad["authorId"] = json!(ID);
        send_page(
            &server,
            None,
            Some(LATER),
            json!({"items":[bad],"nextCursor":null}),
        );
        send_page(
            &server,
            None,
            Some(LATER),
            json!({"items":[item(ID, "2026-12-03T00:00:00Z")],"nextCursor":"again"}),
        );
        send_page(
            &server,
            Some("again"),
            Some(LATER),
            json!({"items":[],"nextCursor":"again"}),
        );
        send_page(&server, None, Some(LATER), json!({"items":[]}));
        send_page(
            &server,
            None,
            Some(LATER),
            json!({"items":[],"nextCursor":null}),
        );
    });
    let mut list = Catalogue::default();
    let mut lib = Library::default();
    assert!(list.due());
    list.refresh(&api, OWNER, || false)?;
    assert!(!list.due());
    let order = list.pending(&lib);
    assert_eq!(order.len(), 2);
    assert_eq!(order[1].to_string(), ID);
    lib.retired.insert(ID.into());
    for _ in 0..3 {
        assert!(list.refresh(&api, OWNER, || false).is_err());
        assert_eq!(list.pending(&lib).len(), 1);
    }
    list.refresh(&api, OWNER, || false)?;
    assert_eq!(list.pending(&lib).len(), 1);
    assert!(list.refresh(&api, OWNER, || true).is_err());
    thread.join().unwrap();
    Ok(())
}

#[test]
fn owner_listing_recovers_legacy_dates_and_picks_up_later_publication() -> Result<()> {
    use crate::library::{Record, Stamp};
    use std::time::SystemTime;
    use time::macros::datetime;
    let (api, server) = fixture();
    let thread = std::thread::spawn(move || {
        send_page(
            &server,
            None,
            None,
            json!({"items":[item(ID, FIRST)],"nextCursor":null}),
        );
        let mut published = item(ID, LATER);
        published["publishedAt"] = json!("2026-12-01T10:14:00Z");
        send_page(
            &server,
            None,
            Some(FIRST),
            json!({"items":[published],"nextCursor":null}),
        );
    });
    let mut list = Catalogue::default();
    let mut lib = Library::default();
    let mut record = Record::fresh(Stamp {
        size: 8,
        modified: SystemTime::now(),
    });
    record.id = ID.into();
    let path = std::path::PathBuf::from("legacy.mp4");
    lib.finish(path.clone(), record, None);
    let synced = lib.uploads[&path].synced;
    list.refresh(&api, OWNER, || false)?;
    assert!(list.apply_dates(&mut lib));
    assert_eq!(
        lib.uploads[&path].posted_at,
        Some(datetime!(2021-10-14 12:00 UTC))
    );
    assert!(!list.apply_dates(&mut lib));
    list.refresh(&api, OWNER, || false)?;
    assert!(list.apply_dates(&mut lib));
    assert_eq!(
        lib.uploads[&path].posted_at,
        Some(datetime!(2026-12-01 10:14 UTC))
    );
    assert_eq!(lib.uploads[&path].synced, synced);
    assert!(list.pending(&lib).is_empty());
    thread.join().unwrap();
    Ok(())
}

#[test]
fn paused_sync_lists_for_restore_only_and_respects_retries_when_resumed() -> Result<()> {
    let (api, server) = fixture();
    let thread = std::thread::spawn(move || {
        let mut no_size = item(&Uuid::new_v4().to_string(), LATER);
        no_size["sourceSizeBytes"] = Value::Null;
        send_page(
            &server,
            None,
            None,
            json!({"items":[item(ID,FIRST),no_size],"nextCursor":null}),
        );
    });
    let mut lib = Library {
        account: OWNER.into(),
        downloads: Some("originals".into()),
        ..Default::default()
    };
    let mut incoming = Incoming::default();
    let mut sizes = std::collections::HashSet::new();
    assert!(incoming.plan(&api, &lib, &sizes, || false)?.is_empty());
    assert_eq!(incoming.pending, 1);
    lib.running = true;
    sizes.insert(8);
    assert!(incoming.plan(&api, &lib, &sizes, || false)?.is_empty());
    assert_eq!(
        incoming.pending, 1,
        "size equality only defers, never pairs"
    );
    sizes.clear();
    assert_eq!(
        incoming
            .plan(&api, &lib, &sizes, || false)?
            .pop_front()
            .as_deref(),
        Some(ID)
    );
    incoming.failure(ID, false, &anyhow::anyhow!("disk full"));
    assert!(incoming.plan(&api, &lib, &sizes, || false)?.is_empty());
    incoming.resume();
    assert_eq!(incoming.plan(&api, &lib, &sizes, || false)?.len(), 1);
    incoming.failure(ID, false, &RateLimited(Duration::from_secs(30)).into());
    incoming.resume();
    assert!(incoming.limited());
    assert!(incoming.plan(&api, &lib, &sizes, || false)?.is_empty());
    thread.join().unwrap();
    Ok(())
}

#[test]
fn changed_local_files_survive_restore_and_removed_copies_stay_removed_after_restart() -> Result<()>
{
    let (api, server) = fixture();
    let thread = std::thread::spawn(move || {
        send_page(
            &server,
            None,
            None,
            json!({"items":[item(ID, FIRST)],"nextCursor":null}),
        );
        for _ in 0..3 {
            let req = request(&server);
            assert_eq!(req.url(), format!("/api/v1/clips/{ID}/media/original"));
            req.respond(mp4(b"original")).unwrap();
        }
    });
    let tmp = tempfile::tempdir()?;
    let folder = tmp.path().canonicalize()?;
    let db = folder.join("library.json");
    let mut lib = Library {
        downloads: Some(folder.clone()),
        ..Default::default()
    };
    let mut list = Catalogue::default();
    list.refresh(&api, OWNER, || false)?;
    let mut source = source();
    source.clip.title = "../some\\..//CON:\n💻 ?<>*".repeat(20);
    assert_eq!(list.pending(&lib), [source.id]);
    let (path, record) = downloads::save(&api, &lib, &source, |_, _, _| Ok(()))?;
    assert_eq!(path.parent(), Some(folder.as_path()));
    assert_eq!(path.extension().unwrap(), "mp4");
    assert_eq!(record.slug.as_deref(), Some("control"));
    assert_eq!(
        record.posted_at,
        Some(time::macros::datetime!(2021-10-14 12:00 UTC))
    );
    assert_eq!(std::fs::read(&path)?, b"original");
    // Crash window after the final file was placed but before library.save.
    let (again, _) = downloads::save(&api, &lib, &source, |_, _, _| Ok(()))?;
    assert_eq!(path, again);
    lib.finish(path.clone(), record, None);
    lib.save(&db)?;
    let mut scan = Scan::default();
    scan.include_downloads(&lib)?;
    assert!(scan.ready(&scan, &lib).is_empty());
    assert!(list.missing(&lib, &scan).is_empty());
    // Simulate the owner removing the copy, then putting a different file of
    // the same length at the same path before requesting a one-off restore.
    std::fs::remove_file(&path)?;
    let mut lib = Library::load(&db)?;
    assert_eq!(lib.uploads[&path].posted_at, source.clip.posted_at());
    let mut scan = Scan::default();
    scan.include_downloads(&lib)?;
    assert!(list.pending(&lib).is_empty());
    assert_eq!(list.missing(&lib, &scan).len(), 1);
    lib.metadata.insert(
        ID.into(),
        crate::recent::Metadata {
            clip: None,
            unavailable: true,
        },
    );
    assert!(list.missing(&lib, &scan).is_empty());
    lib.metadata.clear();
    std::fs::write(&path, b"preserve")?;
    let (restored, copy) = downloads::save(&api, &lib, &source, |_, _, _| Ok(()))?;
    assert_ne!(restored, path);
    assert_eq!(std::fs::read(&path)?, b"preserve");
    assert_eq!(std::fs::read(&restored)?, b"original");
    lib.finish(restored.clone(), copy, None);
    scan.include_downloads(&lib)?;
    assert!(list.missing(&lib, &scan).is_empty());
    assert!(list.pending(&lib).is_empty());
    thread.join().unwrap();
    Ok(())
}

#[test]
fn failed_cancelled_or_redirected_transfers_leave_no_partial_files() -> Result<()> {
    let (api, server) = fixture();
    let thread = std::thread::spawn(move || {
        request(&server).respond(mp4(b"short")).unwrap();
        request(&server)
            .respond(Response::from_string("original"))
            .unwrap();
        request(&server).respond(mp4(b"original")).unwrap();
        request(&server)
            .respond(
                Response::empty(302)
                    .with_header(Header::from_bytes("Location", "/different").unwrap()),
            )
            .unwrap();
        request(&server).respond(Response::empty(401)).unwrap();
        request(&server)
            .respond(
                Response::empty(429).with_header(Header::from_bytes("Retry-After", "85").unwrap()),
            )
            .unwrap();
    });
    let tmp = tempfile::tempdir()?;
    let lib = Library {
        downloads: Some(tmp.path().canonicalize()?),
        ..Default::default()
    };
    for n in 0..6 {
        let Err(error) = downloads::save(&api, &lib, &source(), |_, done, _| {
            ensure!(n != 2 || done < 8, "cancelled");
            Ok(())
        }) else {
            panic!("unexpected completed download")
        };
        match n {
            2 => assert_eq!(error.to_string(), "cancelled"),
            4 => assert!(error.is::<SessionExpired>()),
            5 => assert_eq!(
                error.downcast_ref::<RateLimited>().unwrap().0,
                Duration::from_secs(85)
            ),
            _ => {}
        }
        assert_eq!(std::fs::read_dir(tmp.path())?.count(), 0);
    }
    thread.join().unwrap();
    Ok(())
}

#[test]
fn interrupted_bytes_are_resumed_only_against_the_same_original() -> Result<()> {
    for changed in [false, true] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        let api = Api {
            client: crate::api::client()?,
            origin: format!("http://{}", listener.local_addr()?),
            token: "scoped-token".into(),
            access: Access::TwoWay,
        };
        let thread = std::thread::spawn(move || -> Result<()> {
            let tag = "\"orig-0123456789abcdef\"";
            for retry in [false, true] {
                let (mut stream, _) = listener.accept()?;
                let mut lines = Vec::new();
                for line in BufReader::new(&stream).lines() {
                    let line = line?;
                    if line.is_empty() {
                        break;
                    }
                    lines.push(line.to_lowercase());
                }
                if !retry {
                    write!(
                        stream,
                        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: video/mp4\r\nETag: {tag}\r\nContent-Length: 8\r\n\r\norig"
                    )?;
                } else {
                    assert!(lines.contains(&"range: bytes=4-".to_owned()));
                    assert!(lines.contains(&format!("if-range: {tag}")));
                    let tag = if changed {
                        "\"orig-9876543210abcdef\""
                    } else {
                        tag
                    };
                    write!(
                        stream,
                        "HTTP/1.1 206 Partial Content\r\nContent-Type: video/mp4\r\nETag: {tag}\r\nContent-Length: 4\r\nContent-Range: bytes 4-7/8\r\n\r\ninal"
                    )?;
                }
            }
            Ok(())
        });
        let mut bytes = Vec::new();
        let result = api.download(&source(), &mut bytes, |_, _| Ok(()));
        assert_eq!(result.is_err(), changed);
        assert_eq!(
            &bytes[..],
            if changed {
                &b"orig"[..]
            } else {
                &b"original"[..]
            }
        );
        thread.join().unwrap()?;
    }
    Ok(())
}
