//! The engine a user interface talks to.

mod many;
mod mods;
mod online;
mod packs;
pub use many::Import;
pub use packs::Found;
pub use online::Launch;
mod pictures;
mod saved;
mod status;
mod tools;
mod upkeep;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime};

use parking_lot::{Condvar, Mutex, RwLock};

use crate::chord::Pressed;
use crate::error::{Error, Result};
use crate::game::Game;
use crate::images::{self, Ask, Crop, Plan};
use crate::importer::{Aliases, Item};
use crate::install::{self, Request};
use crate::lang::Lang;
use crate::library::{self, Category, Mod};
use crate::logging::{self, Detail, Logger};
use crate::modjson::ModJson;
use crate::queue::{self, JobCtx, Queue, Summary};
use crate::screenshots::Capture;
use crate::settings::{self, CategoryList, Favorites, Paths, Settings};
use crate::status_keeper::{self, SyncReport};
use crate::update::{self, Release};
use crate::{backup, d3dx, fsx, hotkeys, importer, platform, presets};
use saved::Task;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    Success,
    Info,
    Warning,
    Error,
}

/// Something to tell the user once.
#[derive(Clone, Debug)]
pub struct Notice {
    pub kind: NoticeKind,
    pub text: String,
}

#[derive(Clone, Debug, Default)]
pub struct Library {
    /// Whose library this is.
    pub game: Option<Game>,
    pub categories: Vec<Category>,
    pub mods: Vec<Mod>,
}

impl Library {
    /// All categories, each with the numbers of what it shows: mods that are
    /// hidden count neither as there nor as switched on.
    pub fn counted_categories(&self, s: &Settings) -> Vec<Category> {
        let mut hidden: HashMap<&str, (usize, usize)> = HashMap::new();
        for m in self.mods.iter().filter(|m| s.hide_nsfw_mods && m.nsfw || s.hide_broken_mods && m.broken) {
            let (all, active) = hidden.entry(&m.category).or_default();
            *all += 1;
            *active += usize::from(m.active);
        }
        let count = |c: &Category| {
            let (all, active) = hidden.get(&*c.name).copied().unwrap_or_default();
            Category { count: c.count.saturating_sub(all), active: c.active.saturating_sub(active), ..c.clone() }
        };
        self.categories.iter().map(count).collect()
    }

    /// The categories as the rail has them: in its order and without hidden
    /// ones.
    pub fn visible_categories(&self, s: &Settings) -> Vec<Category> {
        let list = |which| s.game().map_or(&[][..], |g| s.list(which, g));
        let (pinned, hidden) = (list(CategoryList::Pinned), list(CategoryList::Hidden));
        let mut all = self.counted_categories(s);
        all.retain(|c| !fsx::contains_ci(hidden, &c.name) && (!s.hide_empty_categories || c.count > 0));
        all.sort_by_cached_key(|c| (!fsx::contains_ci(pinned, &c.name), !c.favorite, c.name.to_lowercase()));
        all
    }
}

/// A job waits for the user to say what the tiles of a mod show.
#[derive(Clone, Debug)]
pub struct CropRequest {
    pub id: u64,
    pub job: u64,
    /// The mod or category.
    pub name: String,
    pub sources: Vec<PathBuf>,
    /// What happens without a change.
    pub plan: Plan,
    /// The sources themselves can be cut or removed, too.
    pub previews: bool,
    /// Which question this is, and of how many.
    pub nth: (usize, usize),
    /// The rest of the job can go on without questions.
    pub more: bool,
}

#[derive(Clone, Debug)]
pub enum CropAnswer {
    Use(Plan),
    /// This, and no more questions for the rest of the job.
    UseAndGoOn(Plan),
    /// Leave the tiles of this one as they are.
    Skip,
    /// End the whole job.
    Stop,
}

/// A game and its mods, or why there are none.
type Place = std::result::Result<(Game, PathBuf), String>;

/// The question on the screen.
#[derive(Default)]
struct Question {
    request: Option<Arc<CropRequest>>,
    /// The part of a source each tile would show, found out while waiting.
    suggested: HashMap<(PathBuf, usize), Crop>,
    answer: Option<CropAnswer>,
}

type Waker = Arc<dyn Fn() + Send + Sync>;

