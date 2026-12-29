//! Packs: several mods in one 7z, with a file that says what they are and for
//! which game. In the archive they are `<category>/DISABLED_<mod>`, whether on
//! or off: who unpacks it by hand into the mods has nothing switched on.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, IoContext, Result};
use crate::game::Game;
use crate::modjson::ModJson;
use crate::queue::JobCtx;
use crate::{archive, fsx, gamebanana, install, library};

/// Tells a pack from any other archive.
pub const FILE: &str = "flairx-pack.json";

/// The form of the file. A higher one is from a newer version.
const FORM: u32 = 1;

/// Mostly textures, so all 7-Zip has; but the game may run meanwhile, so not
/// more than half of the memory. With one missing file it is no pack.
const OPTIONS: [&str; 5] = ["-t7z", "-mx=9", "-ms=on", "-mmemuse=p50", "-ssw"];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pack {
    pub flairx_pack: u32,
    /// The game, by the tag of its XXMI folder.
    pub game: String,
    pub mods: Vec<Entry>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub category: String,
    pub name: String,
    /// Its page, to tell it from another one of that name.
    #[serde(default)]
    pub url: String,
}

impl Pack {
    fn parse(text: &[u8]) -> Option<Self> {
        serde_json::from_slice(text).inspect_err(|e| log::warn!("{FILE}: {e}")).ok()
    }

    /// Its game, unless the pack is broken or from a newer version.
    pub fn game(&self) -> Option<Game> {
        let known = self.flairx_pack == FORM && !self.mods.is_empty();
        Game::ALL.into_iter().find(|g| known && g.tag() == self.game)
    }
}

/// What an archive or a folder says about itself, without unpacking it all.
/// `None` if it is no pack, or one that only shows after a password.
pub fn peek(source: &Path) -> Option<Pack> {
    if source.is_dir() {
        return read(source);
    }
    // What a pack is, or becomes when somebody packs it anew.
    if !["7z", "zip"].contains(&&*fsx::ext_lower(source)) {
        return None;
    }
    Some(Pack::parse(&archive::read_one(source, FILE)?).unwrap_or_default())
}

/// The pack in a folder. One that cannot be read is an empty one.
pub fn read(dir: &Path) -> Option<Pack> {
    let file = dir.join(FILE);
    file.is_file().then(|| fs::read(file).ok().and_then(|t| Pack::parse(&t)).unwrap_or_default())
}

/// Packs these mods. `roots` are places for the files on the way: links to
/// them, so that nothing is copied and mods can be switched meanwhile.
pub fn write(target: &Path, game: Game, mods: &[PathBuf], roots: &[PathBuf], ctx: &JobCtx) -> Result<Pack> {
    let mut stage = None;
    let sample = fsx::files(mods.first().ok_or_else(|| Error::msg("no mods"))?).into_iter().next();
    for root in roots {
        let dir = fsx::TempDir::new(root, "pack")?;
        let links = sample.as_ref().is_none_or(|f| fs::hard_link(f, dir.0.join("link")).is_ok());
        let _ = fs::remove_file(dir.0.join("link"));
        // Where links are not possible at all, the first place gets copies.
        if links || stage.is_none() {
            stage = Some(dir);
        }
        if links {
            break;
        }
    }
    let stage = stage.ok_or_else(|| Error::msg("no place for the pack"))?;
    let mut pack = Pack { flairx_pack: FORM, game: game.tag().into(), mods: Vec::new() };
    for dir in mods {
        ctx.check()?;
        let dir = library::locate(dir).ok_or_else(|| Error::msg(format!("\"{}\" is gone", fsx::name_of(dir))))?;
        let category = dir.parent().map(fsx::name_of).unwrap_or_default();
        let name = library::clean_name(&fsx::name_of(&dir)).to_owned();
        let to = stage.0.join(&category).join(format!("{}{name}", library::DISABLED));
        if to.exists() {
            // On and off under the same name.
            return Err(Error::msg(format!("\"{category} / {name}\" is there twice")));
        }
        link_tree(&dir, &to, ctx)?;
        pack.mods.push(Entry { category, name, url: url_of(&dir) });
    }
    fsx::write_atomic(&stage.0.join(FILE), serde_json::to_string_pretty(&pack)?)?;
    archive::pack_folder(target, &OPTIONS, &stage.0, FILE, &mut |p| ctx.step(p))?;
    Ok(pack)
}

