//! What the ini files of the mods say, read in the background: hotkeys, and
//! namespaces for StatusKeeper. So mods that were copied in or changed by
//! hand are known, too.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize};

use serde::{Deserialize, Serialize};

use super::*;
use crate::inis;

#[derive(Default)]
pub(super) struct State {
    /// Off in the overlay: one process does this.
    on: AtomicBool,
    /// Times it was asked for since the last look.
    asked: AtomicUsize,
}

/// A mod as it was at the last look. While it is the same, nothing is read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Seen {
    inis: u64,
    hotkeys: bool,
    namespaces: usize,
}

/// By game, then by category and name, which stay when a mod is switched.
type Record = BTreeMap<String, BTreeMap<String, Seen>>;

impl Engine {
    pub(super) fn start_upkeep(&self) {
        self.0.upkeep.on.store(true, Ordering::Relaxed);
        self.look_after_mods();
    }

    /// Looks at the ini files that changed since the last time, on a thread.
    pub(super) fn look_after_mods(&self) {
        let state = &self.0.upkeep;
        // One thread does it. Asked in the meantime, it goes round again.
        if !state.on.load(Ordering::Relaxed) || state.asked.fetch_add(1, Ordering::Relaxed) > 0 {
            return;
        }
        let e = self.clone();
        std::thread::spawn(move || {
            let state = &e.0.upkeep;
            loop {
                let asked = state.asked.load(Ordering::Relaxed);
                e.read_inis();
                e.measure();
                if state.asked.compare_exchange(asked, 0, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
                    return;
                }
            }
        });
    }

    pub(super) fn read_inis(&self) {
        let Some(game) = self.game() else { return };
        let file = self.0.paths.settings("IniFiles.json");
        let mut record: Record = settings::load(&file);
        let before = record.remove(game.tag()).unwrap_or_default();
        let mut now = BTreeMap::new();
        let mut changed = Vec::new();
        let lib = self.library();
        for m in &lib.mods {
            if lib.game != Some(game) || self.game() != Some(game) {
                return;
            }
            match self.read_inis_of(m, before.get(&m.key())) {
                Ok((seen, is_new)) => {
                    now.insert(m.key(), seen);
                    if is_new {
                        changed.push((m.path.clone(), Some(self.now_at(&m.path))));
                    }
                }
                Err(e) => log::warn!("{}: {e}", m.path.display()),
            }
        }
        if !changed.is_empty() {
            self.patch_all(&changed);
        }
        if now != before {
            record.insert(game.tag().into(), now);
            self.report(settings::save(&file, &record));
        }
    }

    /// Returns the mod as it is now, and whether something in it is new.
    fn read_inis_of(&self, m: &Mod, before: Option<&Seen>) -> Result<(Seen, bool)> {
        let look = |dir: &Path, inis: u64, namespaces: usize| {
            Seen { inis, hotkeys: dir.join(hotkeys::FILE).is_file(), namespaces }
        };
        // Windows does not rename or delete a folder while it is read.
        let _files = self.0.files.lock();
        let dir = self.now_at(&m.path);
        let (files, stamp) = inis::find(&dir);
        let seen = look(&dir, stamp, m.namespaces.len());
        if before == Some(&seen) {
            return Ok((seen, false));
        }
        let inis = inis::read(&dir, &files);
        let all_read = inis.iter().all(|i| i.text.is_some());
        let old = hotkeys::load(&dir);
        let new = hotkeys::detect_in(&dir, &inis)?;
        let namespaces = inis::namespaces(&inis);
        let json = ModJson::edit(&dir, |j| {
            let stars = update_stars(j, &new.hotkeys);
            j.take_namespaces(&namespaces, all_read) || stars
        })?;
        // What could not be read is looked at again next time.
        let seen = look(&dir, if all_read { stamp } else { 0 }, namespaces.len());
        Ok((seen, json || old != new))
    }

    /// Sets the hotkey `id` of a mod to `key`, or back to what the mod came
    /// with when that is `None`. Without an `id` all of them go back.
    pub fn set_hotkey(&self, path: &Path, id: Option<&str>, key: Option<&str>) -> Result<()> {
        let _files = self.0.files.lock();
        let m = self.find(path)?;
        let list = hotkeys::detect(&m.path)?.hotkeys;
        // By their old names the stars would not find a hotkey that changed.
        ModJson::edit(&m.path, |j| update_stars(j, &list))?;
        let result = match (id, key) {
            (Some(id), Some(key)) => hotkeys::change(&m.path, id, key),
            _ => hotkeys::restore(&m.path, id),
        };
        self.changed();
        if m.active {
            self.mods_changed();
        }
        result
    }

    pub fn star_hotkey(&self, path: &Path, id: &str, on: bool) -> Result<()> {
        let list = hotkeys::load(&self.now_at(path)).hotkeys;
        self.edit_mod(path, |j| {
            update_stars(j, &list);
            let mut stars = j.favorite_hotkeys();
            stars.retain(|s| s != id);
            stars.extend(on.then(|| id.to_owned()));
            j.set("favoriteHotkeys", stars);
        })
    }
}

/// Older versions wrote the key or the description of a favorite hotkey.
fn update_stars(j: &mut ModJson, list: &[hotkeys::Hotkey]) -> bool {
    let stars = j.favorite_hotkeys();
    let old = stars.iter().any(|s| !s.contains('|'));
    if old {
        j.set("favoriteHotkeys", hotkeys::favorites(&stars, list));
    }
    old
}