struct Inner {
    paths: Paths,
    logger: &'static Logger,
    settings: RwLock<Arc<Settings>>,
    favorites: RwLock<Arc<Favorites>>,
    lang: RwLock<Arc<Lang>>,
    library: RwLock<Arc<Library>>,
    has_library: AtomicBool,
    /// Held while the library is read, one time after the other.
    known: Mutex<library::Known>,
    /// Counts the changes made to the library without reading it.
    patches: AtomicU64,
    /// How often the library was read.
    scans: AtomicU64,
    /// Serialises operations that rename folders.
    files: Mutex<()>,
    /// Folders of mods that were switched, renamed or moved, old to new.
    moves: Mutex<HashMap<PathBuf, PathBuf>>,
    upkeep: upkeep::State,
    revision: AtomicU64,
    waker: Arc<RwLock<Option<Waker>>>,
    notices: Mutex<Vec<Notice>>,
    queue: Queue,
    /// The program ends, and the file of the queue is written.
    queue_left: Mutex<bool>,
    question: Mutex<Question>,
    answered: Condvar,
    /// Held while asking: one question at a time.
    asking: Mutex<()>,
    /// This process has the main window; the overlay is another one.
    is_main: AtomicBool,
    /// Counts the changes the game has to hear of, and how far it has.
    f10: AtomicU64,
    f10_sent: Mutex<u64>,
    /// The user knows that keys do not reach the game.
    shielded: AtomicBool,
    /// Held while a shortcut of a mod is pressed, and until when its keys may
    /// still arrive at a window of ours.
    pressing: Mutex<()>,
    keys_until: Mutex<Option<Instant>>,
    capture: Mutex<Option<Capture>>,
    imports: Mutex<Vec<Item>>,
    /// Read from their file once per game.
    aliases: Mutex<Option<(Game, Arc<Aliases>)>>,
    release: Mutex<Option<Release>>,
    launch: Mutex<Option<Launch>>,
    /// What StatusKeeper said last, and when.
    synced: Mutex<Option<(String, String)>>,
}

#[derive(Clone)]
pub struct Engine(Arc<Inner>);

impl Engine {
    /// Reads settings and library.
    pub fn start(paths: Paths) -> Self {
        let engine = Self::open(paths);
        engine.reload();
        engine
    }

    /// Reads the settings. The library is empty until [`Engine::reload`].
    pub fn open(paths: Paths) -> Self {
        let logger = Logger::install(&paths.settings("Application.log"));
        let (s, favorites) = read_settings(&paths);
        let lang = Lang::load(&paths.language(), s.language_file.as_deref().unwrap_or("en"));
        let waker: Arc<RwLock<Option<Waker>>> = Arc::default();
        let w = waker.clone();
        let queue = Queue::new(Arc::new(move || {
            if let Some(w) = &*w.read() {
                w();
            }
        }));
        let engine = Engine(Arc::new(Inner {
            paths,
            logger,
            settings: RwLock::new(Arc::new(s)),
            favorites: RwLock::new(Arc::new(favorites)),
            lang: RwLock::new(Arc::new(lang)),
            library: RwLock::default(),
            has_library: AtomicBool::new(false),
            known: Mutex::default(),
            patches: AtomicU64::new(0),
            scans: AtomicU64::new(0),
            files: Mutex::default(),
            moves: Mutex::default(),
            upkeep: Default::default(),
            revision: AtomicU64::new(1),
            waker,
            notices: Mutex::default(),
            queue,
            queue_left: Mutex::default(),
            question: Mutex::default(),
            answered: Condvar::new(),
            asking: Mutex::default(),
            is_main: AtomicBool::new(false),
            f10: AtomicU64::new(0),
            f10_sent: Mutex::default(),
            shielded: AtomicBool::new(false),
            pressing: Mutex::default(),
            keys_until: Mutex::default(),
            capture: Mutex::default(),
            imports: Mutex::default(),
            aliases: Mutex::default(),
            release: Mutex::default(),
            launch: Mutex::default(),
            synced: Mutex::default(),
        }));
        engine.apply_settings();
        log::info!("FlairX {} started", crate::APP_VERSION);
        engine
    }

    /// Reads the library if that was not done yet, clears leftovers and starts
    /// the periodic work: StatusKeeper, the update check, the GameBanana check,
    /// the look at the ini files. Only for the main window, which holds the
    /// instance lock, not for the overlay.
    pub fn start_background(&self) {
        self.0.is_main.store(true, Ordering::Relaxed);
        update::clean_up(&self.0.paths);
        let start = SystemTime::now();
        let e = self.clone();
        std::thread::spawn(move || {
            if !e.has_library() {
                e.reload();
            }
            e.start_upkeep();
            e.let_the_game_listen();
            for work in [Self::check_online, Self::keep_status] {
                let e = e.clone();
                std::thread::spawn(move || work(&e));
            }
            let s = e.settings();
            let dirs = Game::ALL.map(|g| e.0.paths.mods(&s, g));
            if dirs.iter().filter(|d| fsx::recover(d, start)).count() > 0 {
                e.reload();
            }
            e.resume_queue();
        });
    }

