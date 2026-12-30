//! The library: mods, categories, favorites and presets.

use std::collections::HashSet;

use super::*;

impl Engine {
    /// Reads the library again.
    pub fn reload(&self) {
        let mut known = self.0.known.lock();
        let file = self.0.paths.settings("Library.json");
        if !self.has_library() {
            *known = library::Known::load(&file);
        }
        loop {
            let patches = self.0.patches.load(Ordering::Relaxed);
            let start = Instant::now();
            let s = self.settings();
            let library = s.game().map_or_else(Library::default, |game| {
                let (categories, mods) =
                    library::scan(&self.0.paths.mods(&s, game), game, &self.favorites(), &mut known);
                Library { game: Some(game), categories, mods }
            });
            let level = if self.has_library() { log::Level::Debug } else { log::Level::Info };
            log::log!(level, "read {} mods in {} ms", library.mods.len(), start.elapsed().as_millis());
            let mut lock = self.0.library.write();
            // A mod that was switched meanwhile may be in there as it was.
            if patches == self.0.patches.load(Ordering::Relaxed) {
                *lock = Arc::new(library);
                self.0.scans.fetch_add(1, Ordering::SeqCst);
                break;
            }
        }
        self.0.has_library.store(true, Ordering::Relaxed);
        self.changed();
        if self.0.is_main.load(Ordering::Relaxed)
            && let Err(e) = known.save(&file)
        {
            log::warn!("{e}");
        }
        drop(known);
        self.look_after_mods();
    }

    /// The library of `game` in `dir`, for a job that may run while another
    /// game is shown.
    pub(super) fn library_of(&self, game: Game, dir: &Path) -> Arc<Library> {
        let shown = self.library();
        if self.has_library() && shown.game == Some(game) {
            return shown;
        }
        let (categories, mods) = library::scan(dir, game, &self.favorites(), &mut library::Known::default());
        Arc::new(Library { game: Some(game), categories, mods })
    }

