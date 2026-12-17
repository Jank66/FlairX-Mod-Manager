# FlairX Mod Manager 4.3.0

Release date: 2026-12-17

## Highlights

- A permanent **global operation queue** now handles installs, downloads, image optimization, imports, backups and automatic updates. Progress, cancellation, ordering and history are available from one title-bar panel.
- Large-library **search is responsive again**: debounced input, cached data and lazy-loaded results replace the old full-library scan and full tile rebuild.
- Image optimization refreshes only the mods whose images actually changed, without reloading the whole grid.
- Cleaner, more consistent layouts for GameBanana Update and the Settings footer, plus a global Escape handler for sliding panels.
- Removed the old duplicated installation paths and legacy beta-only code; shared helpers now cover recursive copying and sync summaries.

## Operation queue

- The queue is always enabled — the beta toggle and all old direct/legacy execution branches are gone.
- Added a title-bar queue panel with Active, Waiting, History and Failed sections, progress display, badge, cancel/remove actions, pending reorder, retry and clear-finished.
- Cancelled entries disappear from the queue and are not added to history; their temporary files are cleaned up.
- Queued jobs now cover:
  - GameBanana installs, updates and preview-only downloads,
  - Starter Pack installation,
  - XXMI Launcher download/install,
  - manual preview optimization,
  - Mod Importer scans and imports,
  - GameBanana Update (all data, previews, category folders),
  - ModInfo and Status Keeper backups/restores/deletes/checks,
  - Status Keeper manual and automatic synchronization,
  - GameBanana auto-update on startup,
  - DevTools cache/cookie cleanup and mod-list rebuild,
  - minitile/category thumbnail regeneration and image drag & drop.
- Automatic Status Keeper sync and GameBanana auto-update run through the queue while retaining their original automatic behavior.
- Cancelling the automatic Status Keeper sync task no longer disables dynamic synchronization itself.
- Automatic GameBanana updates report their progress to the queue and no longer show a separate persistent "update in progress" notification; cancelling the queue entry stops the update sweep.

## GameBanana and installers

- GameBanana installs are prepared first (downloads, preview crop/optimization, optional preview combining) and then queued; the queue job handles download, extraction, optional backup, clean-install, staging, atomic commit and rollback.
- Added queue-safe dedicated installers for GameBanana and Starter Pack instead of duplicating dialog logic.
- Preview-only downloads use the same queue and staging path.
- Legacy inline extraction, password-prompt and completion-event code was removed.
- Password-protected archives are not handled automatically by the queue: the user gets a clear message to extract the archive manually and add the mod to the library.
- Shared `FileTreeHelper.CopyDirectory` replaces four separate recursive copy implementations and supports cancellation.

## Search and mod grid

- Search is debounced by 180 ms and filters the in-memory ModListManager cache instead of reading every `mod.json`.
- Initial search results create only the first 20 tiles; further tiles load with scrolling, so large result sets no longer freeze the UI.
- Clearing search restores the previous category/menu state.
- Post-optimization refresh uses the existing tile-image refresh path and only for mods whose preview/minitile files were actually modified.
- Search performance was verified against a live library of 1,642 filtered mods: a common query rendered its first batch immediately, incremental loading worked, and clearing restored the grid.

## UI and localization

- GameBanana Update was rebuilt with uniform full-width settings cards; all Start buttons are aligned and the missing button labels are restored.
- The About/Update/Report buttons at the bottom of Settings are centered.
- Global window-level Escape handling closes open sliding panels even when keyboard focus moved away from the panel after starting an operation.
- Queue labels and messages now use the correct language dictionary; missing keys are no longer masked by fallback text and show `[MISSING:key]` for diagnosis.
- Updated all 41 languages: added queue strings, removed obsolete beta keys, corrected archive-password messages and kept key/placeholder audits clean.
- Retained the category picker polish from the previous update (native checkbox rows, tooltips, selected-count badge).

## Under the hood

- Removed obsolete legacy handlers, duplicate completion/callback logic, dead progress state and unused localization entries.
- Shared Status Keeper sync summary builder in the queue code.
- Builds cleanly in Debug and Release with 0 warnings and 0 errors; queue cancellation/cleanup smoke tests pass.

## Upgrade notes

- Existing 4.2.3.x installations can update through the normal GitLab updater.
- No settings migration is required; the old `OperationQueueBetaEnabled` setting is simply ignored.
- Image optimization now preserves the existing grid state and refreshes affected tiles in place.
- Password-protected GameBanana archives require manual extraction as described above.
- New queue translations and the updated archive-password messages were machine-translated; native review is recommended.

## SHA-256

The release ZIP checksum is published as `FlairX Mod Manager.zip.sha256` next to the ZIP asset.
