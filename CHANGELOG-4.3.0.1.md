# FlairX Mod Manager 4.3.0.1

Release date: 2026-12-17

Patch release for 4.3.0.

## Fixes

- Mod count badges now always show the number of items actually displayed for the active view, after HideNSFW/HideBroken, category, filter and search rules. This covers All Mods, Active, Broken, Outdated, No Previews, Duplicates, category views, the categories grid and table search.
- The **Outdated** view now always reads all outdated mods from the whole game library instead of only the previously loaded category/search subset, and applies HideBroken/HideNSFW consistently. With 22 outdated mods of which 18 were hidden NSFW, the view now shows 4 tiles and the badge **4** instead of 22.
- The Broken view also respects HideNSFWMods.
- Search results show the number of matching mods instead of the total library count. Clearing search from Outdated, No Previews or Duplicates now restores the correct localized view and its count instead of a raw category name or an empty grid.
- The app update dialog now keeps the status and progress bar pinned below the scrollable changelog, so long release notes no longer scroll the progress bar out of sight.
- The GameBanana install/update dialog pins the preview-download status and progress bar below the scrollable description, file list and options.

## Upgrade notes

- Existing 4.3.0 installations can update through the normal GitLab updater.
- No settings migration is required.

## SHA-256

The release ZIP checksum is published as `FlairX Mod Manager.zip.sha256` next to the ZIP asset.
