//! What is done to several mods at once, their tags, the room they take, and
//! presets that go to somebody else.

use std::collections::HashSet;

use super::*;
use crate::fsx::eq_ci;
use crate::library::Switched;
use crate::presets::{Shared, SharedMod};

/// A preset of somebody else, compared with the library.
#[derive(Clone, Debug)]
pub struct Import {
    pub shared: Shared,
    /// Mods that are here already.
    pub have: usize,
    /// Those GameBanana has.
    pub missing: Vec<(u64, SharedMod)>,
    /// Names of those that came from elsewhere.
    pub lost: Vec<String>,
}

impl Engine {
    fn find_all(&self, paths: &[PathBuf]) -> Vec<Mod> {
        paths.iter().filter_map(|p| self.find(p).ok()).collect()
    }

    /// Switches several mods. Others that are on in their categories go off
    /// if the settings say so; otherwise it takes `force`, as with
    /// [`Engine::toggle`]. Those in `paths` may share a category.
    pub fn switch_mods(&self, paths: &[PathBuf], on: bool, force: bool) -> Result<Switched> {
        let _files = self.0.files.lock();
        let mods = self.find_all(paths);
        let own: HashSet<&Path> = mods.iter().map(|m| &*m.path).collect();
        let (lib, s) = (self.library(), self.settings());
        let mut rivals: Vec<&Mod> = Vec::new();
        if on && !force {
            let excluded = self.excluded(CategoryList::ConflictExcluded);
            let mut done = HashSet::new();
            for m in mods.iter().filter(|m| !m.active && done.insert(&m.category)) {
                rivals.extend(library::conflicts(&lib.mods, m, &excluded).into_iter().filter(|r| !own.contains(&*r.path)));
            }
        }
        if !s.auto_deactivate_conflicting_mods {
            if !rivals.is_empty() && !s.dont_ask_category_conflict_again {
                let mut categories: Vec<String> = rivals.iter().map(|m| m.category.clone()).collect();
                categories.dedup();
                let active = rivals.iter().map(|m| m.name.clone()).collect();
                return Err(Error::Conflict { category: categories.join(", "), active });
            }
            rivals.clear();
        }
        let mut out = Switched::default();
        let mut changes = Vec::new();
        let todo = rivals.into_iter().map(|m| (m, false)).chain(mods.iter().map(|m| (m, on)));
        for (m, on) in todo.filter(|(m, on)| m.active != *on) {
            match library::set_active(&m.path, on) {
                Ok(new) => {
                    out.count += usize::from(own.contains(&*m.path));
                    changes.push((m.path.clone(), Some(new)));
                }
                Err(e) => {
                    log::warn!("{}: {e}", m.path.display());
                    out.failed.push(m.name.clone());
                }
            }
        }
        log::info!("switched {} mods {}", out.count, if on { "on" } else { "off" });
        self.patch_all(&changes);
        self.mods_changed();
        Ok(out)
    }

    /// Moves several mods into a category.
    pub fn move_mods(&self, paths: &[PathBuf], category: &str) -> Result<Switched> {
        let _files = self.0.files.lock();
        let (_, dir) = self.need_mods_dir()?;
        let mut out = Switched::default();
        let (mut changes, mut keys) = (Vec::new(), HashMap::new());
        for m in self.find_all(paths).into_iter().filter(|m| !eq_ci(&m.category, category)) {
            match library::move_to_category(&m, &dir, category) {
                Ok(new) => {
                    out.count += 1;
                    let name = fsx::name_of(&new);
                    keys.insert(m.key().to_lowercase(), format!("{category}|{}", library::clean_name(&name)));
                    changes.push((m.path, Some(new)));
                }
                Err(e) => {
                    log::warn!("{}: {e}", m.path.display());
                    out.failed.push(m.name);
                }
            }
        }
        log::info!("moved {} mods to {category}", out.count);
        self.follow_all(|key| keys.get(&key.to_lowercase()).cloned());
        self.patch_all(&changes);
        Ok(out)
    }

