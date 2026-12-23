# AGENTS.md

Developer and agent guide for `funkbild-sync`, a Rust 2024 desktop app built with Rune for uploading private drafts and optionally downloading MP4 originals from a self-hosted Funkbild server.

## Branch Names and Commit Messages

- Name branches `<type>/<short-kebab-case-description>`, for example `feat/ci-win-package` or `fix/tray-icon`.
- Use Conventional Commits with a lowercase type, an optional scope, and a short imperative summary. Examples include `feat(windows): build and test the installer in CI` and `docs: explain draft uploads`.
- Separate the subject from the body with a blank line. Use the body when the reason for the change or its consequences need more context.

## Non-Negotiable Invariants

- `#![forbid(unsafe_code)]` is enforced at crate root ([src/main.rs](src/main.rs)).
- **Scoped device access.** Upload-only sign-in requests exactly `clips:upload_draft`. Only an explicit opt-in to two-way sync may add `clips:read`. Require the exact set for the selected mode at exchange and on device token inspection. Never request publishing or deletion permissions.
- **Non-destructive files.** Never delete, rename, or modify user recordings. Keep deletions independent in both directions. Restore and Re-upload are explicit actions. Downloads must stay outside recording roots and never overwrite an existing file.
- **Manual re-upload safety:** While a manual re-upload is in flight, keep the existing deletion marker in `library.json` until completion so a failed manual attempt never becomes an automatic upload ([src/worker.rs](src/worker.rs)).
- **Existing recordings are opt-in.** Turning a folder on records what's already there as `skipped`, so only new recordings upload on their own. Never clear a skip or add to `requested` without an explicit action ([src/library.rs](src/library.rs)).
- **Startup outage tolerance:** Keep `restore_pending = true` and retry on network errors (`reqwest::Error`), interrupted response bodies, HTTP 429 and 5xx during session restore. Honor `Retry-After` on 429 ([src/worker.rs](src/worker.rs)).

## Environment & Build

[flake.nix](flake.nix) targets `x86_64-linux` and `aarch64-darwin`. Run Cargo, scripts, and checks inside the Nix dev shell on either:

```sh
nix develop
```

The dev shell provides:
- Rust toolchain (`cargo`, `rustc`, `clippy`, `rustfmt`), `pkg-config`, and `ffmpeg-headless`.
- On Linux, `LD_LIBRARY_PATH` with the dynamic graphics/windowing libraries Rune loads at runtime (`dbus`, `fontconfig`, `libGL`, `libx11`, `libxcb`, `libxkbcommon`, `openssl`, `vulkan-loader`, `wayland`).
- On Linux, `LAVAPIPE_ICD` pointing to Mesa's software Vulkan ICD for headless rendering and CI-like verification.

macOS needs no extra libraries. Rune links the system frameworks and renders with Metal, headless scenes included.

[packaging/nix/package.nix](packaging/nix/package.nix) builds the release package. On macOS it also assembles `Applications/Funkbild Sync.app`. The wrapped binary stays inside the bundle, because macOS finds `Info.plist` from its location. Rune compiles as one crate, so an uncached `nix build` spends most of its time there. Flakes ignore untracked files, so `git add -N` new sources first.

Build conventions:
- Pass `--locked -j 1` to Cargo commands (`cargo build`, `cargo run`, `cargo test`, `cargo clippy`).
- Rune's default features are off. `metal-backend` and `macos-standard-menus` are on for macOS only. Without them there's no GPU backend, and no Edit menu for copy and paste.
- `Cargo.toml` pins `rune` (and patches `parley_engine`, `wgpu-hal`, `naga`) to a specific git revision.
- `[profile.dev]` sets `debug = 0` and compiles `sha2` at `opt-level = 3` so hashing large MP4s stays fast during development.

## Architecture

### Module Map

