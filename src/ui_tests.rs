use super::*;
use crate::scenes::{sample, sample_downloads, sample_files, sample_metadata};
use rune::{Env, Runtime};

fn tap(rt: &mut Runtime<State>, key: &str) {
    rt.frame(0.);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1. / 60.);
}

fn keyboard_activate(rt: &mut Runtime<State>, target: &str) {
    rt.frame(0.);
    let press = |rt: &mut Runtime<State>, key| {
        rt.key(rune::KeyEvent {
            key,
            mods: Default::default(),
        });
        rt.frame(1. / 60.);
    };
    let controls = rt.elements().iter().filter(|e| e.focusable).count();
    for _ in 0..=controls {
        press(rt, rune::Key::Tab);
        if rt
            .elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(target) && e.focused && e.focus_visible && !e.exiting)
        {
            press(rt, rune::Key::Enter);
            return;
        }
    }
    panic!("Could not Tab to {target}");
}

fn labels(rt: &Runtime<State>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.text)
        .collect()
}

#[test]
fn download_countdown_stops_after_the_last_second() {
    let mut state = State::default();
    sample_downloads(&mut state);
    state.progress = Some(transfer::Progress {
        path: "highlight.mp4".into(),
        phase: transfer::Phase::Downloading(uuid::Uuid::nil()),
        done: 9_750_000,
        total: 10_000_000,
        rate: 1_000_000.,
    });
    let mut rt = Runtime::new(state, ui::view, (760., 500.), Env::default());
    rt.frame(0.);
    let active = labels(&rt);
    assert!(active.iter().any(|t| t == "1.0 MB/s · 1s left"));
    assert!(active.iter().any(|t| t == "98%"));
    rt.update(|s, _| s.progress.as_mut().unwrap().done = 10_000_000);
    rt.frame(1. / 60.);
    let complete = labels(&rt);
    assert!(complete.iter().any(|t| t == "100%"));
    assert!(
        !complete.iter().any(|t| t.ends_with(" left")),
        "{complete:?}"
    );
}

#[test]
fn catalog_selection_requests_resolution_before_changing_a_link() {
    let mut state = State::default();
    sample(&mut state);
    let (tx, rx) = std::sync::mpsc::channel();
    state.games.sender = Some(tx);
    let mut rt = Runtime::new(
        state,
        ui::view,
        FULL,
        Env {
            system_dark: true,
            scale: 1.,
        },
    );
    tap(&mut rt, "game-2");
    let path = rt.state.picker.clone().unwrap();
    let original = rt.state.lib.rules[&path].game.clone();
    rt.update(|s, _| {
        s.games.results.hits = serde_json::from_value(serde_json::json!([
            {"id":5512140,"name":"CONTROL Resonant"}
        ]))
        .unwrap();
    });
    tap(&mut rt, "result-0");
    assert!(matches!(
        rx.try_recv(),
        Ok((_, games::Request::Resolve(5512140)))
    ));
    assert!(rt.state.games.resolving);
    assert_eq!(rt.state.lib.rules[&path].game, original);
}

#[test]
fn appearance_changes_keep_page_and_sync_state() {
    let mut state = State::default();
    sample(&mut state);
    let mut rt = Runtime::new(
        state,
        ui::view,
        (760., 500.),
        Env {
            system_dark: false,
            scale: 1.,
        },
    );
    tap(&mut rt, "recent");
    tap(&mut rt, "connection");
    for (key, scheme) in [
        ("theme-dark", ColorScheme::Dark),
        ("theme-light", ColorScheme::Light),
        ("theme-system", ColorScheme::System),
    ] {
        tap(&mut rt, key);
        assert_eq!(rt.state.appearance, scheme);
        assert!(rt.state.account_open && rt.state.page == Page::Recent);
        assert!(rt.state.connected && rt.state.lib.running);
    }
}

