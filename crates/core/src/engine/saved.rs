//! The queue outlives the program. What waits or runs is kept in
//! `Settings/Queue.json`, and starts again with the next start of the
//! program: a job that was not done from its beginning, the others after it.

use std::cell::Cell;
use std::sync::mpsc;

use serde::{Deserialize, Serialize};

use super::*;
use crate::gamebanana;
use crate::presets::Shared;

/// A job that ends the whole program each time is not started forever.
const MOST_TRIES: u32 = 3;

/// What a job does, in a form a file can hold. Those that make no sense
/// later, such as an update of the program, have none.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) enum Task {
    Install(Box<Request>),
    InstallAll { requests: Vec<Request>, preset: Option<Shared> },
    Preset(Shared),
    Local {
        source: PathBuf,
        category: String,
        /// Only for a pack.
        #[serde(default)]
        replace: bool,
    },
    Previews { dir: PathBuf, replace: bool },
    AllPreviews { only_missing: bool, replace: bool },
    Metadata,
    Categories,
    Icon { dir: PathBuf, character: gamebanana::Category },
    Starter,
    Xxmi,
    AddPreviews { dir: PathBuf, files: Vec<PathBuf>, is_category: bool },
    OptimizeAll,
    Convert,
    Optimize { dir: PathBuf, is_category: bool },
    Tiles { dir: PathBuf, is_category: bool },
    Backup,
    Restore(usize),
    Hotkeys,
    Import(Vec<Item>),
    Pack { mods: Vec<PathBuf>, to: PathBuf },
}

#[derive(Serialize, Deserialize)]
struct Saved {
    /// The tag of the game that was chosen.
    game: Option<String>,
    /// How often it was started and the program ended before it did.
    #[serde(default)]
    tries: u32,
    task: Task,
}

thread_local! {
    /// The game of the job that is put back, which may be another one than
    /// the one that is chosen now.
    static GAME: Cell<Option<Game>> = const { Cell::new(None) };
}

impl Engine {
    /// The game a new job is for.
    pub(super) fn job_game(&self) -> Option<Game> {
        GAME.get().or_else(|| self.settings().game())
    }

    /// Notes what the job `id` does, so it can be put back.
    pub(super) fn keep(&self, id: u64, game: Option<Game>, task: Task) {
        let saved = Saved { game: game.map(|g| g.tag().into()), tries: 0, task };
        match serde_json::to_value(saved) {
            Ok(v) => self.queue().keep(id, v),
            Err(e) => log::error!("the queue: {e}"),
        }
    }

    fn queue_file(&self) -> PathBuf {
        self.0.paths.settings("Queue.json")
    }

    /// Puts back what was not done the last time, and keeps the file up to
    /// date from then on. Only for the process with the main window.
    pub(super) fn resume_queue(&self) {
        let file = self.queue_file();
        // One by one: what a newer version wrote must not cost the rest.
        let list = fsx::read_text(&file).ok().and_then(|t| serde_json::from_str::<Vec<serde_json::Value>>(&t).ok());
        let mut count = 0;
        for v in list.unwrap_or_default() {
            let saved: Saved = match serde_json::from_value(v) {
                Ok(s) => s,
                Err(e) => {
                    log::warn!("Queue.json: {e}");
                    continue;
                }
            };
            if saved.tries >= MOST_TRIES {
                log::warn!("not started again after {} tries: {:?}", saved.tries, saved.task);
                continue;
            }
            GAME.set(Game::ALL.into_iter().find(|g| saved.game.as_deref() == Some(g.tag())));
            if let Some(id) = self.start_task(saved.task) {
                self.queue().set_tries(id, saved.tries);
                count += 1;
            }
            GAME.set(None);
        }
        if count > 0 {
            log::info!("{count} jobs go on");
            self.notify(NoticeKind::Info, self.lang().format("queue.resumed", &[&count]));
        }
        let (tx, changes) = mpsc::channel();
        self.queue().on_change(move || {
            let _ = tx.send(());
        });
        self.write_queue(false);
        let e = self.clone();
        std::thread::spawn(move || {
            while changes.recv().is_ok() {
                // Changes come in groups.
                std::thread::sleep(Duration::from_millis(100));
                while changes.try_recv().is_ok() {}
                e.write_queue(false);
            }
        });
    }

    /// The program ends as it should: no job is to blame for that.
    pub fn leave_queue(&self) {
        if self.queue().is_kept() {
            self.write_queue(true);
        }
    }

