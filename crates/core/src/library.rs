//! The mod library: folders in `Mods/<category>/<mod>`. The folder name is
//! the state, as XXMI reads it: a `DISABLED_` prefix means off.

use std::collections::HashMap;
use std::fs::DirEntry;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use chrono::NaiveDateTime;
use rand::seq::IndexedRandom;
use serde::{Deserialize, Serialize};

use crate::error::{Error, IoContext, Result};
use crate::fsx::{self, contains_ci, eq_ci};
use crate::game::Game;
use crate::modjson::{self, ModJson, Namespace};
use crate::platform;
use crate::settings::Favorites;

pub const DISABLED: &str = "DISABLED_";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Mod {
    /// Folder name without the disabled prefix.
    pub name: String,
    /// Folder name as it is on disk.
    pub folder: String,
    pub category: String,
    pub character: String,
    pub author: String,
    pub url: String,
    pub version: String,
    pub checked: Option<NaiveDateTime>,
    pub updated: Option<NaiveDateTime>,
    pub active: bool,
    pub nsfw: bool,
    pub broken: bool,
    pub outdated: bool,
    /// No longer on GameBanana.
    pub gone: bool,
    /// The day it was last switched on or off.
    pub used: Option<NaiveDateTime>,
    pub favorite: bool,
    pub status_sync: bool,
    pub namespaces: Vec<Namespace>,
    /// What the user wrote about it.
    pub tags: Vec<String>,
    pub note: String,
    /// Bytes on the disk; 0 until it was measured.
    pub size: u64,
    /// Tile images: portrait (600 x 722) and wide (1280 x 720).
    pub tile: Option<PathBuf>,
    pub tile_wide: Option<PathBuf>,
    pub path: PathBuf,
}

impl Mod {
    /// `category|name`, the form presets and favorites use.
    pub fn key(&self) -> String {
        format!("{}|{}", self.category, self.name)
    }

    /// The last day something happened with it: used, or installed if it was
    /// never switched since.
    pub fn touched(&self) -> Option<NaiveDateTime> {
        self.used.max(self.updated)
    }

    pub fn image(&self, wide: bool) -> Option<&PathBuf> {
        if wide { self.tile_wide.as_ref().or(self.tile.as_ref()) } else { self.tile.as_ref() }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Category {
    pub name: String,
    pub path: PathBuf,
    pub count: usize,
    pub active: usize,
    pub favorite: bool,
    pub icon: Option<PathBuf>,
    pub tile: Option<PathBuf>,
    pub tile_wide: Option<PathBuf>,
}

pub fn is_disabled(folder: &str) -> bool {
    folder.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("DISABLED"))
}

pub fn clean_name(folder: &str) -> &str {
    match folder.get(..9) {
        Some(p) if p.eq_ignore_ascii_case(DISABLED) && folder.len() > 9 => &folder[9..],
        _ => folder,
    }
}

/// Where a mod is now, if it was switched on or off since `path` was noted.
pub fn locate(path: &Path) -> Option<PathBuf> {
    if path.is_dir() {
        return Some(path.to_path_buf());
    }
    let name = fsx::name_of(path);
    let same = |d: &PathBuf| eq_ci(clean_name(&fsx::name_of(d)), clean_name(&name));
    fsx::subdirs(path.parent()?).into_iter().find(same)
}

/// The files of a folder, from one look at it: asking for each file costs far
/// more, on Windows above all.
struct Files(Vec<DirEntry>);

impl Files {
    fn of(dir: &Path) -> std::io::Result<Self> {
        Ok(Self(std::fs::read_dir(dir)?.flatten().filter(|e| e.file_type().is_ok_and(|t| !t.is_dir())).collect()))
    }

    fn get(&self, name: &str) -> Option<&DirEntry> {
        self.0.iter().find(|e| e.file_name().eq_ignore_ascii_case(name))
    }

    /// First existing of `<stem>.<ext>`.
    fn image(&self, stem: &str, exts: &[&str]) -> Option<PathBuf> {
        exts.iter().find_map(|e| self.get(&format!("{stem}.{e}"))).map(DirEntry::path)
    }
}

/// Mods by folder as they were at the last scan, with the time and size of
/// their `mod.json`. While these are the same the file is not read again.
#[derive(Default)]
pub struct Known {
    mods: HashMap<PathBuf, (Stamp, Mod)>,
    /// Differs from what was saved.
    changed: bool,
}
type Stamp = (SystemTime, u64);

impl Known {
    /// What the last start saved, if this version did.
    pub fn load(file: &Path) -> Self {
        let read = || serde_json::from_slice(&std::fs::read(file).ok()?).ok();
        let (version, mods): (String, Vec<(Stamp, Mod)>) = read().unwrap_or_default();
        let mods = if version == crate::APP_VERSION { mods } else { Vec::new() };
        Self { mods: mods.into_iter().map(|(at, m)| (m.path.clone(), (at, m))).collect(), changed: false }
    }

