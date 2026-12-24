# Using Funkbild Sync

[Install](../README.md#install) · [Connect](#connect-to-funkbild) · [Upload](#choose-recording-folders) · [Activity](#follow-your-transfers) · [Download](#download-originals) · [Recover a clip](#recover-a-missing-copy) · [Troubleshooting](#troubleshooting)

## Connect to Funkbild

1. Enter your server's public address, such as `clips.example.org`. Sync connects over HTTPS. For a server on this computer, type the full address, such as `http://localhost:2552`.
2. Click Continue in browser. Sync checks that the server supports Funkbild API V1 and has finished setup. Review the permissions in your browser and approve Funkbild Sync.
3. Click the server name to see your account and storage usage, open Funkbild, or sign out. You can also revoke access in Funkbild's security settings.

| Mode | Permissions you approve | What Sync can do |
| --- | --- | --- |
| Upload only (default) | `clips:upload_draft` | Send recordings as private drafts and check their status. |
| Two-way sync | `clips:upload_draft` and `clips:read` | Also list your clips and download ready MP4 originals. |

Sync signs in with PKCE and stores its token in Windows Credential Manager, the macOS Keychain, or your Linux Secret Service keyring. It verifies the exact permissions on sign-in and on every session restore, and never asks to publish or delete clips.

### If you used Alloy Sync

Funkbild Sync is a separate app. It doesn't read Alloy Sync's folders, upload history, or saved sign-in, and it can't connect to an Alloy server. Quit and uninstall Alloy Sync, then set up your folders again here.

## Choose recording folders

1. Open Folders and choose a recording directory. Use Add folder to track more directories. Recording roots cannot overlap.
2. Turn on the folders you want to upload. New folders start off, and each Upload switch covers new MP4s directly inside that folder. Enabling `ShadowPlay/Apex Legends` leaves `ShadowPlay/Desktop` alone.
3. Click Choose game to search Funkbild and SteamGridDB. Picking a SteamGridDB result adds it to the server's catalogue. Changing the game only applies to future uploads, leaving existing clips and filenames alone.
4. Press the play button in the bottom bar. Sync scans every 10 seconds, skipping dotfiles, symlinks, and empty files, and queues a recording once its size and modification time stay unchanged across two scans.

Recordings that were already in a folder when you turned it on stay where they are. To send them, open the folder and click Upload next to one or Upload all above the list. This works for folders that are off and while sync is paused. Sync sends the newest recordings first, so what you just recorded doesn't wait behind older footage.

Uploads arrive as private drafts visible only to you and your instance admins. Change visibility in Funkbild when you want to share one.

**Pause** next to a recording folder stops automatic uploads for that folder and its subfolders. The pause button in the bottom bar stops automatic uploads and downloads across the whole app. Upload, Restore, and Re-upload still work while paused.

To stop tracking a recording folder, click Remove and confirm. That clears its folder settings while leaving your recordings, uploaded clips, and upload history intact.

## Follow your transfers

Activity lists every recording Sync has moved, will move, or couldn't move. Search by name, clip title, or folder, or filter to what's in progress, failed, or done. Click a recording to play it, or click its status to open the clip on Funkbild.

| Status | What you can do |
| --- | --- |
| Uploading | Stop cancels the upload once the current part finishes. Parts Funkbild already has are kept, so a later Upload resumes from there. |
| Queued | Skip keeps the recording off Funkbild. If a connection problem holds it up, the row says so and Sync tries again after a minute. |
| Failed | The row gives the reason. Retry tries again now, and Sync retries on its own about every 15 minutes. Skip gives up on the recording. |
| Skipped | Upload sends it after all. |

When something fails, the header notes it next to Activity. The tray and narrow windows show a Review button that opens the list.

Copy link appears next to published and unlisted clips here, in Recent clips, and in the tray. Private drafts don't have it because their links only work for you.

## Download originals

On any computer where you want local copies, open Folders and click Set up next to Two-way sync. A machine that only downloads clips doesn't need any recording folders.

1. Click Choose folder and pick a writable directory outside all recording folders.
2. Click Turn on two-way sync and approve both permissions for the same account. If you cancel, nothing changes.
3. Press play if sync is paused. Otherwise downloads start right after approval.

> [!IMPORTANT]
> Make sure your drive has room for every ready MP4 original this device hasn't synced yet. That includes private clips and full recordings outside any trims you made in Funkbild.

Open Downloaded clips to browse the copies Sync has saved. Other files in that folder are ignored, and Sync never overwrites an existing file.

Use Manage to pick a new destination for future downloads or turn two-way sync off. Turning it off requires a fresh draft-only approval, while existing downloads stay where they are. Signing out turns off two-way sync on this device.

## Browse recordings

- Click a folder name or clip count to see recordings, newest first, 20 per page. This works for disabled and paused folders too.
- Click a recording to play it in your default player. Open folder launches your file manager, and clicking the status under On Funkbild opens the clip in your browser.
- Recent clips shows up to 20 distinct clips synced on this device. The tray shows the latest three available on Funkbild. Both sort by publication date, or creation date for unpublished clips, and downloading or restoring keeps that date. After a week, Sync switches to the calendar date in your time zone.

Sync matches files by path, size, and modification time. Edits on Funkbild never rename local files or change folder links. Sync checks for updated titles, games, visibility, and processing status when you open a view, then every 10 seconds while processing and every five minutes after that.

## Recover a missing copy

Deleting a file or clip leaves the other copy alone. Sync remembers paired clips across restarts, so a missing copy stays missing until you ask for a one-time transfer.

| What remains | What you can do |
| --- | --- |
| Both copies | Play the local file or open the clip on Funkbild. |
| On Funkbild only | With two-way sync on, click Restore in Recent clips or under Folders -> Only on Funkbild. The original goes to your current download folder. |
| On this device only | Look for No longer on Funkbild. Click Re-upload in the folder or Recent clips. Sync checks again and creates a private draft if the clip is still unavailable. |
| Neither copy | Sync hides the pair from Recent clips and the tray. |

No longer on Funkbild means someone deleted the clip or your account lost access. Network errors keep the last known status. A recording with an Upload button has no previous upload, and nothing will send it on its own.

## Tray and appearance

Closing the main window keeps Sync running in the tray, or in the menu bar on macOS. On Linux this requires a tray host. Click the icon or use its context menu for compact controls, and press `Escape` or click the icon again to close them. On macOS the Dock icon shows only while the main window is open; elsewhere placement depends on your desktop.

Sync follows the desktop theme by default. Click the server name to pick System, Light, or Dark for both windows.

## Troubleshooting

### Sync asks me to sign in again

If Funkbild stops accepting a saved session, Sync pauses transfers. Click Sign in again in the bottom bar or tray, or choose Sign in for uploads only in the server menu to drop read access. Use the same account and press play after approval. Temporary network errors retry on their own.

### A transfer stopped

The tray shows the transfer phase and byte count; open the full window for a time estimate. If Funkbild asks Sync to slow down, Sync waits for the server's retry interval.

Uploads run one at a time. On retry, Sync asks Funkbild which parts arrived and sends only the missing ones. A SHA-256 hash lets Funkbild recognize the same recording on your account even after a rename, though a clip uploaded without that key can still produce a duplicate.

Downloads alternate with uploads. Sync checks for new originals on startup and every 30 seconds while running, with a full list refresh every 30 minutes. An interrupted download resumes if the server confirms the same strong ETag. Sync checks the file type and size before moving the temporary file into place.

### A recording won't fit

Funkbild reserves space for new uploads and checks quota again when finalizing. Free space in Funkbild or ask your admin to raise the limit. Other recordings can still sync. Automatic uploads retry about every 15 minutes while sync is running, or right away if you click Retry in Activity. For a failed manual re-upload, click Re-upload again.

Downloads also need free space on your machine. Sync leaves at least 100 MiB free when planning each download.

### A preview is dark or the browser cannot play the clip

Sync looks for a clear frame near the end of the recording, then checks the beginning. It can brighten shadows for local thumbnails without touching the video, and it skips nearly black frames when making a small JPEG for Funkbild's upload queue.

On servers that defer encoding, Funkbild's editor plays the original until you trim or share the clip. Until then your browser needs to support the original codec. See [Funkbild's recording guide](https://github.com/elster-works/funkbild/blob/main/docs/recording.md) for capture settings and audio tracks.

### Desktop integration or uninstallation

- **Linux.** Needs a StatusNotifierItem tray host, an XDG file picker portal, and an unlocked Secret Service keyring. Some Wayland panels look up `app.funkbild.Sync.desktop` for the name and icon. Run `nix profile add github:elster-works/funkbild-sync` to put the launcher and its Start in tray action on your desktop search path.
- **macOS.** Asks for access the first time Sync reads a recording folder in a protected location such as Desktop, Documents, Downloads, or a removable drive. If you declined, turn it on under System Settings -> Privacy & Security -> Files & Folders.
- **Windows.** Quit from the tray before upgrading or uninstalling. Removing Sync from Windows Settings leaves recordings, history, and preferences behind. Sign out first if you want to remove the saved credentials.

Sync saves folder settings, clip IDs, upload checkpoints, and metadata in `library.json` inside your local app data directory. Because it contains local filenames and server details, don't attach it to public issues.