    /// Puts several mods into the recycle bin.
    pub fn delete_mods(&self, paths: &[PathBuf]) -> Result<Switched> {
        let _files = self.0.files.lock();
        let mut out = Switched::default();
        let mut changes = Vec::new();
        for m in self.find_all(paths) {
            match library::delete(&m.path) {
                Ok(()) => {
                    out.count += 1;
                    changes.push((m.path, None));
                }
                Err(e) => {
                    log::warn!("{}: {e}", m.path.display());
                    out.failed.push(m.name);
                }
            }
        }
        log::info!("deleted {} mods", out.count);
        self.patch_all(&changes);
        Ok(out)
    }

    // ---- Tags ----

    /// Puts a tag on mods, or takes it off. One the library has already keeps
    /// its spelling.
    pub fn tag_mods(&self, paths: &[PathBuf], tag: &str, on: bool) -> Result<()> {
        let tag = tag.trim().trim_start_matches('#').trim();
        if tag.is_empty() {
            return Ok(());
        }
        let known = library::tags(&self.library().mods);
        let tag = known.iter().find(|(t, _)| eq_ci(t, tag)).map_or(tag, |(t, _)| t).to_owned();
        let _files = self.0.files.lock();
        let mut changes = Vec::new();
        let mut result = Ok(());
        for p in paths {
            let p = self.now_at(p);
            match ModJson::edit(&p, |j| j.set_tag(&tag, on)) {
                Ok(true) => changes.push((p.clone(), Some(p))),
                Ok(false) => {}
                Err(e) => result = Err(e),
            }
        }
        self.patch_all(&changes);
        result
    }

    // ---- Room on the disk ----

    /// Reads the library, and measures every mod again.
    pub fn reload_all(&self) {
        self.0.known.lock().forget_sizes();
        self.reload();
    }

