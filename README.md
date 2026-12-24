<p align="center">
  <img src="assets/icon.png" width="80" height="80" alt="" />
</p>

<h1 align="center">Funkbild Sync</h1>

<p align="center">
  Upload MP4 recordings to your <a href="https://github.com/elster-works/funkbild">Funkbild</a> server as private drafts.<br />
  Pull originals down to another computer with optional two-way sync.
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="docs/usage.md">User guide</a> ·
  <a href=".github/CONTRIBUTING.md">Contributing</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/folders-dark.png" />
    <img src="docs/images/folders-light.png" width="900" alt="Funkbild Sync showing uploads turned on for Apex Legends, Counter-Strike 2, and Elden Ring, and turned off for Desktop and Rocket League." />
  </picture>
</p>

Funkbild Sync is still early. You need a self-hosted [Funkbild](https://github.com/elster-works/funkbild) server and permission to upload drafts. If you haven't set up a recorder yet, start with [Funkbild's recording guide](https://github.com/elster-works/funkbild/blob/main/docs/recording.md).

> [!IMPORTANT]
> Run a server built from Funkbild's `main` branch. Releases up to `v1.0.0-rc.3` still identify themselves as Alloy, and Sync refuses to sign in to them.

Pick your recording folders and flip on the games you want uploaded. Every folder starts off and only watches for new MP4s, so Desktop clips stay local and older recordings stay put until you upload them yourself. Drafts stay private until you share them in Funkbild, and SHA-256 hashing keeps renamed files from uploading twice.

Sync never modifies or deletes your recordings. Deleting a clip in Funkbild leaves the local file alone, and deleting a local file leaves Funkbild alone. If you want local copies on another machine, set up two-way sync in Folders and pick a separate download directory.

Read the [user guide](docs/usage.md) for setup, permissions, game links, Activity, recovery, and troubleshooting.

## Install

### Windows

No permanent releases yet. x64 builds come from GitHub Actions and expire after 14 days.

1. Sign in to GitHub and open a passing run on the [Windows installer workflow](https://github.com/elster-works/funkbild-sync/actions/workflows/windows-installer.yml?query=branch%3Amain+is%3Asuccess).
2. Download `funkbild-sync-windows-x64` under Artifacts and extract the ZIP.
3. Run `Funkbild-Sync-<version>-x64-setup.exe`, then launch Funkbild Sync from Start.

The installer is unsigned, installs for the current user, and bundles FFmpeg.

### macOS

Requires an Apple silicon Mac with Nix flakes enabled:

```sh
nix run github:elster-works/funkbild-sync
```

The package bundles `Applications/Funkbild Sync.app` with FFmpeg. nix-darwin and Home Manager link it into your Applications folder automatically. If you install it with `nix profile add github:elster-works/funkbild-sync`, open it from `~/.nix-profile/Applications`.

### Linux

Requires x86_64 Linux with Nix flakes enabled:

```sh
nix run github:elster-works/funkbild-sync
```

To install it with a desktop launcher, run `nix profile add github:elster-works/funkbild-sync`. The package bundles FFmpeg and expects a desktop tray, an XDG file picker portal, and a Secret Service keyring.

## Links

- [User guide](docs/usage.md)
- [Contributing](.github/CONTRIBUTING.md)
- [Security policy](.github/SECURITY.md)
- [Open an issue](https://github.com/elster-works/funkbild-sync/issues/new/choose)

## License

Funkbild Sync and its [brand artwork](https://github.com/elster-works/funkbild-brand) are [MIT licensed](LICENSE). [Mona Sans](assets/fonts/MonaSans-LICENSE.txt) uses the SIL Open Font License. The Windows installer bundles [FFmpeg 8.1.2 essentials](https://github.com/GyanD/codexffmpeg/releases/tag/8.1.2) along with its license and build notes.
