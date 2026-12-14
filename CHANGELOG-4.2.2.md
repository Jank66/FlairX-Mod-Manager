# FlairX Mod Manager 4.2.2

Release date: 2026-12-14

## Highlights

- Migrated the application and launcher to **.NET 11**.
- Updated **Windows App SDK to 2.7.2** and refreshed NuGet dependencies.
- Installing or updating a single mod no longer triggers a full library reload.
- Manual image optimization now skips mods that are already complete unless
  **Reoptimize** is enabled.

## Changed

### Platform

- Application target updated from `net10.0-windows10.0.19041.0` to
  `net11.0-windows10.0.19041.0`.
- Launcher target updated from `net10.0` to `net11.0`.
- Both the release app and launcher are self-contained; users do not need to
  install the .NET 11 runtime separately.
- Windows App SDK updated from 2.7.0 to **2.7.2**.
- CommunityToolkit WinUI controls updated to **8.3.261208**.
- ReverseMarkdown updated to **6.4.1**.
- System.Drawing.Common updated to **11.0.1**.
- The runtime check now skips the system .NET check for self-contained builds.
- All language files and runtime messages were updated for .NET 11.

### Performance

- GameBanana installs, updates, and quick updates now update only the affected
  mod in the cached lists instead of rescanning and rebuilding the whole mod
  library.
- The current grid view is refreshed from cache after an install/update.
- Active, Broken, Outdated, and NoPreviews views are refreshed immediately
  after the change.
- A quick update now removes the mod from the **Outdated** collection without
  requiring a full reload.
- The mod is added to the collection immediately after installation.

### Image optimization

- Manual optimization now respects the **Reoptimize** setting and skips mods
  that already have `minitile`, `minitile-wide`, and valid preview files.
- Already optimized mods no longer ask for a minitile source or crop again on
  every manual optimization run.
- Fixed a batch optimization crash caused by creating a progress dialog from a
  background thread, which aborted processing for some mods on every run.
- Manual optimization no longer creates a redundant per-file progress dialog;
  the main optimization progress bar is used instead.

### UI fixes

- Mod thumbnails no longer disappear after opening and closing mod details.
- The cached image path is refreshed after previews/minitiles are generated.
- Search queries now remain active after closing mod details or panels with
  `Escape`; the grid is filtered again with the previous query.

### Updater

- Fixed update ZIP selection when the checksum asset filename also contains
  `.zip` (for example `FlairX Mod Manager.zip.sha256`).
- The updater now selects the actual update ZIP instead of downloading the
  checksum file as the update package.
- SHA-256 verification remains mandatory; a missing or mismatched checksum
  stops the update.

## Upgrade notes

- 4.2.2 is self-contained; a separate .NET runtime installation is not required.
- Windows App SDK **2.7.2** is required and is prompted for automatically if
  missing.
- Existing 4.2.1 installations can update normally through the GitLab updater.
- Installations still on 4.2.0 must update to 4.2.1 manually once because 4.2.0
  still checks the old GitHub release source.

## SHA-256

The release ZIP checksum is published as `FlairX Mod Manager.zip.sha256` next
to the ZIP asset.
