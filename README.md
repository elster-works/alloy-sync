# Alloy Sync

A native desktop tray app for syncing MP4 recordings with a self-hosted [Alloy](https://github.com/zekurio/alloy) library. Upload local recordings as private drafts and optionally download originals added on other devices.

Alloy Sync has no publishing action. Private clips are visible only to the owner and instance admins. You can change visibility later in Alloy.

## Requirements

- **Alloy server** with [API V1 device sign-in](https://github.com/zekurio/alloy/blob/v1.0.0-rc.3/api/README.md#device-sign-in--api-tokens) and the `clips:upload_draft` permission enabled for your account.
  - Two-way sync also requires `clips:read`. You can keep using upload-only sync without granting read access.
  - **Upgrading from an earlier build?** If Sync asks you to reconnect, use the same server and account to keep your folder choices and upload history. Click **Resume auto-sync** after signing in. Revoke any old full-access Alloy Sync sessions in Alloy's security settings.
- **Windows x64** or **x86_64 Linux with Nix**, and a web browser for sign-in.
- **Linux desktop services** include a StatusNotifierItem host (tray), an XDG portal (folder selection), and an unlocked Secret Service keyring. Windows uses Credential Manager.
- **FFmpeg** is included in the Windows installer, Nix package, and development shell for local thumbnails and upload previews.

## Running

### Windows

Download the `alloy-sync-windows-x64` artifact from a successful [Windows installer run](https://github.com/elster-works/alloy-sync/actions/workflows/windows-installer.yml) on `main`. Extract the ZIP and run `Alloy-Sync-<version>-x64-setup.exe`. The installer is unsigned and installs for the current user without administrator access.

Open **Alloy Sync** from Start. Quit from the tray before upgrading or uninstalling. Removing the app from Windows Settings keeps your recordings, sync history, and preferences. Sign out first to remove the saved credentials.

### Linux

Run Alloy Sync directly from GitHub with Nix flakes enabled.

```sh
nix run github:elster-works/alloy-sync
```

From a local checkout, run the packaged app or start it directly in the tray.

```sh
nix run .
nix run . -- --tray
```

Build with `nix build` and launch `./result/bin/alloy-sync`, or install with `nix profile add .#alloy-sync`. The package includes an **Alloy Sync** desktop launcher with a **Start in Tray** action.

Some Wayland panels look up the name and icon using `app.alloy.Sync.desktop`. Running `cargo run` or `nix run .` alone leaves that entry outside the desktop search path. Installing the package makes it available to the panel, including for debug windows.

### Tray & Appearance

- Closing the main window keeps sync running when a tray host is available.
- Click the tray icon to toggle compact controls, or use its context menu to open the full window or quit. Compact view stays open across focus changes; press `Escape`, click its close button, or click the tray icon again to dismiss it while sync continues. Popup placement depends on your compositor.
- Appearance follows the desktop theme by default. Click the server name (or **Connect to Alloy**) to pick **System**, **Light**, or **Dark**. Both windows share the saved preference.

## Usage

### 1. Connect to Alloy

1. Click **Connect to Alloy** and enter the server's configured public address, such as `https://clips.example.org`. Local servers can use HTTP on `localhost`, `127.0.0.1` or `[::1]`. Sync checks that the address serves Alloy API V1 and setup is complete before opening the browser.
2. Approve **Alloy Sync** in your browser. Initial sign-in uses PKCE and requests only `clips:upload_draft`. Sync checks the exact permissions for your chosen mode when signing in and restoring a session. The token stays in the system keyring.
3. Click the server name to see your username and storage usage, open Alloy, or sign out. You can also revoke the session in Alloy's security settings.

If Alloy stops accepting your saved session, Sync pauses transfers. Click **Sign in again** beside the server name in the toolbar or tray to reconnect in your browser. To drop read access instead, open the server menu and choose **Sign in for uploads only**. Use the same account to keep your folders and history, then click **Resume auto-sync**. Temporary network failures retry automatically.

### 2. Choose Folders & Link Games

1. Open **Folders** and select a recording directory. Use **Add folder** to track additional directories (tracked roots cannot overlap).
2. New folders default to **off**. Each toggle covers existing and new MP4s directly in that directory; nested directories have independent switches.
3. Use **Link game** to search Alloy and SteamGridDB as you type (seeded with the folder name). Selecting a SteamGridDB result adds it to Alloy's catalogue. Game changes apply to future upload tickets.
4. Click **Resume auto-sync** in the toolbar once your folders are ready. **Pause auto-sync** stops automatic uploads and downloads. You can still choose **Restore** or **Re-upload** for a single clip.
5. **Pause folder** / **Resume folder** suspends or restores automatic uploads for a root directory and all of its subfolders; the toolbar toggle controls all folders together. The trash icon removes a directory and its sync settings after confirmation without touching local files, uploaded clips, or upload history.

### 3. Enable two-way sync (optional)

1. In **Folders**, click **Two-way sync** and **Choose folder**. Pick a writable folder outside all recording folders. On a second device you can skip recording folders entirely.
2. Click **Enable two-way sync**. Approve `clips:read` and `clips:upload_draft` for the same account in your browser. You can cancel approval from the window or tray. Cancelling keeps your current permissions and auto-sync setting.
3. Click **Resume auto-sync** if paused. If sync was running, downloads start after approval. Allow space for **all** your ready MP4 originals that this device has never synced. Originals include private clips and footage outside any trims made in Alloy.

Open **From Alloy** to browse the copies Sync has saved. Other files in that folder are ignored. **Manage** lets you change the destination for future downloads or switch back to upload only with a fresh draft-only approval. Existing files stay in place. Signing out turns off two-way sync on this device.

### 4. Browse recordings and recover missing copies

- Click any folder name or clip count to browse its MP4s newest first (20 per page), even when the folder is disabled or paused.
- Click a thumbnail or filename to play the recording in your default player, **Open folder** to open it in your file manager, or **Open on Alloy** to view the uploaded clip in your browser.
- **Recent clips** shows up to 20 distinct clips synced on this device. The tray lists the latest 3 available on Alloy. Both use Alloy’s publication date, or its creation date for unpublished clips. A download or restore keeps that date. Clips at least a week old show the calendar date in your time zone.
- Sync matches files in configured folders by path, size and modification time. Edits on Alloy never rename files or change folder game links.

Removing one copy **never deletes the other**. Sync remembers completed pairs across restarts. Restore and Re-upload are one-time actions that also work while paused.

| What remains of a synced pair | What Sync does |
| --- | --- |
| Both copies | Shows the latest title, game, visibility and processing status from Alloy. |
| On Alloy only | Keeps the server copy. In two-way mode, click **Restore** in Recent clips or **Folders → On Alloy only** to save the original to the download folder. |
| On this device only | Keeps the file and marks the clip **Unavailable on Alloy**. Choose **Re-upload** in Recent clips or the folder to check again and create a private draft if the clip is still missing. |
| Neither copy | Hides the pair from Recent clips and the tray. |

An Alloy `404` can mean a clip was deleted or access was lost. Network errors keep the last known status. **Local only** means a recording has no previous upload and still follows its folder's automatic upload setting.

## How Sync Works

- **Safe, non-destructive scanning:** Polls every 10 seconds and waits for two identical observations of file size and modification time before queueing an upload. Skips dotfiles, symlinks, and empty files. Never deletes or modifies source recordings and never mirrors remote deletions.
- **Resumable, deduplicated uploads:** Uploads run one at a time. Each new recording is hashed with SHA-256 so Alloy can recognize matching uploads for the account even after a rename (clips uploaded without the same deduplication key may still duplicate). On retry, Sync asks Alloy which parts were already acknowledged and sends only the missing ones. During transfers, the tray displays phase and bytes read by the HTTP client; the full window also estimates time remaining.
- **Storage limits.** Alloy reserves space when it accepts a new upload and checks the quota again at finalization. If a recording won't fit, free up space in Alloy or ask an admin to raise your limit. Other recordings can still sync. Automatic uploads retry while sync is running. For a failed manual re-upload, click **Re-upload** again. If Alloy rate-limits uploads, Sync waits for the server's retry interval.
- **Thumbnails and previews.** Sync looks for a clear frame near the end of each replay, then checks the beginning. For dark gameplay, it can brighten the shadows in a local thumbnail. The recording stays untouched. New upload tickets can include a small JPEG for Alloy’s web queue. Sync skips nearly black frames for these previews.
- **Deferred encoding.** On servers with deferred encoding, Alloy’s editor uses the original video until trimming or sharing starts encoding other qualities. Until then, playback requires a browser that can decode the original recording.
- **Live metadata:** Sync refreshes titles, games, visibility, and processing status using conditional requests (`ETag`) when opening the tray, recent history, or a folder page, plus roughly every 10 seconds while processing and every 5 minutes afterward.
- **Original downloads.** Sync reads the account's ready videos on startup, checks for updates about every 30 seconds while running and refreshes the full list every 30 minutes. Transfers alternate with uploads. Files are staged in the destination and checked for type and size before placement. An existing file is never overwritten. An interrupted response can resume against the same strong ETag. Sync leaves at least 100 MiB of free space when planning a download.
- **Local state.** Folder settings, clip IDs, multipart checkpoints, and cached metadata are stored in `library.json` inside the local app data directory.

## Development

### Windows installer

Use PowerShell 7.3 or later with stable x64 MSVC Rust, Visual Studio C++ Build Tools, the Windows SDK, and NSIS 3 installed in its default location. From the repository root, run

```powershell
./packaging/windows/build.ps1
```

The script verifies the pinned FFmpeg archive, runs release tests, embeds the icon and Cargo version, and writes the installer under `target/`. CI also tests silent installation and removal. Pull requests, pushes to `main`, `v*` tags, and manual runs produce artifacts retained for 14 days.

### Linux

To run a debug build:

```sh
nix develop
cargo run --locked -j 1
```

With direnv hooked into Nushell, you can load the development shell automatically on entering the repository:

```nu
"use flake ." | save .envrc
direnv allow
```

See [AGENTS.md](AGENTS.md) for architecture notes, verification commands, integration tests, and headless Rune scene debugging.

## License

Alloy Sync is available under the [MIT License](LICENSE). The same license covers the logo and tray artwork from Alloy and the app icons from Alloy Desktop.

[Mona Sans](assets/fonts/MonaSans-LICENSE.txt) uses the SIL Open Font License. The Windows package includes [FFmpeg 8.1.2 essentials](https://github.com/GyanD/codexffmpeg/releases/tag/8.1.2) with its license and build notes.
