//! Headless render fixtures shared by the debug binary and UI tests.
use super::*;
use files::PAGE_SIZE;
use std::{path::Path, time::SystemTime};

type Scene = (&'static str, fn(&mut State));
pub(super) const SCENES: &[Scene] = &[
    ("two-way", |s| {
        sample(s);
        s.page = Page::TwoWay;
        s.download_target = Some("/home/player/Videos/Funkbild".into());
    }),
    ("two-way-error", |s| {
        sample(s);
        s.page = Page::TwoWay;
        s.download_target = Some("/home/player/Videos/Funkbild".into());
        s.error = "Sign-in declined. Upload-only access is unchanged.".into();
    }),
    ("manage-two-way", |s| {
        sample_downloads(s);
        s.page = Page::TwoWay;
    }),
    ("downloads", sample_downloads),
    ("light-downloads", |s| {
        sample_downloads(s);
        s.appearance = ColorScheme::Light;
    }),
    ("restore", |s| {
        sample_downloads(s);
        s.page = Page::Recent;
    }),
    ("server-only", |s| {
        sample_downloads(s);
        s.page = Page::ServerOnly;
    }),
    ("downloading", |s| {
        sample_transfer(s, false, false);
        s.lib.downloads = Some("/home/player/Videos/Funkbild".into());
        s.pending_downloads = 12;
        s.progress.as_mut().unwrap().phase = transfer::Phase::Downloading(uuid::Uuid::from_u128(3));
    }),
    ("downloading-tray", |s| {
        sample_downloads(s);
        s.compact = true;
        s.error = "A recording folder is unavailable. Check that the drive is connected.".into();
        s.progress = Some(transfer::Progress {
            path: "Overtime on Mirage.mp4".into(),
            phase: transfer::Phase::Downloading(uuid::Uuid::from_u128(3)),
            done: 9_750_000,
            total: 10_000_000,
            rate: 1_000_000.,
        });
    }),
    ("activity", sample_activity),
    ("light-activity", |s| {
        sample_activity(s);
        s.appearance = ColorScheme::Light;
    }),
    ("activity-failed", |s| {
        sample_activity(s);
        s.show_tab(activity::Tab::Failed);
    }),
    ("activity-search", |s| {
        sample_activity(s);
        s.filter.query = TextEdit::new("nothing like this");
    }),
    ("no-activity", |s| {
        sample(s);
        s.page = Page::Activity;
    }),
    ("failed", |s| {
        sample_activity(s);
        s.page = Page::Folders;
    }),
    ("failed-tray", |s| {
        sample_activity(s);
        s.compact = true;
        s.progress = None;
    }),
    ("upload-all", |s| {
        sample_files(s);
        s.uploading_all = true;
    }),
    ("folders", sample),
    ("files", sample_files),
    ("recent", |s| sample_metadata(s, false)),
    ("recent-tray", |s| sample_metadata(s, true)),
    ("upload", |s| sample_transfer(s, false, false)),
    ("upload-tray", |s| sample_transfer(s, true, false)),
    ("upload-history", |s| {
        sample_transfer(s, true, false);
        s.recent.push(recent::Recent {
            posted_at: None,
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
    ("light-recent", |s| {
        sample_metadata(s, false);
        s.appearance = ColorScheme::Light;
    }),
    ("light-connect", |s| {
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
    ("no-folders", |s| {
        sample(s);
        s.lib = Library {
            instance: s.lib.instance.clone(),
            account: s.lib.account.clone(),
            signed_in: true,
            ..Default::default()
        };
        s.folders.clear();
        s.recent.clear();
    }),
    ("sync-off", |s| {
        sample(s);
        s.lib.running = false;
    }),
    ("removing", |s| {
        sample(s);
        s.removing = s.lib.roots.first().cloned();
    }),
    ("paused", |s| {
        sample(s);
        s.lib.paused = s.lib.roots.clone();
    }),
    ("error", |s| {
        sample(s);
        s.error = "Couldn’t check Funkbild for clips. The server took too long to respond.".into();
    }),
    ("error-tray", |s| {
        sample(s);
        s.compact = true;
        s.error = "Couldn’t check Funkbild for clips. The server took too long to respond.".into();
    }),
    ("sign-in-error", |s| {
        s.url = TextEdit::new("https://clips.example.org");
        s.login_error = Some("No Funkbild server answered at that address.".into());
    }),
    ("tray", |s| {
        sample(s);
        s.compact = true
    }),
    ("connect", |_| {}),
    ("reconnect", reconnect),
    ("reconnect-two-way", |s| {
        reconnect(s);
        s.lib.downloads = Some("/home/player/Videos/Funkbild".into());
        s.account_open = true;
    }),
    ("reconnect-tray", |s| {
        reconnect(s);
        s.compact = true;
    }),
    ("waiting", |s| {
        s.sign_in = Some(api::SignIn::Approving);
        s.url = TextEdit::new("https://clips.example.org");
    }),
    ("waiting-tray", |s| {
        sample(s);
        s.compact = true;
        s.connected = false;
        s.url = TextEdit::new("https://clips.example.org");
        s.sign_in = Some(api::SignIn::Approving);
    }),
    ("connected", |s| {
        sample(s);
        s.account_open = true;
    }),
    ("quota", |s| {
        sample(s);
        s.account_open = true;
        s.storage = recent::Storage::Usage(api::StorageUsage {
            used_bytes: 49 << 30,
            quota_bytes: Some(50 << 30),
        });
    }),
    ("unlimited", |s| {
        sample(s);
        s.account_open = true;
        s.storage = recent::Storage::Usage(api::StorageUsage {
            used_bytes: 268 << 30,
            quota_bytes: None,
        });
    }),
];

pub(super) fn reconnect(s: &mut State) {
    sample(s);
    s.connected = false;
    s.lib.end_session();
    s.lib.account = "saved-account".into();
    s.recent.clear();
    s.username.clear();
    s.storage = recent::Storage::default();
    s.url = TextEdit::new(&s.lib.instance);
}

pub(super) fn sample(s: &mut State) {
    s.connected = true;
    s.lib.signed_in = true;
    s.lib.running = true;
    s.lib.instance = "https://funkbild.example".into();
    s.username = "player".into();
    s.storage = recent::Storage::Usage(api::StorageUsage {
        used_bytes: 18 << 30,
        quota_bytes: Some(50 << 30),
    });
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
            posted_at: None,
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

pub(super) fn sample_downloads(s: &mut State) {
    sample_files(s);
    s.folder = None;
    s.page = Page::Folders;
    s.lib.downloads = Some("/home/player/Videos/Funkbild".into());
    s.server_only.push(api::Original {
        id: uuid::Uuid::from_u128(3),
        updated: time::OffsetDateTime::now_utc(),
        size: 540_000_000,
        clip: s.metadata["3"].clip.clone().unwrap(),
    });
}

/// Videos to take pictures from, separated like `PATH`.
fn preview_files() -> Vec<PathBuf> {
    std::env::var_os("SYNC_PREVIEW_FILE")
        .map(|files| std::env::split_paths(&files).collect())
        .unwrap_or_default()
}

fn show_frame(s: &mut State, video: &Path, path: &Path, stamp: Stamp) {
    if let Some(frame) = transfer::thumbnail(video) {
        let cache = rune::ImageCache::new(std::sync::Arc::new(|| {}));
        let image = cache.load(frame);
        image.wait().expect("Decode recording preview");
        s.frames.insert(path.to_owned(), (stamp, image));
    }
}

fn sample_transfer(s: &mut State, compact: bool, finished: bool) {
    sample(s);
    s.compact = compact;
    s.recent.clear();
    let path = preview_files().into_iter().next().unwrap_or_else(|| {
        PathBuf::from(
            "/home/player/Replay/CONTROL Resonant/CONTROL Resonant - 2026-12-15 15-10-44.mp4",
        )
    });
    let stamp = stamp(&path).unwrap_or(Stamp {
        size: 723_309_834,
        modified: SystemTime::now(),
    });
    show_frame(s, &path, &path, stamp);
    if finished {
        s.recent.push(recent::Recent {
            posted_at: None,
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
                posted_at: None,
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
            "title":title,"game":game,"status":status,"privacy":privacy,"failureReason":"Could not decode video",
            "createdAt":"2021-10-14T12:00:00Z",
            "publishedAt": (i == 0).then_some("2022-03-31T12:00:00Z")
        })).unwrap();
        s.metadata.insert(
            id,
            recent::Metadata {
                clip: Some(clip),
                unavailable: i == 4,
            },
        );
    }
    let recent: Vec<_> = s
        .recent
        .iter()
        .map(|row| (row.path.clone(), row.stamp))
        .collect();
    for (video, (path, stamp)) in preview_files().iter().cycle().zip(recent) {
        show_frame(s, video, &path, stamp);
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
    let rows: Vec<_> = rows
        .iter()
        .map(|row| (row.path.clone(), row.stamp))
        .collect();
    for (video, (path, stamp)) in preview_files().iter().cycle().zip(rows).take(PAGE_SIZE) {
        show_frame(s, video, &path, stamp);
    }
    s.browse(Some(folder), 0);
}

/// One row for every way a transfer can stand.
pub(super) fn sample_activity(s: &mut State) {
    use activity::{Entry, Outcome};
    sample_files(s);
    s.browse(None, 0);
    s.page = Page::Activity;
    let root = s.lib.roots.first().unwrap().clone();
    let row = |path: &str, mb: u64, outcome: Outcome| Entry {
        path: root.join(path),
        stamp: Stamp {
            size: mb * 1_000_000,
            modified: SystemTime::UNIX_EPOCH,
        },
        at: None,
        remote: None,
        download: false,
        outcome,
    };
    s.activity = vec![
        Entry {
            at: Some(SystemTime::now() - std::time::Duration::from_secs(900)),
            ..row(
                "Apex Legends/Apex Legends - 2026-12-15 19-20-11.mp4",
                2_410,
                Outcome::Failed(
                    "Not enough space on Funkbild (49 GiB of 50 GiB used). Free up space or contact an admin.".into(),
                ),
            )
        },
        Entry {
            at: Some(SystemTime::now() - std::time::Duration::from_secs(1000)),
            ..row(
                "Elden Ring/Malenia.mp4",
                640,
                Outcome::Failed("Recording changed during upload".into()),
            )
        },
        row("Counter-Strike 2/Retake on B.mp4", 723, Outcome::Queued(None)),
        row("Counter-Strike 2/Warmup.mp4", 240, Outcome::Queued(None)),
        row(
            "Apex Legends/Third party.mp4",
            318,
            Outcome::Queued(Some("Funkbild is temporarily unavailable.".into())),
        ),
        Entry {
            at: Some(SystemTime::now() - std::time::Duration::from_secs(120)),
            ..row("Elden Ring/Menu.mp4", 3_050, Outcome::Skipped)
        },
    ];
    for (i, recent) in s.recent.iter().enumerate() {
        s.activity.push(Entry {
            path: recent.path.clone(),
            stamp: recent.stamp,
            at: Some(recent.synced),
            remote: Some(recent::Remote {
                id: recent.remote.id.clone(),
                slug: None,
            }),
            download: i == 3,
            outcome: Outcome::Done,
        });
    }
    s.progress = Some(transfer::Progress {
        path: root.join("Counter-Strike 2/Retake on B.mp4"),
        total: 723_000_000,
        done: 288_415_232,
        phase: transfer::Phase::Uploading,
        rate: 4_250_000.,
    });
}
