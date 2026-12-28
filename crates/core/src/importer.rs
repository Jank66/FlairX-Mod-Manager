//! Sorts a folder of mods from elsewhere into the categories of the library.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::{Error, Result};
use crate::game::Game;
use crate::queue::{JobCtx, Summary};
use crate::{fsx, library, settings};

/// Other names of a category, as `{"Raiden": ["Ei", "Shogun"]}`.
pub type Aliases = BTreeMap<String, Vec<String>>;

fn aliases_path(paths: &settings::Paths) -> PathBuf {
    paths.settings("mod_importer_aliases.json")
}

/// The file has the aliases of each game under its tag. Version 5.0 wrote
/// them without a game: those belong to the game that has the category.
fn flat_aliases<'a>(all: &'a Map<String, Value>, mods: &'a Path) -> impl Iterator<Item = (&'a String, &'a Value)> {
    all.iter().filter(|(category, v)| v.is_array() && mods.join(category).is_dir())
}

pub fn load_aliases(paths: &settings::Paths, game: Game, mods: &Path) -> Aliases {
    let all: Map<String, Value> = settings::load(&aliases_path(paths));
    let names = |v: &Value| serde_json::from_value::<Vec<String>>(v.clone()).unwrap_or_default();
    let own = all.get(game.tag()).and_then(Value::as_object);
    let own = own.into_iter().flatten();
    let mut out = Aliases::new();
    for (category, v) in flat_aliases(&all, mods).chain(own) {
        out.entry(category.clone()).or_default().extend(names(v));
    }
    out
}

pub fn save_aliases(paths: &settings::Paths, game: Game, mods: &Path, aliases: &Aliases) -> Result<()> {
    let path = aliases_path(paths);
    let mut all: Map<String, Value> = settings::load(&path);
    let moved: Vec<String> = flat_aliases(&all, mods).map(|(category, _)| category.clone()).collect();
    moved.iter().for_each(|category| drop(all.shift_remove(category)));
    all.insert(game.tag().into(), serde_json::to_value(aliases)?);
    settings::save(&path, &all)
}

/// The category that has this very name, or it as an alias.
pub fn named(name: &str, categories: &[String], aliases: &Aliases) -> Option<String> {
    let alias = |c: &&String| aliases.get(*c).is_some_and(|l| fsx::contains_ci(l, name));
    categories.iter().find(|c| fsx::eq_ci(c, name)).or_else(|| categories.iter().find(alias)).cloned()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub source: PathBuf,
    pub name: String,
    /// Categories the name points to. One means it was assigned.
    pub matches: Vec<String>,
    pub target: Option<String>,
    pub exists: bool,
    pub overwrite: bool,
}

impl Item {
    pub fn needs_attention(&self) -> bool {
        self.matches.len() != 1 || self.exists
    }
}

