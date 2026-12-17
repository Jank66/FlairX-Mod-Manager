# FlairX Mod Manager

<img align="right" width="220" alt="FlairX" src="https://i.imgur.com/rFbHc8Y.png" />

**Modern mod manager for XXMI-supported games**

![Platform](https://img.shields.io/badge/platform-Windows-blue)
![.NET](https://img.shields.io/badge/.NET-11-512BD4)
[![License](https://img.shields.io/badge/license-GPL--3.0-green)](LICENSE)

One window for every XXMI game: a mod library that stays fast with 1500+ mods, a built-in
GameBanana browser, preview image tooling and an in-game overlay you can drive with a controller.
Built with .NET 11 and WinUI 3.

**Repository:** https://gitlab.com/Jank8/flairx-mod-manager

![FlairX Mod Manager](docs/screenshots/main.png)

---

## Contents

- [Supported games](#supported-games)
- [Installation](#installation)
- [Features](#features)
- [Quick start](#quick-start)
- [Shortcuts and controller](#shortcuts-and-controller)
- [Folder structure](#folder-structure)
- [Updates](#updates)
- [Building from source](#building-from-source)
- [Credits](#credits) · [License](#license)

## Supported games

| Game | Tag |
|---|---|
| Arknights: Endfield | EFMI |
| Genshin Impact | GIMI |
| Honkai Impact 3rd | HIMI |
| Honkai: Star Rail | SRMI |
| Wuthering Waves | WWMI |
| Zenless Zone Zero | ZZMI |

## Installation

1. Download the latest release ZIP.
2. Extract it anywhere, keeping `app\` and `FlairX Mod Manager Launcher.exe` together.
3. Run `FlairX Mod Manager Launcher.exe`.
4. Pick your game. If the XXMI Launcher or Windows App SDK is missing, FlairX offers to set it up.

**Requirements:** Windows 10 22H2 or Windows 11 (x64), Windows App SDK 2.7.2 (prompted if
missing). The release is self-contained, so no separate .NET runtime is needed.

> Use a folder you can write to (not `Program Files`): FlairX is portable and keeps its settings,
> mods and update files next to itself.

## Features

**Mod library**

- Fast with 1500+ mods; installs and updates refresh only the affected mod, not the whole library
- Grid, category and table views with live search, sorting and Active / Broken / Outdated filters
- One-click activation (`DISABLED_` prefix, no symlinks), duplicate detection, conflict auto-deactivation
- Per-mod details: preview gallery, author, version and dates, NSFW flag, individual hotkeys
- Deleting a mod or a category moves it to the Recycle Bin
- Mod importer that sorts an existing mod folder into categories

**GameBanana**

- Built-in browser with search (`user:name` finds mods by author), filters and install status
- Download and install with options: full or previews only, clean install, backup before update
- Comments and author profiles in the app; optional sign-in for age-restricted content
- Automatic update checks for installed mods (versions, dates, authors) on a 1–365 day interval
- Batch fetch of metadata and preview images for the whole library

**Images**

- Screenshot capture with cropping, drag & drop onto tiles, previews downloaded from GameBanana
- Smart cropping (Center, Smart, Entropy, Attention) with optional manual inspection
- Automatic thumbnails (minitile, minitile-wide, catprev, catmini), JPEG or WebP output
- Multi-threaded batch optimization; already optimized mods are skipped unless **Reoptimize** is on

**Game overlay**

- Always-on-top mod switcher for use in game, with category navigation and an active-only filter
- Native XInput controller support with 2D grid navigation and optional vibration

**Everything else**

- 41 languages with automatic detection, RTL support for Arabic/Hebrew/Persian/Urdu and dedicated fonts for non-Latin scripts
- Themes (Auto / Light / Dark), Mica and Acrylic backdrops, preview effects
- Global hotkeys, minimize to tray, single instance (a second launch brings the window to front)

## Quick start

**Install a mod from GameBanana (recommended)**

1. Click **Browse GameBanana** and find a mod.
2. Click **Download and Install**, choose the options, then **Start**.
3. Activate the mod by clicking the footer of its tile.

**Install a mod manually**

1. Extract it to `XXMI\<Tag>\Mods\<Category>\<ModName>\`.
2. Press the reload button (↻) or `Ctrl+R`.
3. Activate it by clicking the tile footer.

**Add preview images:** use the **+** button in mod details (screenshot), drop images onto a tile,
or use **Download Previews** for mods that came from GameBanana.

## Shortcuts and controller

| Keyboard | Controller | Action |
|---|---|---|
| `Alt+W` | Back + Start | Toggle game overlay |
| `Alt+A` | Back + A | Show only active mods |
| `Ctrl+R` | | Reload mod library |
| `Ctrl+S` | | Shuffle active mods |
| `Ctrl+D` | | Deactivate all mods |
| `Esc` | B | Close panels / overlay |
| | D-Pad / Left Stick | Navigate the overlay grid |
| | A | Toggle the selected mod |
| | LB / RB | Previous / next category |

Most shortcuts can be changed in **Settings → Hotkeys**.

## Folder structure

```
FlairX Mod Manager/
├── FlairX Mod Manager Launcher.exe
├── app/                          # application, Settings/, logs
└── XXMI/
    └── GIMI/                     # one folder per game tag
        └── Mods/
            ├── Raiden/           # category
            │   ├── Outfit_Casual/        # mod (active)
            │   └── DISABLED_Recolor/     # mod (inactive)
            └── Nahida/
```

Mods use exactly two levels: `XXMI\<Tag>\Mods\<Category>\<ModName>\`.
`Mods\Characters\Raiden\Outfit\` is one level too deep and will not be recognized correctly.
The XXMI root can be moved per game in Settings.

## Updates

FlairX checks GitLab for a new release on startup. An update is applied like this:

1. The ZIP is downloaded to `.fxmm-update\` next to the app and verified with **SHA-256**.
   No checksum or a mismatch stops the update.
2. The launcher from the new package is started from that folder as an updater, and FlairX closes.
3. The updater waits for FlairX to exit, copies the new files over the install (launcher included),
   optionally clears settings, and starts the new version.
4. On the next start FlairX removes `.fxmm-update\`. The updater log is kept in `app\Settings\updater.log`.

External links never open inside the app: GameBanana pages use the built-in browser, everything
else opens in your default browser. The GameBanana session stays in WebView2's encrypted profile;
no cookies are written to the portable folder.

## Building from source

**Prerequisites**

- **[.NET 11 SDK](https://dotnet.microsoft.com/download/dotnet/11.0)** (11.0.100 or newer;
  pinned by `global.json`) — Visual Studio 2026 or the command line
- **[Windows App SDK 2.7.2](https://learn.microsoft.com/windows/apps/windows-app-sdk/downloads)**

**Build the app**

```bash
git clone https://gitlab.com/Jank8/flairx-mod-manager.git
cd "flairx-mod-manager"
dotnet restore "FlairX-Mod-Manager/FlairX-Mod-Manager.csproj"
dotnet build "FlairX-Mod-Manager/FlairX-Mod-Manager.csproj" -c Release -p:Platform=x64
```

`-p:Platform=x64` matters: without it the output goes to `bin\Release` instead of
`bin\x64\Release\...\win-x64`.

**Build the launcher**

```bash
dotnet publish "FlairX-Mod-Manager Launcher/FlairX Mod Manager Launcher.csproj" -c Release -p:PublishSingleFile=true -r win-x64 --self-contained true
```

The launcher is also the updater (`--apply-update`), so it ships in every release ZIP.

**Build a release ZIP**

```bat
make-release.cmd
```

Builds the app and the launcher, then creates `FlairX Mod Manager.zip` and
`FlairX Mod Manager.zip.sha256` in the repository root, with the release layout (`app\` plus the
launcher at the root). It uses NanaZip; paths are configured at the top of the script.

**Tech stack**

| Package | Used for |
|---|---|
| .NET 11, Windows App SDK 2.7.2 (WinUI 3) | Application and UI |
| CommunityToolkit.WinUI | UI controls |
| Microsoft.Web.WebView2 | GameBanana browser |
| SharpSevenZip | Archive extraction (zip, 7z, rar, …) |
| SixLabors.ImageSharp, System.Drawing.Common | Image processing |
| ReverseMarkdown | Mod descriptions |

## Credits

**Author:** [Jank8](https://gitlab.com/Jank8)

**Contributors:** [Dyendless](https://github.com/Dyendless) — GameBanana enhancements (character filter, time range sorting, secondary sort)

**AI assistance:** [Kiro](https://kiro.dev/), [GitHub Copilot](https://github.com/features/copilot), [Qoder](https://qoder.org/)

**Special thanks:** [XLXZ](https://github.com/XiaoLinXiaoZhu), [Noto Fonts](https://notofonts.github.io/), [Kenney Input Prompts](https://kenney.nl/assets/input-prompts), Microsoft WinUI 3, XXMI Framework

## License

GNU General Public License v3.0 — see [LICENSE](LICENSE).

*Not affiliated with HoYoverse. Community tool for managing game modifications.*

---

<sub>Part of [@Jank8](https://gitlab.com/Jank8)'s tools — see also
[Metacine Editor](https://gitlab.com/Jank8/metacine-editor),
[Audio Desync Finder](https://gitlab.com/Jank8/audio-desync-finder),
[Windows PS Service Manager](https://gitlab.com/Jank8/windows-ps-service-manager),
[Droid Prune](https://gitlab.com/Jank8/droid-prune),
[Parsec uPnP Fix](https://gitlab.com/Jank8/parsec-upnp-fix) and
[Tidarr for Windows](https://gitlab.com/Jank8/tidarr-for-windows).</sub>
