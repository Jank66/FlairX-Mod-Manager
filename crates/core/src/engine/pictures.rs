//! Previews, tiles, crops and screenshots.

use super::*;
use crate::error::IoContext;

/// The user, as a job sees him: he can be asked about tiles until he wants
/// no more questions.
pub(super) struct User<'a> {
    engine: &'a Engine,
    ctx: &'a JobCtx,
    /// The job has more than one mod.
    more: bool,
    silent: AtomicBool,
}

impl<'a> User<'a> {
    pub fn new(engine: &'a Engine, ctx: &'a JobCtx, more: bool) -> Self {
        Self { engine, ctx, more, silent: AtomicBool::new(false) }
    }

    /// Shows the question about the mod `name` and waits for the answer.
    pub fn ask(&self, name: &str, a: &Ask) -> Result<Plan> {
        self.ask_nth(name, a, (1, 1))
    }

    /// The same for one question of several.
    pub fn ask_nth(&self, name: &str, a: &Ask, nth: (usize, usize)) -> Result<Plan> {
        let _one = self.engine.0.asking.lock();
        self.ctx.check()?;
        if self.silent.load(Ordering::Relaxed) {
            return Ok(a.plan.clone());
        }
        match self.engine.wait_for_answer(name, a, nth, self.more, self.ctx)? {
            CropAnswer::Use(plan) => Ok(plan),
            CropAnswer::UseAndGoOn(plan) => {
                self.silent.store(true, Ordering::Relaxed);
                Ok(plan)
            }
            CropAnswer::Skip => Ok(Plan::default()),
            CropAnswer::Stop => {
                self.ctx.stop();
                Err(Error::Cancelled)
            }
        }
    }
}

impl Engine {
    /// Copies pictures into a mod, or one of them into a category, and
    /// finishes them.
    pub fn add_previews(&self, dir: &Path, files: Vec<PathBuf>, is_category: bool) {
        let path = dir.to_path_buf();
        let key = format!("add:{}:{files:?}", dir.display());
        let task = Task::AddPreviews { dir: dir.into(), files: files.clone(), is_category };
        let id = self.job(library::clean_name(&fsx::name_of(dir)), &key, move |e, ctx| {
            let dir = e.place_of(&path)?;
            if is_category {
                if let Some(f) = files.iter().find(|f| images::is_image(f)) {
                    images::set_category_picture(&dir, f)?;
                }
                return e.process_images(&dir, true, true, ctx).map(|()| String::new());
            }
            let mut added = Vec::new();
            let result = files.iter().filter(|f| images::is_image(f)).try_for_each(|f| {
                added.push(images::add_preview(&dir, f)?);
                Ok(())
            });
            let result = result.and_then(|()| e.process_images(&dir, false, true, ctx));
            if result.is_err() {
                // Copies that were not finished.
                added.iter().for_each(|p| drop(std::fs::remove_file(p)));
            }
            result.map(|()| String::new())
        });
        self.keep(id, self.job_game(), task);
    }

    pub fn delete_preview(&self, file: &Path) -> Result<()> {
        platform::trash(file)?;
        self.changed();
        Ok(())
    }

    pub(super) fn image_options(&self) -> images::Options {
        images::Options::from_settings(&self.settings())
    }

    /// The folder of a mod a job was queued for.
    pub(super) fn place_of(&self, path: &Path) -> Result<PathBuf> {
        library::locate(&self.now_at(path)).ok_or_else(|| Error::msg(format!("\"{}\" is gone", fsx::name_of(path))))
    }

    /// Takes over a mod that a job changed, wherever it is now.
    pub(super) fn patch_moved(&self, path: &Path) {
        let now = library::locate(&self.now_at(path));
        self.patch(now.as_deref().unwrap_or(path), now.as_deref());
    }

    /// Finishes the pictures of one mod or category. `remake`: also the tiles
    /// of a category that has them.
    pub(super) fn process_images(&self, dir: &Path, is_category: bool, remake: bool, ctx: &JobCtx) -> Result<()> {
        let user = User::new(self, ctx, false);
        let name = library::clean_name(&fsx::name_of(dir)).to_owned();
        let ask = |a: &Ask| user.ask(&name, a);
        let o = self.image_options();
        if is_category {
            images::process_category(dir, &o, remake, Some(&ask))?;
            self.reload();
        } else {
            images::process_mod(dir, &o, Some(&ask))?;
            self.patch_moved(dir);
        }
        Ok(())
    }