    /// Waits until the library was read, but not longer than `most`.
    pub fn wait_for_library(&self, most: Duration) {
        let start = Instant::now();
        while !self.has_library() && start.elapsed() < most {
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    /// Whether the library was read. Until then it is empty.
    pub fn has_library(&self) -> bool {
        self.0.has_library.load(Ordering::Relaxed)
    }

    /// Takes over what the overlay, another process, changed. The game hears
    /// of it from here: the overlay may be gone by then.
    pub fn overlay_changed(&self, mods: bool) {
        *self.0.favorites.write() = Arc::new(settings::load(&self.0.paths.settings("Favorites.json")));
        self.reload();
        if mods {
            self.mods_changed();
        }
    }

    /// For the overlay: takes over what the main window changed.
    pub fn catch_up(&self) {
        let (s, favorites) = read_settings(&self.0.paths);
        let code = s.language_file.clone().unwrap_or_default();
        if self.settings().language_file.as_ref() != Some(&code) {
            *self.0.lang.write() = Arc::new(Lang::load(&self.0.paths.language(), &code));
        }
        *self.0.settings.write() = Arc::new(s);
        *self.0.favorites.write() = Arc::new(favorites);
        self.apply_settings();
        self.reload();
    }

    /// Takes over the change of one mod without reading the others.
    pub(super) fn patch(&self, old: &Path, new: Option<&Path>) {
        self.patch_all(&[(old.into(), new.map(Into::into))]);
    }

    /// The same for several: where each was and is, `None` for one that is gone.
    pub(super) fn patch_all(&self, changes: &[(PathBuf, Option<PathBuf>)]) {
        let (Some(game), Some(dir)) = (self.game(), self.mods_dir()) else { return };
        let favorites = self.favorites();
        // A job may have been at work for the game that was chosen before.
        let read = |new: &Option<PathBuf>| {
            library::read_mod(new.as_ref().filter(|p| p.starts_with(&dir))?, game, &favorites).ok()
        };
        let fresh: Vec<Option<Mod>> = changes.iter().map(|(_, new)| read(new)).collect();
        self.moved(changes.iter().filter_map(|(old, new)| Some((old.clone(), new.clone()?))));
        {
            let mut lock = self.0.library.write();
            self.0.patches.fetch_add(1, Ordering::Relaxed);
            let mut lib = (**lock).clone();
            let at: HashMap<&Path, usize> = lock.mods.iter().enumerate().map(|(i, m)| (&*m.path, i)).collect();
            let mut gone = Vec::new();
            for ((old, _), fresh) in changes.iter().zip(fresh) {
                let known = at.get(&**old).or_else(|| at.get(&*fresh.as_ref()?.path)).copied();
                match (known, fresh) {
                    (Some(i), Some(mut m)) => {
                        if m.size == 0 {
                            m.size = lib.mods[i].size;
                        }
                        lib.mods[i] = m;
                    }
                    (Some(i), None) => gone.push(i),
                    (None, Some(m)) => lib.mods.push(m),
                    (None, None) => {}
                }
            }
            gone.sort_unstable();
            for i in gone.into_iter().rev() {
                lib.mods.remove(i);
            }
            for c in &mut lib.categories {
                let own = || lib.mods.iter().filter(|m| m.category == c.name);
                (c.count, c.active) = (own().count(), own().filter(|m| m.active).count());
            }
            drop(at);
            *lock = Arc::new(lib);
        }
        self.changed();
    }

    fn moved(&self, moves: impl Iterator<Item = (PathBuf, PathBuf)>) {
        let mut known = self.0.moves.lock();
        for (old, new) in moves.filter(|(old, new)| old != new) {
            known.remove(&new);
            known.insert(old, new);
        }
    }

    /// The folder of the mod that was in `path` a while ago. It gets another
    /// one when it is switched, renamed or moved.
    pub fn now_at(&self, path: &Path) -> PathBuf {
        let lib = self.library();
        let moves = self.0.moves.lock();
        let mut at = path;
        while !lib.mods.iter().any(|m| m.path == at) {
            let Some(next) = moves.get(at) else {
                // Shuffle and presets change only the prefix.
                let key = |p: &Path| (p.parent().map(fsx::name_of), library::clean_name(&fsx::name_of(p)).to_lowercase());
                let found = lib.mods.iter().find(|m| key(&m.path) == key(at));
                return found.map_or(path, |m| &m.path).into();
            };
            at = next;
        }
        at.into()
    }

    pub(super) fn find(&self, path: &Path) -> Result<Mod> {
        let now = self.now_at(path);
        let found = self.library().mods.iter().find(|m| m.path == now).cloned();
        found.ok_or_else(|| Error::msg(format!("\"{}\" is gone, reload the library", fsx::name_of(path))))
    }

    /// Switches a mod on or off and returns its new folder. Other active mods
    /// of its category are switched off if the settings say so; otherwise the
    /// call fails with [`Error::Conflict`] until it is made with `force`.
    pub fn toggle(&self, path: &Path, force: bool) -> Result<PathBuf> {
        let _files = self.0.files.lock();
        let m = self.find(path)?;
        let mut rivals = Vec::new();
        if !m.active && !force {
            let lib = self.library();
            let active = library::conflicts(&lib.mods, &m, &self.excluded(CategoryList::ConflictExcluded));
            let s = self.settings();
            if s.auto_deactivate_conflicting_mods {
                rivals = active.iter().map(|m| m.path.clone()).collect();
            } else if !active.is_empty() && !s.dont_ask_category_conflict_again {
                let active = active.iter().map(|m| m.name.clone()).collect();
                return Err(Error::Conflict { category: m.category, active });
            }
        }
        let mut changes = Vec::new();
        let mut switch = |path: &Path, on: bool| {
            let now = library::set_active(path, on)?;
            changes.push((path.to_path_buf(), Some(now.clone())));
            Ok(now)
        };
        let rivals_off = rivals.iter().try_for_each(|r| switch(r, false).map(drop));
        let result = rivals_off.and_then(|()| switch(&m.path, !m.active));
        log::info!("{} {}: {}", if m.active { "off" } else { "on" }, m.key(), if result.is_ok() { "done" } else { "failed" });
        if result.is_err() {
            // Not half a change: the others come back on.
            for off in changes.drain(..).filter_map(|(_, off)| off) {
                let _ = library::set_active(&off, true);
            }
        } else {
            self.patch_all(&changes);
            self.mods_changed();
        }
        result
    }

    /// Tells the game, shortly after the last of several changes.
    pub(super) fn mods_changed(&self) {
        let is_main = self.0.is_main.load(Ordering::Relaxed);
        if !is_main || !self.settings().send_f10_on_mod_change {
            return;
        }
        let n = self.0.f10.fetch_add(1, Ordering::Relaxed) + 1;
        let e = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            if e.0.f10.load(Ordering::Relaxed) == n {
                e.tell_the_game();
            }
        });
    }

    /// Sends what [`Self::mods_changed`] still waits with, and returns once
    /// the key is up again. Also for the end of the program.
    pub fn tell_the_game(&self) {
        let mut sent = self.0.f10_sent.lock();
        let n = self.0.f10.load(Ordering::Relaxed);
        if *sent < n {
            *sent = n;
            match self.press_f10() {
                Ok(true) => log::debug!("F10 to the game"),
                Ok(false) => log::debug!("no F10, as no game runs"),
                // Once is enough, as every mod that is switched would say so.
                Err(e @ Error::Shielded) if !self.0.shielded.swap(true, Ordering::Relaxed) => {
                    self.notify(NoticeKind::Warning, self.explain(&e));
                }
                Err(e) => log::warn!("{e}"),
            }
        }
    }