    /// Saves it if the last scan found something new.
    pub fn save(&mut self, file: &Path) -> Result<()> {
        if std::mem::take(&mut self.changed) {
            let mods: Vec<_> = self.mods.values().collect();
            fsx::write_atomic(file, serde_json::to_vec(&(crate::APP_VERSION, mods))?)?;
        }
        Ok(())
    }

    pub fn forget_sizes(&mut self) {
        self.mods.values_mut().for_each(|(_, m)| m.size = 0);
    }

    pub fn set_sizes(&mut self, sizes: &HashMap<PathBuf, u64>) {
        for (path, (_, m)) in &mut self.mods {
            if let Some(size) = sizes.get(path) {
                self.changed |= m.size != *size;
                m.size = *size;
            }
        }
    }

    fn take(&mut self, found: &[(Mod, Option<Stamp>)]) {
        let new = found.iter().filter_map(|(m, stamp)| Some((m.path.clone(), ((*stamp)?, m.clone()))));
        let new: HashMap<_, _> = new.collect();
        let same = |(path, (at, _)): (&PathBuf, &(Stamp, Mod))| self.mods.get(path).is_some_and(|(old, _)| old == at);
        self.changed |= new.len() != self.mods.len() || !new.iter().all(same);
        self.mods = new;
    }
}

/// `None` for a file so new that another change could get the same time.
fn stamp(file: &DirEntry) -> Option<Stamp> {
    let meta = file.metadata().ok()?;
    let time = meta.modified().ok()?;
    time.elapsed().is_ok_and(|age| age.as_secs() > 2).then_some((time, meta.len()))
}

/// Reads one mod folder. A missing `mod.json` is created.
pub fn read_mod(dir: &Path, game: Game, favorites: &Favorites) -> Result<Mod> {
    look_at_mod(dir, game, favorites, &Known::default()).map(|(m, _)| m)
}

fn look_at_mod(dir: &Path, game: Game, favorites: &Favorites, known: &Known) -> Result<(Mod, Option<Stamp>)> {
    let files = Files::of(dir).at(dir)?;
    let file = files.get(modjson::FILE);
    let stamp = file.and_then(stamp);
    let mut m = match known.mods.get(dir) {
        Some((at, m)) if stamp == Some(*at) => m.clone(),
        _ if file.is_some() => {
            // A damaged file must not hide the mod. It stays as it is.
            let json = ModJson::load(dir).unwrap_or_else(|e| {
                log::error!("{}: {e}", ModJson::path(dir).display());
                ModJson::default()
            });
            new_mod(dir, &json)
        }
        _ => {
            let json = ModJson::new_default();
            json.save(dir)?;
            new_mod(dir, &json)
        }
    };
    let map = &favorites.favorite_mods;
    m.favorite = Favorites::has(map, game, &m.key()) || Favorites::has(map, game, &m.name);
    m.tile = files.image("minitile", &["webp", "jpg"]);
    m.tile_wide = files.image("minitile-wide", &["webp", "jpg"]);
    Ok((m, stamp))
}

fn new_mod(dir: &Path, json: &ModJson) -> Mod {
    let folder = fsx::name_of(dir);
    Mod {
        name: clean_name(&folder).to_owned(),
        category: dir.parent().map(fsx::name_of).unwrap_or_default(),
        character: json.text("character").to_owned(),
        author: json.text("author").to_owned(),
        url: json.text("url").to_owned(),
        version: json.text("version").to_owned(),
        checked: json.date("dateChecked"),
        updated: json.date("dateUpdated"),
        active: !is_disabled(&folder),
        nsfw: json.flag("isNSFW"),
        broken: json.flag("modBroken"),
        outdated: json.has_update() && !json.is_gone(),
        gone: json.is_gone(),
        used: json.date("dateUsed"),
        status_sync: json.status_keeper_sync(),
        namespaces: json.namespaces(),
        tags: json.texts("tags"),
        note: json.text("note").to_owned(),
        path: dir.to_path_buf(),
        folder,
        ..Default::default()
    }
}

/// Reads the whole library on all cores, and only what changed since `known`.
pub fn scan(mods: &Path, game: Game, favorites: &Favorites, known: &mut Known) -> (Vec<Category>, Vec<Mod>) {
    let dirs = fsx::mod_dirs(mods);
    let workers = std::thread::available_parallelism().map_or(4, usize::from);
    let chunk = dirs.len().div_ceil(workers).max(1);
    let before = &*known;
    let read = |dir: &PathBuf| {
        let found = look_at_mod(dir, game, favorites, before);
        found.map_err(|e| log::error!("skipped {}: {e}", dir.display())).ok()
    };
    let found: Vec<(Mod, Option<Stamp>)> = std::thread::scope(|s| {
        let part = |part| s.spawn(move || <[PathBuf]>::iter(part).filter_map(read).collect::<Vec<_>>());
        let jobs: Vec<_> = dirs.chunks(chunk).map(part).collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap_or_default()).collect()
    });
    known.take(&found);
    let found: Vec<Mod> = found.into_iter().map(|(m, _)| m).collect();
    (categories(mods, game, favorites, &found), found)
}

