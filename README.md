# FlairX Mod Manager

<img align="right" width="220" alt="FlairX" src="https://i.imgur.com/rFbHc8Y.png" />

**Modern mod manager for XXMI-supported games**

![Platform](https://img.shields.io/badge/platform-Windows-blue)
![.NET](https://img.shields.io/badge/.NET-11-512BD4)
[![License](https://img.shields.io/badge/license-GPL--3.0-green)](LICENSE)

Manages game modifications across every XXMI-supported game from one window: a mod library that
stays fast with 1500+ mods, GameBanana built in, preview image tooling, and an in-game overlay that
works with a controller. Built with .NET 11 and WinUI 3.

**Repository:** https://gitlab.com/Jank8/flairx-mod-manager

![FlairX Mod Manager](docs/screenshots/main.png)

---

## Features

- Handles 1500+ mods with optimized performance
- GameBanana integration with in-app author profiles, comments, auto-update and Cloudflare support
- Screenshot capture with smart cropping and preview management
- Game overlay with full controller support (native XInput)
- 29 languages with specialized font support
- One-click updates and XXMI Launcher download/setup when missing
- Incremental mod refresh after installs and updates — no full library rescan
- Self-contained .NET 11 build; no separate .NET runtime install required

## Supported Games

| Game | Framework | Status |
|------|-----------|--------|
| **Arknights: Endfield** | EFMI | Fully supported |
| **Genshin Impact** | GIMI | Fully supported |
| **Honkai Impact 3rd** | HIMI | Fully supported |
| **Honkai: Star Rail** | SRMI | Fully supported |
| **Wuthering Waves** | WWMI | Fully supported |
| **Zenless Zone Zero** | ZZMI | Fully supported |

## Requirements

- **Windows 11** (recommended) or **Windows 10 22H2**
- **.NET 11** — bundled with the self-contained release; no separate runtime install needed
- **Windows App SDK 2.7.2** — automatically installed if missing
- 4 GB RAM (8 GB recommended)
- 1280×720 display resolution
- 500 MB free disk space

## Installation

1. Download the latest release
2. Extract the ZIP to your desired location, keeping `app\` and
   `FlairX Mod Manager Launcher.exe` together
3. Run `FlairX Mod Manager Launcher.exe`
4. If Windows App SDK 2.7.2 is missing, FlairX will prompt you to install it
5. Select your game and start managing mods

## Quick start

### Adding mods

**GameBanana Browser (recommended):**

1. Click **Browse GameBanana**
2. Search mods (use `user:exampleuser` to find by author)
3. Click **Download and Install** on a mod card
4. Configure options and click **Start**
5. Activate the mod by clicking its tile footer

**Manual installation:**

1. Download mods from any source
2. Extract to `XXMI/[GameTag]/Mods/[Category]/[ModName]/`
3. Click the reload button (↻) in FlairX
4. Activate the mod by clicking its tile footer

### Game overlay

- Press **Alt+W** (keyboard) or **Back+Start** (controller)
- Navigate with D-Pad / Left Stick
- **A** toggles mods, **B** closes
- **LB/RB** switch categories
- **Alt+A** (keyboard) or **Back+A** (controller) filters active mods

### Preview images

**Add images:**

- Screenshot capture: plus (+) button on mod details
- Drag & drop: drop images onto mod tiles
- GameBanana: automatic with downloads, or the **Download Previews** button

**Optimize:**

- Smart cropping (Center, Smart, Entropy, Attention)
- Automatic thumbnail generation
- Multi-threaded batch processing

## Mod management

- **Visual mod tiles**: large preview images with mod names in footer bars
- **One-click activation**: toggle a mod by clicking the footer area
- **Category navigation**: left sidebar with expandable categories
- **Game selection**: top dropdown for switching between games
- **Advanced search**: real-time filtering across all mods; the active search
  survives opening and closing mod details
- **Multiple view modes**: mods grid, categories grid and table view
- **Duplicate detection**: identify and manage duplicate mods
- **Persistent views**: remembers Active/Broken/Outdated filter states

**Context menus:**

- **Mod actions**: activate/deactivate, open folder, view details, open URL, copy name, rename, delete
- **Category actions**: open folder, copy name, rename
- **Sorting options**: by name, category, date
- **Filtering**: active mods, outdated mods, broken mods, hide broken mods

**Mod details:**

- **Preview gallery**: navigate through multiple images
- **Download previews**: fetch preview images from GameBanana for installed mods
- **Thumbnail stability**: generated thumbnails stay visible after opening and
  closing mod details
- **Update monitoring**: track dates and author changes
- **Author information**: avatar, name and **View Profile** open the creator's GameBanana profile in the built-in browser, using the current session
- **NSFW control**: per-mod adult content marking
- **Individual hotkeys**: assign keys to mod components

## GameBanana integration

- **Built-in browser**: browse and search GameBanana directly; navigation is restricted to GameBanana and its sign-in/Cloudflare frames
- **Author search**: find mods by creator using `user:exampleuser` syntax
- **Cloudflare support**: automatic handling of protection; the GameBanana session stays in WebView2's encrypted profile, with no plaintext cookie file in the portable folder
- **Sign-in**: log in to GameBanana inside an acrylic browser panel — required only for comments on age-restricted or private mods. Your avatar and name then appear in the browser header; the same menu opens all mods by that author or signs you out. The session is reused by comments and author profiles and restored on the next launch.
- **Comments**: public comments load without signing in. An empty list explains that the mod may be NSFW or may simply have no comments, and offers a Login button; after signing in it only reports that there are no comments. **Load More** appears after the first batch and is translated.
- **Author profiles**: on a mod page, the avatar, author name and **View Profile** open the creator's GameBanana profile in the same sliding browser, instead of the system browser.
- **Smart mod cards**: preview images, author info, dates and statistics
- **Installation status**: visual indicators for downloaded mods
- **Download previews**: fetch preview images for mods in browser or library
- **NSFW control**: filtering with blur options
- **Auto-update**: when enabled, fetch versions, dates and authors on startup (configurable interval: 1–365 days)

**Download system:**

- **Flexible options**: full install or previews-only
- **Preview management**: keep, combine or replace images
- **Clean install**: remove existing files before updates
- **Optional backups**: create a backup before updates
- **Progress tracking**: real-time download and extraction progress
- **Incremental refresh**: after an install or quick update, only the affected
  mod is refreshed and added to the collection

**Batch operations:**

- **Fetch all data**: update authors, versions and dates in one operation
- **Fetch previews**: download all or missing preview images
- **Smart update**: skip mods with valid data
- **Skip invalid URLs**: ignore mods without GameBanana links

## Image system

- **Screenshot capture**: built-in capture with cropping
- **Smart cropping**: Center, Smart, Entropy and Attention strategies, with
  optional manual crop inspection
- **Batch processing**: optimize a whole library at once; complete mods are
  skipped unless **Reoptimize** is enabled
- **No repeated prompts**: once a mod has a complete thumbnail set, manual
  optimization does not ask for its minitile source again
- **Automatic thumbnails**: generate minitile, minitile-wide, catprev and catmini
- **Drag & drop**: add images with automatic optimization
- **Format support**: JPEG or WebP output
- **Quality control**: adjustable JPEG/WebP quality (1–100%)
- **Optional backup safety**: create ZIP archives before optimization

## Game overlay

- **Always-on-top**: quick mod toggle during gameplay
- **Category navigation**: browse mods by category
- **Active-only filter**: show only active mods
- **Customizable theme**: Auto/Light/Dark with backdrop effects

**Controller support (native XInput):**

- **Navigation**: D-Pad or Left Stick with 2D grid navigation
- **Haptic feedback**: configurable vibration on actions
- **Button mapping**: A (select), B (back), LB/RB (categories), Back+Start (toggle), Back+A (filter)

## Keyboard shortcuts

| Key | Action |
|---|---|
| `Ctrl+R` | Reload mod library |
| `Ctrl+S` | Shuffle active mods |
| `Ctrl+D` | Deactivate all mods |
| `Alt+W` | Toggle game overlay |
| `Alt+A` | Filter active mods |
| `Esc` | Close all sliding panels |

Most hotkeys are customizable in Settings; the developer-tools shortcut is fixed.

## Multi-language support

FlairX supports **29 languages** with automatic detection:

- English, Spanish, French, German, Italian, Dutch, Swedish, Danish, Norwegian, Finnish
- Japanese, Korean, Chinese (Simplified/Traditional)
- Russian, Polish, Portuguese (BR/PT), Czech, Romanian, Ukrainian
- Hindi, Thai, Filipino, Turkish, Vietnamese, Indonesian, Hungarian, Greek

- Automatic language detection based on system locale
- Specialized fonts for Asian and RTL languages
- Complete UI localization including runtime check dialogs

## Settings

**Appearance**

- Theme: Auto, Light, Dark
- Backdrop effect: Mica, Mica Alt, Acrylic, Acrylic Thin, None
- Preview effect: Default, Border, Accent, Parallax, Glassmorphism
- Language: 29 languages with automatic detection

**Behavior**

- Skip XXMI Launcher startup
- Move active mods to top
- Auto-deactivate conflicting mods (can be disabled; re-enable to reset the "don't ask again" preference)
- Dynamic filtering
- Minimize to tray
- Hide NSFW content

**GameBanana Update** (Settings → GameBanana Update)

- Enable/disable automatic updates
- Configurable interval (1–365 days)
- Fetches versions, dates and authors on startup
- Skip mods with invalid URLs

**Hotkeys**

- Enable/disable global hotkeys
- Customize all shortcuts with edit and reset options

**Updates**

- Automatic update check on startup
- Updates are delivered through GitLab
- Every update ZIP is verified with SHA-256 before installation
- Self-contained package; no separate .NET runtime is required
- Requires Windows App SDK 2.7.2 or newer

## Folder structure

```
FlairX Mod Manager/
└── XXMI/
    ├── EFMI/
    │   └── Mods/
    │       ├── Ayaka/                # Category folder
    │       │   ├── Outfit_Red/       # Mod folder
    │       │   ├── Dress_Blue/       # Mod folder
    │       │   └── Recolor_Gold/     # Mod folder
    │       ├── Ganyu/                # Category folder
    │       │   ├── Outfit_Winter/    # Mod folder
    │       │   └── Dress_Summer/     # Mod folder
    │       └── UI/                   # Category folder
    │           └── Menu_Redesign/    # Mod folder
    ├── GIMI/
    │   └── Mods/
    │       ├── Raiden/
    │       │   ├── Outfit_Casual/
    │       │   └── Recolor_Purple/
    │       └── Nahida/
    ├── HIMI/
    │   └── Mods/
    ├── SRMI/
    │   └── Mods/
    ├── WWMI/
    │   └── Mods/
    └── ZZMI/
        └── Mods/
```

- Path format: `XXMI/[GameTag]/Mods/[Category]/[ModName]/`
- **Two-level organization**: category → mod
- Categories are created manually or during a GameBanana install

Correct: `XXMI/GIMI/Mods/Raiden/Outfit_Casual/` — wrong: `XXMI/GIMI/Mods/Characters/Raiden/Outfit_Casual/`.

| Tag | Game |
|---|---|
| EFMI | Arknights: Endfield |
| GIMI | Genshin Impact |
| HIMI | Honkai Impact 3rd |
| SRMI | Honkai: Star Rail |
| WWMI | Wuthering Waves |
| ZZMI | Zenless Zone Zero |

## Building from source

**Prerequisites**

- **[.NET 11 SDK](https://dotnet.microsoft.com/download/dotnet/11.0)** (11.0.100 or newer)
  — Visual Studio 2026 or a command-line build
- **[Windows App SDK 2.7.2](https://learn.microsoft.com/windows/apps/windows-app-sdk/downloads)** (stable release with SemVer)

> **Important:** .NET 11 is officially supported in Visual Studio 2026. Older
> Visual Studio versions may require preview SDK support and are not recommended.

**Build steps**

```bash
git clone https://gitlab.com/Jank8/flairx-mod-manager.git
cd "flairx-mod-manager"
dotnet restore "FlairX-Mod-Manager/FlairX-Mod-Manager.csproj"
dotnet build "FlairX-Mod-Manager/FlairX-Mod-Manager.csproj" -c Release -p:Platform=x64
```

The x64 flag matters: without it the Release output goes to `bin\Release` instead of
`bin\x64\Release\...\win-x64`.

The repository includes `global.json` to pin the .NET 11 SDK. On a machine with
multiple SDKs installed, this keeps builds reproducible.

**Build the launcher**

```bash
dotnet publish "FlairX-Mod-Manager Launcher/FlairX Mod Manager Launcher.csproj" -c Release -p:PublishSingleFile=true -r win-x64 --self-contained true
```

**Build a release ZIP**

From the repository root:

```bat
make-release.cmd
```

This builds the app and launcher, then creates `FlairX Mod Manager.zip` and
`FlairX Mod Manager.zip.sha256` in the repository root. The ZIP uses the same
layout as the published release (`app\` plus the launcher at the root) and is
compressed with NanaZip at the ultra level. Paths and the NanaZip location are
configured at the top of `make-release.cmd`.

**Key technologies**

- **.NET 11** — application and launcher runtime
- **Microsoft.WindowsAppSDK (2.7.2)** — modern Windows UI
- **CommunityToolkit.WinUI (7.1.2) + controls (8.3.261208)** — UI components
- **Microsoft.Web.WebView2 (1.0.4370.26)** — GameBanana browser
- **SharpSevenZip (2.0.130)** — archive extraction
- **SixLabors.ImageSharp (4.1.4)** — image processing
- **System.Drawing.Common (11.0.1)** — Windows imaging support
- **NLua (1.7.9)** — Lua scripting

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
