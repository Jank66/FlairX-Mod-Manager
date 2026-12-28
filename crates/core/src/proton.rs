//! Starts XXMI on Linux where the game lives: in its Wine prefix and with the
//! Proton it is used to. A game of Steam has to be started by Steam, or it
//! does not reach its servers; Steam then calls FlairX to put XXMI in the
//! place of the game, see [`wrap`].

use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use regex::Regex;
use walkdir::WalkDir;

use crate::error::{Error, IoContext, Result};
use crate::game::Game;
use crate::queue::JobCtx;
use crate::settings::{Paths, Settings, load};
use crate::{fsx, install};

/// The option of the program that [`wrap`] stands behind.
pub const WRAP: &str = "--xxmi";
/// Chosen instead of a Proton.
pub const WINE: &str = "wine";
/// umu downloads the newest one.
const NEWEST: &str = "GE-Proton";

/// The number of a game on Steam, if it is there.
fn steam_id(game: Game) -> Option<&'static str> {
    match game {
        Game::Honkai3 => Some("1671200"),
        Game::Wuthering => Some("3513350"),
        Game::Zzz => Some("4162040"),
        Game::Endfield => Some("4732690"),
        Game::Genshin | Game::StarRail => None,
    }
}

/// Words that name the prefix of a game.
fn words(game: Game) -> &'static [&'static str] {
    match game {
        Game::Genshin => &["genshin", "anime-game-launcher"],
        Game::Honkai3 => &["honkai-impact", "honkai impact", "honkers-launcher"],
        Game::StarRail => &["star-rail", "star rail", "starrail", "honkers-railway"],
        Game::Wuthering => &["wuthering", "wavey-launcher"],
        Game::Zzz => &["zenless", "sleepy-launcher"],
        Game::Endfield => &["endfield"],
    }
}

/// What there is to start a game with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// Those with the game come first.
    pub prefixes: Vec<PathBuf>,
    /// How many of them have the game.
    pub fit: usize,
    pub protons: Vec<PathBuf>,
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

fn dirs(path: impl AsRef<Path>) -> Vec<PathBuf> {
    let list = std::fs::read_dir(path).into_iter().flatten().flatten();
    let mut list: Vec<_> = list.map(|e| e.path()).filter(|p| p.is_dir()).collect();
    list.sort();
    list
}

/// Proton keeps a prefix in `pfx` of the folder it is given; for umu the
/// folder is the prefix itself. Both go by the folder that is given.
fn folder(prefix: &Path) -> PathBuf {
    let inner = prefix.file_name().is_some_and(|n| n == "pfx" || n == "drive_c");
    prefix.parent().filter(|_| inner).map_or_else(|| prefix.to_owned(), folder)
}

/// `drive_c` of a prefix.
fn drive(folder: &Path) -> Option<PathBuf> {
    [folder.join("pfx/drive_c"), folder.join("drive_c")].into_iter().find(|p| p.is_dir())
}