| File | Responsibility |
| --- | --- |
| [src/main.rs](src/main.rs) | Entry point, `State`, appearance persistence, font setup, and tray wiring (`--tray`). |
| [src/ui.rs](src/ui.rs) | Main window, header, and compact tray composition. Screen modules live in [src/ui/](src/ui/). |
| [src/ui/bar.rs](src/ui/bar.rs) | Bottom bar with play/pause, sync status and the running transfer, in the window and the tray. |
| [src/ui/brand.rs](src/ui/brand.rs) | Logo from the synced mark and wordmark token, and the halftone behind sign-in and missing thumbnails. |
| [src/ui/primitives.rs](src/ui/primitives.rs) | Shared controls and layout helpers. [theme.rs](src/ui/theme.rs) holds the light and dark palettes from Funkbild's `web/src/styles/globals.css` and [icons.rs](src/ui/icons.rs) contains SVG glyphs. |
| [src/ui/activity.rs](src/ui/activity.rs) | Activity page with tabs, search and row actions, and the failure count in the tray. |
| [src/ui/clips.rs](src/ui/clips.rs) | Shared clip titles, links, status, thumbnails, and re-upload controls. |
| [src/ui/downloads.rs](src/ui/downloads.rs) | Two-way consent, destination picker, download folder and paginated Restore actions. |
| [src/scenes.rs](src/scenes.rs) and [src/ui_tests.rs](src/ui_tests.rs) | Debug scene fixtures and headless `rune::Runtime` interaction tests. |
| [src/worker.rs](src/worker.rs) | Background worker thread owning `library.json` (atomic writes via `NamedTempFile` + `sync_all` + `persist`), exclusive lock file, 10s scan loop, alternating upload and download queues, generation-based cancellation (`AtomicU64`), automatic retries, and manual Upload, Skip, Re-upload and Restore requests. |
| [src/activity.rs](src/activity.rs) | Activity rows built from the scan, upload history and failures. Holds retry times and explicit requests (`Uploads`), and the `State` methods for filtering, Upload, Skip, Stop and Retry. |
| [src/library.rs](src/library.rs) | Persistent `Library`, `Rule`, `Record`, `Stamp`, non-overlapping root validation, recursive `Scan::read` (skips dotfiles, symlinks, empty files; matches `.mp4` case-insensitively), and two-observation stability filter (`Scan::ready`). |
| [src/api.rs](src/api.rs) | Blocking `reqwest` client (redirects disabled), V1 errors and retry delays, account storage, resumable multipart upload with SHA-256 `dedupKey` and preview upload, conditional `ETag` clip reads, game search/resolve, and `#[ignore]` Funkbild integration test harnesses. |
| [src/api/device.rs](src/api/device.rs) | Origin validation (HTTPS except loopback HTTP, and HTTPS when no scheme is given), public instance discovery, PKCE loopback sign-in, system keyring storage, and device token inspection and revocation through `/auth/token`. |
| [src/api/download.rs](src/api/download.rs) | V1 owner listing via `/me/clips`, authenticated original downloads, type/length checks, and recovery with a matching strong ETag and byte range. |
| [src/downloads.rs](src/downloads.rs) | Catalogue refresh with pagination and inclusive `updatedSince` every 30s while running, full refresh every 30min, reconciliation by clip ID, retry handling and atomic no-clobber placement of originals. |
| [src/transfer.rs](src/transfer.rs) | Transfer `Phase` / `Progress` events, `Part<R>` for throttled progress, and FFmpeg preview extraction. Uploaded `preview()` images are 256×144 MJPEG ≤ 24 KiB and reject frames with ≥ 90% nearly black pixels. Local `thumbnail()` images are 512×288 for the clip cards and can fall back to a brighter frame from dark footage. |
| [src/files.rs](src/files.rs) | Per-folder recording index (newest first, `PAGE_SIZE = 20`), visible-page tracking, and single-threaded `Previews` FFmpeg decoder that drops stale work when pages change and replaces small upload previews. |
| [src/recent.rs](src/recent.rs) | Distinct clips sorted by Funkbild’s `publishedAt` or `createdAt` (`LIMIT = 20` full, `TRAY_LIMIT = 3` tray). Each record keeps `posted_at` separate from its transfer time so dates survive metadata eviction. `Monitor` fetches storage on demand and polls clip metadata with `ETag`s (5s on view open, 10s while processing, 300s steady state) without blocking uploads. |
| [src/games.rs](src/games.rs) | Debounced background game search merging local Funkbild games and SteamGridDB results (Unicode NFKD normalization and ranking) plus SteamGridDB game resolution. |

