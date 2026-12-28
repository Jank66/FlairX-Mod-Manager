//! Presets: which mods are on, as `{"category|mod": true}` per game.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, IoContext, Result};
use crate::fsx::{self, contains_ci};
use crate::game::Game;
use crate::gamebanana;
use crate::library::{self, Mod};
use crate::settings::Paths;

pub type Preset = BTreeMap<String, bool>;

/// The ending of a preset for somebody else.
pub const SHARED: &str = "flairx";

/// A preset with all that is needed to get its mods.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shared {
    /// The form of the file.
    pub flairx: u32,
    /// The game, by the tag of its XXMI folder.
    pub game: String,
    pub name: String,
    pub mods: Vec<SharedMod>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SharedMod {
    pub name: String,
    pub category: String,
    pub author: String,
    pub url: String,
    /// The files of the page that were installed.
    pub files: Vec<String>,
}

impl SharedMod {
    /// Its number on GameBanana.
    pub fn id(&self) -> Option<u64> {
        gamebanana::parse_url(&self.url).filter(|(kind, _)| kind == "Mod").map(|(_, id)| id)
    }

    /// The same mod in a library. Of several copies the one of that name.
    pub fn find<'a>(&self, mods: &'a [Mod]) -> Option<&'a Mod> {
        let id = self.id();
        let same = |m: &&Mod| match id {
            Some(id) => gamebanana::parse_url(&m.url).is_some_and(|(kind, n)| kind == "Mod" && n == id),
            None => fsx::eq_ci(&m.name, &self.name) && fsx::eq_ci(&m.category, &self.category),
        };
        let named = mods.iter().filter(same).find(|m| fsx::eq_ci(&m.name, &self.name));
        named.or_else(|| mods.iter().find(same))
    }
}

pub fn write_shared(file: &Path, shared: &Shared) -> Result<()> {
    fsx::write_atomic(file, serde_json::to_string_pretty(shared)?)
}

pub fn read_shared(file: &Path) -> Result<Shared> {
    Ok(serde_json::from_str(&fsx::read_text(file)?)?)
}

/// Saves a preset under a name that is free, and returns that.
pub fn write_new(paths: &Paths, game: Game, name: &str, preset: &Preset) -> Result<String> {
    let base = fsx::sanitize(name, "Preset");
    let have = list(paths, game);
    let names = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base} ({n})")));
    let name = names.into_iter().find(|n| !contains_ci(&have, n)).expect("endless");
    write(paths, game, &name, preset)?;
    Ok(name)
}

pub fn dir(paths: &Paths, game: Game) -> PathBuf {
    paths.settings("Presets").join(game.short())
}

/// Names of the saved presets.
pub fn list(paths: &Paths, game: Game) -> Vec<String> {
    fsx::files(&dir(paths, game))
        .iter()
        .filter(|p| fsx::ext_lower(p) == "json")
        .filter_map(|p| Some(p.file_stem()?.to_string_lossy().into_owned()))
        .filter(|n| n != "Default Preset")
        .collect()
}

fn file(paths: &Paths, game: Game, name: &str) -> Result<PathBuf> {
    if !fsx::is_valid_name(name) {
        return Err(Error::msg(format!("\"{name}\" is not a valid name")));
    }
    Ok(dir(paths, game).join(format!("{name}.json")))
}

pub fn read(paths: &Paths, game: Game, name: &str) -> Result<Preset> {
    Ok(serde_json::from_str(&fsx::read_text(&file(paths, game, name)?)?)?)
}

fn write(paths: &Paths, game: Game, name: &str, preset: &Preset) -> Result<()> {
    fsx::write_atomic(&file(paths, game, name)?, serde_json::to_string_pretty(preset)?)
}

pub fn save(paths: &Paths, game: Game, name: &str, mods: &Path, excluded: &[String]) -> Result<()> {
    let mut preset = Preset::new();
    for dir in fsx::mod_dirs(mods) {
        let category = dir.parent().map(fsx::name_of).unwrap_or_default();
        if !contains_ci(excluded, &category) {
            let folder = fsx::name_of(&dir);
            preset.insert(format!("{category}|{}", library::clean_name(&folder)), !library::is_disabled(&folder));
        }
    }
    write(paths, game, name, &preset)
}

pub fn delete(paths: &Paths, game: Game, name: &str) -> Result<()> {
    let path = file(paths, game, name)?;
    std::fs::remove_file(&path).at(path)
}

/// Follows mods that were renamed or moved: `new` gives the new key of a mod,
/// or `None` if it stays. One preset that cannot be read does not keep the
/// others from it.
pub fn rename_keys(paths: &Paths, game: Game, new: impl Fn(&str) -> Option<String>) {
    let rename = |name: &str| -> Result<()> {
        let old = read(paths, game, name)?;
        let now: Preset = old.iter().map(|(k, on)| (new(k).unwrap_or_else(|| k.clone()), *on)).collect();
        if now == old { Ok(()) } else { write(paths, game, name, &now) }
    };
    for name in list(paths, game) {
        if let Err(e) = rename(&name) {
            log::error!("preset {name}: {e}");
        }
    }
}

/// Switches the library to the preset. Mods it does not mention keep their
/// state. Returns the mods that could not be switched.
pub fn apply(preset: &Preset, mods: &Path, excluded: &[String]) -> Vec<String> {
    let mut failed = Vec::new();
    // Off first, so a category never has two active mods on the way.
    for on in [false, true] {
        for dir in fsx::mod_dirs(mods) {
            let category = dir.parent().map(fsx::name_of).unwrap_or_default();
            if contains_ci(excluded, &category) {
                continue;
            }
            let folder = fsx::name_of(&dir);
            let key = format!("{category}|{}", library::clean_name(&folder));
            if preset.get(&key) == Some(&on) && library::set_active(&dir, on).is_err() {
                failed.push(key);
            }
        }
    }
    failed
}

/// True if every mod is as the preset wants it. Mods that are gone do not
/// count.
pub fn in_effect(preset: &Preset, mods: &[Mod], excluded: &[String]) -> bool {
    let mut any = false;
    mods.iter().filter(|m| !contains_ci(excluded, &m.category)).all(|m| {
        let wanted = preset.get(&m.key());
        any |= wanted.is_some();
        wanted.is_none_or(|on| *on == m.active)
    }) && any
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let t = tempfile::tempdir().unwrap();
        let paths = Paths { base: t.path().into() };
        let mods = t.path().join("Mods");
        for d in ["A/One", "A/DISABLED_Two", "B/DISABLED_Three"] {
            std::fs::create_dir_all(mods.join(d)).unwrap();
        }
        save(&paths, Game::Zzz, "mine", &mods, &[]).unwrap();
        library::deactivate_all(&mods, &[]);
        library::set_active(&mods.join("A/DISABLED_Two"), true).unwrap();
        assert!(apply(&read(&paths, Game::Zzz, "mine").unwrap(), &mods, &[]).is_empty());
        assert!(mods.join("A/One").is_dir() && mods.join("A/DISABLED_Two").is_dir());
        assert_eq!(list(&paths, Game::Zzz), ["mine"]);
        assert!(read(&paths, Game::Zzz, "../x").is_err());
        // "broken" comes first and cannot be read.
        std::fs::write(dir(&paths, Game::Zzz).join("broken.json"), "{oops").unwrap();
        rename_keys(&paths, Game::Zzz, |k| (k == "A|One").then(|| "A|Uno".into()));
        assert!(read(&paths, Game::Zzz, "mine").unwrap().contains_key("A|Uno"));
    }
}
