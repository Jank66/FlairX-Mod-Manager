# FlairX for developers

How it is built, where things are and why. For what it does, see the [README](../README.md).

## Layout

The tab bar at the bottom switches between the library, GameBanana, presets and settings
(Ctrl+1 to 4). The column on the left lists what that part has to choose from: views (those to
clean up fold under Problems) and categories, GameBanana characters, presets, or the groups of settings. The bar at the top has
the title, the search (Ctrl+F) and what can be done with what is shown. In the library, the +
at the left of the tab bar adds mods and categories and imports a folder of mods, and the wheel with Ctrl changes the size of the
tiles. The gap beside the column makes it wider or narrower; a double click puts it back. Page Up and Page Down go
from one open mod to the next. The tab bar goes down while a page scrolls down, all but its edge, and
comes back when the page goes up or the pointer comes near. The bubble at its right starts XXMI
(`bubble.rs` and `sparks.rs` in `crates/app/src`).

A click with Ctrl or Shift selects several mods, Ctrl+A all of them; the bar and the menu then
work on all that are selected, and dragging one takes the others along. Under GameBanana the same
selects mods to install: first their files are chosen, then the pictures are cut one mod after
the other, and the rest goes by itself. A search for `#winter`
finds mods with that tag, `#winter coat` those that have the word as well.

A preset can be exported as a `.flairx` file: a list of its mods with their pages on GameBanana.
Who drops it on the window gets the mods that are missing, and the preset.

A mod pack is a 7z with the mods themselves as `<category>/DISABLED_<mod>`, and `flairx-pack.json`, which
names the game. "Add mods from archives" and a drop on the window know it by that file. The mods
go into the library of their game, switched off; if another game is selected, there is a question
first. For mods that are there already it asks whether to skip or
overwrite them; overwritten ones go to the recycle bin and stay on or off. See `crates/core/src/pack.rs`.

`Settings/Application.log` is the one log of the program, its overlay and StatusKeeper. The
button in Settings > Logs puts it, and what else helps with a bug, into `FlairX-report.txt`.

## Coming from 4.x

Version 4.3 updates itself to 5.0.0, which then offers the newest version. By hand, unpack
version 5 over the old folder. The first start moves `Settings` and `XXMI`
from `app` up beside the program, corrects the paths in the settings, and removes the rest of
version 4 with its launcher, also what only that one used in `Settings`. Files in `app` that
version 4 did not bring stay there. Everything is renamed and not copied. While the game or the
XXMI Launcher uses the mods, nothing is changed.

`mod.json`, `hotkeys.json` and all other files keep their format. How it works is in
`crates/core/src/update/from_v4.rs`.

## Build

On Windows start `build.cmd`: it makes the packages for Windows and Linux, puts them into
`dist/VERSION` and opens that folder. `build.cmd windows` and `build.cmd linux` make one of them,
`build.cmd test` runs the tests first. On Linux `./build.sh` makes the one for Linux. With
`cargo-zigbuild` and Zig, which `build.cmd` always uses, that one runs from glibc 2.28 on.

By hand it takes Rust 1.97 or newer, on Windows with the C++ build tools of Visual Studio, on
Linux with a C compiler and the headers of libudev.

```
cargo run                       # uses Settings and XXMI in this folder
cargo run -- --demo pl          # made-up library in a temporary folder
cargo run -- --shot library library.png pl
cargo test
cargo xtask package             # the archives of a release, in dist/VERSION
```

`--shot` renders a page without a window: `library`, `wide`, `table`, `categories`,
`light`, `detail`, `confirm`, `browse`, `browse-detail`, `install`, `install-update`, `crop`, `overlay`, `welcome`,
`selected`, `start`, `down`, `import`, `overlay-presets`, `tags`, `settings-0` to `settings-10`. With `-light` at the end the page is light. `--bench` prints frame
times. The log of every start says where the time until the first frame went.

## Where things are

