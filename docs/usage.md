# Using Alloy Sync

[Install Sync](../README.md#get-started) · [Connect](#connect-to-alloy) · [Upload](#choose-recording-folders) · [Download](#download-originals) · [Recover a clip](#recover-a-missing-copy) · [Troubleshooting](#troubleshooting)

## Connect to Alloy

1. Select **Connect to Alloy** and enter your server's public address, such as `https://clips.example.org`. Use HTTPS unless you run Alloy on `localhost`, `127.0.0.1` or `[::1]`.
2. Click **Sign in with browser**. Sync checks that the server supports Alloy API V1 and has completed setup. Review the permissions in your browser and approve **Alloy Sync**.
3. Click the server name to see your account and storage usage, open Alloy or sign out. You can also revoke access in Alloy's security settings.

| Mode | Permissions you approve | What Sync can do |
| --- | --- | --- |
| Upload only (default) | `clips:upload_draft` | Send recordings as private drafts and check their status. |
| Two-way sync | `clips:upload_draft` and `clips:read` | Also list your clips and download ready MP4 originals. |

Sync uses PKCE for sign-in and stores its token in Windows Credential Manager or your Linux Secret Service keyring. It checks the exact permissions on sign-in and whenever it restores a session. It never requests permission to publish or delete clips.

If you're upgrading, sign in with the same server and account to keep your folders and upload history. Revoke any old full-access Alloy Sync sessions in Alloy's security settings.

## Choose recording folders

1. Open **Folders** and choose a recording directory. Use **Add folder** to track more directories. Recording roots cannot overlap.
2. Turn on the folders you want to upload. New folders start with uploads off. Each switch covers existing and new MP4s directly inside that folder. For example, enabling `ShadowPlay/Apex Legends` leaves `ShadowPlay/Desktop` alone.
3. Select **Link game** to search Alloy and SteamGridDB. Selecting a SteamGridDB result adds it to the server’s catalogue. Changing a link applies to future uploads. It leaves existing clips and filenames alone.
4. Choose **Resume auto-sync**. Sync checks files about every 10 seconds. It skips dotfiles, symlinks and empty files. A recording enters the queue once its size and modification time match on two consecutive scans.

Uploads arrive as private drafts. Only you and your instance admins can see them. Change visibility in Alloy when you want to share one.

**Pause folder** stops automatic uploads from one recording root and all its subfolders. **Pause auto-sync** stops automatic uploads and downloads everywhere on this device. **Restore** and **Re-upload** still work while paused.

To stop tracking a recording root, use its trash icon and confirm. This removes its folder settings and keeps your recordings, uploaded clips and upload history.

## Download originals

On each computer where you want local copies, open **Folders → Two-way sync**. A computer that only downloads clips needs no recording folders.

1. Click **Choose folder** and pick a writable location outside all recording folders.
2. Select **Enable two-way sync** and approve both permissions for the same account. Cancelling leaves your current access and auto-sync setting unchanged.
3. Click **Resume auto-sync** if paused. If auto-sync is already running, downloads start after approval.

> [!IMPORTANT]
> Allow space for **all ready MP4 originals** the device has never synced. This includes private clips and footage outside edits or trims you made in Alloy.

Open **From Alloy** to browse the copies Sync has saved. Other files in that folder are ignored. Sync never overwrites an existing file.

Use **Manage** to choose a new destination for future downloads or switch back to upload only. Switching back requires a fresh draft-only approval. Existing downloads stay in place. Signing out turns off two-way sync on this device.

## Browse recordings

- Click a folder name or clip count to see recordings, newest first, 20 per page. This also works for disabled or paused folders.
- Click a thumbnail or filename to play the recording in your default player. **Open folder** opens the file manager. **Open on Alloy** opens the clip in your browser.
- **Recent clips** shows up to 20 distinct clips synced on this device. The tray shows the latest three available on Alloy. Both use the publication date, or the creation date for unpublished clips. Downloading or restoring keeps that date. After a week, Sync shows the calendar date in your time zone.

Sync matches files by path, size and modification time. Edits on Alloy never rename local files or change folder links. Sync checks for updated titles, games, visibility and processing status when you open a view, then about every 10 seconds during processing and every five minutes afterward.

## Recover a missing copy

Removing a file or clip leaves the other copy intact. Sync remembers previously paired clips across restarts. A missing copy stays missing until you request a one-time transfer.

| What remains | What you can do |
| --- | --- |
| Both copies | Play the local file or open the clip on Alloy. |
| On Alloy only | With two-way sync enabled, select **Restore** in **Recent clips** or **Folders → On Alloy only**. The original goes to your current download folder. |
| On this device only | Look for **Unavailable on Alloy**. Choose **Re-upload** in the folder or **Recent clips**. Sync checks again and creates a private draft if the clip is still unavailable. |
| Neither copy | Sync hides the pair from **Recent clips** and the tray. |

**Unavailable on Alloy** can mean someone deleted the clip or your account lost access. Network errors preserve the last known status. **Local only** means a recording has no previous upload and follows its folder's automatic upload setting.

## Tray and appearance

With a tray host available, closing the main window keeps Sync running. Click the tray icon or use its context menu for compact controls. Press `Escape` or click the icon again to close them. Placement depends on your desktop.

Sync follows the desktop theme by default. Click the server name or **Connect to Alloy** to select **System**, **Light** or **Dark** for both windows.

## Troubleshooting

### Sync asks me to sign in again

If Alloy stops accepting a saved session, Sync pauses transfers. Choose **Sign in again** in the toolbar or tray. To drop read access, choose **Sign in for uploads only** in the server menu. Use the same account and select **Resume auto-sync** after approval. Temporary network failures retry automatically.

### A transfer stopped

The tray shows the transfer phase and byte count. Open the full window for a time estimate. If Alloy asks Sync to slow down, Sync waits for the server's retry interval.

Uploads run one at a time. On retry, Sync asks Alloy which parts arrived and sends the missing ones. A SHA-256 hash lets Alloy recognize the same recording on your account after you rename it. A clip uploaded without that key can still produce a duplicate.

Downloads alternate with uploads. Sync checks for new originals on startup and about every 30 seconds while running. It refreshes the full list every 30 minutes. An interrupted download can resume when the server confirms the same strong ETag. Sync checks the file type and size before moving the temporary file into place.

### A recording won't fit

Alloy reserves space for new uploads and checks quota again when finalizing. Free space in Alloy or ask your administrator to raise the limit. Other recordings can still sync. Automatic uploads retry while sync is running. For a failed manual re-upload, select **Re-upload** again.

Downloads also need free space on the device. Sync leaves at least 100 MiB free when planning each download.

### A preview is dark or the browser cannot play the clip

Sync looks for a clear frame near the end of the recording, then checks the beginning. It can brighten shadows for local thumbnails without modifying the video. It skips nearly black frames when preparing a small JPEG for Alloy's upload queue.

On servers that defer encoding, Alloy's editor plays the original until you trim or share the clip. Until then your browser needs to support the original codec. See [Alloy's recording guide](https://github.com/zekurio/alloy/blob/91b420f91d708fa897bd02b1b90c1df456383d5b/docs/recording.md) for capture settings and audio tracks.

### Desktop integration or uninstallation

- **Linux** needs a StatusNotifierItem tray host, an XDG file picker portal and an unlocked Secret Service keyring. Some Wayland panels look up `app.alloy.Sync.desktop` for the name and icon. Use `nix profile add github:elster-works/alloy-sync` to put the launcher and its **Start in Tray** action on the desktop search path.
- **Windows** users should quit from the tray before upgrading or uninstalling. Removing Sync from Windows Settings keeps recordings, history and preferences. Sign out first to remove the saved credentials.

Sync stores folder settings, clip IDs, upload checkpoints and metadata in `library.json` under the local app data directory. It can contain private filenames and server details. Keep it out of public issues.