    /// Asks for a new version of the program and of the mods.
    fn check_online(&self) {
        self.ask_where_updates_are();
        match update::check(&self.settings()) {
            Ok(Some(r)) if self.settings().skipped_version.as_ref() != Some(&r.version) => {
                *self.0.release.lock() = Some(r);
                self.changed();
            }
            Ok(_) => {}
            Err(err) => log::warn!("update check: {err}"),
        }
        if self.metadata_check_due() {
            self.fetch_metadata();
        }
    }

    pub fn paths(&self) -> &Paths {
        &self.0.paths
    }

    pub fn settings(&self) -> Arc<Settings> {
        self.0.settings.read().clone()
    }

    pub fn favorites(&self) -> Arc<Favorites> {
        self.0.favorites.read().clone()
    }

    pub fn lang(&self) -> Arc<Lang> {
        self.0.lang.read().clone()
    }

    pub fn library(&self) -> Arc<Library> {
        self.0.library.read().clone()
    }

    pub fn queue(&self) -> &Queue {
        &self.0.queue
    }

    pub fn game(&self) -> Option<Game> {
        self.settings().game()
    }

    pub fn mods_dir(&self) -> Option<PathBuf> {
        let s = self.settings();
        Some(self.0.paths.mods(&s, s.game()?))
    }

    fn need_mods_dir(&self) -> Result<(Game, PathBuf)> {
        self.dir_of(self.job_game().ok_or_else(|| Error::msg(self.lang().get("game.no_game")))?)
    }

    fn dir_of(&self, game: Game) -> Result<(Game, PathBuf)> {
        let s = self.settings();
        let dir = self.0.paths.mods(&s, game);
        std::fs::create_dir_all(&dir).map_err(|source| Error::Io { path: dir.clone(), source })?;
        Ok((game, dir))
    }

    /// Grows with every change of library, settings or language.
    pub fn revision(&self) -> u64 {
        self.0.revision.load(Ordering::Relaxed)
    }

