use super::*;
use crate::activity::{Outcome, Tab};
use crate::scenes::{sample, sample_activity, sample_downloads, sample_files, sample_metadata};
use rune::{Env, Runtime};

fn tap(rt: &mut Runtime<State>, key: &str) {
    rt.frame(0.);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1. / 60.);
}

/// Scrolls the page until the control is clear of the bar at the bottom.
fn scroll_to(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..40 {
        rt.frame(1. / 60.);
        let (_, bottom) = rt.find("bar").expect("Missing bar");
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
        if y < bottom - 60. {
            return;
        }
        rt.wheel(x, 200., -40.);
    }
    panic!("Could not scroll to {key}");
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
    assert!(active.iter().any(|t| t == "1s left at 1.0 MB/s"));
    assert!(active.iter().any(|t| t == "98%"));
    rt.update(|s, _| s.progress.as_mut().unwrap().done = 10_000_000);
    rt.frame(1. / 60.);
    let complete = labels(&rt);
    assert!(complete.iter().any(|t| t == "100%"));
    assert!(
        !complete.iter().any(|t| t.contains(" left")),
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
    // A row takes presses once it starts to fade in.
    for _ in 0..6 {
        rt.frame(1. / 60.);
    }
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
    tap(&mut rt, "open-server");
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
        state.lib.instance = "https://a-long-server-name-for-funkbild.example.com".into();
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
    state.lib.downloads = Some("/home/player/Videos/Funkbild".into());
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
fn first_run_asks_for_a_server_before_showing_anything_else() {
    let mut rt = Runtime::new(State::default(), ui::view, (760., 500.), Env::default());
    rt.frame(0.);
    for key in ["folders", "recent", "connection", "choose", "bar"] {
        assert!(rt.find(key).is_none(), "{key}");
    }
    rt.update(|s, _| s.url = TextEdit::new("https://clips.example.org"));
    tap(&mut rt, "login");
    assert_eq!(rt.state.sign_in, Some(api::SignIn::Checking));
    assert!(rt.find("url").is_none() && rt.find("cancel").is_some());
    // The worker reports a failure this way. The address stays for a retry.
    rt.update(|s, _| {
        s.sign_in = None;
        s.account_open = true;
        s.login_error = Some("No Funkbild server answered at that address.".into());
    });
    rt.frame(1. / 60.);
    assert!(rt.find("login-error").is_some() && rt.find("login").is_some());
    assert_eq!(rt.state.url.text, "https://clips.example.org");
    rt.update(|s, _| {
        s.connected = true;
        s.account_open = false;
        s.lib.instance = "https://clips.example.org".into();
    });
    rt.frame(1. / 60.);
    assert!(rt.find("url").is_none() && rt.find("choose").is_some());
}

#[test]
fn a_saved_account_skips_the_first_run_page() {
    let mut state = State::default();
    state.lib.instance = "https://clips.example.org".into();
    state.lib.signed_in = true;
    let mut rt = Runtime::new(state, ui::view, (760., 500.), Env::default());
    rt.frame(0.);
    assert!(rt.find("welcome").is_none() && rt.find("folders").is_some());
    assert!(labels(&rt).iter().any(|t| t == "Connecting"));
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
    let mut state = State::default();
    scenes::reconnect(&mut state);
    let mut rt = Runtime::new(
        state,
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
fn recent_clips_and_tray_show_server_dates_after_a_download() {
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
                .is_some_and(|t| t.ends_with(", 2021") || t.ends_with(", 2022"))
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
    assert!(!labels(&rt).iter().any(|t| t == "On"));
    assert!(rt.find("choose-downloads").is_some());
    assert!(rt.find("enable-downloads").is_none());
    let dir = PathBuf::from("/home/player/Downloads/Funkbild");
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
    assert!(labels(&rt).iter().any(|t| t == "On"));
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
    let sample = state.server_only[0].clone();
    for _ in 0..files::PAGE_SIZE {
        state.server_only.push(api::Original {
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
    tap(&mut rt, "server-only");
    assert_eq!(rt.state.visible_originals().len(), files::PAGE_SIZE);
    tap(&mut rt, "next");
    assert_eq!(rt.state.visible_originals().len(), 1);
    let last = rt.state.visible_originals()[0].id.to_string();
    tap(&mut rt, "original-0");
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
        s.server_only.clear();
        s.pending_downloads = 2;
    });
    rt.frame(0.);
    assert!(labels(&rt).iter().any(|text| text == "Nothing to restore"));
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
    tap(&mut rt, "server-only");
    let details = labels(&rt);
    assert!(details.iter().any(|t| t == "Counter-Strike 2"));
    assert!(details.iter().any(|t| t == "540 MB"));
    assert!(details.iter().any(|t| t.ends_with(", 2021")));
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
    scroll_to(&mut rt, "restore-3");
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
    let [_, notice, _, _] = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("error"))
        .unwrap()
        .rect;
    // All three clips stay readable between the header and the notice.
    assert!(y + h <= history_top && height >= 3. * 61.);
    assert!(history_top + height <= notice);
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
    assert!(rt.find("upload-2").is_some() && rt.find("upload-0").is_none());
    assert!(info.iter().any(|t| t == "No longer on Funkbild"));
    tap(&mut rt, "file-0");
    assert_eq!(
        rt.take_path_requests()[0].path,
        rt.state.visible_files()[0].path
    );
    assert!(rt.take_url_requests().is_empty());
    tap(&mut rt, "remote-0");
    assert_eq!(
        rt.take_url_requests(),
        ["https://funkbild.example/games/uncategorised/clips/0"]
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
    assert!(rt.find("open-server").is_some());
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
    tap(&mut rt, "server-only");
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
    scroll_to(&mut rt, "game-2");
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

#[test]
fn welcome_stays_centered_and_inside_small_windows() {
    for (width, height) in [MIN, (380., 420.), (500., 480.), (627., 687.), (760., 500.)] {
        let mut rt = Runtime::new(State::default(), ui::view, (width, height), Env::default());
        rt.frame(0.);
        let elements = rt.elements();
        let rect = |key| {
            elements
                .iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("Missing {key} at {width}x{height}"))
                .rect
        };
        let [bar_x, bar_y, bar_w, bar_h] = rect("toolbar");
        let [x, y, w, h] = rect("welcome");
        let left = x;
        let right = width - (x + w);
        assert!(bar_x >= 0. && bar_x + bar_w <= width + 0.5);
        assert!(
            left >= 15. && right >= 15. && (left - right).abs() <= 1.5,
            "Off-center welcome at {width}x{height}: rect={:?}",
            [x, y, w, h]
        );
        assert!(
            y >= bar_y + bar_h - 0.5,
            "Welcome overlaps header at {width}x{height}: card y={y}, header bottom={}",
            bar_y + bar_h
        );
        assert!(
            y + h <= height + 0.5,
            "Welcome overflows bottom at {width}x{height}: bottom={}",
            y + h
        );
    }
}

#[test]
fn narrow_windows_keep_controls_in_bounds_and_non_overlapping() {
    for (width, height) in [MIN, (500., 480.), (627., 687.)] {
        // Folders view: header, heading actions, and stacked/compact folder controls.
        let mut state = State::default();
        sample(&mut state);
        let mut rt = Runtime::new(state, ui::view, (width, height), Env::default());
        rt.frame(0.);
        let bounds = |rt: &Runtime<State>, key: &str| {
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("Missing {key} at {width}x{height}"))
                .rect
        };
        let [cx, _, cw, _] = bounds(&rt, "connection");
        let [rx, _, rw, _] = bounds(&rt, "recent");
        assert!(
            rx + rw <= cx + 0.5 && cx + cw <= width + 0.5,
            "Header overflow at {width}x{height}: recent={:?}, connection={:?}",
            [rx, rw],
            [cx, cw]
        );
        let [px, _, pw, _] = bounds(&rt, "pause-0");
        let [rmx, _, rmw, _] = bounds(&rt, "remove-0");
        assert!(
            px + pw <= rmx + 0.5 && rmx + rmw <= width + 0.5,
            "Folder heading overflow at {width}x{height}"
        );
        let [bx, by, bw, bh] = bounds(&rt, "browse-2");
        let [gx, gy, gw, _] = bounds(&rt, "game-2");
        let [tx, _, tw, _] = bounds(&rt, "toggle-2");
        assert!(
            bx + bw <= tx + 0.5 && gx + gw <= tx + 0.5 && tx + tw <= width + 0.5,
            "Folder row overflow at {width}x{height}"
        );
        if width < 500. {
            assert!(
                gy >= by + bh - 0.5,
                "Stacked game row overlaps folder row at {width}x{height}"
            );
        } else {
            assert!(
                bx + bw <= gx + 0.5,
                "Folder overlaps game column at {width}x{height}"
            );
        }
        scroll_to(&mut rt, "toggle-1");
        tap(&mut rt, "toggle-1");
        assert!(
            !rt.state.lib.rules[&rt.state.lib.roots.first().unwrap().join("Apex Legends")].enabled,
            "Toggle failed at {width}x{height}"
        );

        // Recordings view: title, action slot, and header stay inside bounds.
        let mut files_state = State::default();
        sample_files(&mut files_state);
        let mut rt = Runtime::new(files_state, ui::view, (width, height), Env::default());
        rt.frame(0.);
        let [fx, _, fw, _] = bounds(&rt, "file-0");
        let [remx, _, remw, _] = bounds(&rt, "remote-0");
        assert!(
            fw >= 150. && fx + fw <= remx + 0.5 && remx + remw <= width + 0.5,
            "Recording row cramped or overflowing at {width}x{height}: file={:?}, remote={:?}",
            [fx, fw],
            [remx, remw]
        );
        let [ox, _, ow, _] = bounds(&rt, "open-folder");
        let [nx, _, nw, _] = bounds(&rt, "next");
        assert!(
            nx + nw <= ox + 0.5 && ox + ow <= width + 0.5,
            "Recordings header overflow at {width}x{height}"
        );

        // Activity: names stay readable next to the row's actions.
        let mut activity_state = State::default();
        sample_activity(&mut activity_state);
        let mut rt = Runtime::new(activity_state, ui::view, (width, height), Env::default());
        rt.frame(0.);
        let [navx, _, navw, _] = bounds(&rt, "recent");
        let [accx, _, accw, _] = bounds(&rt, "connection");
        assert!(
            navx + navw <= accx + 0.5 && accx + accw <= width + 0.5,
            "Header overflow on Activity at {width}x{height}"
        );
        rt.update(|s, _| s.navigate(Page::Folders));
        rt.frame(1. / 60.);
        let [navx, _, navw, _] = bounds(&rt, "recent");
        let [accx, _, accw, _] = bounds(&rt, "connection");
        assert!(
            navx + navw <= accx + 0.5 && accw >= 70. && accx + accw <= width + 0.5,
            "Failures crowd the header at {width}x{height}: {accw}"
        );
        assert_eq!(rt.find("review").is_some(), width < 600.);
        assert_eq!(labels(&rt).iter().any(|t| t == "2 failed"), width >= 600.);
        rt.update(|s, _| s.navigate(Page::Activity));
        rt.frame(1. / 60.);
        assert!(rt.find("review").is_none());
        assert!(!labels(&rt).iter().any(|t| t == "2 failed"));
        for key in ["tab-done", "activity-search", "retry-all", "retry-0"] {
            let [x, _, w, _] = bounds(&rt, key);
            assert!(
                x >= 0. && x + w <= width + 0.5,
                "{key} overflows at {width}x{height}"
            );
        }
        let [skip, _, _, _] = bounds(&rt, "skip-0");
        let name = rt
            .elements()
            .into_iter()
            .find(|e| {
                e.text
                    .as_deref()
                    .is_some_and(|t| t.starts_with("Not enough space"))
            })
            .unwrap();
        assert!(
            name.rect[2] >= 110. && name.rect[0] + name.rect[2] <= skip + 0.5,
            "Cramped activity row at {width}x{height}: {:?}, {skip}",
            name.rect
        );

        // Server-only restore list: title stays readable and action stays in bounds.
        let mut dl_state = State::default();
        sample_downloads(&mut dl_state);
        dl_state.page = Page::ServerOnly;
        let mut rt = Runtime::new(dl_state, ui::view, (width, height), Env::default());
        rt.frame(0.);
        let [orig_x, _, orig_w, _] = bounds(&rt, "original-0");
        let [rest_x, _, rest_w, _] = bounds(&rt, "restore-0");
        assert!(
            orig_w >= 150. && orig_x + orig_w <= rest_x + 0.5 && rest_x + rest_w <= width + 0.5,
            "Server-only row cramped or overflowing at {width}x{height}: orig={:?}, restore={:?}",
            [orig_x, orig_w],
            [rest_x, rest_w]
        );

        // Two-way setup: explanatory text stays within the viewport.
        let mut tw_state = State::default();
        sample(&mut tw_state);
        tw_state.page = Page::TwoWay;
        tw_state.download_target = Some("/home/player/Videos/Funkbild".into());
        let mut rt = Runtime::new(tw_state, ui::view, (width, height), Env::default());
        rt.frame(0.);
        let note = rt
            .elements()
            .into_iter()
            .find(|e| {
                e.text
                    .as_deref()
                    .is_some_and(|t| t.starts_with("Your browser asks you"))
            })
            .unwrap();
        assert!(
            note.rect[0] + note.rect[2] <= width + 0.5,
            "Two-way note overflows at {width}x{height}: {:?}",
            note.rect
        );
    }
}

#[test]
fn row_text_stays_clear_of_the_hover_edge() {
    type Setup = fn(&mut State);
    let views: [(Setup, &str); 7] = [
        (sample_activity, "tab-"),
        (sample_activity, "activity-file-"),
        (sample, "browse-"),
        (sample, "game-"),
        (sample_files, "file-"),
        (sample_files, "remote-"),
        (
            |s| {
                sample_downloads(s);
                s.page = Page::ServerOnly;
            },
            "original-",
        ),
    ];
    for width in [360., 500., 627., 760., 1440.] {
        for (setup, prefix) in views {
            let mut state = State::default();
            setup(&mut state);
            // Tall enough that no row is scrolled behind the bar.
            let mut rt = Runtime::new(state, ui::view, (width, 2400.), Env::default());
            rt.frame(0.);
            let elements = rt.elements();
            let mut checked = 0;
            for row in elements
                .iter()
                .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with(prefix)))
            {
                let [x, y, w, h] = row.rect;
                for text in elements.iter().filter(|e| e.text.is_some()) {
                    let [tx, ty, tw, th] = text.rect;
                    let (cx, cy) = (tx + tw / 2., ty + th / 2.);
                    if cx < x || cx > x + w || cy < y || cy > y + h {
                        continue;
                    }
                    assert!(
                        tx >= x + 9.5 && tx + tw <= x + w - 9.5,
                        "{:?} touches the edge of {:?} at {width}",
                        text.text,
                        row.key
                    );
                    checked += 1;
                }
            }
            assert!(checked > 0, "No {prefix} rows at {width}");
        }
    }
}

#[test]
fn activity_rows_offer_what_each_transfer_still_allows() {
    let mut state = State::default();
    sample_activity(&mut state);
    let mut rt = Runtime::new(state, ui::view, (950., 1200.), Env::default());
    rt.frame(0.);
    let visible = labels(&rt);
    for status in ["Uploading", "Queued", "Failed", "Skipped", "Published"] {
        assert!(visible.iter().any(|t| t == status), "Missing {status}");
    }
    assert!(visible.iter().any(|t| t.starts_with("Not enough space")));
    let outcome = |rt: &Runtime<State>, i: usize| rt.state.activity[i].outcome.clone();

    // Stop leaves the row readable while the current part finishes.
    tap(&mut rt, "skip-2");
    assert_eq!(outcome(&rt, 2), Outcome::Skipped);
    assert!(labels(&rt).iter().any(|t| t == "Stopping"));
    tap(&mut rt, "skip-3");
    assert_eq!(outcome(&rt, 3), Outcome::Skipped);
    tap(&mut rt, "retry-3");
    assert_eq!(outcome(&rt, 3), Outcome::Queued(None));

    tap(&mut rt, "tab-failed");
    assert_eq!(rt.state.visible_activity().0.len(), 2);
    tap(&mut rt, "retry-all");
    assert_eq!(rt.state.failures(), 0);
    assert!(labels(&rt).iter().any(|t| t == "Nothing failed"));
    assert!(rt.find("retry-all").is_none());
    assert!(rt.take_url_requests().is_empty() && rt.take_path_requests().is_empty());

    rt.update(|s, _| {
        s.show_tab(Tab::All);
        s.filter.query = TextEdit::new("ELDEN");
    });
    rt.frame(1. / 60.);
    assert!(rt.state.follow_search() && !rt.state.follow_search());
    assert!(rt.state.visible_activity().0.iter().all(|e| {
        e.path.to_string_lossy().contains("Elden") || e.remote.as_ref().is_some_and(|r| r.id == "2")
    }));
    // Nothing on this page can act for someone who is signed out.
    rt.update(|s, _| {
        s.connected = false;
        s.filter.query = TextEdit::new("");
    });
    rt.frame(1. / 60.);
    assert!(rt.find("skip-0").is_none() && rt.find("retry-0").is_none());
}

#[test]
fn only_links_that_work_for_others_can_be_copied() {
    // Clip 0 is public and clip 3 unlisted. The rest are private or gone.
    for (page, size, compact) in [
        (Page::Activity, (950., 1400.), false),
        (Page::Recent, (950., 1400.), false),
        (Page::Recent, SMALL, true),
    ] {
        let mut state = State::default();
        sample_activity(&mut state);
        state.page = page;
        state.compact = compact;
        let mut rt = Runtime::new(state, ui::view, size, Env::default());
        rt.frame(0.);
        let copies: Vec<_> = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key.filter(|k| k.starts_with("copy-")))
            .collect();
        assert_eq!(copies.len(), if compact { 1 } else { 2 }, "{copies:?}");
        let key = copies[0].to_string();
        tap(&mut rt, &key);
        let copied = rt.take_copy_request().expect("Nothing copied");
        assert!(
            copied.content().text().ends_with("/clips/0"),
            "Copied {copied:?}"
        );
        assert_eq!(rt.state.copied.as_deref(), Some("0"));
        assert!(rt.take_url_requests().is_empty());
    }
}

#[test]
fn older_recordings_upload_one_by_one_or_together_after_a_confirmation() {
    let mut state = State::default();
    sample_files(&mut state);
    state.lib.running = false;
    let mut rt = Runtime::new(state, ui::view, (760., 500.), Env::default());
    rt.frame(0.);
    let left = rt.state.left_here().len();
    assert_eq!(left, 33);
    tap(&mut rt, "upload-2");
    assert!(rt.find("upload-2").is_none());
    assert_eq!(rt.state.left_here().len(), left - 1);
    tap(&mut rt, "upload-all");
    assert!(labels(&rt).iter().any(|t| t == "Upload 32 recordings?"));
    tap(&mut rt, "keep-local");
    assert_eq!(rt.state.left_here().len(), left - 1);
    tap(&mut rt, "upload-all");
    tap(&mut rt, "confirm-upload-all");
    assert!(rt.state.left_here().is_empty() && !rt.state.uploading_all);
    assert!(rt.find("upload-all").is_none());
    assert_eq!(rt.state.activity.len(), left);
    assert!(!rt.state.lib.running);
}

#[test]
fn failures_lead_from_the_header_and_tray_to_their_reasons() {
    let mut state = State::default();
    sample_activity(&mut state);
    state.navigate(Page::Folders);
    state.compact = true;
    state.progress = None;
    let mut rt = Runtime::new(state, ui::view, SMALL, Env::default());
    rt.frame(0.);
    assert!(labels(&rt).iter().any(|t| t == "2 transfers failed"));
    tap(&mut rt, "review");
    assert!(!rt.state.compact && rt.state.page == Page::Activity);
    assert!(rt.state.filter.tab == Tab::Failed);
    assert_eq!(rt.state.visible_activity().0.len(), 2);
}
