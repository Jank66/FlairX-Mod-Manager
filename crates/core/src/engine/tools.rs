//! Backups, hotkey search and the importer.

use super::*;

impl Engine {
    pub fn backup_info(&self) -> [backup::Generation; 3] {
        self.mods_dir().map(|d| backup::info(&d)).unwrap_or_default()
    }

    pub fn backup_create(&self) {
        let title = self.lang().get("backups.backup").to_owned();
        let id = self.job_here(&title, "backup", |e, ctx, _, dir| {
            let s = backup::create(dir, ctx)?;
            Ok(e.sum_up(ctx, e.lang().format("backups.backup_done", &[&s.ok]), s.failed))
        });
        self.keep(id, self.job_game(), Task::Backup);
    }

    pub fn backup_restore(&self, n: usize) {
        let title = self.lang().get("backups.restore").to_owned();
        let id = self.job_here(&title, "backup", move |e, ctx, _, dir| {
            let s = backup::restore(dir, n, ctx)?;
            e.reload();
            Ok(e.sum_up(ctx, e.lang().format("backups.restore_done", &[&s.ok]), s.failed))
        });
        self.keep(id, self.job_game(), Task::Restore(n));
    }

    pub fn backup_delete(&self, n: usize) -> Result<usize> {
        Ok(backup::delete(&self.need_mods_dir()?.1, n))
    }

    pub fn detect_hotkeys(&self) {
        let title = self.lang().get("keys.search_title").to_owned();
        let id = self.job_here(&title, "hotkeys", |e, ctx, _, dir| {
            let found = AtomicU64::new(0);
            let name = |d: &PathBuf| library::clean_name(&fsx::name_of(d)).to_owned();
            let s = ctx.each(&fsx::mod_dirs(dir), queue::threads(), name, |d| {
                found.fetch_add(hotkeys::detect(d)?.hotkeys.len() as u64, Ordering::Relaxed);
                Ok(true)
            })?;
            Ok(e.sum_up(ctx, e.lang().format("keys.done", &[&found.into_inner()]), s.failed))
        });
        self.keep(id, self.job_game(), Task::Hotkeys);
    }

    pub fn clean_mod_json(&self) -> Result<(usize, usize)> {
        Ok(library::clean_mod_json(&self.need_mods_dir()?.1))
    }

    /// Other names of the categories of the current game.
    pub fn import_aliases(&self) -> Arc<Aliases> {
        let (Some(game), Some(mods)) = (self.game(), self.mods_dir()) else { return Arc::default() };
        let mut cache = self.0.aliases.lock();
        if cache.as_ref().is_none_or(|(of, _)| *of != game) {
            *cache = Some((game, Arc::new(importer::load_aliases(&self.0.paths, game, &mods))));
        }
        cache.as_ref().map(|(_, aliases)| aliases.clone()).unwrap_or_default()
    }

    pub fn save_import_aliases(&self, a: &Aliases) {
        let (Some(game), Some(mods)) = (self.game(), self.mods_dir()) else { return };
        if self.report(importer::save_aliases(&self.0.paths, game, &mods, a)).is_some() {
            *self.0.aliases.lock() = Some((game, Arc::new(a.clone())));
        }
    }

    pub fn import_scan(&self, source: &Path, nested: bool) -> Result<()> {
        let items = importer::scan(source, nested, &self.need_mods_dir()?.1, &self.import_aliases())?;
        *self.0.imports.lock() = items;
        self.changed();
        Ok(())
    }

    pub fn import_items(&self) -> Vec<Item> {
        self.0.imports.lock().clone()
    }

    pub fn edit_import(&self, f: impl FnOnce(&mut Vec<Item>)) {
        f(&mut self.0.imports.lock());
    }

    pub fn import_run(&self) {
        let items = std::mem::take(&mut *self.0.imports.lock());
        self.import_these(items);
    }

    pub(super) fn import_these(&self, items: Vec<Item>) {
        let title = self.lang().get("import.job").to_owned();
        let task = Task::Import(items.clone());
        let id = self.job_here(&title, "import", move |e, ctx, _, dir| {
            let result = importer::import(&items, dir, ctx);
            e.reload();
            let (s, replaced) = result?;
            let text = e.lang().format("import.done", &[&(s.ok - replaced), &replaced, &s.skipped]);
            Ok(e.sum_up(ctx, text, s.failed))
        });
        self.keep(id, self.job_game(), task);
    }
}