    /// Measures the mods whose size is not known. It takes a while, so it
    /// runs in the background.
    pub fn measure(&self) {
        const AT_ONCE: Duration = Duration::from_secs(1);
        // Once the library was read again there may be other mods in the same
        // folders, so it starts over with what is still not known.
        'read: loop {
            let scan = self.0.scans.load(Ordering::SeqCst);
            let lib = self.library();
            let (mut sizes, mut since) = (HashMap::new(), Instant::now());
            for m in lib.mods.iter().filter(|m| m.size == 0) {
                {
                    // Windows does not rename or delete a folder while it is read.
                    let _files = self.0.files.lock();
                    if self.game() != lib.game {
                        return;
                    }
                    let at = self.now_at(&m.path);
                    if at.is_dir() {
                        // Never 0, which stands for "not known".
                        let size = fsx::size_of(&at).max(1);
                        sizes.insert(at, size);
                    }
                }
                if since.elapsed() > AT_ONCE {
                    if !self.take_sizes(scan, &std::mem::take(&mut sizes)) {
                        continue 'read;
                    }
                    since = Instant::now();
                }
            }
            if self.take_sizes(scan, &sizes) {
                return;
            }
        }
    }

    /// False if the library was read again since `scan`: they may be wrong.
    fn take_sizes(&self, scan: u64, sizes: &HashMap<PathBuf, u64>) -> bool {
        // Held while the library is read.
        let mut known = self.0.known.lock();
        if self.0.scans.load(Ordering::SeqCst) != scan {
            return false;
        }
        if sizes.is_empty() {
            return true;
        }
        known.set_sizes(sizes);
        if let Err(e) = known.save(&self.0.paths.settings("Library.json")) {
            log::warn!("{e}");
        }
        {
            let mut lock = self.0.library.write();
            let mut lib = (**lock).clone();
            for m in &mut lib.mods {
                if let Some(size) = sizes.get(&m.path) {
                    m.size = *size;
                }
            }
            *lock = Arc::new(lib);
        }
        drop(known);
        log::debug!("measured {} mods", sizes.len());
        self.changed();
        true
    }

    /// Bytes that are free on the disk of the mods, and all it has.
    pub fn disk(&self) -> Option<(u64, u64)> {
        let dir = self.mods_dir()?;
        dir.ancestors().find(|d| d.is_dir()).and_then(platform::disk)
    }

    // ---- Presets of others ----

    /// Writes a preset as one file for somebody else, with the pages of its
    /// mods. Returns the names of those that have none.
    pub fn export_preset(&self, name: &str, to: &Path) -> Result<Vec<String>> {
        let (game, _) = self.need_mods_dir()?;
        let on: HashSet<String> = presets::read(&self.0.paths, game, name)?
            .into_iter()
            .filter(|(_, on)| *on)
            .map(|(key, _)| key.to_lowercase())
            .collect();
        let lib = self.library();
        let mods: Vec<SharedMod> = lib
            .mods
            .iter()
            .filter(|m| on.contains(&m.key().to_lowercase()))
            .map(|m| SharedMod {
                name: m.name.clone(),
                category: m.category.clone(),
                author: m.author.clone(),
                url: m.url.clone(),
                files: ModJson::load(&m.path).map(|j| j.texts("gbFiles")).unwrap_or_default(),
            })
            .collect();
        let lost = mods.iter().filter(|m| m.id().is_none()).map(|m| m.name.clone()).collect();
        presets::write_shared(to, &Shared { flairx: 1, game: game.tag().into(), name: name.into(), mods })?;
        log::info!("exported the preset {name}");
        Ok(lost)
    }

    /// Reads such a file and says what of it is here.
    pub fn read_shared(&self, file: &Path) -> Result<Import> {
        let l = self.lang();
        let shared = presets::read_shared(file).map_err(|e| {
            log::warn!("{}: {e}", file.display());
            Error::msg(l.format("presets.no_file", &[&fsx::name_of(file)]))
        })?;
        let theirs = Game::ALL.into_iter().find(|g| g.tag() == shared.game);
        if theirs != self.game() {
            let title = theirs.map_or(shared.game.as_str(), |g| g.title());
            return Err(Error::msg(l.format("presets.other_game", &[&title])));
        }
        let lib = self.library();
        let (mut have, mut missing, mut lost) = (0, Vec::new(), Vec::new());
        for m in &shared.mods {
            match m.id() {
                _ if m.find(&lib.mods).is_some() => have += 1,
                Some(id) if missing.iter().any(|(i, _)| *i == id) => {}
                Some(id) => missing.push((id, m.clone())),
                None => lost.push(m.name.clone()),
            }
        }
        Ok(Import { shared, have, missing, lost })
    }

    /// Saves the preset of somebody else once the jobs before this one, which
    /// bring its mods, are done.
    pub fn take_shared(&self, shared: Shared) {
        self.take_shared_in(self.place(), shared);
    }

    pub(super) fn take_shared_in(&self, place: Place, shared: Shared) {
        let title = self.lang().format("presets.import", &[&shared.name]);
        let task = Task::Preset(shared.clone());
        let of = place.as_ref().ok().map(|(game, _)| *game);
        let id = self.job_in(place, &title, &format!("preset:{}", shared.name), move |e, _, game, dir| {
            let lib = e.library_of(game, dir);
            let excluded = e.settings().list(CategoryList::ShuffleExcluded, game).to_vec();
            // As with one that is saved here, all other mods are off in it.
            let mut preset: presets::Preset = lib
                .mods
                .iter()
                .filter(|m| !fsx::contains_ci(&excluded, &m.category))
                .map(|m| (m.key(), false))
                .collect();
            let found: Vec<String> = shared.mods.iter().filter_map(|m| Some(m.find(&lib.mods)?.key())).collect();
            for key in &found {
                preset.insert(key.clone(), true);
            }
            let name = presets::write_new(&e.0.paths, game, &shared.name, &preset)?;
            e.changed();
            Ok(e.lang().format("presets.imported", &[&name, &found.len(), &shared.mods.len()]))
        });
        self.keep(id, of, task);
    }
}
