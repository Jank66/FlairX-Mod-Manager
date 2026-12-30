<div align="center">

<img width="180" alt="FlairX" src="https://i.imgur.com/rFbHc8Y.png" />

# FlairX Mod Manager

**Every XXMI game, every mod, one window of glass.**

![Windows](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4)
![Linux](https://img.shields.io/badge/Linux-x86__64-FCC624?logo=linux&logoColor=black)
![Rust](https://img.shields.io/badge/built%20with-Rust-B7410E?logo=rust&logoColor=white)
[![License](https://img.shields.io/badge/license-GPL--3.0-3DA639)](LICENSE)

[**Download**](https://gitlab.com/Jank8/flairx-mod-manager/-/releases) ·
[Screenshots](#screenshots) ·
[Features](#features) ·
[Shortcuts](#shortcuts) ·
[Coming from 4.x](#coming-from-4x) ·
[Linux](#linux) ·
[Build](#build)

![All categories of a library in FlairX](docs/screenshots/library.png)

</div>

Version 5 is a full rewrite in Rust. One program, no .NET, no installer, no launcher.

## Screenshots

| | |
|---|---|
| ![The mods of one character](docs/screenshots/category.webp) | ![The GameBanana browser](docs/screenshots/gamebanana.webp) |
| The mods of a character | GameBanana in the window |
| ![Followed authors](docs/screenshots/authors.webp) | ![Broken mods](docs/screenshots/broken.webp) |
| Authors you follow | What needs a look |
| ![Settings](docs/screenshots/settings.webp) | ![About FlairX](docs/screenshots/about.webp) |
| Settings | Thank you! |

## Games

| | | |
|---|---|---|
| Genshin Impact `GIMI` | Honkai: Star Rail `SRMI` | Zenless Zone Zero `ZZMI` |
| Wuthering Waves `WWMI` | Honkai Impact 3rd `HIMI` | Arknights: Endfield `EFMI` |

## Start

1. [Download](https://gitlab.com/Jank8/flairx-mod-manager/-/releases) the package for your system
   and unpack it to a folder of its own, not in `Program Files`.
2. Run `FlairX-Mod-Manager` and choose your game.
3. Find a mod under **GameBanana**, or drop an archive on the window.
4. Click the name on a tile to switch the mod on.

It is portable. Settings and mods lie beside the program, so you can move the folder, or carry it
on a drive that gets another letter on every computer.

```
FlairX-Mod-Manager.exe
Assets/      fonts, icon, 7-Zip
Language/    41 languages
Settings/    settings, presets, log
XXMI/        XXMI/ZZMI/Mods/<Category>/<Mod>
```

Already have an XXMI folder? Choose it in **Settings → Library**.

## Features

**Library.** Tiles, wide tiles or a table, with search, tags, notes and favorites. Select many mods
at once to switch, move, tag or update them. Finds duplicates, outdated and broken mods, and those
that are gone from GameBanana, and switches
off the other mods of a character when you switch one on.

**GameBanana.** Search, authors, comments and installs without leaving the window. Follow authors,
hide what you do not want to see, and update everything in one go. A queue does the work and goes on
after a restart.

**Presets.** Save which mods are on and change the whole set with a click. Export one as a file, and
whoever opens it gets the mods that are missing.

**Overlay.** Switch mods and whole presets over the game, with the mouse, the keyboard or an Xbox controller.

**Phone.** Open the panel in a browser on your phone to switch mods, press their hotkeys and install
new ones. Only in your local network, always encrypted, off until you want it.

**Pictures.** Drop them in, download them or capture them from the game, and cut every tile the way
you like it. JPEG or WebP.

**StatusKeeper.** Writes what you set in the game into the mods, so it is still there next time.

**Mod packs.** Select mods, right-click, **Export as a pack…**, and you get one 7z. FlairX puts the mods of
such a pack into their categories, and into the right game.

**Archives.** ZIP, 7z, RAR and all else that 7-Zip opens, in parts and with passwords too.

## Shortcuts

| | |
|---|---|
| `Ctrl+1` … `Ctrl+4` | Library, GameBanana, presets, settings |
| `Ctrl+F` | Search. `#winter` finds a tag |
| `Ctrl+A`, `Ctrl+click`, `Shift+click` | Select mods |
| `Ctrl+wheel` | Size of the tiles |
| `Page Up`, `Page Down` | Previous and next mod |
| `Ctrl+R` | Read the mods again |
| `Ctrl+Shift+M` | One random mod for every character |
| `Ctrl+Shift+D` | Switch all mods off |
| `Alt+W` | Overlay |

<details>
<summary><b>Controller in the overlay</b></summary>

| | |
|---|---|
| Back + Start | Open and close |
| D-pad, left stick | Choose a mod |
| Right stick | Scroll its hotkeys |
| A | Switch it |
| B | Back, close |
| LB, RB | Previous and next category |
| LT, RT | All, active, favorites, presets |
| X, Y | Favorite category, favorite mod |

Turn the controller on in **Settings → Overlay**.

</details>

Hotkeys and buttons can be changed in the settings.

## Coming from 4.x

Close the game and the XXMI Launcher, then update as always. You get 5.0.0 first, and that one offers
the newest version. By hand, unpack the new version over the old folder and start `FlairX-Mod-Manager.exe`.

The first start moves `Settings` and `XXMI` out of `app`, removes everything of version 4 and at last
the old launcher. From then on you start `FlairX-Mod-Manager.exe`.

## Linux

FlairX is a native program there, too. XXMI runs in the Wine prefix of the game, which FlairX looks for
in Steam, Heroic, Lutris, Bottles, umu, Twintail and the launchers of An Anime Team.

- **To start it:** run `FlairX.sh` once, in GNOME with a right-click and *Run as a Program*. It also puts
  FlairX into the menu of applications; `./FlairX.sh --remove` takes it out again.
- **Outside of Steam:** the XXMI button starts it with umu or Wine.
- **From Steam:** paste the line that FlairX gives you into the launch options of the game.
- **Overlay:** give `FlairX-Mod-Manager --toggle-overlay` a key in the settings of your desktop.

The desktop shines blurred through the window on KDE Plasma with Wayland. Elsewhere the glass is denser.
Mods need DirectX 11, and the anti-cheat of some games does not let XXMI run on Linux.

## Build

```
build.cmd        packages for Windows and Linux, on Windows
./build.sh       the package for Linux, on Linux
```

`build.cmd` offers to install what is missing. Everything else, from the layout of the code to
publishing a release, is in [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## Something is wrong?

**Settings → Logs** has a button that puts all that helps into `FlairX-report.txt`. Attach it to an
[issue](https://gitlab.com/Jank8/flairx-mod-manager/-/issues).

## Thanks

To everyone who uses FlairX, reports bugs and makes mods, to
[Dyendless](https://github.com/Dyendless) and [XLXZ](https://github.com/XiaoLinXiaoZhu), and to the
projects it stands on: XXMI, GameBanana, [7-Zip](https://www.7-zip.org/),
[Rust](https://www.rust-lang.org/), [wgpu](https://wgpu.rs/),
[rust-glass](https://github.com/MasterKPG/rust-glass),
[gilrs](https://gitlab.com/gilrs-project/gilrs), [Noto Fonts](https://notofonts.github.io/) and
[Input Prompts](https://kenney.nl/assets/input-prompts) by Kenney (CC0).

Names and logos of Discord, GameBanana, GitHub, GitLab and others belong to their owners. They only
mark links to these services, are not covered by the license of FlairX, and do not mean that their
owners support it.

---

<div align="center">

Made by [Jank8](https://gitlab.com/Jank8) · [GPL-3.0](LICENSE) · Not affiliated with the makers of the games

</div>