    /// Called from any thread after something changed.
    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.0.waker.write() = Some(Arc::new(f));
    }

    fn changed(&self) {
        self.0.revision.fetch_add(1, Ordering::Relaxed);
        self.wake();
    }

    /// Asks the UI for a frame, for work that does not change the engine.
    pub fn wake(&self) {
        if let Some(w) = &*self.0.waker.read() {
            w();
        }
    }

    pub fn notify(&self, kind: NoticeKind, text: impl Into<String>) {
        let text = text.into();
        let level = match kind {
            NoticeKind::Error => log::Level::Error,
            NoticeKind::Warning => log::Level::Warn,
            _ => log::Level::Info,
        };
        log::log!(target: "flairx::notice", level, "{text}");
        self.0.notices.lock().push(Notice { kind, text });
        self.changed();
    }

    pub fn take_notices(&self) -> Vec<Notice> {
        std::mem::take(&mut *self.0.notices.lock())
    }

    /// Reports the error of an action; `Cancelled` is none.
    pub fn report<T>(&self, r: Result<T>) -> Option<T> {
        match r {
            Ok(v) => Some(v),
            Err(Error::Cancelled) => None,
            Err(e) => {
                self.notify(NoticeKind::Error, self.explain(&e));
                None
            }
        }
    }

    /// The error in the words of the user's language, where there are some.
    pub fn explain(&self, e: &Error) -> String {
        self.lang().explain(e)
    }

    pub fn edit(&self, f: impl FnOnce(&mut Settings)) {
        let reload_changed;
        {
            let mut lock = self.0.settings.write();
            let mut s = (**lock).clone();
            f(&mut s);
            if s == **lock {
                return;
            }
            log_changes(&lock, &s);
            reload_changed = s.game_listens() != lock.game_listens();
            *lock = Arc::new(s);
            if let Err(e) = settings::save(&self.0.paths.settings("Settings.json"), &**lock) {
                log::error!("settings: {e}");
            }
        }
        self.apply_settings();
        if reload_changed {
            self.let_the_game_listen();
        }
        self.changed();
    }

    /// The game has to take keys while another window is in front.
    pub(crate) fn let_the_game_listen(&self) {
        if !self.0.is_main.load(Ordering::Relaxed) {
            return;
        }
        let Some(mods) = self.mods_dir() else { return };
        match d3dx::listen_in_background(&mods, self.settings().game_listens()) {
            Ok(true) => log::info!("changed check_foreground_window in d3dx.ini"),
            Ok(false) => {}
            Err(e) => log::warn!("d3dx.ini: {e}"),
        }
    }

    fn apply_settings(&self) {
        let s = self.settings();
        self.0.logger.configure(s.anonymize_logs_enabled, Detail::of(&s.log_level));
        self.0.queue.set_limit(s.max_download_jobs.max(1) as usize);
    }

    /// The last entries of the log, oldest first.
    pub fn log_entries(&self) -> Vec<logging::Line> {
        self.0.logger.entries()
    }

    pub fn clear_log(&self) -> Result<()> {
        let file = self.0.paths.settings("Application.log");
        self.0.logger.clear().map_err(|source| Error::Io { path: file, source })
    }

    /// Writes the logs and what else helps to find a bug into one file, without
    /// the names of the user and the computer.
    pub fn write_report(&self) -> Result<PathBuf> {
        let (s, lib) = (self.settings(), self.library());
        let game = s.game().map_or("none", Game::title);
        let head = format!(
            "FlairX {} · {} {}\nGame: {game}\nMods: {}, active: {}\nLog: {}\nLanguage: {}\nHotkeys: {}, overlay: {}, \
             controller: {}\nStatusKeeper: {}\nd3dx_user.ini: {}\nMods folder: {}\n",
            crate::APP_VERSION,
            std::env::consts::OS,
            std::env::consts::ARCH,
            lib.mods.len(),
            lib.mods.iter().filter(|m| m.active).count(),
            s.log_level,
            s.language_file.as_deref().unwrap_or("-"),
            s.hotkeys_enabled,
            s.overlay_hotkeys_enabled,
            s.gamepad_enabled,
            s.status_keeper_dynamic_sync_enabled,
            self.user_ini().is_some(),
            self.mods_dir().map(|d| d.display().to_string()).unwrap_or_default(),
        );
        let file = self.0.paths.settings("FlairX-report.txt");
        fsx::write_atomic(&file, self.0.logger.report(&head, &[self.0.paths.settings("XXMI.log")]))?;
        Ok(file)
    }

    pub fn set_game(&self, game: Option<Game>) {
        {
            // Nobody reads the library meanwhile, and until it is read the
            // one of the game before is not taken for it.
            let _known = self.0.known.lock();
            self.0.has_library.store(false, Ordering::Relaxed);
            *self.0.library.write() = Arc::new(Library { game, ..Default::default() });
            self.edit(|s| {
                s.selected_game_index = game.map_or(0, Game::index);
                s.selected_preset_index = 0;
                s.last_selected_category = None;
            });
        }
        self.let_the_game_listen();
        self.reload();
    }

    /// `of_system` when `code` is the language of the system and is to follow
    /// it.
    pub fn set_language(&self, code: &str, of_system: bool) {
        self.edit(|s| (s.language_file, s.language_of_system) = (Some(format!("{code}.json")), of_system));
        *self.0.lang.write() = Arc::new(Lang::load(&self.0.paths.language(), code));
        self.changed();
    }

    pub fn set_xxmi_root(&self, root: Option<&Path>) {
        let Some(game) = self.game() else { return };
        self.edit(|s| match root {
            Some(p) => drop(s.game_xxmi_root_paths.insert(game.tag().into(), self.0.paths.portable_form(p))),
            None => drop(s.game_xxmi_root_paths.remove(game.tag())),
        });
        self.let_the_game_listen();
        self.reload();
    }

    /// Back to the defaults, except for the game and where its mods are.
    pub fn reset_settings(&self) {
        self.edit(|s| {
            let keep = s.clone();
            *s = Settings {
                language_file: keep.language_file,
                language_of_system: keep.language_of_system,
                selected_game_index: keep.selected_game_index,
                game_xxmi_root_paths: keep.game_xxmi_root_paths,
                linux_prefixes: keep.linux_prefixes,
                linux_protons: keep.linux_protons,
                linux_steam_ready: keep.linux_steam_ready,
                followed_authors: keep.followed_authors,
                followed_seen: keep.followed_seen,
                ..Settings::default()
            };
        });
        self.reload();
    }

    fn excluded(&self, which: CategoryList) -> Vec<String> {
        let s = self.settings();
        s.game().map(|g| s.list(which, g).to_vec()).unwrap_or_default()
    }

    pub fn set_listed(&self, which: CategoryList, category: &str, on: bool) {
        let Some(game) = self.game() else { return };
        self.edit(|s| {
            let list = s.list_mut(which, game);
            list.retain(|c| !fsx::eq_ci(c, category));
            if on {
                list.push(category.to_owned());
            }
        });
    }

    /// A job in the library of the game that is chosen now. That may be
    /// another one by the time it is its turn.
    fn job_here(
        &self,
        title: &str,
        key: &str,
        work: impl Fn(&Engine, &JobCtx, Game, &Path) -> Result<String> + Send + Sync + 'static,
    ) -> u64 {
        self.job_in(self.place(), title, key, work)
    }

    fn place(&self) -> Place {
        self.need_mods_dir().map_err(|e| self.explain(&e))
    }

    /// The same in a library that was chosen before.
    fn job_in(
        &self,
        place: Place,
        title: &str,
        key: &str,
        work: impl Fn(&Engine, &JobCtx, Game, &Path) -> Result<String> + Send + Sync + 'static,
    ) -> u64 {
        let key = format!("{key}:{}", place.as_ref().map_or("", |(game, _)| game.tag()));
        self.job(title, &key, move |e, ctx| {
            let (game, dir) = place.as_ref().map_err(Error::msg)?;
            work(e, ctx, *game, dir)
        })
    }

    /// Queues `work`; its text is shown when it ends.
    fn job(&self, title: &str, key: &str, work: impl Fn(&Engine, &JobCtx) -> Result<String> + Send + Sync + 'static) -> u64 {
        self.job_alone_on(None, title, key, work)
    }

    /// The same for work that touches nothing but `alone_on`: it can run
    /// beside others.
    fn job_alone_on(
        &self,
        alone_on: Option<u64>,
        title: &str,
        key: &str,
        work: impl Fn(&Engine, &JobCtx) -> Result<String> + Send + Sync + 'static,
    ) -> u64 {
        let (e, name) = (self.clone(), title.to_owned());
        self.0.queue.push_alone_on(title, key, alone_on, move |ctx| {
            let start = Instant::now();
            log::info!("job \"{name}\" starts");
            let result = work(&e, ctx);
            let end = match &result {
                Ok(_) => "done",
                Err(Error::Cancelled) => "cancelled",
                Err(_) => "failed",
            };
            log::info!("job \"{name}\": {end} after {:.1} s", start.elapsed().as_secs_f32());
            match result {
                Ok(text) => {
                    if !text.is_empty() {
                        e.notify(NoticeKind::Success, text);
                    }
                    Ok(())
                }
                Err(Error::Cancelled) => Err(Error::Cancelled),
                Err(err) => {
                    let text = e.explain(&err);
                    e.notify(NoticeKind::Error, &text);
                    Err(Error::msg(text))
                }
            }
        })
    }

    /// Ends a job with many items. If some failed that is said as a warning,
    /// and the queue has their names.
    fn sum_up(&self, ctx: &JobCtx, text: String, failed: Vec<String>) -> String {
        let count = failed.len();
        ctx.sum_up(&text, failed);
        if count == 0 {
            return text;
        }
        self.notify(NoticeKind::Warning, format!("{text}. {}", self.lang().format("queue.failed_see_queue", &[&count])));
        String::new()
    }
}