fn categories(mods: &Path, game: Game, favorites: &Favorites, found: &[Mod]) -> Vec<Category> {
    let mut count = HashMap::<&str, (usize, usize)>::new();
    for m in found {
        let (all, active) = count.entry(&m.category).or_default();
        *all += 1;
        *active += usize::from(m.active);
    }
    let category = |path: PathBuf| {
        let name = fsx::name_of(&path);
        let (count, active) = count.get(&*name).copied().unwrap_or_default();
        let files = Files::of(&path).unwrap_or(Files(Vec::new()));
        let tile = files.image("catmini", &["webp", "jpg"]);
        Category {
            count,
            active,
            favorite: Favorites::has(&favorites.favorite_categories, game, &name),
            icon: files.image("gbicon", &["webp", "png"]).or_else(|| tile.clone()),
            tile,
            tile_wide: files.image("catmini-wide", &["webp", "jpg"]),
            name,
            path,
        }
    };
    fsx::subdirs(mods).into_iter().map(category).collect()
}

/// `folder`, or that with `_duplicate` behind it if it is taken.
fn free_name(folder: &str, taken: impl Fn(&str) -> bool) -> String {
    let more = (1..).map(|n| if n == 1 { format!("{folder}_duplicate") } else { format!("{folder}_duplicate{n}") });
    std::iter::once(folder.to_owned()).chain(more).find(|n| !taken(n)).expect("endless")
}

/// Whether `category` has a mod of that name, switched on or off.
fn has_mod(category: &Path, name: &str) -> bool {
    fsx::subdirs(category).iter().any(|d| eq_ci(clean_name(&fsx::name_of(d)), name))
}

/// Writes down that the mod was in use today, for those who want to tidy up.
fn note_use(dir: &Path) {
    let today = modjson::today();
    let set = ModJson::path(dir).is_file().then(|| {
        ModJson::edit(dir, |j| {
            let new = j.text("dateUsed") != today;
            j.set("dateUsed", today);
            new
        })
    });
    if let Some(Err(e)) = set {
        log::warn!("{}: {e}", dir.display());
    }
}

/// Renames the folder to its active or inactive form; returns the new path.
pub fn set_active(path: &Path, on: bool) -> Result<PathBuf> {
    let folder = fsx::name_of(path);
    if is_disabled(&folder) != on {
        return Ok(path.to_path_buf());
    }
    let parent = path.parent().ok_or_else(|| Error::msg("not a mod folder"))?;
    let wanted = if on {
        let name = clean_name(&folder);
        // "DISABLED" without an underscore, written by other tools.
        let rest = if is_disabled(name) { name[8..].trim_start_matches([' ', '-', '_']) } else { name };
        if rest.is_empty() {
            return Err(Error::msg(format!("\"{folder}\" has no name besides the prefix")));
        }
        rest.to_owned()
    } else {
        format!("{DISABLED}{folder}")
    };
    let target = parent.join(free_name(&wanted, |n| parent.join(n).exists()));
    fsx::move_dir(path, &target)?;
    note_use(&target);
    Ok(target)
}

/// Active mods that share a category with `target`. `Other` never conflicts.
pub fn conflicts<'a>(mods: &'a [Mod], target: &Mod, excluded: &[String]) -> Vec<&'a Mod> {
    if eq_ci(&target.category, "Other") || contains_ci(excluded, &target.category) {
        return Vec::new();
    }
    mods.iter().filter(|m| m.active && m.category == target.category && m.path != target.path).collect()
}

/// What switching many mods at once came to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Switched {
    pub count: usize,
    /// Mods whose folder could not be renamed, by name.
    pub failed: Vec<String>,
}

impl Switched {
    /// Switches one mod; true if it is that way now.
    fn set(&mut self, dir: &Path, on: bool) -> bool {
        let result = set_active(dir, on);
        if let Err(e) = &result {
            log::warn!("{}: {e}", dir.display());
            self.failed.push(clean_name(&fsx::name_of(dir)).to_owned());
        }
        result.is_ok()
    }
}

/// The categories of the library except `excluded`, each with its mods.
fn mods_by_category(mods: &Path, excluded: &[String]) -> impl Iterator<Item = Vec<PathBuf>> {
    fsx::subdirs(mods).into_iter().filter(|c| !contains_ci(excluded, &fsx::name_of(c))).map(|c| fsx::subdirs(&c))
}

fn is_on(dir: &Path) -> bool {
    !is_disabled(&fsx::name_of(dir))
}