#[test]
fn storage_updates_keep_account_actions_in_place() {
    use recent::Storage;
    let mut state = State::default();
    sample(&mut state);
    state.username = "a".repeat(48);
    let mut rt = Runtime::new(
        state,
        ui::view,
        (760., 500.),
        Env {
            system_dark: false,
            scale: 1.,
        },
    );
    tap(&mut rt, "connection");
    for key in ["username", "storage", "quota"] {
        assert!(rt.find(key).is_some());
    }
    let position = rt.find("disconnect").unwrap();
    for storage in [
        Storage::Loading,
        Storage::Unavailable,
        Storage::Usage(api::StorageUsage {
            used_bytes: 987_654_321_000,
            quota_bytes: None,
        }),
    ] {
        rt.update(move |s, _| s.storage = storage);
        rt.frame(1. / 60.);
        assert!(rt.find("quota").is_none());
        assert_eq!(rt.find("disconnect"), Some(position));
    }
    tap(&mut rt, "open-alloy");
    assert_eq!(rt.take_url_requests(), [rt.state.lib.instance.clone()]);
    assert!(!rt.state.account_open);
}

#[test]
fn reconnect_uses_the_displayed_server_from_the_window_and_tray() {
    for (size, compact) in [((760., 500.), false), (SMALL, true)] {
        let mut state = State::default();
        scenes::reconnect(&mut state);
        state.compact = compact;
        state.page = Page::Recent;
        state.lib.instance = "https://a-long-server-name-for-alloy.example.com".into();
        // A dismissed server edit must not redirect a one-click sign-in.
        state.url = TextEdit::new("https://different.example.org");
        let mut rt = Runtime::new(
            state,
            ui::view,
            size,
            Env {
                system_dark: true,
                scale: 1.,
            },
        );
        rt.frame(0.);
        assert!(rt.find("error").is_none());
        assert!(rt.find("clip-0").is_none());
        assert!(rt.find("control").is_none());
        tap(&mut rt, "reconnect");
        assert!(rt.state.account_open && !rt.state.compact);
        assert_eq!(rt.state.url.text, rt.state.lib.instance);
        assert_eq!(rt.state.sign_in, Some(api::SignIn::Checking));
        assert!(rt.find("reconnect").is_none());
        assert!(rt.find("sign-in-status").is_some());
        tap(&mut rt, "cancel");
        assert!(rt.state.page == Page::Recent && !rt.state.lib.running);
        assert!(rt.find("url").is_some());
        assert!(rt.state.can_reconnect());
    }
}

#[test]
fn expired_two_way_sessions_can_reconnect_without_read_access() {
    let mut state = State::default();
    scenes::reconnect(&mut state);
    state.account_open = true;
    state.lib.downloads = Some("/home/player/Videos/Alloy".into());
    let mut rt = Runtime::new(
        state,
        ui::view,
        (760., 500.),
        Env {
            system_dark: true,
            scale: 1.,
        },
    );
    rt.frame(0.);
    assert!(labels(&rt).iter().any(|t| t == "Sign in to resume"));
    assert!(rt.find("manage-downloads").is_none());
    assert!(rt.find("browse-downloads").is_none());
    assert!(rt.find("reconnect").is_none());
    assert!(rt.find("login-uploads").is_some());
    rt.update(|s, _| s.url = TextEdit::new("https://other.example"));
    rt.frame(0.);
    assert!(rt.find("login-uploads").is_none());
    rt.update(|s, _| s.url = TextEdit::new(&s.lib.instance));
    tap(&mut rt, "login-uploads");
    assert_eq!(rt.state.sign_in, Some(api::SignIn::Checking));
    tap(&mut rt, "cancel");
    assert!(rt.state.lib.downloads.is_some());
}

#[test]
fn clicks_around_the_text_focus_the_whole_field() {
    for (scene, key) in [("connect", "url"), ("game-search", "query")] {
        let mut state = State::default();
        let (_, setup) = scenes::SCENES
            .iter()
            .find(|(name, _)| *name == scene)
            .unwrap();
        setup(&mut state);
        let mut rt = Runtime::new(state, ui::view, (760., 500.), Env::default());
        rt.frame(0.);
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_down(x, y - 15.);
        rt.pointer_up(x, y - 15.);
        rt.frame(1. / 60.);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some(key) && e.focused)
        );
    }
}