/// Settings and favorites from their files, with what old versions left there
/// brought up to date.
/// Which settings change, for the detailed log.
fn log_changes(old: &Settings, new: &Settings) {
    if !log::log_enabled!(log::Level::Debug) {
        return;
    }
    let (Ok(old), Ok(new)) = (serde_json::to_value(old), serde_json::to_value(new)) else { return };
    for (key, v) in new.as_object().into_iter().flatten().filter(|(key, v)| old.get(key) != Some(v)) {
        log::debug!("setting {key}: {v}");
    }
}

fn read_settings(paths: &Paths) -> (Settings, Favorites) {
    let (file, favorites_file) = (paths.settings("Settings.json"), paths.settings("Favorites.json"));
    let mut s: Settings = settings::load(&file);
    let mut favorites: Favorites = settings::load(&favorites_file);
    if favorites.take_from(&mut s) {
        // First where they go, then where they leave.
        let saved = settings::save(&favorites_file, &favorites).and_then(|()| settings::save(&file, &s));
        if let Err(e) = saved {
            log::error!("favorites: {e}");
        }
    }
    s.take_old_logging();
    s.move_old_hotkeys();
    // Lists are filtered while one types, always.
    s.other.shift_remove("DynamicModSearchEnabled");
    s.language_of_system |= matches!(s.language_file.as_deref(), None | Some("" | "auto"));
    let chosen = s.language_file.as_deref().filter(|_| !s.language_of_system);
    s.language_file = Some(Lang::choose(&paths.language(), chosen));
    (s, favorites)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine() -> (tempfile::TempDir, Engine) {
        let t = tempfile::tempdir().unwrap();
        let paths = Paths { base: t.path().into() };
        fsx::write_atomic(&paths.settings("Settings.json"), r#"{"SelectedGameIndex":1,"LanguageFile":"en.json"}"#).unwrap();
        for d in ["Raiden/Casual", "Raiden/DISABLED_Red", "Nahida/DISABLED_Leaf"] {
            std::fs::create_dir_all(t.path().join("XXMI/GIMI/Mods").join(d)).unwrap();
        }
        let e = Engine::start(paths);
        (t, e)
    }

    fn path(e: &Engine, name: &str) -> PathBuf {
        e.library().mods.iter().find(|m| m.name == name).unwrap().path.clone()
    }

    #[test]
    fn hidden_mods_count_nowhere() {
        let m = |active, nsfw, broken| Mod { category: "Other".into(), active, nsfw, broken, ..Default::default() };
        let mods = vec![m(true, false, false), m(true, true, false), m(true, true, true), m(false, false, true)];
        let categories = vec![Category { name: "Other".into(), count: 4, active: 3, ..Default::default() }];
        let lib = Library { mods, categories, ..Default::default() };
        let of = |hide_nsfw_mods, hide_broken_mods| {
            let s = Settings { hide_nsfw_mods, hide_broken_mods, ..Default::default() };
            let c = &lib.visible_categories(&s)[0];
            (c.count, c.active)
        };
        assert_eq!((of(false, false), of(true, false), of(true, true)), ((4, 3), (2, 1), (1, 1)));
    }

    #[test]
    fn toggling_resolves_conflicts_as_configured() {
        let (_t, e) = engine();
        e.toggle(&path(&e, "Red"), false).unwrap();
        let active = |e: &Engine| e.library().mods.iter().filter(|m| m.active).map(|m| m.name.clone()).collect::<Vec<_>>();
        assert_eq!(active(&e), ["Red"]);
        assert_eq!(e.library().categories.iter().find(|c| c.name == "Raiden").unwrap().active, 1);
        e.edit(|s| s.auto_deactivate_conflicting_mods = false);
        let casual = path(&e, "Casual");
        assert!(matches!(e.toggle(&casual, false), Err(Error::Conflict { active, .. }) if active == ["Red"]));
        e.toggle(&casual, true).unwrap();
        assert_eq!(active(&e).len(), 2);
    }

    #[test]
    fn favorites_presets_and_renames() {
        let (_t, e) = engine();
        e.save_preset("one").unwrap();
        let m = e.library().mods.iter().find(|m| m.name == "Red").unwrap().clone();
        e.toggle_favorite_mod(&m);
        let c = e.library().categories.iter().find(|c| c.name == "Raiden").unwrap().clone();
        e.rename_category(&c, "Ei").unwrap();
        let m = e.library().mods.iter().find(|m| m.name == "Red").unwrap().clone();
        assert!(m.favorite && m.category == "Ei");
        let p = e.rename_mod(&m.path, "Crimson").unwrap();
        assert!(p.ends_with("Ei/DISABLED_Crimson") && p.is_dir());
        assert!(e.rename_mod(&p, "a/b").is_err());
        // The star and the preset follow the new names.
        assert!(e.library().mods.iter().find(|m| m.name == "Crimson").unwrap().favorite);
        assert_eq!(e.preset("one").0, ["Ei|Casual"]);
        e.deactivate_all().unwrap();
        assert!(!e.preset("one").1);
        e.apply_preset("one").unwrap();
        assert!(e.preset("one").1);
        assert!(e.library().mods.iter().find(|m| m.name == "Casual").unwrap().active);
        let p = e.move_mod(&path(&e, "Casual"), "Nahida").unwrap();
        assert!(p.ends_with("Nahida/Casual"));
        assert_eq!(e.preset("one").0, ["Nahida|Casual"]);
    }

    fn wait(e: &Engine, done: impl Fn() -> bool) {
        for _ in 0..2000 {
            if done() && !e.queue().jobs().iter().any(|j| e.queue().is_open(j.id)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("took too long");
    }

    #[test]
    fn a_rival_that_is_stuck_leaves_all_as_it_was() {
        let (_t, e) = engine();
        let (red, casual) = (path(&e, "Red"), path(&e, "Casual"));
        // Switching off is a rename to a name that is too long.
        let long = casual.with_file_name("x".repeat(250));
        std::fs::rename(&casual, &long).unwrap();
        std::fs::create_dir(&casual).unwrap();
        e.reload();
        assert!(e.toggle(&red, false).is_err());
        e.reload();
        let active = |name: &str| e.library().mods.iter().any(|m| m.name == name && m.active);
        assert!(active("Casual") && active(&"x".repeat(250)) && !active("Red"));
    }

    #[test]
    fn inis_are_read_again_when_they_change() {
        let (_t, e) = engine();
        let red = path(&e, "Red");
        let write = |text: &str| fsx::write_atomic(&e.now_at(&red).join("red.ini"), text).unwrap();
        let namespaces = || e.library().mods.iter().find(|m| m.name == "Red").unwrap().namespaces.len();
        write("namespace = Lumen\\Red\n[KeyHat]\nkey = h\n[KeySwap]\nkey = 1\n");
        e.edit_mod(&red, |j| j.set("favoriteHotkeys", vec!["H"])).unwrap();
        e.read_inis();
        assert_eq!(namespaces(), 1);
        assert_eq!(hotkeys::load(&red).hotkeys.len(), 2);
        // The star of version 4 was its key. It stays when the key changes.
        let stars = || ModJson::load(&e.now_at(&red)).unwrap().favorite_hotkeys();
        assert_eq!(stars(), ["red.ini|keyhat|key"]);
        e.set_hotkey(&red, Some("red.ini|keyhat|key"), Some("J")).unwrap();
        e.star_hotkey(&red, "red.ini|keyswap|key", true).unwrap();
        assert_eq!(stars().len(), 2);
        // Switched on it is the same mod, and nothing is written.
        e.read_inis();
        e.toggle(&red, false).unwrap();
        let revision = e.revision();
        e.read_inis();
        assert_eq!(e.revision(), revision);
        write("[KeyHat]\nkey = h\n");
        e.read_inis();
        assert_eq!((namespaces(), hotkeys::load(&e.now_at(&red)).hotkeys.len()), (0, 1));
    }

    #[test]
    fn a_capture_goes_with_the_mod() {
        let (t, e) = engine();
        e.edit(|s| s.auto_create_mod_thumbnails = true);
        let from = t.path().join("shots");
        std::fs::create_dir(&from).unwrap();
        e.set_screenshots_dir(Some(&from));
        let shoot = |name: &str| image::RgbImage::new(80, 60).save(from.join(name)).unwrap();
        shoot("before.png");
        let red = path(&e, "Red");
        e.capture_into(&red);
        shoot("1.png");
        wait(&e, || e.capture_count(&red) == Some(1));
        let on = e.toggle(&red, false).unwrap();
        let now = e.rename_mod(&on, "Crimson").unwrap();
        shoot("2.png");
        wait(&e, || e.capture_count(&now) == Some(2));
        assert_eq!((e.now_at(&red), library::previews(&now).len()), (now.clone(), 2));
        e.end_capture(true);
        wait(&e, || now.join("minitile.jpg").is_file());
        assert_eq!((e.capture_count(&now), library::previews(&now).len()), (None, 2));
        // Cancelled, the pictures it took go again.
        e.capture_into(&now);
        shoot("3.png");
        wait(&e, || e.capture_count(&now) == Some(1));
        e.end_capture(false);
        wait(&e, || library::previews(&now).len() == 2);
        assert!(!red.exists() && from.join("3.png").is_file());
    }

    #[test]
    fn a_deleted_category_leaves_the_lists() {
        let (_t, e) = engine();
        e.set_listed(CategoryList::Pinned, "Raiden", true);
        e.toggle_favorite_category("Raiden");
        let c = e.library().categories.iter().find(|c| c.name == "Raiden").unwrap().clone();
        e.edit_category_lists(|l| l.retain(|x| !fsx::eq_ci(x, &c.name)));
        let game = e.game().unwrap();
        assert!(e.settings().list(CategoryList::Pinned, game).is_empty());
        assert!(!Favorites::has(&e.favorites().favorite_categories, game, "Raiden"));
    }

    #[test]
    fn old_favorites_and_an_automatic_language() {
        let t = tempfile::tempdir().unwrap();
        let paths = Paths { base: t.path().into() };
        for code in ["en", "pl"] {
            fsx::write_atomic(&paths.language().join(format!("{code}.json")), "{}").unwrap();
        }
        let old = r#"{"LanguageFile":"auto","FavoriteMods":{"GIMI":["Red"]},"TileSize":200}"#;
        fsx::write_atomic(&paths.settings("Settings.json"), old).unwrap();
        let (s, f) = read_settings(&paths);
        assert_ne!(s.language_file.as_deref(), Some("auto"));
        assert!(s.language_of_system);
        assert_eq!((s.tile_size, &f.favorite_mods["GIMI"][..]), (200, &["Red".to_owned()][..]));
        let text = std::fs::read_to_string(paths.settings("Settings.json")).unwrap();
        assert!(!text.contains("FavoriteMods") && paths.settings("Favorites.json").is_file());
        // A language that is gone is no language.
        fsx::write_atomic(&paths.settings("Settings.json"), r#"{"LanguageFile":"xx.json"}"#).unwrap();
        assert_ne!(read_settings(&paths).0.language_file.as_deref(), Some("xx.json"));
    }

    #[test]
    fn the_overlay_sees_what_the_main_window_changes() {
        let (t, main) = engine();
        let overlay = Engine::start(Paths { base: t.path().into() });
        main.edit(|s| s.hide_broken_mods = true);
        main.toggle_favorite_mod(&main.library().mods.iter().find(|m| m.name == "Red").unwrap().clone());
        main.toggle(&path(&main, "Leaf"), false).unwrap();
        overlay.catch_up();
        assert!(overlay.settings().hide_broken_mods);
        let lib = overlay.library();
        let is = |name: &str| lib.mods.iter().find(|m| m.name == name).map(|m| (m.active, m.favorite));
        assert_eq!((is("Red"), is("Leaf")), (Some((false, true)), Some((true, false))));
    }

    #[test]
    fn the_overlay_leaves_running_installs_alone() {
        let (t, e) = engine();
        let part = e.paths().temp().join("install-1/mod.part");
        fsx::write_atomic(&part, "half").unwrap();
        Engine::start(Paths { base: t.path().into() });
        assert!(part.is_file());
    }

    #[test]
    fn installs_folders_and_archives_from_disk() {
        let (t, e) = engine();
        let source = t.path().join("from/Nice Mod");
        fsx::write_atomic(&source.join("mod.ini"), "[KeyHat]\nkey = y\n").unwrap();
        let zip = t.path().join("from/Zipped.zip");
        crate::archive::create_zip(&zip, &[("Inner/a.ini".into(), source.join("mod.ini"))]).unwrap();
        for s in [&source, &zip, &source] {
            e.install_local(s, "Nahida");
            while e.queue().jobs().iter().any(|j| e.queue().is_open(j.id)) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let mods = t.path().join("XXMI/GIMI/Mods/Nahida");
        for f in ["DISABLED_Nice Mod/hotkeys.json", "DISABLED_Nice Mod_1/mod.ini", "DISABLED_Zipped/a.ini"] {
            assert!(mods.join(f).is_file(), "{f}");
        }
        assert!(source.join("mod.ini").is_file());
        assert_eq!(e.guess_category("raiden_swimsuit").as_deref(), Some("Raiden"));
    }

    /// Runs what is queued and gives each question to `answer`.
    fn finish(e: &Engine, mut answer: impl FnMut(&CropRequest) -> CropAnswer) {
        for _ in 0..2000 {
            if let Some(r) = e.crop_request() {
                e.answer_crop(r.id, answer(&r));
            } else if !e.queue().jobs().iter().any(|j| e.queue().is_open(j.id)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the queue does not end");
    }

    fn picture(path: &Path, w: u32, h: u32) {
        image::RgbImage::from_pixel(w, h, image::Rgb([9, 99, 200])).save(path).unwrap();
    }

    #[test]
    fn one_question_for_both_tiles_of_a_mod() {
        let (_t, e) = engine();
        let dir = path(&e, "Casual");
        picture(&dir.join("preview001.png"), 800, 900);
        e.optimize_one(&dir, false);
        let mut asked = 0;
        finish(&e, |r| {
            asked += 1;
            assert_eq!((r.name.as_str(), r.more, r.previews), ("Casual", false, false));
            let mut plan = r.plan.clone();
            assert!(plan.tiles[1].take().is_some());
            CropAnswer::Use(plan)
        });
        assert_eq!(asked, 1);
        assert!(dir.join("minitile.jpg").is_file() && !dir.join("minitile-wide.jpg").exists());
        // Switched on, the setting asks nothing.
        e.edit(|s| s.auto_create_mod_thumbnails = true);
        e.optimize_one(&dir, false);
        finish(&e, |_| panic!("a question"));
        assert!(dir.join("minitile-wide.jpg").is_file());
    }

    #[test]
    fn questions_of_a_batch_can_be_ended_or_stopped() {
        let (_t, e) = engine();
        let dirs = ["Casual", "Red", "Leaf"].map(|n| path(&e, n));
        dirs.iter().for_each(|d| picture(&d.join("preview001.png"), 80, 90));
        e.optimize_all();
        finish(&e, |r| {
            assert!(r.more);
            CropAnswer::Stop
        });
        assert_eq!(e.queue().jobs()[0].state, crate::queue::JobState::Cancelled);
        assert!(!dirs.iter().any(|d| d.join("minitile.jpg").exists()));
        e.optimize_all();
        let mut asked = 0;
        finish(&e, |r| {
            asked += 1;
            CropAnswer::UseAndGoOn(r.plan.clone())
        });
        assert_eq!(asked, 1);
        assert!(dirs.iter().all(|d| d.join("minitile.jpg").is_file()));
    }

    #[test]
    fn pictures_that_were_added_go_when_the_user_stops() {
        let (t, e) = engine();
        let dir = path(&e, "Casual");
        let source = t.path().join("shot.png");
        picture(&source, 80, 90);
        e.add_previews(&dir, vec![source.clone()], false);
        finish(&e, |_| CropAnswer::Stop);
        assert!(source.is_file() && library::previews(&dir).is_empty());
        // Between adding and the start of the job the mod is switched off.
        let off = e.toggle(&dir, false).unwrap();
        e.add_previews(&dir, vec![source], false);
        finish(&e, |r| CropAnswer::Use(r.plan.clone()));
        assert!(!dir.exists() && off.join("preview.jpg").is_file() && off.join("minitile.jpg").is_file());
    }
}