/// Turns every mod off except in `excluded` categories.
pub fn deactivate_all(mods: &Path, excluded: &[String]) -> Switched {
    let mut out = Switched::default();
    for dir in mods_by_category(mods, excluded).flatten().filter(|d| is_on(d)) {
        out.count += usize::from(out.set(&dir, false));
    }
    out
}

/// Picks one random mod per category and turns the others off.
pub fn shuffle(mods: &Path, excluded: &[String]) -> Switched {
    let mut out = Switched::default();
    for all in mods_by_category(mods, excluded) {
        let Some(pick) = all.choose(&mut rand::rng()) else { continue };
        let mut others_off = true;
        for d in all.iter().filter(|d| *d != pick && is_on(d)) {
            others_off &= out.set(d, false);
        }
        // One that is stuck stays the active one, rather than two at once.
        if others_off && (is_on(pick) || out.set(pick, true)) {
            out.count += 1;
        } else if is_on(pick) {
            out.set(pick, false);
        }
    }
    out
}

pub fn move_to_category(m: &Mod, mods: &Path, category: &str) -> Result<PathBuf> {
    let target = mods.join(category);
    if !target.is_dir() {
        return Err(Error::msg(format!("category \"{category}\" does not exist")));
    }
    let path = target.join(free_name(&m.folder, |n| has_mod(&target, clean_name(n))));
    fsx::move_dir(&m.path, &path)?;
    Ok(path)
}

/// Renames a mod, keeping it on or off. Two mods of a category cannot have
/// one name, not even if one of them is off.
pub fn rename_mod(m: &Mod, name: &str) -> Result<PathBuf> {
    if !eq_ci(name, &m.name) && m.path.parent().is_some_and(|c| has_mod(c, name)) {
        return Err(Error::Exists(name.to_owned()));
    }
    let folder = if m.active { name.to_owned() } else { format!("{DISABLED}{name}") };
    rename(&m.path, name, &folder)
}

pub fn rename_category(path: &Path, name: &str) -> Result<PathBuf> {
    if !eq_ci(name, &fsx::name_of(path)) && path.with_file_name(name).exists() {
        return Err(Error::Exists(name.to_owned()));
    }
    rename(path, name, name)
}

fn rename(path: &Path, name: &str, folder: &str) -> Result<PathBuf> {
    if !fsx::is_valid_name(name) {
        return Err(Error::msg(format!("\"{name}\" is not a valid folder name")));
    }
    let target = path.with_file_name(folder);
    fsx::move_dir(path, &target)?;
    Ok(target)
}

pub fn delete(path: &Path) -> Result<()> {
    platform::trash(path)
}

pub fn create_category(mods: &Path, name: &str) -> Result<()> {
    if !fsx::is_valid_name(name) {
        return Err(Error::msg(format!("\"{name}\" is not a valid folder name")));
    }
    let dir = mods.join(name);
    if dir.exists() {
        return Err(Error::Exists(name.to_owned()));
    }
    std::fs::create_dir_all(&dir).at(dir)
}

/// Removes fields no part of the manager reads. Returns `(changed, seen)`.
pub fn clean_mod_json(mods: &Path) -> (usize, usize) {
    let (mut changed, mut seen) = (0, 0);
    for dir in fsx::mod_dirs(mods) {
        let Ok(mut json) = ModJson::load(&dir) else { continue };
        seen += 1;
        let before = json.map.len();
        json.map.retain(|k, _| crate::modjson::KNOWN_FIELDS.contains(&k.as_str()));
        if json.map.len() != before && json.save(&dir).is_ok() {
            changed += 1;
        }
    }
    (changed, seen)
}

// ---- What the grid shows ----

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum View {
    #[default]
    All,
    Categories,
    Category(String),
    Active,
    Favorites,
    Broken,
    Outdated,
    Gone,
    NoPreview,
    Duplicates,
    Tag(String),
}

/// Views as `LastSelectedCategory` stores them, beside the names of
/// categories.
const STORED: [(View, &str); 8] = [
    (View::Categories, "Categories"),
    (View::Active, "Active"),
    (View::Favorites, "Favorites"),
    (View::Broken, "Broken"),
    (View::Outdated, "Outdated"),
    (View::Gone, "GoneFromGameBanana"),
    (View::NoPreview, "NoPreviews"),
    (View::Duplicates, "Duplicates"),
];

impl View {
    pub fn stored(&self) -> Option<String> {
        match self {
            View::Category(name) => Some(name.clone()),
            View::Tag(tag) => Some(format!("#{tag}")),
            view => STORED.iter().find(|(v, _)| v == view).map(|(_, name)| (*name).to_owned()),
        }
    }