### Threading & State Persistence

- **Single instance:** GUI startup checks `rune::single_instance("app.funkbild.Sync")`; the worker also acquires an exclusive `fs2` lock on `<data_local_dir>/lock`.
- **Worker owns durable state:** Only `worker.rs` writes `<data_local_dir>/library.json`. `recent.rs` sends updated metadata cache snapshots back over a channel for the worker to persist.
- **Failures.** A rejected upload goes to Activity, not to `State::error`. Keep the banner for problems that affect everything, such as an unreachable server. A long upload blocks the worker, so row actions change `State::activity` themselves and the worker confirms them later.
- **Local paths** (`directories::ProjectDirs::from("", "Funkbild", "Funkbild Sync")`):
  - `<data_local_dir>/library.json` — roots, paused roots, per-folder rules/game links, optional download folder, completed pairs and upload checkpoints (`uploads`), previously seen IDs displaced by path reuse (`retired`), recordings kept off Funkbild (`skipped`), explicit uploads still to do (`requested`), cached clip metadata. A missing pair stays in history to prevent automatic recreation.
  - `<data_local_dir>/lock` — exclusive worker lock.
  - `<config_dir>/appearance` — `system`, `light`, or `dark`.
- **Credentials.** The `Funkbild Sync` keyring service uses `{origin}/{account}` for upload-only and `{origin}/{account}/two-way` for two-way access. Scope changes require the same account. Keep the old credential until the new approval and mode are saved, then revoke the old session.

### Rune & UI Details

- `App` enables `.prewarm_effects(rune::PrewarmEffects::ISOLATION)` because navigation and text focus can emit isolated layers before any explicit effect.
- Fontsource's variable Mona Sans face registers with `"Mona Sans ExtraLight"` as its internal family name (`families: ("Mona Sans ExtraLight, Inter", "ui-monospace")` in [src/main.rs](src/main.rs)).
- Compact tray controls open as a `SharedWindowSpec` (`374×370`, borderless, always-on-top, non-resizable) positioned under the pointer; `Escape` or tray toggle closes it.

- On macOS the 56pt header is the titlebar (`App::titlebar`). `Cx::chrome_insets().leading` keeps the logo clear of the traffic lights. Only read it while `height > 0`, because headless renders report an inset without a titlebar.
- On macOS the tray is a menu bar template image drawn from `assets/logo.svg`, where opacity separates the three frames. The Dock icon shows only while the main window is open. Rune reopens the window by itself unless `on_reopen` returns `true`.
- `el()` doesn't stretch its child. Wrap full-width content in `col()`.
- Mona Sans's `tnum` feature gives zeros a slash, so numbers use proportional figures.

### Look and wording

- Follow Funkbild's web app. Controls are ink on paper. Red belongs to the logo, the transfer line and trouble, never to buttons or decoration.
- Status and actions use words. Don't add icons beside labels, pills, tinted panels or joined "A · B · C" lines. Put separate facts in separate columns.
- Say each fact once per screen, and leave out normal states. A synced clip needs no badge.
- Use sentence case, and name things the way the user sees them: "Not uploaded", not "Local only".

## Verification

Run all checks inside `nix develop`:

```sh
python3 scripts/sync-brand.py --check
cargo test --locked -j 1
tests/server.sh
tests/render.sh
cargo clippy --locked -j 1 --all-targets -- -D warnings
cargo fmt --check
nix flake check
```

### Brand Assets

Shared icons and the wordmark (`assets/logo.svg`, `assets/wordmark.json`, `assets/icon.png`, `assets/icon.ico`, `assets/tray-32.png`, `assets/tray-64.png`) are checked in locally and pinned to `elster-works/funkbild-brand` in [brand.json](brand.json). Verify or sync them without cloning the brand repo:

```sh
python3 scripts/sync-brand.py --check --offline
python3 scripts/sync-brand.py --sync
python3 scripts/sync-brand.py --update
```

### Test Suites