#[test]
fn first_run_sign_in_keeps_the_retry_form_clear_of_folder_controls() {
    let mut rt = Runtime::new(State::default(), ui::view, (760., 500.), Env::default());
    tap(&mut rt, "connection");
    rt.update(|s, _| {
        s.url = TextEdit::new("https://clips.example.org");
        s.login_error = Some("No Alloy server answered at that address.".into());
    });
    rt.frame(1. / 60.);
    assert!(rt.find("login-error").is_some() && rt.find("login").is_some());
    assert!(rt.find("choose").is_none());
    tap(&mut rt, "close-sign-in");
    assert!(rt.find("choose").is_some());
    tap(&mut rt, "connection");
    assert_eq!(rt.state.url.text, "https://clips.example.org");
}

#[test]
fn first_launch_and_pending_restore_do_not_offer_another_sign_in() {
    let mut state = State::default();
    assert!(!state.can_reconnect());
    scenes::reconnect(&mut state);
    state.lib.signed_in = true;
    assert!(!state.can_reconnect());
}

#[test]
fn account_menu_preserves_the_page_and_pending_approval() {
    let mut rt = Runtime::new(
        State::default(),
        ui::view,
        FULL,
        Env {
            system_dark: true,
            scale: 1.,
        },
    );
    tap(&mut rt, "recent");
    tap(&mut rt, "connection");
    assert!(rt.find("url").is_some());
    rt.state.url = TextEdit::new("https://clips.example.org");
    tap(&mut rt, "login");
    assert_eq!(rt.state.sign_in, Some(api::SignIn::Checking));
    assert!(rt.find("sign-in-status").is_some());
    assert!(rt.find("url").is_none());
    rt.update(|s, _| s.sign_in = Some(api::SignIn::Approving));
    assert!(rt.find("cancel").is_some());
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: Default::default(),
    });
    rt.frame(1. / 60.);
    assert!(!rt.state.account_open);
    assert_eq!(rt.state.sign_in, Some(api::SignIn::Approving));
    assert!(rt.state.page == Page::Recent);
    tap(&mut rt, "connection");
    tap(&mut rt, "cancel");
    assert!(rt.state.sign_in.is_none());
    assert!(rt.find("sign-in-status").is_none());
    assert!(rt.find("url").is_some());
    assert_eq!(rt.state.url.text, "https://clips.example.org");
    tap(&mut rt, "folders");
    assert!(!rt.state.account_open);
}
#[test]
fn folder_controls_preserve_choices_and_confirm_removal() {
    let mut s = State::default();
    sample(&mut s);
    let mut rt = Runtime::new(
        s,
        ui::view,
        (760., 500.),
        Env {
            system_dark: true,
            scale: 1.,
        },
    );
    tap(&mut rt, "pause-0");
    assert!(!rt.state.lib.has_active_folder());
    assert!(rt.state.lib.running);
    tap(&mut rt, "pause-0");
    assert!(rt.state.lib.has_active_folder());
    tap(&mut rt, "remove-0");
    tap(&mut rt, "keep");
    assert_eq!(rt.state.lib.roots.len(), 1);
    tap(&mut rt, "remove-0");
    tap(&mut rt, "confirm-remove");
    assert!(rt.state.lib.roots.is_empty());
    assert!(rt.state.folders.is_empty());
    assert!(rt.find("choose").is_some());
    assert_eq!(rt.state.recent.len(), 3);
}
#[test]
fn recent_clips_and_tray_show_alloy_dates_after_a_download() {
    for (compact, size) in [(false, (760., 500.)), (true, SMALL)] {
        let mut state = State::default();
        sample_files(&mut state);
        state.navigate(Page::Recent);
        state.compact = compact;
        state.recent[0].synced = std::time::SystemTime::now();
        let mut rt = Runtime::new(state, ui::view, size, Env::default());
        rt.frame(0.);
        let visible = labels(&rt);
        assert!(visible.iter().any(|t| t == "Published"));
        assert!(visible.iter().any(|t| t.ends_with(", 2022")));
        assert!(visible.iter().any(|t| t.ends_with(", 2021")));
        assert!(!visible.iter().any(|t| t.contains("Just now")));
        assert_eq!(visible.iter().any(|t| t == "Counter-Strike 2"), !compact);
        for element in rt.elements() {
            if element
                .text
                .as_deref()
                .is_some_and(|t| t.starts_with(" · "))
            {
                assert!(!element.text_cut, "Clipped date {:?}", element.text);
            }
        }
    }
}