| | |
|---|---|
| `crates/core` | The engine. Knows nothing of the interface. `engine/` is its front door. |
| `crates/web` | The panel in the browser: a small HTTPS server and, in `www`, its page. `examples/panel.rs` runs it without the window. |
| `crates/app` | The interface. Only calls `Engine`, never touches mod files itself. |
| `crates/app/src/design.rs` | Every color, glass material and corner, and the pane the window is made of. Start here to change the look. |
| `crates/app/src/window.rs` | What Windows does for the window: the blur of the desktop, shadow, tray and focus. |
| `crates/app/src/stage.rs` | The page of one mod and its picture viewer, for the library and GameBanana. |
| `crates/app/src/components.rs` | Tiles, rows, panels, setting lines. |
| `linux/FlairX.sh` | Starts the program from a file manager on Linux and puts it into the menu of applications. Only in that package. |
| `xtask` | Builds and publishes releases. |
| `vendor/rust-glass` | rust-glass 0.5.1 with small additions, listed in `CHANGES-FLAIRX.md`. |
| `vendor/wgpu-hal` | wgpu-hal 30.0.2 that keeps compiled DirectX shaders, for a fast start. |
| `Language/<code>.json` | All texts of one language in groups. What several places say, such as Cancel, is once in `common`; the code asks for `common.cancel`. A new text has to be in every file: a test says which one lacks it. |

## The glass

The window has no background. It is a pane of glass over the live desktop, which Windows
blurs (Windows 10 1803 or newer; DirectX 12). `Settings > General > Glass` sets how clear it
is and what is behind it. Without DirectX 12 the window is opaque and everything else stays
the same.

On Linux only KDE Plasma on Wayland blurs behind windows. Elsewhere the glass is denser, so
text stays readable.

## Windows and Linux

The overlay hotkeys, the tray and controller shortcuts outside the window are for Windows. On Linux, bind `FlairX-Mod-Manager --toggle-overlay`
to a key in the desktop settings.

The controller is read through XInput on Windows, and on Linux through evdev with the same
buttons. `Settings > Overlay` says what each of them does; only choosing a mod stays with the cross and
the left stick.

After a mod is switched, F10 makes the game read the mods again. On Linux a tiny program of
Windows presses it (`crates/core/src/platform/f10`, also for the shortcuts of mods), in the Wine the game already runs in. That
Wine has to be reachable: a Steam or launcher from Flatpak hides it.

### XXMI on Linux

XXMI has to run in the Wine prefix of the game. FlairX looks for the prefix and for Proton in the
folders of Steam, Heroic, Lutris, Bottles, umu, Twintail and the launchers of An Anime Team;
`Settings > Library > Linux` sets others.

