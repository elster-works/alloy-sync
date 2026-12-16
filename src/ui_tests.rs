use super::*;
use crate::scenes::{sample, sample_files, sample_metadata};
use rune::{Env, Runtime};

fn tap(rt: &mut Runtime<State>, key: &str) {
    rt.frame(0.);
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("Missing {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1. / 60.);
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
    assert!(rt.state.busy);
    assert!(rt.find("cancel").is_some());
    rt.key(rune::KeyEvent {
        key: rune::Key::Escape,
        mods: Default::default(),
    });
    rt.frame(1. / 60.);
    assert!(!rt.state.account_open);
    assert!(rt.state.busy);
    assert!(rt.state.page == Page::Recent);
    tap(&mut rt, "connection");
    tap(&mut rt, "cancel");
    assert!(!rt.state.busy);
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
fn unavailable_rows_stay_in_history_without_taking_a_tray_slot() {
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
    assert_eq!(state.recent_rows(false).count(), 5);
    for meta in state.metadata.values_mut() {
        meta.unavailable = true;
    }
    assert_eq!(state.recent_rows(true).count(), 0);
    assert_eq!(state.recent_rows(false).count(), 5);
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