    /// The view stored as `name`. A category of that name comes first.
    pub fn from_stored(name: &str, categories: &[Category]) -> Option<View> {
        if let Some(tag) = name.strip_prefix('#') {
            return Some(View::Tag(tag.to_owned()));
        }
        let category = categories.iter().find(|c| eq_ci(&c.name, name)).map(|c| View::Category(c.name.clone()));
        category.or_else(|| STORED.into_iter().find(|(_, n)| eq_ci(n, name)).map(|(view, _)| view))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Sort {
    #[default]
    NameAz,
    NameZa,
    CategoryAz,
    CategoryZa,
    CheckedNewest,
    CheckedOldest,
    UpdatedNewest,
    UpdatedOldest,
    Largest,
    LongestUnused,
    ActiveFirst,
    InactiveFirst,
}

#[derive(Clone, Debug, Default)]
pub struct Query {
    pub view: View,
    /// Looks through the whole library, whatever the view.
    pub search: String,
    pub sort: Sort,
    pub hide_broken: bool,
    pub hide_nsfw: bool,
    pub active_to_top: bool,
    /// Sorts by `sort` alone, as a table does: favorites and active mods stay
    /// in line.
    pub plain: bool,
}

/// `Name_2` and `Name` are copies of each other: splits off the number.
fn copy_number(folder: &str) -> (&str, i64) {
    let clean = clean_name(folder);
    clean
        .rsplit_once('_')
        .and_then(|(base, n)| (!base.is_empty()).then_some((base, n.parse().ok()?)))
        .unwrap_or((clean, -1))
}

/// The page a mod comes from: the number GameBanana gave it, or the address
/// without what two of the same page can differ in.
#[derive(PartialEq)]
enum Page {
    GameBanana(String, u64),
    Other(String),
}

fn page_of(url: &str) -> Option<Page> {
    let url = modjson::web_address(url)?;
    if let Some((kind, id)) = crate::gamebanana::parse_url(&url) {
        return Some(Page::GameBanana(kind, id));
    }
    let (_, rest) = url.split_once("://")?;
    Some(Page::Other(rest.trim_start_matches("www.").trim_end_matches('/').to_lowercase()))
}

/// Indices into `mods` of what a view shows, in order. The count in a badge
/// is the length of this list, so both always agree.
pub fn query(mods: &[Mod], q: &Query) -> Vec<usize> {
    // Words that start with # are tags, the rest is one text.
    let search = q.search.trim().to_lowercase();
    let (tags, words): (Vec<&str>, Vec<&str>) = search.split_whitespace().partition(|w| w.starts_with('#'));
    let tags: Vec<&str> = tags.into_iter().map(|t| &t[1..]).filter(|t| !t.is_empty()).collect();
    let needle = if search.contains('#') { words.join(" ") } else { search.clone() };
    let tagged = |m: &Mod| tags.iter().all(|t| m.tags.iter().any(|own| own.to_lowercase().starts_with(t)));
    let has = |t: &String| t.to_lowercase().contains(&needle);
    // Most addresses have "gamebanana" in them, so only what looks like a part
    // of one is looked for there.
    let address = needle.contains(['.', '/']) || needle.bytes().all(|b| b.is_ascii_digit());
    let shows = |m: &Mod| match &q.view {
        _ if !search.is_empty() => {
            let texts = [&m.name, &m.author, &m.category, &m.note].into_iter();
            tagged(m) && (texts.chain(&m.tags).any(has) || address && has(&m.url))
        }
        View::All | View::Categories | View::Duplicates => true,
        View::Category(c) => eq_ci(&m.category, c),
        View::Active => m.active,
        View::Favorites => m.favorite,
        View::Broken => m.broken,
        View::Outdated => m.outdated,
        // Neither has a page to go back to.
        View::Gone => m.gone || crate::modjson::web_address(&m.url).is_none(),
        View::NoPreview => m.tile.is_none() && m.tile_wide.is_none(),
        View::Tag(t) => contains_ci(&m.tags, t),
    };
    let hidden = |m: &Mod| q.hide_broken && m.broken && q.view != View::Broken || q.hide_nsfw && m.nsfw;
    let mut out: Vec<usize> = (0..mods.len()).filter(|&i| !hidden(&mods[i]) && shows(&mods[i])).collect();
    if q.view == View::Duplicates && search.is_empty() {
        let key = |i: usize| (mods[i].category.to_lowercase(), copy_number(&mods[i].folder).0.to_lowercase());
        let mut groups = std::collections::BTreeMap::<_, Vec<usize>>::new();
        for i in out {
            groups.entry(key(i)).or_default().push(i);
        }
        return groups
            .into_values()
            .flat_map(|mut g| {
                g.sort_by_key(|&i| copy_number(&mods[i].folder).1);
                let pages: Vec<Option<Page>> = g.iter().map(|&i| page_of(&mods[i].url)).collect();
                // Two pages, two mods. One without a page may be a copy of any.
                let same = |a: usize, b: usize| a != b && (pages[a].is_none() || pages[b].is_none() || pages[a] == pages[b]);
                let n = g.len();
                (0..n).filter(|&a| (0..n).any(|b| same(a, b))).map(|a| g[a]).collect::<Vec<_>>()
            })
            .collect();
    }
    out.sort_by(|&a, &b| {
        let (a, b) = (&mods[a], &mods[b]);
        let name = || a.name.to_lowercase().cmp(&b.name.to_lowercase());
        let category = || a.category.to_lowercase().cmp(&b.category.to_lowercase());
        let first = |on: bool, a: bool, b: bool| if on { b.cmp(&a) } else { std::cmp::Ordering::Equal };
        // Sorting by state is the order of the states already.
        let by_state = match q.sort {
            Sort::ActiveFirst => first(true, a.active, b.active),
            Sort::InactiveFirst => first(true, b.active, a.active),
            _ => first(q.active_to_top && !q.plain, a.active, b.active),
        };
        by_state.then(first(!q.plain, a.favorite, b.favorite)).then_with(|| match q.sort {
            Sort::NameAz | Sort::ActiveFirst | Sort::InactiveFirst => name(),
            Sort::NameZa => name().reverse(),
            Sort::CategoryAz => category().then_with(name),
            Sort::CategoryZa => category().reverse().then_with(name),
            Sort::CheckedNewest => b.checked.cmp(&a.checked).then_with(name),
            Sort::CheckedOldest => a.checked.cmp(&b.checked).then_with(name),
            Sort::UpdatedNewest => b.updated.cmp(&a.updated).then_with(name),
            Sort::UpdatedOldest => a.updated.cmp(&b.updated).then_with(name),
            Sort::Largest => b.size.cmp(&a.size).then_with(name),
            // Those that are on are in use now.
            Sort::LongestUnused => a.active.cmp(&b.active).then(a.touched().cmp(&b.touched())).then_with(name),
        })
    });
    out
}

/// All tags with the number of mods that have them, by name.
pub fn tags<'a>(mods: impl IntoIterator<Item = &'a Mod>) -> Vec<(String, usize)> {
    let mut all = std::collections::BTreeMap::<String, (String, usize)>::new();
    for t in mods.into_iter().flat_map(|m| &m.tags) {
        all.entry(t.to_lowercase()).or_insert_with(|| (t.clone(), 0)).1 += 1;
    }
    all.into_values().collect()
}

/// Preview pictures of a mod in display order.
pub fn previews(dir: &Path) -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = fsx::files(dir)
        .into_iter()
        .filter(|p| {
            let stem = fsx::stem_lower(p);
            stem.starts_with("preview") && !stem.ends_with("_original") && crate::images::is_image(p)
        })
        .collect();
    list.sort_by_key(|p| (crate::images::preview_order(p), fsx::name_of(p)));
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> (tempfile::TempDir, PathBuf) {
        let t = tempfile::tempdir().unwrap();
        let mods = t.path().join("Mods");
        for d in ["Raiden/Casual", "Raiden/DISABLED_Red", "Raiden/DISABLED_Red_2", "Nahida/DISABLED_Leaf", "Other/A", "Other/B"] {
            std::fs::create_dir_all(mods.join(d)).unwrap();
        }
        (t, mods)
    }

