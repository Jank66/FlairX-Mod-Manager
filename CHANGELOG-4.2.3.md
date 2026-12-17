# FlairX Mod Manager 4.2.3

Release date: 2026-12-17

## Highlights

- Major UI refresh with a custom title bar, global search, modern navigation pane and redesigned mod/category tiles.
- Image workflow improvements: faster crop previews, smarter automatic cropping, stable ratio-locked resizing and no more repeated optimization of updated mods.
- Stability fixes for view-mode switching, pane collapsing, active-mod filtering and scroll-time image loading.
- 12 new languages (41 total), including RTL support and new Noto fonts.
- Hardened updater and file operations, with mandatory SHA-256 verification and safer Recycle Bin handling.

## UI

- Added a custom title bar with drag region, centered global search and passthrough handling for the search box.
- Rebuilt the navigation pane with category sections, favourites, pinned categories and category previews.
- Category list now hides completely in Categories mode; section headers and pinned categories no longer linger.
- Redesigned mod and category tiles with rounded clipped artwork, hover zoom, status badges and a fixed-height acrylic footer.
- Restored the original full-width Activate / Deactivate appearance in the tile footer.
- Refreshed Settings, Game Overlay, GameBanana browser, mod details, mod importer, StatusKeeper, DevTools and image panels.
- Improved typography, contrast and spacing across the application.
- Added reusable tile clipping and visual helpers for smooth rounded-card rendering.

## Mod library and performance

- Fixed Active, Broken, Outdated, NoPreviews and Duplicates views stopping after the initial batch of tiles.
- Thumbnails now load while the user is still scrolling instead of waiting for scrolling to stop.
- Sidebar rebuilds are serialized and no longer dropped when another refresh is already running.
- Fixed a crash when switching between Mods and Categories and collapsing the side pane during the transition.
- Pinned categories remain available while the category menu is filtered.
- Recycled mods and categories now use the Recycle Bin consistently.
- Added shared file-access and filename helpers for safer concurrent operations.

## Image tools

- Fixed `minitile-wide` being deleted when an updated mod was cleaned with "Keep previews" enabled; already optimized mods are no longer reprocessed after every update.
- Manual optimization now respects the Reoptimize setting and keeps both classic and wide thumbnails.
- Crop panel previews are downscaled for display while crop coordinates remain in original image space.
- All crop handles now keep the locked aspect ratio and remain anchored to the opposite edge/corner.
- Improved automatic crop scoring with edge/colour/skin attention, transparent-pixel handling and centre weighting.
- Added newlines and missing keys in image conversion dialogs across all languages.

## GameBanana and updates

- Updated the GameBanana browser and download/install UI, including refined tile visuals and preview handling.
- Update installation now requires a SHA-256 checksum and works through the new `.fxmm-update` flow.
- Update staging no longer collides with settings cleanup and supports install paths containing non-ASCII characters or `%`.
- Launcher and updater paths were aligned with the package layout (`app\` plus the launcher at the release root).

## Languages

- Added 12 languages: Slovak, Bulgarian, Malay, Silesian, Croatian, Serbian, Arabic, Hebrew, Persian, Urdu, Bengali and Tamil.
- Total language coverage is now 41 languages across all seven language dictionaries.
- Added Noto Sans Bengali and Noto Sans Tamil fonts; Persian and Urdu reuse the existing Arabic-script font.
- Added right-to-left layout direction for Arabic, Hebrew, Persian and Urdu.
- Completed a full key audit: no missing or extra keys, no empty values, no invalid JSON and no unused keys.
- Fixed template placeholder mismatches and literal `\n` sequences in conversion messages.

## Upgrade notes

- Existing 4.2.2 installations can update through the normal GitLab updater.
- The release remains self-contained and still requires Windows App SDK 2.7.2.
- New-language translations were generated with machine translation from English or closely related languages; native review is recommended.
- RTL layout support is implemented at the main window and overlay root; localized panels should be reviewed in RTL mode.

## SHA-256

The release ZIP checksum is published as `FlairX Mod Manager.zip.sha256` next to the ZIP asset.