    pub fn optimize_all(&self) {
        let title = self.lang().get("pictures.optimize").to_owned();
        let id = self.job_here(&title, "optimize", |e, ctx, game, dir| {
            let threads = e.settings().image_optimizer_thread_count;
            // The threads are for the mods, each of which gets one.
            let o = images::Options { threads: 1, ..e.image_options() };
            let mut todo = picture_folders(&e.library_of(game, dir));
            todo.retain(|(p, category)| o.redo || *category || !images::is_mod_done(p, o.format));
            let user = User::new(e, ctx, todo.len() > 1);
            let threads = if threads > 0 { threads as usize } else { queue::threads() };
            let result = ctx.each(&todo, threads.min(64), folder_name, |folder| {
                let ask = |a: &Ask| user.ask(&folder_name(folder), a);
                match folder {
                    // As in version 4: only a new picture is worth a question.
                    (dir, true) => images::process_category(dir, &o, false, None)?,
                    (dir, false) => images::process_mod(dir, &o, Some(&ask))?,
                }
                Ok(true)
            });
            e.reload();
            Ok(e.summary(ctx, result?))
        });
        self.keep(id, self.job_game(), Task::OptimizeAll);
    }

    /// Brings all finished pictures into the format of the settings.
    pub fn convert_pictures(&self) {
        let title = self.lang().get("pictures.convert_title").to_owned();
        let id = self.job_here(&title, "convert", |e, ctx, game, dir| {
            let o = images::Options { threads: 1, ..e.image_options() };
            let result = ctx.each(&picture_folders(&e.library_of(game, dir)), queue::threads(), folder_name, |(dir, _)| {
                Ok(images::convert_all(dir, &o) > 0)
            });
            e.reload();
            Ok(e.summary(ctx, result?))
        });
        self.keep(id, self.job_game(), Task::Convert);
    }

    pub fn optimize_one(&self, dir: &Path, is_category: bool) {
        let path = dir.to_path_buf();
        let title = library::clean_name(&fsx::name_of(dir)).to_owned();
        let id = self.job(&title, &format!("optimize:{}", dir.display()), move |e, ctx| {
            e.process_images(&e.place_of(&path)?, is_category, false, ctx).map(|()| String::new())
        });
        self.keep(id, self.job_game(), Task::Optimize { dir: dir.into(), is_category });
    }

    /// Lets the user choose the tiles again.
    pub fn remake_tiles(&self, dir: &Path, is_category: bool) {
        let path = dir.to_path_buf();
        let name = library::clean_name(&fsx::name_of(dir)).to_owned();
        let id = self.job(&name.clone(), &format!("tiles:{}", dir.display()), move |e, ctx| {
            let dir = e.place_of(&path)?;
            if !fsx::files(&dir).iter().any(|p| images::is_source(p)) {
                e.notify(NoticeKind::Info, e.lang().get("pictures.no_pictures"));
                return Ok(String::new());
            }
            if is_category {
                e.process_images(&dir, true, true, ctx)?;
            } else {
                // Choosing this by hand means wanting to be asked.
                let user = User::new(e, ctx, false);
                images::remake_tiles(&dir, &e.image_options(), Some(&|a: &Ask| user.ask(&name, a)))?;
                e.patch_moved(&dir);
            }
            Ok(String::new())
        });
        self.keep(id, self.job_game(), Task::Tiles { dir: dir.into(), is_category });
    }

