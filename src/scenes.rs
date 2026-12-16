//! Headless render fixtures shared by the debug binary and UI tests.
use super::*;
use std::time::SystemTime;

type Scene = (&'static str, fn(&mut State));
pub(super) const SCENES: &[Scene] = &[
    ("folders", sample),
    ("files", sample_files),
    ("recent", |s| sample_metadata(s, false)),
    ("recent-tray", |s| sample_metadata(s, true)),
    ("upload", |s| sample_transfer(s, false, false)),
    ("upload-tray", |s| sample_transfer(s, true, false)),
    ("upload-history", |s| {
        sample_transfer(s, true, false);
        s.recent.push(recent::Recent {
            synced: SystemTime::now() - std::time::Duration::from_secs(3000),
            path: "/home/player/Replay/CONTROL Resonant/CONTROL Resonant.mp4".into(),
            stamp: Stamp {
                size: 400_000_000,
                modified: SystemTime::now(),
            },
            remote: recent::Remote {
                id: "1".into(),
                slug: None,
            },
        });
    }),
    ("finished-tray", |s| sample_transfer(s, true, true)),
    ("game-search", |s| {
        sample(s);
        s.picker = Some(s.lib.roots.first().unwrap().join("CONTROL Resonant"));
        s.query = TextEdit::new("CONTROL Resonant");
        s.games.reset();
        s.games.results.hits = serde_json::from_value(serde_json::json!([
            {"id":5512140,"name":"CONTROL Resonant"},
            {"id":"local","name":"Control","releaseDate":"2019-08-27T00:00:00Z"},
            {"id":28601,"name":"Control Ultimate Edition","releaseDate":"2020-08-27T00:00:00Z"}
        ]))
        .unwrap();
    }),
    ("light", |s| {
        sample(s);
        s.appearance = ColorScheme::Light;
    }),
    ("light-tray", |s| {
        sample(s);
        s.compact = true;
        s.appearance = ColorScheme::Light;
    }),
    ("light-connect", |s| {
        s.account_open = true;
        s.appearance = ColorScheme::Light;
    }),
    ("light-account", |s| {
        sample(s);
        s.account_open = true;
        s.appearance = ColorScheme::Light;
    }),
    ("single", |s| {
        sample(s);
        s.lib.rules.clear();
        s.lib.running = false;
        s.folders.retain(|dir, _| s.lib.roots.contains(dir));
    }),
    ("removing", |s| {
        sample(s);
        s.removing = s.lib.roots.first().cloned();
    }),
    ("paused", |s| {
        sample(s);
        s.lib.paused = s.lib.roots.clone();
    }),
    ("tray", |s| {
        sample(s);
        s.compact = true
    }),
    ("connect", |s| s.account_open = true),
    ("waiting", |s| {
        s.account_open = true;
        s.busy = true;
        s.url = TextEdit::new("https://clips.example.org");
    }),
    ("connected", |s| {
        sample(s);
        s.account_open = true;
    }),
];

pub(super) fn sample(s: &mut State) {
    s.connected = true;
    s.lib.running = true;
    s.lib.instance = "https://alloy.example".into();
    let root = PathBuf::from("/home/player/Videos/ShadowPlay");
    s.lib.add(root.clone()).unwrap();
    for (name, count, on) in [
        ("", 0, false),
        ("Apex Legends", 18, true),
        ("Counter-Strike 2", 36, true),
        ("Desktop", 3, false),
        ("Elden Ring", 12, true),
        ("Rocket League", 7, false),
    ] {
        let p = root.join(name);
        s.folders.insert(p.clone(), count);
        s.lib.rules.insert(
            p,
            Rule {
                enabled: on,
                game: on.then(|| Game {
                    id: "game".into(),
                    name: name.into(),
                }),
            },
        );
    }
    for (i, name) in [
        "Counter-Strike 2/Overtime on Mirage.mp4",
        "Apex Legends/Ranked match.mp4",
        "Elden Ring/First clear.mp4",
    ]
    .iter()
    .enumerate()
    {
        s.recent.push(recent::Recent {
            synced: SystemTime::now() - std::time::Duration::from_secs((i as u64 + 1) * 360),
            path: root.join(name),
            stamp: Stamp {
                size: 400_000_000,
                modified: SystemTime::now(),
            },
            remote: recent::Remote {
                id: i.to_string(),
                slug: None,
            },
        });
    }
}

fn sample_transfer(s: &mut State, compact: bool, finished: bool) {
    sample(s);
    s.compact = compact;
    s.recent.clear();
    let path = std::env::var_os("SYNC_PREVIEW_FILE")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(
                "/home/player/Replay/CONTROL Resonant/CONTROL Resonant - 2026-12-15 15-10-44.mp4",
            )
        });
    let stamp = stamp(&path).unwrap_or(Stamp {
        size: 723_309_834,
        modified: SystemTime::now(),
    });
    if let Some(frame) = transfer::preview(&path) {
        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        let image = cache.load(frame);
        image.wait().expect("Decode recording preview");
        s.frames.insert(path.clone(), (stamp, image));
    }
    if finished {
        s.recent.push(recent::Recent {
            synced: SystemTime::now(),
            path,
            stamp,
            remote: recent::Remote {
                id: "0".into(),
                slug: None,
            },
        });
    } else {
        s.progress = Some(transfer::Progress {
            path,
            total: 723_309_834,
            done: 288_415_232,
            phase: transfer::Phase::Uploading,
            rate: 4_250_000.,
        });
    }
}
pub(super) fn sample_metadata(s: &mut State, compact: bool) {
    sample(s);
    s.compact = compact;
    s.page = Page::Recent;
    for (i, (title, game, status, privacy)) in [
        ("Overtime on Mirage", "Counter-Strike 2", "ready", "public"),
        (
            "Last squad standing with just one round to spare",
            "Apex Legends",
            "processing",
            "private",
        ),
        (
            "That was close",
            "ELDEN RING Shadow of the Erdtree",
            "failed",
            "private",
        ),
        ("Warmup", "Counter-Strike 2", "ready", "unlisted"),
        ("Old recording", "Rocket League", "ready", "private"),
    ]
    .into_iter()
    .enumerate()
    {
        let id = i.to_string();
        if i >= s.recent.len() {
            s.recent.push(recent::Recent {
                synced: SystemTime::now(),
                path: PathBuf::from(format!("/home/player/{game}/{title}.mp4")),
                stamp: Stamp {
                    size: 400_000_000,
                    modified: SystemTime::now(),
                },
                remote: recent::Remote {
                    id: id.clone(),
                    slug: None,
                },
            });
        }
        let clip = serde_json::from_value(serde_json::json!({
            "title":title,"game":game,"status":status,"privacy":privacy,"failureReason":"Could not decode video"
        })).unwrap();
        s.metadata.insert(
            id,
            recent::Metadata {
                clip: Some(clip),
                unavailable: i == 4,
            },
        );
    }
}
pub(super) fn sample_files(s: &mut State) {
    sample_metadata(s, false);
    s.page = Page::Folders;
    let folder = s.lib.roots.first().unwrap().join("Counter-Strike 2");
    let rows = s.files.entry(folder.clone()).or_default();
    for i in 0..s.folders[&folder] {
        let (filename, id) = match i {
            0 => ("Counter-Strike 2 - 2026-12-15 17-28-03.mp4".into(),Some("0")),
            1 => ("Counter-Strike 2 - 2026-12-15 16-04-38.mp4".into(),Some("4")),
            2 => ("Warmup.mp4".into(),None),
            3 => ("Counter-Strike 2 - a very long recording name that should still fit in a narrow window - 2026-12-15 15-10-44.mp4".into(),Some("1")),
            _ => (format!("Match {}.mp4", 36-i),None),
        };
        let path = folder.join(filename);
        let stamp = Stamp {
            size: 615_700_000 - i as u64 * 8_000_000,
            modified: SystemTime::now() - std::time::Duration::from_secs(i as u64 * 600),
        };
        if let Some(id) = id
            && let Some(row) = s.recent.iter_mut().find(|r| r.remote.id == id)
        {
            row.path = path.clone();
            row.stamp = stamp;
        }
        rows.push(files::Recording {
            path,
            stamp,
            remote: id.map(|id| recent::Remote {
                id: id.into(),
                slug: Some("counter-strike-2".into()),
            }),
        });
    }
    if let Some(file) = std::env::var_os("SYNC_PREVIEW_FILE")
        && let Some(frame) = transfer::preview(&PathBuf::from(file))
    {
        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        let image = cache.load(frame);
        image.wait().expect("Decode recording preview");
        s.frames
            .insert(rows[0].path.clone(), (rows[0].stamp, image));
    }
    s.browse(Some(folder), 0);
}