fn words(text: &str) -> HashSet<String> {
    text.to_lowercase()
        .split([' ', '_', '-', '.', '(', ')'])
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Long words count anywhere in the name, short ones only as whole words.
pub fn matching(name: &str, categories: &[String], aliases: &Aliases) -> Vec<String> {
    let lower = name.to_lowercase();
    let have = words(name);
    let hit = |w: &str| if w.chars().count() > 5 { lower.contains(w) } else { have.contains(w) };
    categories
        .iter()
        .filter(|c| {
            words(c).iter().any(|w| hit(w))
                || aliases.get(*c).is_some_and(|l| l.iter().any(|a| hit(&a.to_lowercase())))
        })
        .cloned()
        .collect()
}

fn existing(mods: &Path, category: &str, name: &str) -> Option<PathBuf> {
    fsx::subdirs(&mods.join(category))
        .into_iter()
        .find(|d| fsx::eq_ci(library::clean_name(&fsx::name_of(d)), library::clean_name(name)))
}

/// Looks at every mod in `source`. With `nested`, its folders are categories.
pub fn scan(source: &Path, nested: bool, mods: &Path, aliases: &Aliases) -> Result<Vec<Item>> {
    let categories: Vec<String> = fsx::subdirs(mods).iter().map(|p| fsx::name_of(p)).collect();
    if categories.is_empty() {
        return Err(Error::msg("the library has no categories yet"));
    }
    let item = |dir: PathBuf, matches: Vec<String>| {
        let name = fsx::name_of(&dir);
        let target = matches.first().cloned();
        let exists = target.as_ref().is_some_and(|t| existing(mods, t, &name).is_some());
        Item { source: dir, name, matches, target, exists, overwrite: false }
    };
    let mut out = Vec::new();
    for dir in fsx::subdirs(source) {
        let name = fsx::name_of(&dir);
        if !nested {
            let found = matching(&name, &categories, aliases);
            out.push(item(dir, found));
            continue;
        }
        let group = categories.iter().find(|c| fsx::eq_ci(c, &name)).map(|c| vec![c.clone()]);
        let group = group.unwrap_or_else(|| matching(&name, &categories, aliases));
        for inner in fsx::subdirs(&dir) {
            let found =
                if group.len() == 1 { group.clone() } else { matching(&fsx::name_of(&inner), &categories, aliases) };
            out.push(item(inner, found));
        }
    }
    Ok(out)
}

/// Copies the items that have a target. The source stays as it is, and what
/// is replaced goes to the recycle bin. Returns how many were replaced, too.
pub fn import(items: &[Item], mods: &Path, ctx: &JobCtx) -> Result<(Summary, usize)> {
    let replaced = AtomicUsize::new(0);
    let one = |item: &Item| -> Result<bool> {
        let Some(category) = item.target.as_ref().filter(|c| fsx::is_valid_name(c)) else { return Ok(false) };
        let old = existing(mods, category, &item.name);
        if old.is_some() && !item.overwrite {
            return Ok(false);
        }
        let there = old.is_some();
        let target = old.unwrap_or_else(|| mods.join(category).join(&item.name));
        if target.starts_with(&item.source) || item.source.starts_with(&target) {
            return Err(Error::msg("the source and the library overlap"));
        }
        fsx::replace_with_copy(&item.source, &target)?;
        replaced.fetch_add(usize::from(there), Ordering::Relaxed);
        Ok(true)
    };
    let summary = ctx.each(items, 1, |i| i.name.clone(), one)?;
    Ok((summary, replaced.into_inner()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_words_and_aliases() {
        let cats = vec!["Hu Tao".into(), "Raiden Shogun".into(), "Ei".into()];
        let mut aliases = Aliases::new();
        aliases.insert("Hu Tao".into(), vec!["ghostgirl".into()]);
        assert_eq!(matching("RaidenSwimsuit", &cats, &aliases), ["Raiden Shogun"]);
        assert_eq!(matching("My_GhostGirl_v2", &cats, &aliases), ["Hu Tao"]);
        assert!(matching("Being", &cats, &aliases).is_empty());
    }

    #[test]
    fn a_category_is_proposed_by_its_name_only() {
        let cats = vec!["Hu Tao".into(), "Raiden Shogun".into()];
        let aliases = Aliases::from([("Raiden Shogun".into(), vec!["Ei".into()])]);
        assert_eq!(named("hu tao", &cats, &aliases).as_deref(), Some("Hu Tao"));
        assert_eq!(named("ei", &cats, &aliases).as_deref(), Some("Raiden Shogun"));
        assert_eq!(named("Raiden", &cats, &aliases), None);
    }

    #[test]
    fn aliases_are_kept_per_game() {
        let t = tempfile::tempdir().unwrap();
        let paths = settings::Paths { base: t.path().into() };
        let mods = t.path().join("Mods");
        std::fs::create_dir_all(mods.join("Raiden")).unwrap();
        let old = r#"{"GIMI":{"Raiden":["Ei"]},"ZZMI":{"Anby":["A"]},"Raiden":["Shogun"],"Jane":["Doe"]}"#;
        fsx::write_atomic(&aliases_path(&paths), old).unwrap();
        let mut mine = load_aliases(&paths, Game::Genshin, &mods);
        assert_eq!(mine["Raiden"], ["Shogun", "Ei"]);
        mine.insert("Nahida".into(), vec!["Kusanali".into()]);
        save_aliases(&paths, Game::Genshin, &mods, &mine).unwrap();
        let now: Value = serde_json::from_str(&fsx::read_text(&aliases_path(&paths)).unwrap()).unwrap();
        // The other game is as it was, and so is what fits no category here.
        let want = r#"{"GIMI":{"Nahida":["Kusanali"],"Raiden":["Shogun","Ei"]},"ZZMI":{"Anby":["A"]},"Jane":["Doe"]}"#;
        assert_eq!(now, serde_json::from_str::<Value>(want).unwrap());
    }

    #[test]
    fn one_mod_that_cannot_be_copied_does_not_stop_the_others() {
        let t = tempfile::tempdir().unwrap();
        let mods = t.path().join("Mods");
        for f in ["Mods/A/Old/a.ini", "from/Old/b.ini", "from/New/c.ini"] {
            fsx::write_atomic(&t.path().join(f), "x").unwrap();
        }
        let item = |source: PathBuf| Item {
            name: fsx::name_of(&source),
            source,
            matches: vec!["A".into()],
            target: Some("A".into()),
            exists: false,
            overwrite: true,
        };
        let items = [item(mods.clone()), item(t.path().join("from/gone")), item(t.path().join("from/New"))];
        let q = crate::queue::Queue::new(std::sync::Arc::new(|| {}));
        let m = mods.clone();
        let id = q.push("t", "t", move |ctx| {
            let (s, replaced) = import(&items, &m, ctx)?;
            assert_eq!((s.ok, s.failed.len(), replaced), (1, 2, 0));
            Ok(())
        });
        while q.is_open(id) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(q.jobs()[0].state, crate::queue::JobState::Done);
        assert!(mods.join("A/New/c.ini").is_file() && !mods.join("A/gone").exists());
    }
}