    /// Presses F10 for the game, now. False if none runs.
    pub fn press_f10(&self) -> Result<bool> {
        platform::send_f10(&self.0.paths.settings(""))
    }

    /// Presses the hotkey `id` of [`hotkeys::ids`] for the game. The keys come
    /// from the ini file of the mod and from nowhere else.
    pub fn press_hotkey(&self, path: &Path, id: &str) -> Result<Pressed> {
        // One after the other, however many ask.
        let Some(_one) = self.0.pressing.try_lock() else { return Ok(Pressed::Busy) };
        let m = self.find(path)?;
        let Some(game) = self.settings().game() else { return Ok(Pressed::NoGame) };
        if !m.active {
            return Ok(Pressed::ModOff);
        }
        let Some(chord) = hotkeys::chord(&m.path, id) else { return Ok(Pressed::NoKey) };
        *self.0.keys_until.lock() = Some(Instant::now() + Duration::from_secs(12));
        let pressed = platform::press(&self.0.paths.settings(""), game, &chord);
        *self.0.keys_until.lock() = Some(Instant::now() + Duration::from_millis(200));
        log::info!("{id} of {}: {pressed:?}", m.key());
        // The game has to see that the keys are up again.
        std::thread::sleep(Duration::from_millis(80));
        pressed
    }

    /// Whether keys that arrive now are from [`Self::press_hotkey`], and so
    /// not for a window of FlairX.
    pub fn is_pressing(&self) -> bool {
        self.0.keys_until.lock().is_some_and(|until| Instant::now() < until)
    }

    pub fn shuffle(&self) -> Result<library::Switched> {
        self.bulk(|dir, excluded| Ok(library::shuffle(dir, excluded)))
    }

    pub fn deactivate_all(&self) -> Result<library::Switched> {
        self.bulk(|dir, excluded| Ok(library::deactivate_all(dir, excluded)))
    }

    pub(super) fn bulk<T>(&self, f: impl FnOnce(&Path, &[String]) -> Result<T>) -> Result<T> {
        let _files = self.0.files.lock();
        let (_, dir) = self.need_mods_dir()?;
        let on = |e: &Self| e.library().mods.iter().filter(|m| m.active).map(library::Mod::key).collect::<HashSet<_>>();
        let before = on(self);
        let result = f(&dir, &self.excluded(CategoryList::ShuffleExcluded));
        // Also after a failure: part of it may have happened.
        self.reload();
        if on(self) != before {
            self.mods_changed();
        }
        result
    }

    pub fn rename_mod(&self, path: &Path, name: &str) -> Result<PathBuf> {
        let _files = self.0.files.lock();
        let m = self.find(path)?;
        let new = library::rename_mod(&m, name.trim())?;
        log::info!("renamed {} to {}", m.key(), name.trim());
        self.follow(&m.key(), &format!("{}|{}", m.category, name.trim()));
        self.patch(&m.path, Some(&new));
        Ok(new)
    }

    pub fn move_mod(&self, path: &Path, category: &str) -> Result<PathBuf> {
        let _files = self.0.files.lock();
        let (_, dir) = self.need_mods_dir()?;
        let m = self.find(path)?;
        let new = library::move_to_category(&m, &dir, category)?;
        log::info!("moved {} to {category}", m.key());
        let folder = fsx::name_of(&new);
        self.follow(&m.key(), &format!("{category}|{}", library::clean_name(&folder)));
        self.patch(&m.path, Some(&new));
        Ok(new)
    }

    /// Favorites and presets go by name: both keep up with a mod that was
    /// renamed or moved.
    pub(super) fn follow(&self, old: &str, new: &str) {
        self.follow_all(|key| fsx::eq_ci(key, old).then(|| new.to_owned()));
    }

    pub(super) fn follow_all(&self, new: impl Fn(&str) -> Option<String>) {
        let Some(game) = self.game() else { return };
        self.edit_favorites(|f| {
            for key in f.favorite_mods.entry(game.tag().into()).or_default() {
                if let Some(now) = new(key) {
                    *key = now;
                }
            }
        });
        presets::rename_keys(&self.0.paths, game, new);
    }

    pub fn delete_mod(&self, path: &Path) -> Result<()> {
        let _files = self.0.files.lock();
        let path = self.now_at(path);
        library::delete(&path)?;
        log::info!("deleted {}", path.display());
        self.patch(&path, None);
        Ok(())
    }

    pub fn create_category(&self, name: &str) -> Result<()> {
        let (_, dir) = self.need_mods_dir()?;
        library::create_category(&dir, name.trim())?;
        self.reload();
        Ok(())
    }

