<p align="center">
  <img src="assets/icon.png" width="80" height="80" alt="" />
</p>

<h1 align="center">Funkbild Sync</h1>

<p align="center">
  Upload MP4 recordings to your <a href="https://github.com/elster-works/funkbild">Funkbild</a> server as private drafts.<br />
  Download originals to another computer with optional two-way sync.
</p>

<p align="center">
  <a href="#windows">Windows</a> ·
  <a href="#macos">macOS</a> ·
  <a href="#linux">Linux</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="docs/usage.md">User guide</a> ·
  <a href=".github/CONTRIBUTING.md">Contributing</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/folders-dark.png" />
    <img src="docs/images/folders-light.png" width="900" alt="Funkbild Sync showing uploads turned on for Apex Legends, Counter-Strike 2, and Elden Ring, and turned off for Desktop and Rocket League." />
  </picture>
</p>

## Get started

Funkbild Sync is in early development. You need a self-hosted [Funkbild](https://github.com/elster-works/funkbild) server and permission to upload drafts. If you still need to set up a recorder to save MP4 clips, follow [Funkbild's recording guide](https://github.com/elster-works/funkbild/blob/main/docs/recording.md).

> [!IMPORTANT]
> Run a server built from Funkbild's `main` branch. Releases up to `v1.0.0-rc.3` still identify themselves as Alloy, and Sync refuses to sign in to them.

### Windows

There are no permanent releases yet. Windows x64 builds come from GitHub Actions and expire after 14 days.

1. Sign in to GitHub and open a passing run on the [Windows installer workflow](https://github.com/elster-works/funkbild-sync/actions/workflows/windows-installer.yml?query=branch%3Amain+is%3Asuccess).
2. Download `funkbild-sync-windows-x64` under **Artifacts** and extract the ZIP.
3. Run `Funkbild-Sync-<version>-x64-setup.exe` and open **Funkbild Sync** from Start.

The x64 installer is unsigned and installs for the current user. It bundles FFmpeg.

### macOS

Run Sync on an Apple silicon Mac with Nix flakes enabled.

```sh
nix run github:elster-works/funkbild-sync
```

The package contains `Applications/Funkbild Sync.app` with FFmpeg. nix-darwin and Home Manager link it into your Applications folder when you add the package. After `nix profile add github:elster-works/funkbild-sync`, open it from `~/.nix-profile/Applications`.

### Linux

Run Sync on x86_64 Linux with Nix flakes enabled.

```sh
nix run github:elster-works/funkbild-sync
```

To install the app and its desktop launcher, run `nix profile add github:elster-works/funkbild-sync`. The package bundles FFmpeg and uses your desktop tray, an XDG file picker portal, and a Secret Service keyring.

## How it works

### Sign in and pick folders

1. Enter your server address, click **Continue in browser**, and approve **Funkbild Sync**. Default sign-in uses PKCE and asks only for `clips:upload_draft`, never publish or delete access. Sync saves the token in Windows Credential Manager, the macOS Keychain, or your Linux Secret Service keyring.
2. Choose a recording folder and turn on **Upload** for the folders you want on Funkbild. Every switch starts off and covers **new MP4s** in that folder. Open the folder to upload older recordings one by one or all at once. Subfolders have their own switches, so you can upload game folders and keep Desktop recordings local. You can link any folder to a game in Funkbild or SteamGridDB to tag future uploads.
3. Press the play button at the bottom of the window and follow your uploads under **Activity**. Only you and your instance admins can see them until you change visibility in Funkbild.

Sync waits until a recording stops growing before uploading it. Before sending, Sync hashes each MP4 with SHA-256 so Funkbild deduplicates matching uploads for your account, even after a rename.

### Optional two-way sync

To keep local copies of your clips on another computer, open **Folders**, click **Set up** next to **Two-way sync**, and pick a download folder outside your recording folders. Approve `clips:read` alongside `clips:upload_draft` in your browser to turn downloads on.

Make sure your drive has room for every ready MP4 original your device has not synced yet. That includes private clips and full recordings outside any trims you made in Funkbild. Sync never overwrites an existing file.

### Independent deletion and recovery

Sync never alters or deletes your recordings. Deleting a clip in Funkbild leaves the local file alone, and deleting a local file leaves the clip on Funkbild alone. Sync remembers paired clips across restarts so a deleted copy stays gone.

Click **Restore** to download a missing original to your download folder when two-way sync is on, or click **Re-upload** to send a local file again as a private draft. See [how recovery works](docs/usage.md#recover-a-missing-copy) for details.

## Help and development

- [User guide](docs/usage.md) covers game links, failed uploads, permissions, the tray, paused folders, interrupted transfers, and troubleshooting.
- Open an [issue](https://github.com/elster-works/funkbild-sync/issues/new/choose) to report a bug or suggest a feature. Report security issues privately through the [security policy](.github/SECURITY.md).
- [Contributing](.github/CONTRIBUTING.md) explains how to build, test, and package Funkbild Sync.

## License

Funkbild Sync and its [brand artwork](https://github.com/elster-works/funkbild-brand) use the [MIT License](LICENSE).
[Mona Sans](assets/fonts/MonaSans-LICENSE.txt) uses the SIL Open Font License.
The Windows installer includes [FFmpeg 8.1.2 essentials](https://github.com/GyanD/codexffmpeg/releases/tag/8.1.2) with its license and build notes.