#[test]
fn missing_pairs_stay_out_of_recent_and_tray_while_local_copies_can_be_reuploaded() {
    let mut state = State::default();
    sample_metadata(&mut state, true);
    state.metadata.get_mut("0").unwrap().unavailable = true;
    assert_eq!(
        state
            .recent_rows(true)
            .map(|(_, r)| r.remote.id.as_str())
            .collect::<Vec<_>>(),
        ["1", "2", "3"]
    );
    assert_eq!(state.recent_rows(false).count(), 3);
    for meta in state.metadata.values_mut() {
        meta.unavailable = true;
    }
    assert_eq!(state.recent_rows(true).count(), 0);
    assert_eq!(state.recent_rows(false).count(), 0);
    let mut local = State::default();
    sample_files(&mut local);
    assert!(
        local
            .recent_rows(false)
            .any(|(_, row)| row.remote.id == "4")
    );
    assert!(!local.recent_rows(true).any(|(_, row)| row.remote.id == "4"));
}

#[test]
fn two_way_is_opt_in_and_sync_works_with_just_a_download_folder() {
    let mut state = State::default();
    sample(&mut state);
    state.lib.remove(&state.lib.roots.first().unwrap().clone());
    assert!(!state.lib.running && state.lib.downloads.is_none());
    let mut rt = Runtime::new(
        state,
        ui::view,
        (760., 500.),
        Env {
            system_dark: true,
            scale: 1.,
        },
    );
    tap(&mut rt, "two-way");
    assert!(!labels(&rt).iter().any(|t| t == "Enabled"));
    assert!(rt.find("choose-downloads").is_some());
    assert!(rt.find("enable-downloads").is_none());
    let dir = PathBuf::from("/home/player/Downloads/Alloy");
    rt.update(|s, _| {
        s.download_target = Some(dir.clone());
        s.error = "Sign-in declined. Upload-only access is unchanged.".into();
    });
    rt.frame(0.);
    assert!(rt.state.lib.downloads.is_none());
    assert!(rt.find("error").unwrap().1 < rt.find("enable-downloads").unwrap().1);
    assert_eq!(
        labels(&rt)
            .iter()
            .filter(|t| t.starts_with("Sign-in declined"))
            .count(),
        1
    );
    tap(&mut rt, "enable-downloads");
    assert!(rt.state.error.is_empty());
    assert_eq!(rt.state.lib.downloads.as_ref(), Some(&dir));
    assert!(!rt.state.lib.running && rt.state.lib.roots.is_empty());
    tap(&mut rt, "control");
    assert!(rt.state.lib.running);
    tap(&mut rt, "browse-downloads");
    assert_eq!(rt.state.folder.as_ref(), Some(&dir));
    tap(&mut rt, "open-folder");
    assert_eq!(rt.take_path_requests()[0].path, dir);
    tap(&mut rt, "back-folders");
    tap(&mut rt, "manage-downloads");
    assert!(labels(&rt).iter().any(|t| t == "Enabled"));
    rt.update(|s, _| s.sign_in = Some(api::SignIn::Approving));
    tap(&mut rt, "cancel-access");
    assert!(rt.state.lib.downloads.is_some() && rt.state.lib.running);
    tap(&mut rt, "disable-downloads");
    assert!(rt.state.lib.downloads.is_none() && !rt.state.lib.running);
}

