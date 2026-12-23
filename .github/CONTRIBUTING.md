# Contributing to Funkbild Sync

[Report a bug or suggest a feature](https://github.com/elster-works/funkbild-sync/issues/new/choose). For a security issue, [send a private report](SECURITY.md).

## Run on Linux or macOS

On x86_64 Linux and Apple silicon Macs, use the Nix development shell for Rust and FFmpeg. On Linux it also provides the graphics libraries. Run these commands from the repository root.

```sh
nix develop
cargo run --locked -j 1
```

A normal launch uses your saved account and recording folders. For UI work, start with a sample scene. It uses mock clips and skips the worker, keyring and saved settings.

```sh
cargo build --locked -j 1
target/debug/funkbild-sync --scene folders --size 900x542 --snap /tmp/folders.png
```

On Linux without a GPU, put `VK_DRIVER_FILES="$LAVAPIPE_ICD"` in front to render in software.

The README uses the `folders` and `light` scenes at that size and the default 2× scale. [AGENTS.md](../AGENTS.md) lists the other scenes and explains which modules own sync state.

For a local release build, use `nix build` and open `./result/bin/funkbild-sync`, on macOS `./result/Applications/Funkbild Sync.app`, or run `nix run .`. Use `nix run . -- --tray` to start in the tray.

If you use direnv with Nushell, put `use flake .` in the project's `.envrc` and run `direnv allow`.

## Check a change

Run the checks that cover your change inside `nix develop`.

```sh
python3 scripts/sync-brand.py --check --offline
cargo fmt --check
cargo test --locked -j 1
cargo clippy --locked -j 1 --all-targets -- -D warnings
tests/render.sh
nix flake check
```

Shared brand icons are pinned in [brand.json](../brand.json) to `elster-works/funkbild-brand` and kept checked in locally. Run `python3 scripts/sync-brand.py --sync` to restore the pinned files, or `python3 scripts/sync-brand.py --update [ref]` to pull a newer revision without cloning the brand repository.

The two ignored Rust tests need a [Funkbild](https://github.com/elster-works/funkbild) checkout and `jq`. Run `tests/server.sh` with Funkbild at `../funkbild`, or pass its path as the first argument. The script runs both tests against disposable databases using a Go overlay. It leaves the Funkbild checkout untouched. Funkbild's dev shell is Linux only, so on macOS the script fetches Go and starts a temporary Postgres itself.

## Build the Windows installer

Use PowerShell 7.3 or later, stable x64 MSVC Rust, Visual Studio C++ Build Tools, the Windows SDK and NSIS 3 in its default location.

```powershell
./packaging/windows/build.ps1
```

The script verifies the FFmpeg archive, runs release tests and embeds the app icon and version. It writes `target/Funkbild-Sync-<version>-x64-setup.exe`. The [Windows workflow](workflows/windows-installer.yml) also installs and uninstalls it silently and checks the shortcut, registry entry, licenses and FFmpeg.

## Send a pull request

Use a branch name like `fix/tray-icon` and a [Conventional Commit](https://www.conventionalcommits.org/en/v1.0.0/) subject like `fix(tray): keep the transfer visible while paused`. Describe how to reproduce the problem and what you tested. For UI changes, use sample data in screenshots.

For changes to transfers or sign-in, check the failure path too. Upload-only sign-in requests exactly `clips:upload_draft`. Two-way sync adds `clips:read` after approval. Keep the surviving copy when a clip goes missing, and leave **Restore** and **Re-upload** up to the user.