    fn wait_for_answer(
        &self,
        name: &str,
        a: &Ask,
        nth: (usize, usize),
        more: bool,
        ctx: &JobCtx,
    ) -> Result<CropAnswer> {
        static ID: AtomicU64 = AtomicU64::new(1);
        let _turn = ctx.turn_to_ask()?;
        let request = CropRequest {
            id: ID.fetch_add(1, Ordering::Relaxed),
            job: ctx.id(),
            name: name.to_owned(),
            sources: a.sources.to_vec(),
            plan: a.plan.clone(),
            previews: a.previews,
            nth,
            more,
        };
        // While waiting there is time to look at the other pictures.
        let mut todo: Vec<(PathBuf, usize)> = a.sources.iter().rev().flat_map(|s| [(s.clone(), 1), (s.clone(), 0)]).collect();
        let strategy = self.image_options().strategy;
        let mut q = self.0.question.lock();
        *q = Question { request: Some(Arc::new(request)), ..Default::default() };
        self.changed();
        let answer = loop {
            if let Some(answer) = q.answer.take() {
                break Ok(answer);
            }
            if ctx.cancelled() {
                break Err(Error::Cancelled);
            }
            if let Some((source, tile)) = todo.pop() {
                let found = parking_lot::MutexGuard::unlocked(&mut q, || {
                    images::suggest_for(&source, images::TILES[tile], strategy)
                });
                q.suggested.extend(found.ok().map(|crop| ((source, tile), crop)));
            } else {
                self.0.answered.wait_for(&mut q, Duration::from_millis(200));
            }
        };
        *q = Question::default();
        drop(q);
        self.changed();
        answer
    }

    /// What a job wants to know.
    pub fn crop_request(&self) -> Option<Arc<CropRequest>> {
        self.0.question.lock().request.clone()
    }

    /// The part of `source` that suits a tile best, once that is known.
    pub fn suggested_crop(&self, source: &Path, tile: usize) -> Option<Crop> {
        self.0.question.lock().suggested.get(&(source.to_path_buf(), tile)).copied()
    }

    pub fn answer_crop(&self, id: u64, answer: CropAnswer) {
        let mut q = self.0.question.lock();
        if q.request.take_if(|r| r.id == id).is_some() {
            q.answer = Some(answer);
            self.0.answered.notify_all();
        }
    }

    pub fn screenshots_dir(&self) -> PathBuf {
        crate::screenshots::directory(&self.0.paths, &self.settings().screenshot_capture_directory)
    }

    pub fn set_screenshots_dir(&self, dir: Option<&Path>) {
        let text = dir.map_or(String::new(), |d| self.0.paths.portable_form(d));
        self.edit(|s| s.screenshot_capture_directory = text);
    }

    /// Copies every new screenshot into the mod in `dir`, until
    /// [`Self::end_capture`].
    pub fn capture_into(&self, dir: &Path) {
        self.end_capture(true);
        let (e, at) = (self.clone(), dir.to_path_buf());
        let take = move |picture: &Path| {
            // The mod cannot move while this has the lock.
            let _files = e.0.files.lock();
            images::add_preview(&e.now_at(&at), picture)
        };
        let e = self.clone();
        let from = self.screenshots_dir();
        if let Err(e) = std::fs::create_dir_all(&from).at(&from) {
            self.notify(NoticeKind::Error, e.to_string());
        }
        let capture = Capture::start(from, dir.into(), take, move || e.changed());
        *self.0.capture.lock() = Some(capture);
        self.changed();
    }

    /// Ends the capture that runs, if one does. The pictures it took are
    /// finished like others when `keep` is set, or deleted.
    pub fn end_capture(&self, keep: bool) {
        let Some(capture) = self.0.capture.lock().take() else { return };
        self.changed();
        let e = self.clone();
        std::thread::spawn(move || {
            let from = capture.mod_dir.clone();
            let taken = capture.finish();
            let dir = e.now_at(&from);
            if taken.is_empty() || !dir.is_dir() {
                return;
            }
            if keep {
                e.optimize_one(&dir, false);
                return;
            }
            for file in taken.iter().map(|name| dir.join(name)) {
                if let Err(err) = std::fs::remove_file(&file) {
                    log::error!("{}: {err}", file.display());
                }
            }
            e.notify(NoticeKind::Info, e.lang().get("pictures.capture_cancelled"));
        });
    }

    /// Pictures taken so far, while a capture for the mod in `dir` runs.
    pub fn capture_count(&self, dir: &Path) -> Option<usize> {
        self.0.capture.lock().as_ref().filter(|c| self.now_at(&c.mod_dir) == dir).map(Capture::count)
    }
}

/// Every category and mod, and whether it is a category.
fn picture_folders(lib: &Library) -> Vec<(PathBuf, bool)> {
    let categories = lib.categories.iter().map(|c| (c.path.clone(), true));
    categories.chain(lib.mods.iter().map(|m| (m.path.clone(), false))).collect()
}

fn folder_name((dir, _): &(PathBuf, bool)) -> String {
    library::clean_name(&fsx::name_of(dir)).to_owned()
}