#[test]
fn restore_pages_drop_missing_pairs_and_recover_when_the_last_page_disappears() {
    let mut state = State::default();
    sample_downloads(&mut state);
    let sample = state.on_alloy[0].clone();
    for _ in 0..files::PAGE_SIZE {
        state.on_alloy.push(api::Original {
            id: uuid::Uuid::new_v4(),
            ..sample.clone()
        });
    }
    let mut rt = Runtime::new(
        state,
        ui::view,
        (760., 500.),
        Env {
            system_dark: true,
            scale: 1.,
        },
    );
    tap(&mut rt, "on-alloy");
    assert_eq!(rt.state.visible_originals().len(), files::PAGE_SIZE);
    tap(&mut rt, "next");
    assert_eq!(rt.state.visible_originals().len(), 1);
    let last = rt.state.visible_originals()[0].id.to_string();
    tap(&mut rt, "alloy-0");
    assert!(rt.take_url_requests()[0].ends_with(&last));
    rt.update(move |s, _| {
        s.metadata.insert(
            last,
            recent::Metadata {
                unavailable: true,
                clip: None,
            },
        );
        s.update_missing_copies();
    });
    rt.frame(0.);
    assert_eq!(rt.state.restore_page, 0);
    assert_eq!(rt.state.visible_originals().len(), files::PAGE_SIZE);
    assert!(rt.find("next").is_none());
    rt.update(|s, _| {
        s.on_alloy.clear();
        s.pending_downloads = 2;
    });
    rt.frame(0.);
    assert!(
        labels(&rt)
            .iter()
            .any(|text| text == "No missing recordings to restore")
    );
    tap(&mut rt, "show-downloads");
    assert_eq!(rt.state.folder, rt.state.lib.downloads);
}

#[test]
fn restores_are_explicit_and_never_switch_on_automatic_transfers() {
    let mut state = State::default();
    sample_downloads(&mut state);
    state.lib.running = false;
    let mut rt = Runtime::new(
        state,
        ui::view,
        (760., 500.),
        Env {
            system_dark: false,
            scale: 1.,
        },
    );
    tap(&mut rt, "on-alloy");
    let details = labels(&rt);
    assert!(details.iter().any(|t| t == "Counter-Strike 2"));
    assert!(
        details
            .iter()
            .any(|t| t.starts_with("Unlisted · 540.0 MB · ") && t.ends_with(", 2021"))
    );
    tap(&mut rt, "restore-0");
    assert!(
        rt.state
            .restores
            .contains(&uuid::Uuid::from_u128(3).to_string())
    );
    assert!(rt.find("restore-0").is_none());
    assert!(rt.take_url_requests().is_empty());
    tap(&mut rt, "recent");
    assert!(rt.find("restore-0").is_none());
    assert!(rt.find("restore-1").is_none());
    assert!(rt.find("reupload-4").is_some());
    tap(&mut rt, "restore-3");
    assert!(rt.state.restores.contains("3"));
    assert!(!rt.state.lib.running);
    assert!(rt.take_url_requests().is_empty());
    tap(&mut rt, "clip-3");
    assert_eq!(rt.take_url_requests().len(), 1);
    rt.update(|s, _| {
        s.restores.clear();
        s.lib.downloads = None;
    });
    rt.frame(0.);
    assert!(rt.find("restore-3").is_none());
}

#[test]
fn tray_approval_can_be_cancelled_without_toggling_sync() {
    for (connected, running) in [(false, false), (true, false), (true, true)] {
        let mut state = State::default();
        if connected {
            sample(&mut state);
            state.lib.running = running;
        }
        state.compact = true;
        state.sign_in = Some(api::SignIn::Approving);
        let mut rt = Runtime::new(state, ui::view, SMALL, Env::default());
        rt.frame(0.);
        assert!(rt.find("control").is_none());
        let text = labels(&rt);
        assert_eq!(
            text.iter()
                .filter(|t| *t == api::SignIn::Approving.label())
                .count(),
            1
        );
        assert!(!text.iter().any(|t| t == "Sign in to see recent clips"));
        keyboard_activate(&mut rt, "cancel-access");
        assert!(rt.state.sign_in.is_none() && rt.state.compact);
        assert_eq!(rt.state.lib.running, running);
        assert_eq!(rt.state.connected, connected);
        assert!(rt.find("control").is_some());
    }
}

#[test]
fn tray_keeps_the_full_window_button_usable_during_downloads_and_errors() {
    let mut state = State::default();
    let (_, setup) = scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "downloading-tray")
        .unwrap();
    setup(&mut state);
    let mut rt = Runtime::new(state, ui::view, SMALL, Env::default());
    rt.frame(0.);
    assert!(rt.find("download").is_some() && rt.find("error").is_some());
    let elements = rt.elements();
    let [_, history_top, _, height] = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("history"))
        .unwrap()
        .rect;
    let [_, y, _, h] = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("full"))
        .unwrap()
        .rect;
    assert!(height >= 56. && history_top + height <= y && y + h <= SMALL.1);
    tap(&mut rt, "full");
    assert!(!rt.state.compact);
    assert!(rt.take_url_requests().is_empty());
}