    pub fn rename_category(&self, c: &Category, name: &str) -> Result<()> {
        let name = name.trim();
        let _files = self.0.files.lock();
        let new = library::rename_category(&c.path, name)?;
        log::info!("renamed the category {} to {name}", c.name);
        let lib = self.library();
        let own = lib.mods.iter().filter(|m| m.category == c.name);
        self.moved(own.map(|m| (m.path.clone(), new.join(&m.folder))));
        self.edit_category_lists(|list| {
            list.iter_mut().filter(|x| fsx::eq_ci(x, &c.name)).for_each(|x| *x = name.to_owned());
        });
        self.follow_all(|key| {
            let (category, rest) = key.split_once('|')?;
            fsx::eq_ci(category, &c.name).then(|| format!("{name}|{rest}"))
        });
        self.reload();
        Ok(())
    }

    pub fn delete_category(&self, c: &Category) -> Result<()> {
        let _files = self.0.files.lock();
        library::delete(&c.path)?;
        log::info!("deleted the category {}", c.name);
        self.edit_category_lists(|list| list.retain(|x| !fsx::eq_ci(x, &c.name)));
        self.reload();
        Ok(())
    }

    /// The lists and favorites of the game that go by the name of a category.
    pub(super) fn edit_category_lists(&self, f: impl Fn(&mut Vec<String>)) {
        let Some(game) = self.game() else { return };
        self.edit(|s| {
            for l in [CategoryList::Pinned, CategoryList::Hidden, CategoryList::ShuffleExcluded, CategoryList::ConflictExcluded] {
                f(s.list_mut(l, game));
            }
        });
        self.edit_favorites(|favorites| f(favorites.favorite_categories.entry(game.tag().into()).or_default()));
    }

    pub(super) fn edit_favorites(&self, f: impl FnOnce(&mut Favorites)) {
        let mut lock = self.0.favorites.write();
        let mut favorites = (**lock).clone();
        f(&mut favorites);
        *lock = Arc::new(favorites);
        if let Err(e) = settings::save(&self.0.paths.settings("Favorites.json"), &**lock) {
            log::error!("favorites: {e}");
        }
    }

    pub fn toggle_favorite_mod(&self, m: &Mod) {
        let Some(game) = self.game() else { return };
        self.edit_favorites(|f| {
            let list = f.favorite_mods.entry(game.tag().into()).or_default();
            // Older versions stored the bare name.
            list.retain(|k| !fsx::eq_ci(k, &m.name) && !fsx::eq_ci(k, &m.key()));
            if !m.favorite {
                list.push(m.key());
            }
        });
        self.patch(&m.path, Some(&m.path));
    }

    pub fn toggle_favorite_category(&self, name: &str) {
        let Some(game) = self.game() else { return };
        self.edit_favorites(|f| {
            Favorites::toggle(&mut f.favorite_categories, game, name);
        });
        {
            let mut lock = self.0.library.write();
            let mut lib = (**lock).clone();
            lib.categories.iter_mut().filter(|c| c.name == name).for_each(|c| c.favorite = !c.favorite);
            *lock = Arc::new(lib);
        }
        self.changed();
    }

    /// Changes fields of `mod.json`.
    pub fn edit_mod(&self, path: &Path, f: impl FnOnce(&mut ModJson)) -> Result<()> {
        let path = self.now_at(path);
        ModJson::edit(&path, |json| {
            f(json);
            true
        })?;
        self.patch(&path, Some(&path));
        Ok(())
    }

    pub fn presets(&self) -> Vec<String> {
        self.game().map(|g| presets::list(&self.0.paths, g)).unwrap_or_default()
    }

    /// The mods a preset switches on, and whether the library is that way now.
    pub fn preset(&self, name: &str) -> (Vec<String>, bool) {
        let read = self.game().and_then(|g| presets::read(&self.0.paths, g, name).ok()).unwrap_or_default();
        let excluded = self.excluded(CategoryList::ShuffleExcluded);
        let in_effect = presets::in_effect(&read, &self.library().mods, &excluded);
        (read.into_iter().filter(|(_, on)| *on).map(|(k, _)| k).collect(), in_effect)
    }

    pub fn save_preset(&self, name: &str) -> Result<()> {
        let (game, dir) = self.need_mods_dir()?;
        presets::save(&self.0.paths, game, name.trim(), &dir, &self.excluded(CategoryList::ShuffleExcluded))?;
        self.changed();
        Ok(())
    }

    pub fn delete_preset(&self, name: &str) -> Result<()> {
        let (game, _) = self.need_mods_dir()?;
        presets::delete(&self.0.paths, game, name)?;
        self.changed();
        Ok(())
    }

    pub fn apply_preset(&self, name: &str) -> Result<Vec<String>> {
        let (game, _) = self.need_mods_dir()?;
        let preset = presets::read(&self.0.paths, game, name)?;
        log::info!("applies the preset {name}");
        self.bulk(|dir, excluded| Ok(presets::apply(&preset, dir, excluded)))
    }
}
