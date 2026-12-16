# AGENTS.md

Developer and agent guide for `alloy-sync`, a Rust 2024 desktop app built with Rune for uploading local MP4 recordings to a self-hosted Alloy server as private drafts.

## Branch Names and Commit Messages

- Name branches `<type>/<short-kebab-case-description>`, for example `feat/ci-win-package` or `fix/tray-icon`.
- Use Conventional Commits with a lowercase type, an optional scope, and a short imperative summary. Examples include `feat(windows): build and test the installer in CI` and `docs: explain draft uploads`.
- Separate the subject from the body with a blank line. Use the body when the reason for the change or its consequences need more context.

## Non-Negotiable Invariants

- `#![forbid(unsafe_code)]` is enforced at crate root ([src/main.rs](src/main.rs)).
- **Draft-only scope:** Only request `upload_draft` during PKCE device sign-in and reject full-access sessions. Never add publishing actions.
- **Non-destructive local files:** Never delete, rename, or modify user recordings, and never mirror remote deletions locally.
- **Manual re-upload safety:** While a manual re-upload is in flight, keep the existing deletion marker in `library.json` until completion so a failed manual attempt never becomes an automatic upload ([src/worker.rs](src/worker.rs)).
- **Startup outage tolerance:** Network errors (`reqwest::Error`) during session restore keep `restore_pending = true` and retry rather than discarding the saved session ([src/worker.rs](src/worker.rs)).

## Environment & Build

The repository targets `x86_64-linux` via [flake.nix](flake.nix). Run Cargo, scripts, and checks inside the Nix dev shell:

```sh
nix develop
```

The dev shell provides:
- Rust toolchain (`cargo`, `rustc`, `clippy`, `rustfmt`), `pkg-config`, and `ffmpeg-headless`.
- `LD_LIBRARY_PATH` with the dynamic graphics/windowing libraries Rune loads at runtime (`dbus`, `fontconfig`, `libGL`, `libx11`, `libxcb`, `libxkbcommon`, `openssl`, `vulkan-loader`, `wayland`).
- `LAVAPIPE_ICD` pointing to Mesa's software Vulkan ICD for headless rendering and CI-like verification.

Build conventions:
- Pass `--locked -j 1` to Cargo commands (`cargo build`, `cargo run`, `cargo test`, `cargo clippy`).
- `Cargo.toml` pins `rune` (and patches `parley_engine`, `wgpu-hal`, `naga`) to a specific git revision.
- `[profile.dev]` sets `debug = 0` and compiles `sha2` at `opt-level = 3` so hashing large MP4s stays fast during development.

## Architecture

### Module Map

| File | Responsibility |
| --- | --- |
| [src/main.rs](src/main.rs) | Entry point, `State`, appearance persistence, font setup, and tray wiring (`--tray`). |
| [src/ui.rs](src/ui.rs) | Main window, toolbar, and compact tray composition. Screen modules live in [src/ui/](src/ui/). |
| [src/ui/primitives.rs](src/ui/primitives.rs) | Shared controls and layout helpers. [theme.rs](src/ui/theme.rs) defines the OKLCH palette and [icons.rs](src/ui/icons.rs) contains SVG glyphs. |
| [src/ui/clips.rs](src/ui/clips.rs) | Shared clip titles, links, status, thumbnails, and re-upload controls. |
| [src/scenes.rs](src/scenes.rs) and [src/ui_tests.rs](src/ui_tests.rs) | Debug scene fixtures and headless `rune::Runtime` interaction tests. |
| [src/worker.rs](src/worker.rs) | Background worker thread owning `library.json` (atomic writes via `NamedTempFile` + `sync_all` + `persist`), exclusive lock file, 10s scan loop, upload queue, generation-based command cancellation (`AtomicU64`), 60s failure backoff, and manual re-upload requests. |
| [src/library.rs](src/library.rs) | Persistent `Library`, `Rule`, `Record`, `Stamp`, non-overlapping root validation, recursive `Scan::read` (skips dotfiles, symlinks, empty files; matches `.mp4` case-insensitively), and two-observation stability filter (`Scan::ready`). |
| [src/api.rs](src/api.rs) | Blocking `reqwest` client (redirects disabled), origin validation (HTTPS required except loopback HTTP), PKCE loopback auth (`/auth/device/session`), system keyring storage, resumable multipart upload with SHA-256 `dedupKey` and preview upload, conditional `ETag` clip reads, game search/resolve, and `#[ignore]` Alloy integration test harnesses. |
| [src/transfer.rs](src/transfer.rs) | Upload `Phase` / `Progress` events, `Part<R>` read wrapper for throttled in-flight speed/progress updates, and FFmpeg preview extraction (`preview()`, 256×144 MJPEG ≤ 24 KiB, rejects frames with ≥ 90% nearly black pixels). |
| [src/files.rs](src/files.rs) | Per-folder recording index (newest first, `PAGE_SIZE = 20`), visible-page tracking, and single-threaded `Previews` FFmpeg decoder that drops stale work when pages change. |
| [src/recent.rs](src/recent.rs) | Distinct recent uploads (`LIMIT = 20` full, `TRAY_LIMIT = 3` tray) and `Monitor` background thread polling Alloy clip metadata with `ETag`s (5s on view open, 10s while processing, 300s steady state) without blocking uploads. |
| [src/games.rs](src/games.rs) | Debounced background game search merging local Alloy games and SteamGridDB results (Unicode NFKD normalization and ranking) plus SteamGridDB game resolution. |