- A game outside of Steam: the XXMI key starts XXMI with [umu](https://github.com/Open-Wine-Components/umu-launcher),
  which FlairX can download (it needs Python 3), or with plain Wine 9.22 or newer. Set the game folder in
  XXMI once.
- A game from Steam is started by Steam. Its launch options get the line that FlairX puts in the clipboard:
  `"/path/FlairX-Mod-Manager" --xxmi ZZMI -- %command%`. The same works as a wrapper in other launchers.

If XXMI does not open, install the Visual C++ libraries there, and see `Settings/XXMI.log`. Mods need
DirectX 11. FlairX does nothing about the anti-cheat of a game; some of them do not let XXMI run on Linux.

Archives of every kind are read and written by 7-Zip, in `Assets/7zip`, also in parts and with a
password, which the program asks for. The two programs there are 7-Zip 26.06 (LGPL, with the unRAR
license for RAR), built from github.com/ip7z/7zip at d3296e3.

Not written in Rust: the encryption of the panel (aws-lc, on Linux also for HTTPS), and on Linux a
piece of the zstd decoder in assembler. The panel agrees on its keys with X25519MLKEM768, which a
quantum computer cannot break either; browsers that do not know it get X25519.

## The panel in the browser

`Settings > Panel in the browser`, off by default. It is for the local network only, whatever the
firewall and the router do:

- it listens on one private IPv4 address of the computer, never on all of them (`lan.rs`);
- it drops every connection from outside of that subnet before it reads a byte;
- it answers only to its own names, so no page elsewhere can point a name of its own at it.

TLS 1.3 only. FlairX makes an authority of its own once (`Settings/Web/FlairX-CA.crt`) and a new
certificate whenever the address changes. The authority has name constraints: it is good for private
addresses and `.local` alone, so its key, in `Settings/Web/private`, is worth nothing on the internet.
`own.crt` and `own.key` (PEM) in `Settings/Web` take the place of all that.

A device is paired with a code that works once, and only while the settings show it. The QR code has it
in the address, and so has the page that FlairX opens on the same computer. It gets a
secret in a cookie; FlairX keeps only the hash. The panel cannot delete mods or read other files.

It changes the settings listed in `options.rs` and no others: folders, rights and the panel itself
stay with the computer. It answers the question what the tiles show, edits name, category, tags and note of a mod, saves presets
and tidies the queue (`change.rs`, `www/edit.js`). The browser names a picture by its number in the question
and gets only parts that lie inside it; a category has to be there already.

It also has GameBanana: lists, search, authors, the page of a mod with its comments, installs and updates
(`gb.rs`). The browser names a mod and its files by their numbers, and FlairX asks the service itself
where they are, so nobody can have it download something else. Pictures pass through FlairX, from the
picture server of GameBanana alone. The browser itself talks to nobody but FlairX.

It presses the shortcuts of mods that are on, for the game alone. The browser never says which keys:
it names a shortcut of a mod, and FlairX reads the keys from the ini file of that mod at that moment
(`crates/core/src/chord.rs`). So whoever gets into the page or its requests can do no more than the
buttons do. The Windows key, Alt+F4, Alt+Tab and the like are never pressed, not even if a mod has
them. The games run as administrator, and Windows lets no other program press
keys while they are in front. So with the panel on, FlairX asks for these rights at every start
(`Settings > General > Run as administrator`); what it opens for the user, such as the browser,
runs without them. On Windows the game or FlairX has to be in front, or another program would get the keys; on Linux they
go into the Wine of the game and cannot reach anything else.

## Logos

Links to Discord, GameBanana, GitHub and GitLab have plain icons. A file in `Assets/Logos` takes the
place of one: `discord.svg`, `gamebanana.svg`, `github.svg`, `gitlab.svg`, as their owners offer them.
For dark places there can be another one with `-dark` in its name, such as `github-dark.svg`. Each is
fitted into a square canvas without the empty room around it, and neither recolored nor stretched. To
change one, replace the file. Text in an SVG has to be paths.

## Updates

`crates/core/src/update`. The program reads the newest release on GitHub, or on GitLab if the
first has nothing new or does not answer; the settings turn that round. Before that it asks the page
of FlairX on GameBanana, whose description has two lines, `Update-GitHub:` and `Update-GitLab:`, each
with the address of the project. Change them there when it moves, and every program follows at its
next start. An address the user puts in stays until the page has a new one.

It downloads the archive for its system and checks it against `SHA256SUMS.txt`. It unpacks the new version to `.fxmm-update`
beside `Settings`, starts it once to see that it runs, and then lets it take the place of the old
one: every file is replaced in one step, the program last. Killed at any moment, the program
still starts, and goes on with the update. Files that a version no longer has are removed if
`Assets/files.txt` of the old one lists them; everything else in the folder belongs to the user.

`Settings > General` shows whether the page, GitHub and GitLab answer (`settings_page/alive.rs`).
`Force update` does the same with the version that runs already, for broken files.

## Releases

```
cargo xtask package                       # on Windows and on Linux, or with --target
cargo xtask publish --notes notes.md --dry-run
cargo xtask publish --notes notes.md      # needs the environment variable GITLAB_TOKEN
```

The maintainer has a `publish-release.cmd` for Windows, which is not in the repository. It does all of it: it builds what is missing, commits and pushes the
code to the default branch, then publishes with the notes from `CHANGELOG-VERSION.md`. The first time
it connects the folder to the repository; the code becomes the next commit there, so the history
stays. `-CodeOnly` only pushes, `-DryRun` only shows what would be published. The token (scope `api`)
can be kept, encrypted for the Windows account, outside this folder.

`publish` knows GitLab only. For GitHub `publish-release.cmd` pushes the same commit and makes the same
release, without the package for 4.x. `-GitHubOnly` does that alone, `-GitLabOnly` leaves it out.

The version comes from `Cargo.toml` and is the tag. A release has four files:

| | |
|---|---|
| `FlairX-Mod-Manager-windows.zip` | for new users and 5.x |
| `FlairX-Mod-Manager-linux.tar.gz` | the same for Linux |
| `FlairX Mod Manager.zip` | for the updater of 4.x: always the one of 5.0.0. `publish` links to that upload and copies its checksum |
| `SHA256SUMS.txt` | without it no version updates |

Version 4 takes the first `.zip` that GitLab lists, which is the one added last. `publish` adds
them in the right order and checks the result. Do not delete the release 5.0.0. Tags such as `5.4.0-beta1` are not offered to 5.x.