#[test]
fn keyboard_recovery_works_while_paused_without_opening_a_link() {
    for action in ["restore-3", "reupload-4"] {
        let mut state = State::default();
        sample_downloads(&mut state);
        state.navigate(Page::Recent);
        state.lib.running = false;
        let mut rt = Runtime::new(state, ui::view, (760., 500.), Env::default());
        keyboard_activate(&mut rt, action);
        assert!(rt.take_url_requests().is_empty());
        assert!(rt.take_path_requests().is_empty());
        assert!(!rt.state.lib.running);
        assert_eq!(rt.state.restores.contains("3"), action == "restore-3");
        assert_eq!(rt.state.reuploads.contains("4"), action == "reupload-4");
    }
}

#[test]
fn long_folder_titles_leave_room_for_the_pager_and_open_folder() {
    for width in [760., 950., 1440.] {
        let mut state = State::default();
        sample_files(&mut state);
        let path = state.folder.take().unwrap();
        let folder = path.with_file_name("Competitive season highlights ".repeat(6));
        let files = state.files.remove(&path).unwrap();
        state.files.insert(folder.clone(), files);
        state.folder = Some(folder.clone());
        let mut rt = Runtime::new(state, ui::view, (width, 500.), Env::default());
        rt.frame(0.);
        let elements = rt.elements();
        let bounds = |key| {
            elements
                .iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap()
                .rect
        };
        let [x, _, w, _] = bounds("open-folder");
        let [page_x, _, page_w, _] = bounds("next");
        let [left, _, content_w, _] = bounds("content");
        assert!(
            page_x + page_w < x && x + w <= left + content_w - 24.,
            "width {width}"
        );
        assert!(
            elements
                .iter()
                .any(|e| e.text.as_deref() == Some("Open folder") && !e.text_cut)
        );
        keyboard_activate(&mut rt, "open-folder");
        assert_eq!(rt.take_path_requests()[0].path, folder);
        tap(&mut rt, "open-folder");
        assert_eq!(rt.take_path_requests()[0].path, folder);
    }
}

#[test]
fn browse_recordings_open_local_and_remote_and_page_without_enabling_sync() {
    let mut state = State::default();
    sample_files(&mut state);
    let folder = state.folder.clone().unwrap();
    state.lib.running = false;
    state.lib.toggle(folder.clone());
    let mut rt = Runtime::new(
        state,
        ui::view,
        (760., 500.),
        Env {
            system_dark: true,
            scale: 1.,
        },
    );
    tap(&mut rt, "back-folders");
    assert!(rt.state.folder.is_none());
    tap(&mut rt, "browse-2");
    assert_eq!(rt.state.folder.as_ref(), Some(&folder));
    assert_eq!(rt.state.visible_files().len(), files::PAGE_SIZE);
    let info = labels(&rt);
    assert!(info.iter().any(|t| t == "Local only"));
    assert!(info.iter().any(|t| t == "Unavailable on Alloy"));
    tap(&mut rt, "file-0");
    assert_eq!(
        rt.take_path_requests()[0].path,
        rt.state.visible_files()[0].path
    );
    assert!(rt.take_url_requests().is_empty());
    tap(&mut rt, "remote-0");
    assert_eq!(
        rt.take_url_requests(),
        ["https://alloy.example/games/uncategorised/clips/0"]
    );
    assert!(rt.take_path_requests().is_empty());
    tap(&mut rt, "open-folder");
    assert_eq!(rt.take_path_requests()[0].path, folder);
    assert!(rt.find("remote-1").is_none());
    assert!(rt.find("reupload-0").is_none());
    assert!(rt.find("remote-2").is_none());
    assert!(rt.find("reupload-2").is_none());
    tap(&mut rt, "next");
    assert_eq!(rt.state.visible_files().len(), 16);
    assert!(rt.find("next").is_none());
    tap(&mut rt, "prev");
    assert_eq!(rt.state.file_page, 0);
    tap(&mut rt, "reupload-1");
    assert!(rt.state.reuploads.contains("4"));
    assert!(rt.find("reupload-1").is_none());
    assert!(!rt.state.lib.running && !rt.state.lib.active(&folder));
    tap(&mut rt, "recent");
    assert!(rt.state.folder.is_none());
    assert!(rt.find("reupload-4").is_none());
}