### Threading & State Persistence

- **Single instance:** GUI startup checks `rune::single_instance("app.alloy.Sync")`; the worker also acquires an exclusive `fs2` lock on `<data_local_dir>/lock`.
- **Worker owns durable state:** Only `worker.rs` writes `<data_local_dir>/library.json`. `recent.rs` sends updated metadata cache snapshots back over a channel for the worker to persist.
- **Local paths** (`directories::ProjectDirs::from("", "Alloy", "Alloy Sync")`):
  - `<data_local_dir>/library.json` — roots, paused roots, per-folder rules/game links, upload records/checkpoints, cached clip metadata.
  - `<data_local_dir>/lock` — exclusive worker lock.
  - `<config_dir>/appearance` — `system`, `light`, or `dark`.
- **Credentials:** Stored via `keyring` under service `"Alloy Sync"` and account `"{origin}/{account}"`.

### Rune & UI Details

- `App` enables `.prewarm_effects(rune::PrewarmEffects::ISOLATION)` because navigation and text focus can emit isolated layers before any explicit effect.
- Fontsource's variable Mona Sans face registers with `"Mona Sans ExtraLight"` as its internal family name (`families: ("Mona Sans ExtraLight, Inter", "ui-monospace")` in [src/main.rs](src/main.rs)).
- Compact tray controls open as a `SharedWindowSpec` (`374×392`, borderless, always-on-top, non-resizable) positioned under the pointer; `Escape` or tray toggle closes it.

## Verification

Run all checks inside `nix develop`:

```sh
cargo test --locked -j 1
tests/alloy.sh
tests/render.sh
cargo clippy --locked -j 1 --all-targets -- -D warnings
cargo fmt --check
nix flake check
```

### Test Suites

- **Unit & UI Runtime tests (`cargo test --locked -j 1`):** Covers library scanning/rules, multipart resume & API client behavior, preview frame filtering, file indexing, game ranking, metadata scheduling, and headless `rune::Runtime` pointer/keyboard interaction flows.
- **Alloy server integration ([tests/alloy.sh](tests/alloy.sh)):** Expects a sibling Alloy checkout at `../alloy` (or pass its path as `$1`). Compiles the Rust test binary with `--no-run`, injects [tests/sync_test.go](tests/sync_test.go) and [tests/device_test.go](tests/device_test.go) into Alloy using `go test -overlay` (leaving Alloy's tree unmodified), and runs inside Alloy's Nix dev shell against disposable test databases. Executes the `#[ignore]` Rust tests `api::tests::device_fixture` and `api::tests::alloy_fixture` to verify PKCE consent/revocation, MP4 upload with FFmpeg preview, private unpublished draft state, conditional metadata reads, `404` deletion handling, and explicit re-upload.
- **Headless render scripts ([tests/render.sh](tests/render.sh)):** Builds the debug binary, defaults `VK_DRIVER_FILES` to `$LAVAPIPE_ICD`, and renders multi-frame strips for scripted interactions (`tests/navigation.json`, `tests/folder-controls.json`, `tests/manage.json`, `tests/appearance.json`, `tests/browse.json`). Intermediate frames are rendered explicitly because focus changes can trigger effects absent on frame 0.

## Visual Debugging with Rune Scenes

Passing any `--*` flag other than `--tray` starts the binary in headless mode, bypassing single-instance locking, tray creation, worker startup, keyring access, and saved appearance. Debug builds register sample scenes from [src/scenes.rs](src/scenes.rs):

```sh
cargo build --locked -j 1
export VK_DRIVER_FILES="$LAVAPIPE_ICD"
target/debug/alloy-sync --scene folders --snap /tmp/folders.png --tree /tmp/folders.json
target/debug/alloy-sync --scene files --size 760x500 --snap /tmp/files.png
target/debug/alloy-sync --scene tray --size 374x392 --snap /tmp/tray.png
target/debug/alloy-sync --scene connect --snap /tmp/connection.png
```

Available `--scene` names:
- Main views: `folders`, `files`, `recent`, `single`, `removing`, `paused`
- Transfers & search: `upload`, `upload-tray`, `upload-history`, `finished-tray`, `game-search`
- Tray & account: `tray`, `recent-tray`, `connect`, `waiting`, `connected`
- Light theme: `light`, `light-tray`, `light-connect`, `light-account`

Set `SYNC_PREVIEW_FILE=/path/to/video.mp4` when rendering `files`, `upload`, `upload-tray`, `upload-history`, or `finished-tray` to populate thumbnails using real FFmpeg preview extraction.
