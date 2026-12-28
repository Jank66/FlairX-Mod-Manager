//! StatusKeeper: values of the running game, written into the mods.

use super::*;

impl Engine {
    pub fn user_ini(&self) -> Option<PathBuf> {
        let s = self.settings();
        let configured = self.0.paths.resolve(&s.status_keeper_d3dx_user_ini_path);
        status_keeper::find_user_ini(&configured, &self.mods_dir()?)
    }

    /// Runs for ever. Writes the values soon after the game has saved them,
    /// and now and then all the same: a mod may have been switched on or
    /// installed again since, or a file was locked.
    pub(super) fn keep_status(&self) {
        const LOOK: Duration = Duration::from_secs(2);
        const EVERY: Duration = Duration::from_secs(10);
        let mut seen: Option<(PathBuf, SystemTime)> = None;
        let mut last = Instant::now();
        loop {
            std::thread::sleep(LOOK);
            if !self.settings().status_keeper_dynamic_sync_enabled {
                seen = None;
                continue;
            }
            let Some(ini) = self.user_ini() else { continue };
            let now = ini.metadata().and_then(|m| m.modified()).ok().map(|t| (ini, t));
            if now != seen || last.elapsed() >= EVERY {
                (seen, last) = (now, Instant::now());
                self.sync_status(false);
            }
        }
    }

    pub fn sync_status(&self, by_hand: bool) {
        let result = (|| -> Result<SyncReport> {
            let ini = self.user_ini().ok_or_else(|| Error::msg("d3dx_user.ini not found"))?;
            let (_, dir) = self.need_mods_dir()?;
            let _files = self.0.files.lock();
            let lib = self.library();
            if lib.game != self.game() {
                return Ok(SyncReport::default());
            }
            status_keeper::sync(&ini, &dir, &lib.mods)
        })();
        let (line, ok) = match &result {
            Ok(r) => {
                let done = self.lang().format("status_keeper.sync_done", &[&r.variables, &r.files, &r.lod_files]);
                (std::iter::once(&done).chain(&r.failed).cloned().collect::<Vec<_>>().join("\n"), r.failed.is_empty())
            }
            Err(e) => (e.to_string(), false),
        };
        if by_hand {
            self.notify(if ok { NoticeKind::Success } else { NoticeKind::Error }, &line);
        }
        // What goes wrong every ten seconds is said once.
        let nothing = matches!(&result, Ok(r) if *r == SyncReport::default());
        let mut last = self.0.synced.lock();
        let again = !ok && last.as_ref().is_some_and(|(_, l)| *l == line);
        if !by_hand && (nothing || again) {
            return;
        }
        log::log!(if ok { log::Level::Info } else { log::Level::Warn }, "StatusKeeper: {line}");
        *last = Some((chrono::Local::now().format("%H:%M:%S").to_string(), line));
        drop(last);
        self.changed();
    }

    /// When StatusKeeper did something last, and what.
    pub fn last_sync(&self) -> Option<(String, String)> {
        self.0.synced.lock().clone()
    }
}