    fn load(mods: &Path) -> Vec<Mod> {
        scan(mods, Game::Genshin, &Favorites::default(), &mut Known::default()).1
    }

    #[test]
    fn longest_unused_come_first() {
        let day = |d: &str| modjson::parse_date(d);
        let m = |name: &str, active, used, updated| Mod { name: name.into(), active, used: day(used), updated: day(updated), ..Default::default() };
        let mods = [
            m("on", true, "2026-01-01", "2020-01-01"),
            m("used", false, "2026-05-01", "2020-01-01"),
            m("installed", false, "", "2025-01-01"),
            m("unknown", false, "", ""),
        ];
        let got = query(&mods, &Query { sort: Sort::LongestUnused, ..Default::default() });
        assert_eq!(got, [3, 2, 1, 0]);
    }

    #[test]
    fn switching_notes_the_day() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Amber/DISABLED_Red");
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("mod.json"), r#"{"author":"a"}"#).unwrap();
        let on = set_active(&path, true).unwrap();
        let json = ModJson::load(&on).unwrap();
        assert_eq!((json.text("dateUsed"), json.text("author")), (&*modjson::today(), "a"));
        // Without the file it gets none.
        std::fs::remove_file(on.join("mod.json")).unwrap();
        assert!(!set_active(&on, false).unwrap().join("mod.json").exists());
    }

    #[test]
    fn activation_renames_folders_and_never_overwrites() {
        let (_t, mods) = library();
        let p = set_active(&mods.join("Raiden/DISABLED_Red"), true).unwrap();
        assert!(p.ends_with("Raiden/Red") && p.is_dir());
        std::fs::create_dir(mods.join("Raiden/DISABLED_Red")).unwrap();
        let p = set_active(&p, false).unwrap();
        assert_eq!(fsx::name_of(&p), "DISABLED_Red_duplicate");
    }

    #[test]
    fn a_damaged_mod_json_does_not_hide_the_mod() {
        let (_t, mods) = library();
        std::fs::write(mods.join("Other/A/mod.json"), "{oops").unwrap();
        assert!(load(&mods).iter().any(|m| m.name == "A"));
        assert_eq!(std::fs::read_to_string(mods.join("Other/A/mod.json")).unwrap(), "{oops");
    }

    #[test]
    fn a_scan_sees_what_changed_since_the_last() {
        let (_t, mods) = library();
        let (a, b) = (mods.join("Other/A"), mods.join("Other/B"));
        let write = |dir: &Path, author: &str, age: u64| {
            let path = dir.join(modjson::FILE);
            std::fs::write(&path, format!("{{\"author\": \"{author}\"}}")).unwrap();
            let time = SystemTime::now() - std::time::Duration::from_secs(age);
            std::fs::File::options().append(true).open(path).unwrap().set_modified(time).unwrap();
        };
        let mut known = Known::default();
        let mut scan = |favorites: &Favorites| scan(&mods, Game::Genshin, favorites, &mut known).1;
        let find = |all: &[Mod], name: &str| all.iter().find(|m| m.name == name).unwrap().clone();
        write(&a, "one", 100);
        write(&b, "one", 0);
        assert_eq!(find(&scan(&Favorites::default()), "A").author, "one");
        write(&a, "two", 50);
        // As long as before and as new, and yet another.
        write(&b, "two", 0);
        std::fs::write(a.join("minitile.webp"), "").unwrap();
        let mut favorites = Favorites::default();
        favorites.favorite_mods.entry("GIMI".into()).or_default().push("Other|A".into());
        let all = scan(&favorites);
        let (a, b) = (find(&all, "A"), find(&all, "B"));
        assert_eq!((&*a.author, &*b.author, a.tile.is_some(), a.favorite), ("two", "two", true, true));
        // What is not read again still has the present stars and pictures.
        let a = find(&scan(&Favorites::default()), "A");
        assert_eq!((&*a.author, a.tile.is_some(), a.favorite), ("two", true, false));
    }

    #[test]
    fn the_next_start_knows_the_library() {
        let (t, mods) = library();
        let file = t.path().join("Library.json");
        let dir = mods.join("Other/A");
        let json = dir.join(modjson::FILE);
        let old = SystemTime::now() - std::time::Duration::from_secs(100);
        let write = |text: &str| {
            std::fs::write(&json, text).unwrap();
            std::fs::File::options().append(true).open(&json).unwrap().set_modified(old).unwrap();
        };
        let author = |known: &mut Known| {
            let all = scan(&mods, Game::Genshin, &Favorites::default(), known).1;
            all.into_iter().find(|m| m.path == dir).unwrap().author
        };
        write(r#"{"author": "one"}"#);
        let mut known = Known::load(&file);
        assert_eq!(author(&mut known), "one");
        known.save(&file).unwrap();
        // The same time and size: only what was saved can say "one".
        write(r#"{"author": "two"}"#);
        let mut known = Known::load(&file);
        assert_eq!(author(&mut known), "one");
        assert!(!known.changed);
        std::fs::write(&file, "[\"4.0.0\", 3").unwrap();
        assert_eq!(author(&mut Known::load(&file)), "two");
    }

    #[test]
    fn conflicts_skip_other_and_excluded() {
        let (_t, mods) = library();
        let all = load(&mods);
        let red = all.iter().find(|m| m.name == "Red").unwrap();
        assert_eq!(conflicts(&all, red, &[]).len(), 1);
        assert!(conflicts(&all, red, &["raiden".into()]).is_empty());
        let a = all.iter().find(|m| m.name == "A").unwrap();
        assert!(conflicts(&all, a, &[]).is_empty());
    }

    #[test]
    fn shuffle_leaves_one_active_per_category() {
        let (_t, mods) = library();
        assert_eq!(shuffle(&mods, &["Other".into()]), Switched { count: 2, failed: vec![] });
        let all = load(&mods);
        let active = |c: &str| all.iter().filter(|m| m.category == c && m.active).count();
        assert_eq!((active("Raiden"), active("Nahida"), active("Other")), (1, 1, 2));
        assert_eq!(deactivate_all(&mods, &[]).count, 4);
    }

    #[test]
    fn one_folder_that_is_stuck_does_not_stop_the_rest() {
        let (_t, mods) = library();
        // "DISABLED_" alone cannot be switched on: it has no name.
        for d in ["Raiden/Casual", "Raiden/DISABLED_Red", "Raiden/DISABLED_Red_2", "Nahida/DISABLED_Leaf"] {
            std::fs::remove_dir(mods.join(d)).unwrap();
        }
        std::fs::create_dir(mods.join("Nahida/DISABLED_")).unwrap();
        let done = shuffle(&mods, &[]);
        assert_eq!((done.count, done.failed.len()), (1, 1));
        assert_eq!(load(&mods).iter().filter(|m| m.active).count(), 1);
    }

    #[test]
    fn a_name_is_taken_on_or_off() {
        let (_t, mods) = library();
        let all = load(&mods);
        let casual = all.iter().find(|m| m.name == "Casual").unwrap();
        assert!(matches!(rename_mod(casual, "red"), Err(Error::Exists(_))));
        assert!(matches!(create_category(&mods, "Nahida"), Err(Error::Exists(_))));
        // Moved beside one of its name, it gets another.
        std::fs::create_dir(mods.join("Nahida/DISABLED_Casual")).unwrap();
        assert!(move_to_category(casual, &mods, "Nahida").unwrap().ends_with("Nahida/Casual_duplicate"));
    }

    #[test]
    fn views() {
        let (_t, mods) = library();
        let mut all = load(&mods);
        all[0].nsfw = true;
        let q = |view| Query { view, hide_nsfw: true, active_to_top: true, ..Default::default() };
        assert_eq!(query(&all, &q(View::All)).len(), 5);
        assert_eq!(query(&all, &q(View::Duplicates)).len(), 2);
        let first = query(&all, &q(View::All))[0];
        assert!(all[first].active);
        // The search does not stop at the view, and knows addresses.
        all[3].url = "https://gamebanana.com/mods/77".into();
        for (search, found) in [("mods/77", 1), ("77", 1), ("banana", 0)] {
            assert_eq!(query(&all, &Query { search: search.into(), ..q(View::Active) }).len(), found, "{search}");
        }
    }

    #[test]
    fn copies_have_the_same_name_and_not_two_pages() {
        fn copies<'a>(list: &[(&'a str, &str)]) -> Vec<&'a str> {
            let of = |(folder, url): &(&str, &str)| Mod { folder: (*folder).into(), url: (*url).into(), ..Default::default() };
            let mods: Vec<Mod> = list.iter().map(of).collect();
            let q = Query { view: View::Duplicates, ..Default::default() };
            query(&mods, &q).into_iter().map(|i| list[i].0).collect()
        }
        let [one, two] = ["https://gamebanana.com/mods/1", "https://gamebanana.com/mods/2"];
        assert_eq!(copies(&[("Red", one), ("DISABLED_Red_1", two)]), [""; 0]);
        assert_eq!(copies(&[("Red", one), ("DISABLED_Red_1", "http://www.gamebanana.com/mods/1?tab=files")]).len(), 2);
        // Without both addresses the name alone counts.
        for (a, b) in [("", ""), (one, ""), ("https://", two)] {
            assert_eq!(copies(&[("Red", a), ("DISABLED_Red_1", b)]).len(), 2, "{a} {b}");
        }
        assert_eq!(copies(&[("Red", one), ("Red_1", two), ("Red_2", one)]), ["Red", "Red_2"]);
        assert_eq!(copies(&[("Red", "https://a.example/x/"), ("Red_1", "a.example/X"), ("Red_2", "b.example/x")]), ["Red", "Red_1"]);
        assert_eq!(copies(&[("Red", one), ("Blue_1", one)]), [""; 0]);
    }

    #[test]
    fn sorting_by_state_and_in_a_table() {
        let m = |name: &str, active, favorite| Mod { name: name.into(), active, favorite, ..Default::default() };
        let mods = [m("a", false, false), m("b", true, false), m("c", false, true), m("d", true, true)];
        let order = |sort, plain| {
            let q = Query { sort, plain, active_to_top: true, ..Default::default() };
            query(&mods, &q).into_iter().map(|i| mods[i].name.as_str()).collect::<String>()
        };
        assert_eq!(order(Sort::NameAz, false), "dbca");
        assert_eq!(order(Sort::InactiveFirst, false), "cadb");
        assert_eq!(order(Sort::ActiveFirst, false), "dbca");
        assert_eq!(order(Sort::NameZa, true), "dcba");
        assert_eq!(order(Sort::InactiveFirst, true), "acbd");
    }

    #[test]
    fn views_are_stored_as_the_old_version_did() {
        let c = |name: &str| Category { name: name.into(), ..Default::default() };
        assert_eq!(View::Outdated.stored().as_deref(), Some("Outdated"));
        assert_eq!(View::from_stored("Outdated", &[c("Raiden")]), Some(View::Outdated));
        assert_eq!(View::from_stored("raiden", &[c("Raiden")]), Some(View::Category("Raiden".into())));
        assert_eq!(View::from_stored("Active", &[c("Active")]), Some(View::Category("Active".into())));
        assert_eq!((View::All.stored(), View::from_stored("gone", &[])), (None, None));
    }
}