/// The folders of Steam itself, and of its libraries on other drives.
fn steam(home: &Path) -> Vec<PathBuf> {
    const ROOTS: [&str; 5] = [
        ".local/share/Steam",
        ".steam/steam",
        ".steam/root",
        ".var/app/com.valvesoftware.Steam/.local/share/Steam",
        "snap/steam/common/.local/share/Steam",
    ];
    let path = Regex::new(r#""path"\s+"([^"]+)""#).expect("valid");
    let mut list = Vec::new();
    for root in ROOTS.map(|r| home.join(r)) {
        let file = fsx::read_text(&root.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
        list.push(root);
        list.extend(path.captures_iter(&file).map(|c| PathBuf::from(c[1].replace(r"\\", r"\"))));
    }
    // The first three are often the same.
    let mut seen = HashSet::new();
    list.retain(|p| p.canonicalize().is_ok_and(|p| seen.insert(p)));
    list
}

fn protons(home: &Path) -> Vec<PathBuf> {
    let mut list = Vec::new();
    for s in steam(home) {
        list.extend(dirs(s.join("compatibilitytools.d")));
        list.extend(dirs(s.join("steamapps/common")));
    }
    for d in [
        ".config/heroic/tools/proton",
        ".var/app/com.heroicgameslauncher.hgl/config/heroic/tools/proton",
        ".local/share/lutris/runners/proton",
        ".var/app/net.lutris.Lutris/data/lutris/runners/proton",
        ".local/share/bottles/runners",
        ".var/app/com.usebottles.bottles/data/bottles/runners",
    ] {
        list.extend(dirs(home.join(d)));
    }
    list.extend(dirs("/usr/share/steam/compatibilitytools.d"));
    for d in [".local/share/twintaillauncher", ".var/app/app.twintaillauncher.ttl/data/twintaillauncher"] {
        let inside = WalkDir::new(home.join(d)).max_depth(4).into_iter().flatten();
        list.extend(inside.filter(|e| e.file_name() == "proton").filter_map(|e| Some(e.path().parent()?.to_owned())));
    }
    let mut seen = HashSet::new();
    list.retain(|p| p.join("proton").is_file() && p.canonicalize().is_ok_and(|p| seen.insert(p)));
    list
}

/// Every prefix in the places where the known launchers have them.
fn prefixes(home: &Path) -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = steam(home).iter().flat_map(|s| dirs(s.join("steamapps/compatdata"))).collect();
    // Heroic knows where it has put them.
    for h in [".config/heroic", ".var/app/com.heroicgameslauncher.hgl/config/heroic"] {
        for f in std::fs::read_dir(home.join(h).join("GamesConfig")).into_iter().flatten().flatten() {
            let text = fsx::read_text(&f.path()).unwrap_or_default();
            let games = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&text).unwrap_or_default();
            list.extend(games.values().filter_map(|g| g["winePrefix"].as_str()).map(PathBuf::from));
        }
    }
    for d in [
        "Games",
        "Games/umu",
        "Games/Heroic/Prefixes",
        "Games/Heroic/Prefixes/default",
        "Faugus",
        ".local/share/wineprefixes",
        ".local/share/bottles/bottles",
        ".var/app/com.usebottles.bottles/data/bottles/bottles",
    ] {
        list.extend(dirs(home.join(d)));
    }
    // One folder each, some levels down.
    for d in [
        ".local/share/twintaillauncher",
        ".var/app/app.twintaillauncher.ttl/data/twintaillauncher",
        ".local/share/anime-game-launcher",
        ".local/share/honkers-railway-launcher",
        ".local/share/honkers-launcher",
        ".local/share/sleepy-launcher",
        ".local/share/wavey-launcher",
        ".var/app/moe.launcher.an-anime-game-launcher/data/anime-game-launcher",
        ".var/app/moe.launcher.the-honkers-railway-launcher/data/honkers-railway-launcher",
        ".var/app/moe.launcher.honkers-launcher/data/honkers-launcher",
        ".var/app/moe.launcher.sleepy-launcher/data/sleepy-launcher",
    ] {
        let mut walk = WalkDir::new(home.join(d)).max_depth(5).into_iter();
        while let Some(e) = walk.next() {
            if let Ok(e) = e
                && e.file_name() == "drive_c"
            {
                list.push(e.into_path());
                walk.skip_current_dir();
            }
        }
    }
    list.push(home.join(".wine"));
    let mut seen = HashSet::new();
    let list = list.iter().map(|p| folder(p)).filter(|p| drive(p).is_some());
    list.filter(|p| p.canonicalize().is_ok_and(|p| seen.insert(p))).collect()
}

fn has_game(prefix: &Path, game: Game) -> bool {
    let (programs, words) = (game.programs(), words(game));
    let path = prefix.to_string_lossy().to_lowercase();
    if steam_id(game).is_some_and(|id| app_of(prefix) == Some(id)) || words.iter().any(|w| path.contains(w)) {
        return true;
    }
    let Some(drive) = drive(prefix) else { return false };
    let walk = WalkDir::new(drive).max_depth(8).into_iter();
    let known = |n: &str| programs.iter().any(|p| p.eq_ignore_ascii_case(n));
    // The files of Windows are most of a prefix. A game is large, but its
    // program is not deep.
    let skip = |n: &str| ["windows", "StreamingAssets", "Persistent"].contains(&n);
    let mut files = walk.filter_entry(|e| !skip(&e.file_name().to_string_lossy())).flatten().take(30_000);
    files.any(|e| known(&e.file_name().to_string_lossy()))
}

/// The number Steam has given to a prefix. `None`: it is not one of Steam.
fn app_of(prefix: &Path) -> Option<&str> {
    let ours = prefix.parent()?.ends_with("steamapps/compatdata");
    prefix.file_name()?.to_str().filter(|_| ours)
}

/// Looks for prefixes and Protons. Reads many folders.
pub fn find(game: Game) -> Found {
    find_in(&home(), game)
}

fn find_in(home: &Path, game: Game) -> Found {
    let (mut fit, rest): (Vec<_>, Vec<_>) = prefixes(home).into_iter().partition(|p| has_game(p, game));
    let count = fit.len();
    fit.extend(rest);
    Found { prefixes: fit, fit: count, protons: protons(home) }
}

/// Numbers in a name count as numbers: 10-9 comes before 10-21.
fn version(p: &Path) -> Vec<u32> {
    fsx::name_of(p).split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect()
}

/// The Proton that made a prefix, which notes where its fonts are.
fn proton_of(prefix: &Path) -> Option<PathBuf> {
    let text = fsx::read_text(&prefix.join("config_info")).ok()?;
    let inside = |l: &str| ["/files/", "/dist/"].iter().find_map(|d| Some(PathBuf::from(&l[..l.find(d)?])));
    text.lines().find_map(inside).filter(|p| p.join("proton").is_file())
}

/// What suits a game best. The check of Genshin wants an unchanged Proton of
/// Steam, those of the others run best in the ones the community maintains.
fn best_proton(game: Game, list: &[PathBuf]) -> Option<PathBuf> {
    let rank = |p: &Path| {
        let name = fsx::name_of(p).to_lowercase();
        let kind = if name.starts_with("proton ") && !name.contains("experimental") {
            0
        } else if name.contains("dw") {
            1
        } else if name.contains("ge-") || name.contains("-ge") {
            2
        } else {
            3
        };
        let order = if game == Game::Genshin { [0, 2, 1, 3] } else { [1, 2, 0, 3] };
        order.iter().position(|k| *k == kind)
    };
    list.iter().min_by_key(|p| (rank(p), std::cmp::Reverse(version(p)))).cloned()
}

fn in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
}

/// umu runs Proton outside of Steam, in the container Proton is made for.
fn umu(paths: &Paths) -> Option<PathBuf> {
    let own = [paths.settings("umu/umu-run"), home().join(".local/bin/umu-run")];
    let lutris = home().join(".local/share/lutris/runtime/umu/umu-run");
    in_path("umu-run").or_else(|| own.into_iter().chain([lutris]).find(|p| p.is_file()))
}

/// Where a game runs, as chosen in the settings or found.
pub struct Place {
    game: Game,
    prefix: PathBuf,
    /// A folder, [`WINE`] or [`NEWEST`].
    proton: PathBuf,
}

impl Place {
    /// `None`: no prefix has the game, and the user has chosen none.
    pub fn of(s: &Settings, game: Game) -> Option<Self> {
        Self::among(s, game, || find(game), std::env::var_os("WINEPREFIX").map(PathBuf::from))
    }

    fn among(s: &Settings, game: Game, find: impl Fn() -> Found, env: Option<PathBuf>) -> Option<Self> {
        let chosen = |m: &std::collections::BTreeMap<String, String>| m.get(game.tag()).map(PathBuf::from);
        let found = std::cell::OnceCell::new();
        let found = || found.get_or_init(&find);
        let prefix = chosen(&s.linux_prefixes).or(env).or_else(|| {
            let f = found();
            f.prefixes.first().filter(|_| f.fit > 0).cloned()
        })?;
        let prefix = folder(&prefix);
        let proton = chosen(&s.linux_protons).or_else(|| proton_of(&prefix)).unwrap_or_else(|| {
            // Proton would turn a prefix of Wine into one of its own.
            let of_wine = prefix.join("drive_c").is_dir() && !prefix.join("version").is_file();
            let of_wine = of_wine && !prefix.join("pfx").exists() && app_of(&prefix).is_none();
            if of_wine && in_path(WINE).is_some() {
                return WINE.into();
            }
            best_proton(game, &found().protons).unwrap_or_else(|| NEWEST.into())
        });
        Some(Self { game, prefix, proton })
    }

    /// The number with which Steam starts the game, if it is a game of Steam.
    pub fn steam(&self) -> Option<&'static str> {
        steam_id(self.game).filter(|id| app_of(&self.prefix) == Some(id))
    }

    fn uses_wine(&self) -> bool {
        self.proton == Path::new(WINE)
    }

    /// Whether umu is needed and has to be installed first.
    pub fn needs_umu(&self, paths: &Paths) -> bool {
        !self.uses_wine() && umu(paths).is_none()
    }

    /// What is started and where, for the user to read.
    pub fn describe(&self) -> String {
        format!("{} · {}", fsx::name_of(&self.proton), self.prefix.display())
    }

    /// Runs a Windows program there.
    pub fn command(&self, paths: &Paths, s: &Settings, program: impl AsRef<OsStr>) -> Result<Command> {
        let mut c = if self.uses_wine() {
            Command::new(in_path(WINE).ok_or_else(|| Error::msg("Wine is not installed"))?)
        } else {
            let mut c = Command::new(umu(paths).ok_or_else(|| Error::msg("umu-run is not installed"))?);
            c.env("PROTONPATH", &self.proton);
            c.env("GAMEID", steam_id(self.game).map_or("umu-default".into(), |id| format!("umu-{id}")));
            c
        };
        c.arg(program).env("WINEPREFIX", self.wine_prefix());
        c.envs(extras(self.game, &[&paths.base, &paths.xxmi_root(s, self.game)]));
        Ok(c)
    }

    /// Installs the Visual C++ libraries.
    pub fn winetricks(&self, paths: &Paths, s: &Settings) -> Result<Command> {
        let mut c = if self.uses_wine() {
            let mut c = Command::new(in_path("winetricks").ok_or_else(|| Error::msg("winetricks is not installed"))?);
            c.arg("-q").env("WINEPREFIX", self.wine_prefix());
            c
        } else {
            self.command(paths, s, "winetricks")?
        };
        c.arg("vcrun2022");
        Ok(c)
    }

    /// Wine itself wants the folder that has `drive_c`.
    fn wine_prefix(&self) -> PathBuf {
        let inner = self.prefix.join("pfx");
        if self.uses_wine() && inner.join("drive_c").is_dir() { inner } else { self.prefix.clone() }
    }
}

/// Variables XXMI needs, whoever starts it.
fn extras(game: Game, folders: &[&Path]) -> Vec<(&'static str, OsString)> {
    let mut list = Vec::new();
    let join = |name: &str, new: &str, by: &str| match std::env::var(name) {
        Ok(old) if !old.is_empty() => OsString::from(format!("{old}{by}{new}")),
        _ => new.into(),
    };
    // The compiler of Wine breaks the shapes of mods; WWMI has the real one.
    if game == Game::Wuthering {
        list.push(("WINEDLLOVERRIDES", join("WINEDLLOVERRIDES", "d3dcompiler_47=n,b", ";")));
    }
    // The container sees the home folder and the game, not other drives.
    let mut far: Vec<String> =
        folders.iter().filter(|p| !p.starts_with(home())).map(|p| p.to_string_lossy().into_owned()).collect();
    far.dedup();
    if !far.is_empty() {
        list.push(("PRESSURE_VESSEL_FILESYSTEMS_RW", join("PRESSURE_VESSEL_FILESYSTEMS_RW", &far.join(":"), ":")));
    }
    list
}

/// Installs umu into the folder of the settings. It needs nothing but Python.
pub fn install_umu(paths: &Paths, ctx: &JobCtx) -> Result<()> {
    let file = install::release_file("Open-Wine-Components/umu-launcher", "zipapp", ".tar")?;
    let job = fsx::TempDir::new(&paths.temp(), "umu")?;
    let out = install::fetch_and_unpack(&file, &job.0, ctx)?;
    let mut files = WalkDir::new(&out).into_iter().flatten();
    let run = files.find(|e| e.file_name() == "umu-run" && e.file_type().is_file());
    let run = run.ok_or_else(|| Error::msg("the release has no umu-run"))?;
    let to = paths.settings("umu/umu-run");
    fsx::copy_tree(run.path().parent().unwrap_or(&out), &paths.settings("umu"))?;
    std::fs::set_permissions(&to, std::fs::Permissions::from_mode(0o755)).at(&to)
}

/// What the user gives to Steam as the launch options of the game.
pub fn steam_options(game: Game) -> String {
    let exe = std::env::current_exe().unwrap_or_default();
    format!("\"{}\" {WRAP} {} -- %command%", exe.display(), game.tag())
}

/// The arguments XXMI starts with.
pub fn xxmi_args(s: &Settings, game: Game) -> Vec<&'static str> {
    if s.skip_xxmi_launcher_enabled { vec!["--nogui", WRAP, game.tag()] } else { vec![] }
}

/// `args` start with [`WRAP`]: the game, `--` and the command Steam or
/// another launcher starts it with. XXMI takes the place of the game in it.
/// Returns only if that fails.
pub fn wrap(paths: &Paths, args: &[String]) -> String {
    let game = args.get(1).and_then(|t| Game::ALL.into_iter().find(|g| g.tag().eq_ignore_ascii_case(t)));
    let (Some(game), Some("--"), true) = (game, args.get(2).map(String::as_str), args.len() > 3) else {
        return format!("usage: {WRAP} ZZMI -- %command%");
    };
    let s: Settings = load(&paths.settings("Settings.json"));
    let root = paths.xxmi_root(&s, game);
    let command = match install::xxmi_launcher(&root) {
        Some(xxmi) => replace(&args[3..], &xxmi, &xxmi_args(&s, game)),
        // Better without mods than not at all.
        None => args[3..].to_vec(),
    };
    let mut c = Command::new(&command[0]);
    c.args(&command[1..]).envs(extras(game, &[&paths.base, &root]));
    // Steam sees one program from here to the end of the game.
    format!("{}: {}", command[0], c.exec())
}

fn replace(command: &[String], xxmi: &Path, args: &[&str]) -> Vec<String> {
    let Some(at) = command.iter().position(|a| a.to_lowercase().ends_with(".exe")) else { return command.to_vec() };
    let mut new = command[..at].to_vec();
    new.push(xxmi.to_string_lossy().into_owned());
    new.extend(args.iter().map(|a| (*a).to_owned()));
    new
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(path: &Path, text: &str) {
        fsx::write_atomic(path, text).unwrap();
    }

    fn proton(home: &Path, dir: &str) -> PathBuf {
        touch(&home.join(dir).join("proton"), "");
        home.join(dir)
    }

    const STEAM: &str = ".local/share/Steam";

    #[test]
    fn finds_the_game_in_every_kind_of_place() {
        let t = tempfile::tempdir().unwrap();
        let h = t.path();
        let other = h.join("disk/Library");
        touch(
            &h.join(STEAM).join("steamapps/libraryfolders.vdf"),
            &format!("\"libraryfolders\" {{ \"1\" {{ \"path\"\t\t\"{}\" }} }}", other.display()),
        );
        std::fs::create_dir_all(h.join(".steam")).unwrap();
        std::os::unix::fs::symlink(h.join(STEAM), h.join(".steam/steam")).unwrap();
        let data = other.join("steamapps/compatdata/4162040");
        touch(&data.join("pfx/drive_c/x"), "");
        touch(&h.join(".wine/drive_c/windows/zenlesszonezero.exe"), "");
        let genshin = h.join("Games/Heroic/Prefixes/default/HoYo");
        touch(&genshin.join("pfx/drive_c/Program Files/HoYoPlay/games/Genshin Impact game/GenshinImpact.exe"), "");
        let far = h.join("elsewhere/one");
        touch(&far.join("drive_c/Games/StarRail.exe"), "");
        let config = serde_json::json!({"abc": {"winePrefix": far}, "version": "v0", "explicit": true});
        touch(&h.join(".config/heroic/GamesConfig/abc.json"), &config.to_string());
        touch(&h.join(".local/share/twintaillauncher/a/b/wuthering/pfx/drive_c/x"), "");

        let first = |g| {
            let f = find_in(h, g);
            assert_eq!(f.prefixes.len(), 5, "{f:?}");
            f.prefixes.into_iter().next().filter(|_| f.fit == 1)
        };
        assert_eq!(first(Game::Zzz), Some(data));
        assert_eq!(first(Game::Genshin), Some(genshin));
        assert_eq!(first(Game::StarRail), Some(far));
        assert_eq!(first(Game::Wuthering), Some(h.join(".local/share/twintaillauncher/a/b/wuthering")));
        assert_eq!(first(Game::Endfield), None);
    }

    #[test]
    fn chooses_the_proton() {
        let t = tempfile::tempdir().unwrap();
        let h = t.path();
        let tools = format!("{STEAM}/compatibilitytools.d");
        let old = proton(h, &format!("{tools}/GE-Proton10-9"));
        let new = proton(h, &format!("{tools}/GE-Proton10-21"));
        let stock = proton(h, &format!("{STEAM}/steamapps/common/Proton 10.0"));
        std::fs::create_dir_all(h.join(STEAM).join("steamapps/common/Some Game")).unwrap();
        let list = protons(h);
        assert_eq!(list.len(), 3);
        assert_eq!(best_proton(Game::Zzz, &list), Some(new.clone()));
        assert_eq!(best_proton(Game::Genshin, &list), Some(stock.clone()));
        let dw = proton(h, &format!("{tools}/dwproton-11.0-10"));
        assert_eq!(best_proton(Game::StarRail, &protons(h)), Some(dw.clone()));

        // The one a prefix is used to comes before all others.
        let p = h.join("Games/zenless");
        touch(&p.join("drive_c/x"), "");
        touch(&p.join("version"), "10");
        let place = |s: &Settings| Place::among(s, Game::Zzz, || find_in(h, Game::Zzz), None).unwrap();
        assert_eq!(place(&Settings::default()).proton, dw);
        // Heroic lets Proton make `pfx`, which is never one of Wine.
        let in_heroic = h.join("Games/Heroic/Prefixes/zenless");
        touch(&in_heroic.join("pfx/drive_c/x"), "");
        let found = || Found { prefixes: vec![in_heroic.clone()], fit: 1, protons: protons(h) };
        assert_eq!(Place::among(&Settings::default(), Game::Zzz, found, None).unwrap().proton, dw);
        std::fs::remove_dir_all(&in_heroic).unwrap();
        touch(&p.join("config_info"), &format!("10-9\n{}/files/share/fonts/\n", old.display()));
        assert_eq!(place(&Settings::default()).proton, old);
        std::fs::remove_dir_all(&old).unwrap();
        assert_eq!(place(&Settings::default()).proton, dw);
        // And what the user wants before that.
        let mut s = Settings::default();
        s.linux_protons.insert("ZZMI".into(), WINE.into());
        s.linux_prefixes.insert("ZZMI".into(), h.join("mine/pfx").to_string_lossy().into_owned());
        let got = place(&s);
        assert!(got.uses_wine() && got.prefix == h.join("mine") && got.steam().is_none());
        assert!(Place::among(&Settings::default(), Game::Endfield, || find_in(h, Game::Endfield), None).is_none());
    }

    #[test]
    fn xxmi_takes_the_place_of_the_game() {
        let words = |t: &str| t.split('|').map(str::to_owned).collect::<Vec<_>>();
        let steam = words("/s/reaper|SteamLaunch|AppId=1|--|/s/proton|waitforexitandrun|/g/Zen Less.EXE|-dx11");
        let got = replace(&steam, Path::new("/x/XXMI Launcher.exe"), &["--nogui", "--xxmi", "ZZMI"]);
        let want = "/s/reaper|SteamLaunch|AppId=1|--|/s/proton|waitforexitandrun\
                    |/x/XXMI Launcher.exe|--nogui|--xxmi|ZZMI";
        assert_eq!(got, words(want));
        assert_eq!(replace(&words("native|game"), Path::new("/x"), &[]), words("native|game"));
        assert!(steam_options(Game::Zzz).ends_with("\" --xxmi ZZMI -- %command%"));
    }

    #[test]
    fn a_game_of_steam_is_started_by_steam() {
        let place = |p: &str, game| Place { game, prefix: p.into(), proton: WINE.into() };
        assert_eq!(place("/l/steamapps/compatdata/3513350", Game::Wuthering).steam(), Some("3513350"));
        // One that was added to Steam by hand needs no servers of Steam.
        assert_eq!(place("/l/steamapps/compatdata/3251622364", Game::Zzz).steam(), None);
        assert_eq!(place("/home/a/Games/zzz", Game::Zzz).steam(), None);
    }

    #[test]
    fn wuthering_gets_the_real_compiler() {
        let of = |g| extras(g, &[Path::new("/mnt/x")]);
        let (name, value) = of(Game::Wuthering).remove(0);
        assert!(name == "WINEDLLOVERRIDES" && value.to_string_lossy().ends_with("d3dcompiler_47=n,b"));
        assert_eq!(of(Game::Zzz).len(), 1);
        assert!(extras(Game::Zzz, &[&home().join("a")]).is_empty());
    }
}
