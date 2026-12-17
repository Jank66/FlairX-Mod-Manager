# FlairX Mod Manager 4.2.3.1

Release date: 2026-12-17

## Category management

- Replaced the one-click category ComboBoxes with multi-select pickers.
- Select several categories, then confirm with **Add**; **Cancel** closes the picker without changing anything.
- Applied to pinned categories, hidden categories, shuffle exclusions and conflict exclusions.
- The picker only lists categories that can still be added to that section.
- The add button is disabled when there is nothing left to add.
- Selections are cleared whenever the picker is reopened, and committed choices refresh the section immediately.
- Picker rows use explicit WinUI 3 CheckBox controls with consistent 40 px rows, category tooltips and a selected-count badge on the Add button.

## Upgrade notes

- Small UI-only update; no settings migration is required.
- Existing 4.2.3 installations can update normally through the GitLab updater.

## SHA-256

The release ZIP checksum is published as `FlairX Mod Manager.zip.sha256` next to the ZIP asset.
