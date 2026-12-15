# Alloy Sync

A native Rune tray app for copying recordings into a self-hosted Alloy library. Sync creates private clips and has no publishing action. Alloy lets the owner and instance admins see private clips. You can later change visibility in Alloy.

## Run

On x86_64 Linux with Nix, enter the development shell and launch the app.

```sh
nix develop
cargo run --locked -j 1
```

Use `cargo run --locked -j 1 -- --tray` to start in the background. The desktop needs a StatusNotifierItem host for the tray, an XDG portal for folder selection, a browser and an unlocked Secret Service keyring. Closing the window keeps the worker running when the tray is available. Click the tray icon for controls, or use its context menu to open the full window or quit. Compact view stays open when focus changes. Press Escape, click its close button or click the tray icon again to dismiss it while sync continues. Window placement depends on the compositor.

Sync follows the desktop appearance by default. Click the server name or **Connect to Alloy** and choose **System**, **Light** or **Dark**. Both windows use the same saved preference.

Requires an Alloy server with [draft-only device access and resumable uploads](https://github.com/zekurio/alloy/pull/535). If you used a previous build, reconnect once and resume sync. Revoke the previous full-access Alloy Sync session in Alloy’s security settings. Reconnecting to the same server and account keeps your folder choices and history.

1. Choose **Connect to Alloy** and enter the Alloy origin, for example `https://clips.example.org`. HTTP is supported on loopback for local development.
2. Approve **Alloy Sync** in your browser. The app uses Alloy’s existing PKCE device sign-in. Sync requests the limited `upload_draft` scope and rejects full-access sessions. The session token goes into the system keyring. Click the server name to open Alloy or sign out. You can also revoke the session in Alloy security settings.
3. Choose a recording directory in **Folders**. Use **Add folder** to track more recording directories. They cannot overlap. New folders default to off.
4. Use **Link game** to search Alloy and SteamGridDB. The picker starts with the folder name and searches as you type. Alloy adds a SteamGridDB game to its catalogue when you select it. Enable each folder you want, then resume sync. Each switch covers existing and new MP4s directly in that folder. Nested directories have independent switches. Game changes apply to future upload tickets.
5. **Pause folder** suspends automatic uploads for the entire recording directory, including subfolders. **Resume folder** restores your selections. The toolbar controls all folders together. The trash icon removes a directory and its settings after confirmation. Files, uploaded clips and upload history are kept.
6. Click a folder name or clip count to browse its MP4s, newest first. This also works for disabled or paused folders. Click a thumbnail or filename to play the local recording in your default player. **Open folder** opens the directory in your file manager. **Open on Alloy** opens the matching clip in your browser.
7. Check **Recent clips** or the tray to open a clip in Alloy. A completed upload can still be processing on the server.

**Recent clips** shows the last 20 distinct uploads from this device. The tray shows the latest three available clips. Sync reads their current titles, games, visibility and processing status from Alloy. Opening the tray, recent history or a page of recordings refreshes the clips in that view. Each folder page shows up to 20 files. Background checks run about every ten seconds during processing and every five minutes afterward. Unchanged clips use conditional requests.

Sync matches files against this account’s completed uploads by path, size and modification time. **Local only** means Sync has no matching upload for this file. Changes on Alloy never rename local files or change a folder’s game assignment.

**Deleted** means Alloy returned 404 for a previously synced clip. This can also mean you lost access. Network errors leave the last known status in place. Sync keeps the upload record and skips the unchanged file during automatic sync. To send it again, click **Re-upload** in the folder or **Recent clips**. Sync checks that the original is still missing, then sends the local file as a private draft using the current game link. This one-time action works while paused and leaves automatic sync settings alone.

During a transfer the tray shows checking, preparation, upload progress and finalization. Transfer counts show data read by the HTTP client. Only parts acknowledged by Alloy count toward resume. The full window also estimates the time left.

When available, FFmpeg extracts a small JPEG locally for recent clips and the current folder page. Sync also includes a preview with new upload tickets. Alloy servers with upload preview support can show it in the web queue until completion. Sync looks for a clear frame near the end of the replay, skipping nearly black frames. The temporary frame is separate from the permanent poster. Missing files and unavailable FFmpeg use a generic icon.

On Alloy servers with deferred encoding, new Sync drafts use the original video in the editor. Alloy prepares a poster and a waveform if the recording contains audio. Trimming or sharing the clip starts encoding the quality variants. Until then, preview playback requires a browser that can decode the original recording.

Sync polls every ten seconds and waits for two identical observations of file size and modification time. It skips dotfiles and symlinks. Uploads run one at a time and pause between requests. The local app data directory holds `library.json` with folder settings, clip IDs and multipart checkpoints. Sync hashes each new recording with SHA-256. Alloy uses the hash to recognize matching uploads for this account, even after a rename. On retry, Sync asks Alloy which parts are already present and sends only the missing ones. Clips uploaded without the same deduplication key may still be duplicated. Sync never removes source recordings. It does not mirror deletions.

## Verify

Run these in the development shell. The integration script uses an adjacent Alloy checkout (or pass its path), its Nix dev shell and disposable test databases. Go overlays add the fixtures without editing Alloy. They exercise the PKCE callback with simulated browser consent and upload a generated MP4, then check privacy, publication time conditional metadata reads, deletion and explicit re-upload.

```sh
cargo test --locked -j 1
tests/alloy.sh
tests/render.sh
cargo clippy --locked -j 1 --all-targets -- -D warnings
cargo fmt --check
nix flake check
```

Debug builds expose Rune scenes using example data. These commands bypass the live worker and keyring.

```sh
cargo build --locked -j 1
export VK_DRIVER_FILES="$LAVAPIPE_ICD"
target/debug/alloy-sync --scene folders --snap /tmp/folders.png --tree /tmp/folders.json
target/debug/alloy-sync --scene files --size 760x500 --snap /tmp/files.png
target/debug/alloy-sync --scene tray --size 374x392 --snap /tmp/tray.png
target/debug/alloy-sync --scene connect --snap /tmp/connection.png
```

The logo and tray artwork come from Alloy’s public assets.