#[test]
fn recent_reupload_requires_a_matching_file_and_a_connection() {
    let mut state = State::default();
    sample_files(&mut state);
    let folder = state.folder.clone().unwrap();
    state.navigate(Page::Recent);
    let mut rt = Runtime::new(
        state,
        ui::view,
        FULL,
        Env {
            system_dark: false,
            scale: 1.,
        },
    );
    rt.frame(0.);
    assert!(rt.find("reupload-4").is_some());
    rt.update(|s, _| s.connected = false);
    rt.frame(0.);
    assert!(rt.find("reupload-4").is_none());
    rt.update(move |s, _| {
        s.connected = true;
        s.files.get_mut(&folder).unwrap()[1].remote = None;
    });
    rt.frame(0.);
    assert!(rt.find("reupload-4").is_none());
}

#[test]
fn folders_and_tray_share_state() {
    let mut s = State::default();
    sample(&mut s);
    let mut rt = Runtime::new(
        s,
        ui::view,
        FULL,
        Env {
            system_dark: true,
            scale: 1.,
        },
    );
    tap(&mut rt, "toggle-1");
    assert!(!rt.state.lib.rules[&rt.state.lib.roots.first().unwrap().join("Apex Legends")].enabled);
    tap(&mut rt, "game-2");
    assert!(rt.state.picker.is_some());
    tap(&mut rt, "unlink");
    assert!(
        rt.state.lib.rules[&rt.state.lib.roots.first().unwrap().join("Counter-Strike 2")]
            .game
            .is_none()
    );
    rt.update(|s, _| s.show_popup(None));
    rt.frame(1. / 60.);
    assert!(rt.state.compact);
    assert!(rt.find("dismiss").is_some());
    tap(&mut rt, "control");
    assert!(!rt.state.lib.running);
    tap(&mut rt, "full");
    assert!(!rt.state.compact);
    tap(&mut rt, "recent");
    assert!(rt.find("clip-0").is_some());
    tap(&mut rt, "connection");
    assert!(rt.find("disconnect").is_some());
    assert!(rt.find("open-alloy").is_some());
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: Default::default(),
    });
    rt.frame(1. / 60.);
    assert!(!rt.state.account_open);
    assert!(rt.find("clip-0").is_some());
}

#[test]
fn paused_folders_problems_and_queued_restores_stay_visible() {
    let mut state = State::default();
    sample_downloads(&mut state);
    let mut rt = Runtime::new(state, ui::view, (760., 500.), Env::default());
    tap(&mut rt, "on-alloy");
    let slot = rt.find("restore-0").unwrap();
    tap(&mut rt, "restore-0");
    assert!(rt.find("restore-0").is_none());
    let queued = rt
        .elements()
        .into_iter()
        .find(|e| e.text.as_deref() == Some("Queued"))
        .unwrap();
    // The status takes the button's place instead of shifting the row.
    let [x, _, w, _] = queued.rect;
    assert!((x..x + w).contains(&slot.0), "{x} {w} {slot:?}");
    tap(&mut rt, "back-folders");
    assert!(!labels(&rt).iter().any(|t| t == "Paused"));
    tap(&mut rt, "pause-0");
    assert!(labels(&rt).iter().any(|t| t == "Paused"));
    tap(&mut rt, "game-2");
    tap(&mut rt, "back");
    assert!(rt.state.picker.is_none() && rt.find("pause-0").is_some());
    rt.update(|s, _| {
        s.error = "Sync stopped.".into();
        s.compact = true;
    });
    rt.frame(1. / 60.);
    assert!(rt.find("error").is_some());
    assert!(labels(&rt).iter().any(|t| t == "Sync stopped."));
}
