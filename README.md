# Alloy Sync

A native desktop tray app (built with Rune) for uploading local MP4 recordings to a self-hosted [Alloy](https://github.com/zekurio/alloy) library as private drafts.

Alloy Sync has no publishing action. Private clips are visible only to the owner and instance admins; visibility can be changed later in Alloy.

## Requirements

- **Alloy server** with [draft-only device access and resumable uploads](https://github.com/zekurio/alloy/pull/535).
  - *Upgrading from an earlier build:* reconnect once, resume sync, and revoke the previous full-access Alloy Sync session in Alloy's security settings. Reconnecting to the same server and account preserves your folder choices and history.
- **x86_64 Linux with Nix** (via `flake.nix`).
- **Desktop services:** a StatusNotifierItem host (tray), an XDG portal (folder selection), a web browser (sign-in), and an unlocked Secret Service keyring.
- **FFmpeg** (included in the Nix package and development shell) for local thumbnails and upload previews. Without it, Sync falls back to a generic icon.

## Running

From the repository root, run the packaged app or start it directly in the tray:

```sh
nix run .
nix run . -- --tray
```

Build with `nix build` and launch `./result/bin/alloy-sync`, or install with `nix profile add .#alloy-sync`. The package includes an **Alloy Sync** desktop launcher with a **Start in Tray** action.

### Tray & Appearance

- Closing the main window keeps sync running when a tray host is available.
- Click the tray icon to toggle compact controls, or use its context menu to open the full window or quit. Compact view stays open across focus changes; press `Escape`, click its close button, or click the tray icon again to dismiss it while sync continues. Popup placement depends on your compositor.
- Appearance follows the desktop theme by default. Click the server name (or **Connect to Alloy**) to pick **System**, **Light**, or **Dark**. Both windows share the saved preference.

## Usage

### 1. Connect to Alloy

1. Click **Connect to Alloy** and enter your Alloy origin (for example, `https://clips.example.org`). Plain `http://` is permitted on loopback (`localhost`, `127.0.0.1`, `[::1]`) for local servers.
2. Approve **Alloy Sync** in your browser. Sign-in uses Alloy's PKCE device flow, requests only the `upload_draft` scope, and rejects full-access sessions. The token is stored in the system keyring.
3. Click the server name at any time to open Alloy in your browser or sign out. You can also revoke the session in Alloy's security settings.

### 2. Choose Folders & Link Games

1. Open **Folders** and select a recording directory. Use **Add folder** to track additional directories (tracked roots cannot overlap).
2. New folders default to **off**. Each toggle covers existing and new MP4s directly in that directory; nested directories have independent switches.
3. Use **Link game** to search Alloy and SteamGridDB as you type (seeded with the folder name). Selecting a SteamGridDB result adds it to Alloy's catalogue. Game changes apply to future upload tickets.
4. Resume sync from the toolbar once your folders are ready.
5. **Pause folder** / **Resume folder** suspends or restores automatic uploads for a root directory and all of its subfolders; the toolbar toggle controls all folders together. The trash icon removes a directory and its sync settings after confirmation without touching local files, uploaded clips, or upload history.

### 3. Browse Recordings, Recent Clips & Re-upload

- Click any folder name or clip count to browse its MP4s newest first (20 per page), even when the folder is disabled or paused.
- Click a thumbnail or filename to play the recording in your default player, **Open folder** to open it in your file manager, or **Open on Alloy** to view the uploaded clip in your browser.
- **Recent clips** shows the last 20 distinct uploads from this device; the tray lists the latest 3 available clips.
- Sync matches local files against this account's completed uploads by path, size, and modification time. Edits on Alloy never rename local files or change folder game links:
  - **Local only** — no matching completed upload for this file.
  - **Deleted** — Alloy returned `404` for a previously synced clip (deleted on the server or access lost). Network errors keep the last known status. Automatic sync skips unchanged files marked deleted. Click **Re-upload** in the folder view or **Recent clips** to verify the original is still missing and upload the local file again as a private draft using the current game link. This one-time action works while paused and does not change automatic sync settings.

## How Sync Works

- **Safe, non-destructive scanning:** Polls every 10 seconds and waits for two identical observations of file size and modification time before queueing an upload. Skips dotfiles, symlinks, and empty files. Never deletes or modifies source recordings and never mirrors remote deletions.
- **Resumable, deduplicated uploads:** Uploads run one at a time. Each new recording is hashed with SHA-256 so Alloy can recognize matching uploads for the account even after a rename (clips uploaded without the same deduplication key may still duplicate). On retry, Sync asks Alloy which parts were already acknowledged and sends only the missing ones. During transfers, the tray displays phase and bytes read by the HTTP client; the full window also estimates time remaining.
- **Previews & deferred encoding:** When FFmpeg is available, Sync extracts a small local JPEG frame near the end of each replay (skipping nearly black frames) for thumbnails and attaches a preview to new upload tickets so compatible Alloy servers can display it in the web queue before processing finishes. On servers with deferred encoding, new drafts use the original video in Alloy's editor (with poster and waveform prepared) until trimming or sharing starts encoding quality variants; until then, playback requires a browser that can decode the original recording.
- **Live metadata:** Sync refreshes titles, games, visibility, and processing status using conditional requests (`ETag`) when opening the tray, recent history, or a folder page, plus roughly every 10 seconds while processing and every 5 minutes afterward.
- **Local state:** Folder settings, clip IDs, multipart checkpoints, and cached metadata are stored in `library.json` inside the local app data directory.

## Development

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

---

The logo and tray artwork come from Alloy's public assets.