fn url_of(dir: &Path) -> String {
    ModJson::load(dir).map(|j| j.text("url").to_owned()).unwrap_or_default()
}

fn link_tree(from: &Path, to: &Path, ctx: &JobCtx) -> Result<()> {
    fs::create_dir_all(to).at(to)?;
    for e in walkdir::WalkDir::new(from).min_depth(1) {
        let e = e.map_err(|e| Error::msg(e.to_string()))?;
        let path = to.join(e.path().strip_prefix(from).expect("below it"));
        if e.file_type().is_dir() {
            fs::create_dir_all(&path).at(&path)?;
        } else if e.file_type().is_file() && !install::is_backup(&fsx::name_of(e.path())) {
            ctx.check()?;
            fs::hard_link(e.path(), &path).or_else(|_| fs::copy(e.path(), &path).map(drop)).at(e.path())?;
        }
    }
    Ok(())
}

/// What became of the mods of a pack.
#[derive(Debug, Default)]
pub struct Imported {
    pub new: Vec<PathBuf>,
    pub replaced: Vec<PathBuf>,
    /// Were here before, and stay as they are.
    pub had: Vec<String>,
    pub failed: Vec<String>,
}

/// Puts the mods of a pack, unpacked in `root`, into the library `mods`,
/// switched off. `category` gives the name a category has here. `copy`: the
/// folder is of the user and stays. `replace`: mods that are here already give
/// way, or else they are kept.
pub fn take(
    pack: &Pack,
    root: &Path,
    mods: &Path,
    category: impl Fn(&str) -> String,
    copy: bool,
    replace: bool,
    ctx: &JobCtx,
) -> Result<Imported> {
    let mut done = Imported::default();
    for (i, m) in pack.mods.iter().enumerate() {
        ctx.check()?;
        ctx.report(format!("{} / {}", m.category, m.name), Some(0.8 + 0.2 * i as f32 / pack.mods.len() as f32));
        let folder = |name: &str| root.join(&m.category).join(name);
        // Or without the prefix, if somebody changed it.
        let off = folder(&format!("{}{}", library::DISABLED, m.name));
        let from = if off.is_dir() { off } else { folder(&m.name) };
        // The file is of somebody else: no way out of its folder.
        let valid = fsx::is_valid_name(&m.category) && fsx::is_valid_name(&m.name) && from.is_dir();
        if !valid {
            done.failed.push(m.name.clone());
            continue;
        }
        let into = mods.join(category(&m.category));
        let put = match find(&into, &m.name, &url_of(&from)) {
            Some(_) if !replace => {
                done.had.push(m.name.clone());
                continue;
            }
            Some(old) => install::put_over(&from, &old, copy).map(|()| done.replaced.push(old)),
            None => install::put_new(&from, &into, &m.name, copy).map(|dir| done.new.push(dir)),
        };
        match put {
            Ok(()) => {}
            Err(e) => {
                log::error!("{}: {e}", m.name);
                done.failed.push(m.name.clone());
            }
        }
    }
    Ok(done)
}

/// The mod in the folder of a category that is the same: it has the name, and
/// is not from another page than `url`.
pub fn find(category: &Path, name: &str, url: &str) -> Option<PathBuf> {
    let page = gamebanana::parse_url(url);
    fsx::subdirs(category).into_iter().find(|dir| {
        let theirs = ModJson::load(dir).ok().and_then(|j| gamebanana::parse_url(j.text("url")));
        let differ = page.as_ref().zip(theirs.as_ref()).is_some_and(|(a, b)| a != b);
        fsx::eq_ci(library::clean_name(&fsx::name_of(dir)), name) && !differ
    })
}