- **Unit & UI Runtime tests (`cargo test --locked -j 1`):** Covers library scanning/rules, multipart resume & API client behavior, preview frame filtering, file indexing, game ranking, metadata scheduling, and headless `rune::Runtime` pointer/keyboard interaction flows.
- **Funkbild server integration ([tests/server.sh](tests/server.sh)):** Expects a sibling Funkbild checkout at `../funkbild` (or pass its path as `$1`). Compiles the Rust test binary with `--no-run`, injects [tests/sync_test.go](tests/sync_test.go) and [tests/device_test.go](tests/device_test.go) into Funkbild using `go test -overlay` (leaving Funkbild's tree unmodified), and runs inside Funkbild's Nix dev shell against disposable test databases. That shell is Linux only, so on macOS the script gets Go from nixpkgs and starts a throwaway Postgres. It fails if Funkbild skipped the tests. Executes the `#[ignore]` Rust tests `api::tests::device_fixture` and `api::tests::server_fixture` to verify V1 discovery, PKCE consent in both modes, rejection of partial grants, token revocation, storage reservations, quota changes during finalization, MP4 upload with FFmpeg preview, private unpublished drafts, owner listing and byte-for-byte original downloads on a second device, conditional metadata reads, `404` deletion handling, and explicit re-upload.
- **Headless render scripts ([tests/render.sh](tests/render.sh)):** Builds the debug binary, defaults `VK_DRIVER_FILES` to `$LAVAPIPE_ICD` on Linux, and renders four scenes at a time. It makes multi-frame strips for scripted interactions (`tests/welcome.json`, `tests/navigation.json`, `tests/folder-controls.json`, `tests/manage.json`, `tests/appearance.json`, `tests/activity.json`, `tests/browse.json`). Intermediate frames are rendered explicitly because focus changes can trigger effects absent on frame 0. The script also captures two-way setup, missing copies, download progress, sign-in, paused folders, game search, error banners and account menus at the minimum window size and checks the compact tray.

## Visual Debugging with Rune Scenes

Passing any `--*` flag other than `--tray` starts the binary in headless mode, bypassing single-instance locking, tray creation, worker startup, keyring access, and saved appearance. Debug builds register sample scenes from [src/scenes.rs](src/scenes.rs):

```sh
cargo build --locked -j 1
export VK_DRIVER_FILES="$LAVAPIPE_ICD" # Linux without a GPU
target/debug/funkbild-sync --scene folders --snap /tmp/folders.png --tree /tmp/folders.json
target/debug/funkbild-sync --scene files --size 760x500 --snap /tmp/files.png
target/debug/funkbild-sync --scene tray --size 374x370 --snap /tmp/tray.png
target/debug/funkbild-sync --scene connect --snap /tmp/connection.png
```

To drive the real app from a script, start a debug build with `RUNE_INSPECT_SOCKET=app.sock` and send it JSON-RPC lines such as `{"jsonrpc":"2.0","id":1,"method":"snap","params":{"path":"/tmp/live.png"}}`. Set `HOME` to an empty folder to keep it away from your own library.

Available `--scene` names:
- Main views: `folders`, `files`, `recent`, `single`, `no-folders`, `removing`, `paused`, `sync-off`, `upload-all`
- Activity: `activity`, `light-activity`, `activity-failed`, `activity-search`, `no-activity`, `failed`, `failed-tray`
- Error states include `error`, `error-tray`, and `sign-in-error`.
- Two-way sync scenes include `two-way`, `two-way-error`, `manage-two-way`, `reconnect-two-way`, `downloads`, `light-downloads`, `server-only`, `restore`, `downloading`, `downloading-tray`
- Transfers & search: `upload`, `upload-tray`, `upload-history`, `finished-tray`, `game-search`
- Tray & account: `tray`, `recent-tray`, `connect`, `reconnect`, `reconnect-tray`, `waiting`, `waiting-tray`, `connected`, `quota`, `unlimited`
- Light theme: `light`, `light-recent`, `light-tray`, `light-connect`, `light-account`

Set `SYNC_PREVIEW_FILE=/path/to/video.mp4` when rendering `files`, `recent`, `recent-tray`, `restore`, `upload`, `upload-tray`, `upload-history`, or `finished-tray` to populate thumbnails using real FFmpeg preview extraction. Separate several videos with `:`.