    fn write_queue(&self, leaves: bool) {
        // One at a time, and nothing after the last one: the jobs still run
        // while the program ends.
        let mut left = self.0.queue_left.lock();
        if *left {
            return;
        }
        *left = leaves;
        let list: Vec<serde_json::Value> = self.queue().kept(leaves).into_iter().map(|(mut v, tries)| {
            v["tries"] = tries.into();
            v
        }).collect();
        let file = self.queue_file();
        let done = if list.is_empty() {
            match std::fs::remove_file(&file) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(Error::msg(e.to_string())),
                _ => Ok(()),
            }
        } else {
            serde_json::to_string(&list).map_err(Error::from).and_then(|t| fsx::write_atomic(&file, t))
        };
        if let Err(e) = done {
            log::error!("Queue.json: {e}");
        }
    }

    fn start_task(&self, task: Task) -> Option<u64> {
        let before = self.queue().last();
        match task {
            Task::Install(r) => self.install(*r),
            Task::InstallAll { requests, preset } => self.install_all(requests, preset),
            Task::Preset(shared) => self.take_shared(shared),
            Task::Local { source, category, replace } => self.install_local_in(self.place(), &source, &category, replace),
            Task::Previews { dir, replace } => self.refetch_previews(&dir, replace),
            Task::AllPreviews { only_missing, replace } => self.fetch_all_previews(only_missing, replace),
            Task::Metadata => self.fetch_metadata(),
            Task::Categories => self.create_character_categories(),
            Task::Icon { dir, character } => self.fetch_category_icon(&dir, &character),
            Task::Starter => self.install_starter_pack(),
            Task::Xxmi => self.install_xxmi(),
            Task::AddPreviews { dir, files, is_category } => self.add_previews(&dir, files, is_category),
            Task::OptimizeAll => self.optimize_all(),
            Task::Convert => self.convert_pictures(),
            Task::Optimize { dir, is_category } => self.optimize_one(&dir, is_category),
            Task::Tiles { dir, is_category } => self.remake_tiles(&dir, is_category),
            Task::Backup => self.backup_create(),
            Task::Restore(n) => self.backup_restore(n),
            Task::Hotkeys => self.detect_hotkeys(),
            Task::Import(items) => self.import_these(items),
            Task::Pack { mods, to } => self.export_pack(mods, &to),
        }
        Some(self.queue().last()).filter(|id| *id != before)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::JobState;

    /// An engine whose queue is held up, so nothing starts.
    fn held(base: &Path) -> (Engine, mpsc::Sender<()>) {
        let e = Engine::open(Paths { base: base.into() });
        let (go, wait) = mpsc::channel::<()>();
        let wait = Mutex::new(wait);
        let id = e.queue().push("hold", "hold", move |_| {
            let _ = wait.lock().recv();
            Ok(())
        });
        while e.queue().jobs().iter().any(|j| j.id == id && j.state == JobState::Queued) {
            std::thread::sleep(Duration::from_millis(1));
        }
        (e, go)
    }

    fn waiting(e: &Engine) -> Vec<String> {
        e.queue().jobs().into_iter().filter(|j| j.title != "hold" && j.state == JobState::Queued).map(|j| j.title).collect()
    }

    #[test]
    fn the_queue_goes_on_after_a_restart() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("Settings/Queue.json");
        let (e, _go) = held(t.path());
        e.set_game(Some(Game::Genshin));
        e.resume_queue();
        let request = |id: u64, name: &str| Request {
            id,
            name: name.into(),
            files: vec![gamebanana::File { id: 7, name: "a.zip".into(), url: "https://example.org/a".into(), ..Default::default() }],
            quiet: true,
            ..Default::default()
        };
        e.install(request(1, "First"));
        e.install(request(2, "Second"));
        e.set_game(Some(Game::Zzz));
        e.detect_hotkeys();
        e.install(request(3, "Third"));
        // The user cancels one and puts the others into another order.
        let ids: Vec<u64> = e.queue().jobs().iter().map(|j| j.id).collect();
        e.queue().cancel(ids[2]);
        e.queue().arrange(&[ids[4], ids[1], ids[3]]);
        let order = waiting(&e);
        assert_eq!((order.len(), &*order[0], &*order[1]), (3, "Third", "First"));
        e.leave_queue();
        // What happens while the program ends is not written any more.
        ids.iter().for_each(|id| e.queue().cancel(*id));
        std::thread::sleep(Duration::from_millis(250));

        let (e, _go) = held(t.path());
        e.set_game(Some(Game::StarRail));
        e.resume_queue();
        assert_eq!(waiting(&e), order);
        // Each is for the game it was for, with all it needs.
        let kept = e.queue().kept(false);
        let games: Vec<&str> = kept.iter().map(|(v, _)| v["game"].as_str().unwrap()).collect();
        assert_eq!(games, ["ZZMI", "GIMI", "ZZMI"]);
        let saved: Saved = serde_json::from_value(kept[1].0.clone()).unwrap();
        let Task::Install(r) = saved.task else { panic!("not an installation") };
        assert_eq!((r.id, r.files[0].id, &*r.files[0].url, r.quiet), (1, 7, "https://example.org/a", true));
        // With nothing left there is no file.
        assert!(file.is_file());
        e.queue().jobs().iter().for_each(|j| e.queue().cancel(j.id));
        e.leave_queue();
        assert!(!file.exists());
    }

    #[test]
    fn a_job_that_ends_the_program_is_not_started_forever() {
        let t = tempfile::tempdir().unwrap();
        let entry = |tries: u32| serde_json::json!({ "game": "GIMI", "tries": tries, "task": "Hotkeys" });
        let unknown = serde_json::json!({ "game": "GIMI", "task": { "FromTheFuture": 1 } });
        let list = |tries| serde_json::json!([unknown, entry(tries)]).to_string();
        for (tries, count) in [(2, 1), (3, 0)] {
            fsx::write_atomic(&t.path().join("Settings/Queue.json"), list(tries)).unwrap();
            let (e, go) = held(t.path());
            e.resume_queue();
            assert_eq!(waiting(&e).len(), count);
            drop(go);
        }
        // One that runs counts, unless the program is closed as it should be.
        let q = Queue::new(Arc::new(|| {}));
        let (go, wait) = mpsc::channel::<()>();
        let wait = Mutex::new(wait);
        let id = q.push("a", "a", move |_| {
            let _ = wait.lock().recv();
            Ok(())
        });
        q.keep(id, "a".into());
        while q.jobs()[0].state != JobState::Running {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!((q.kept(false)[0].1, q.kept(true)[0].1), (1, 0));
        drop(go);
    }
}
