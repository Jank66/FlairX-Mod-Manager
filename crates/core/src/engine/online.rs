//! What comes from the network: installs, updates, XXMI, the program itself.

use std::hash::{DefaultHasher, Hash, Hasher};

use super::pictures::User;
use super::*;
use crate::gamebanana;
use crate::presets::Shared;
#[cfg(not(windows))]
use crate::{error::IoContext, proton::{self, Place}};
#[cfg(not(windows))]
use std::process::Stdio;

/// What came of starting XXMI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Launch {
    Started,
    NoXxmi,
    /// Linux: umu has to be installed first.
    NoUmu,
    /// Linux: the game is one of Steam, which has to be told of XXMI first.
    AskSteam,
}

impl Engine {
    /// Installs or updates a mod.
    pub fn install(&self, request: Request) {
        self.install_in(self.place(), request);
    }

    /// Several mods, and then the preset they are for. First the user is asked
    /// about the tiles of the new ones, one after the other. From then on it
    /// goes by itself.
    pub fn install_all(&self, requests: Vec<Request>, preset: Option<Shared>) {
        let (place, again) = (self.place(), preset.clone());
        let go = {
            let place = place.clone();
            move |e: &Engine, requests: Vec<Request>| {
                requests.into_iter().for_each(|r| e.install_in(place.clone(), r));
                if let Some(p) = &preset {
                    e.take_shared_in(place.clone(), p.clone());
                }
            }
        };
        let o = self.image_options();
        if !(o.ask_tiles || o.ask_previews) || requests.iter().all(|r| r.previews.is_empty()) {
            return go(self, requests);
        }
        let ids: Vec<u64> = requests.iter().map(|r| r.id).collect();
        let title = self.lang().get("browse.batch_pictures").to_owned();
        let task = Task::InstallAll { requests: requests.clone(), preset: again };
        let of = place.as_ref().ok().map(|(game, _)| *game);
        let id = self.job_in(place, &title, &format!("pictures:{ids:?}"), move |e, ctx, _, _| {
            // Each is asked about. Who wants none of it has a setting for that.
            let user = User::new(e, ctx, false);
            let ready = Mutex::new(HashMap::new());
            let list: Vec<(usize, &Request)> = requests.iter().filter(|r| !r.previews.is_empty()).enumerate().collect();
            // Those that need no question any more.
            let (passed, turn) = (Mutex::new(vec![false; list.len()]), Condvar::new());
            let pass = |i: usize| {
                passed.lock()[i] = true;
                turn.notify_all();
            };
            // While the user looks at one, the next ones are on their way. The
            // questions keep the order of the list.
            ctx.each(&list, 4, |(_, r)| r.name.clone(), |&(i, r)| {
                let ask = |a: &Ask| {
                    let mut p = passed.lock();
                    while p[..i].contains(&false) {
                        ctx.check()?;
                        turn.wait_for(&mut p, Duration::from_millis(200));
                    }
                    drop(p);
                    let plan = user.ask_nth(&r.name, a, (i + 1, list.len()));
                    pass(i);
                    plan
                };
                let made = install::prepare(r, &e.0.paths, &e.image_options(), Some(&ask), ctx);
                pass(i);
                ready.lock().insert(r.id, Arc::new(made?));
                Ok(true)
            })?;
            let mut ready = ready.into_inner();
            let with = |r: &Request| Request { prepared: ready.remove(&r.id), quiet: true, ..r.clone() };
            go(e, requests.iter().map(with).collect());
            Ok(String::new())
        });
        self.keep(id, of, task);
    }

    fn install_in(&self, place: super::Place, request: Request) {
        let title = request.name.clone();
        let game = place.as_ref().map_or("", |(game, _)| game.tag());
        let key = format!("install:{}:{:?}:{game}", request.id, request.folder);
        // Downloads of several mods can run at the same time.
        // Pictures that were made before are gone by then, so the user is asked
        // about them again.
        let quiet = request.quiet && request.prepared.is_none();
        let task = Task::Install(Box::new(Request { quiet, prepared: None, ..request.clone() }));
        let of = place.as_ref().ok().map(|(game, _)| *game);
        let id = self.job_alone_on(Some(request.id), &title, &key, move |e, ctx| {
            let (_, dir) = place.as_ref().map_err(Error::msg)?;
            let mut r = request.clone();
            let s = e.settings();
            r.connections = if s.fast_download_enabled { s.max_download_connections.clamp(1, 16) as usize } else { 1 };
            let user = User::new(e, ctx, false);
            let ask = |a: &Ask| user.ask(&r.name, a);
            let done = install::install(&r, dir, &e.0.paths, &e.image_options(), Some(&ask), ctx)?;
            e.reload();
            // A new mod is off, and the game knows nothing of it.
            if done.in_game {
                e.mods_changed();
            }
            Ok(e.sum_up(ctx, e.lang().format("browse.installed_done", &[&r.name]), done.missing))
        });
        self.keep(id, of, task);
    }

    /// Installs an archive or a folder from this computer, switched off. A
    /// pack has categories of its own.
    pub fn install_local(&self, source: &Path, category: &str) {
        self.install_local_in(self.place(), source, category, false);
    }

    pub(super) fn install_local_in(&self, place: super::Place, source: &Path, category: &str, replace: bool) {
        let of = place.as_ref().ok().map(|(game, _)| *game);
        let (source, category) = (source.to_path_buf(), category.to_owned());
        let task = Task::Local { source: source.clone(), category: category.clone(), replace };
        let key = format!("local:{}", source.display());
        let id = self.job_in(place, &fsx::name_of(&source), &key, move |e, ctx, game, dir| {
            let new = match install::install_local(&source, &dir.join(&category), &e.0.paths, ctx)? {
                install::Local::Mod(new) => new,
                install::Local::Pack { pack, root, _work } => {
                    return e.take_pack(&pack, &root, (_work.is_none(), replace), game, dir, ctx);
                }
            };
            e.reload();
            if !library::previews(&new).is_empty() && !images::is_mod_done(&new, e.settings().image_format()) {
                e.process_images(&new, false, false, ctx)?;
            }
            Ok(e.lang().format("browse.installed_done", &[&format!("{category} / {}", library::clean_name(&fsx::name_of(&new)))]))
        });
        self.keep(id, of, task);
    }

    fn category_names(&self) -> Vec<String> {
        self.library().categories.iter().map(|c| c.name.clone()).collect()
    }

    /// The category a file or folder name points to, if it is only one.
    pub fn guess_category(&self, name: &str) -> Option<String> {
        let mut found = importer::matching(name, &self.category_names(), &self.import_aliases());
        if found.len() == 1 { found.pop() } else { None }
    }

    /// The category that is called `name` here, or has it as an alias.
    pub fn category_named(&self, name: &str) -> Option<String> {
        importer::named(name, &self.category_names(), &self.import_aliases())
    }

    /// The category for a mod of GameBanana, which the library may call
    /// otherwise.
    pub fn category_of(&self, e: &gamebanana::Entry) -> String {
        let theirs = e.category.as_ref().map_or("Other", |c| c.name.as_str());
        self.category_named(theirs).unwrap_or_else(|| fsx::sanitize(theirs, "Other"))
    }

    /// Follows an author, or with `None` the one with this id no more.
    pub fn follow_author(&self, id: u64, author: Option<gamebanana::Author>) {
        self.edit(|s| {
            s.followed_authors.retain(|b| b.id != id);
            if let Some(a) = author {
                // One cannot be both.
                s.game_banana_blacklisted_authors.retain(|b| !fsx::eq_ci(b, &a.name));
                s.followed_authors.push(a);
                s.followed_authors.sort_by_key(|a| a.name.to_lowercase());
            }
        });
    }

    /// Notes that the user looked at the page of a mod today.
    pub fn mark_checked(&self, dir: &Path) {
        let today = crate::modjson::today();
        if let Some(dir) = library::locate(dir)
            && let Err(e) = self.edit_mod(&dir, |j| j.set("dateChecked", today))
        {
            log::warn!("{}: {e}", dir.display());
        }
    }

    /// Downloads the pictures of a mod again, to join its own or, with
    /// `replace`, to take their place.
    pub fn refetch_previews(&self, dir: &Path, replace: bool) {
        let path = dir.to_path_buf();
        let name = library::clean_name(&fsx::name_of(dir)).to_owned();
        let id = self.job(&name.clone(), &format!("previews:{}", dir.display()), move |e, ctx| {
            let user = User::new(e, ctx, false);
            let ask = |a: &Ask| user.ask(&name, a);
            let path = e.place_of(&path)?;
            let (n, missing) =
                install::refetch_previews(&path, replace, &e.0.paths, &e.image_options(), Some(&ask), ctx)?;
            e.patch_moved(&path);
            Ok(e.sum_up(ctx, e.lang().format("browse.previews_done", &[&n]), missing))
        });
        self.keep(id, self.job_game(), Task::Previews { dir: dir.into(), replace });
    }

    /// Previews for the whole library, or only for mods without any.
    pub fn fetch_all_previews(&self, only_missing: bool, replace: bool) {
        let title = self.lang().get("browse.previews").to_owned();
        let id = self.job_here(&title, "previews-all", move |e, ctx, game, dir| {
            let mut todo = e.library_of(game, dir).mods.clone();
            todo.retain(|m| crate::gamebanana::parse_url(&m.url).is_some());
            todo.retain(|m| !only_missing || library::previews(&m.path).is_empty());
            let user = User::new(e, ctx, todo.len() > 1);
            let (paths, o) = (&e.0.paths, e.image_options());
            // One after the other, as each may have a question.
            let result = ctx.each(&todo, 1, |m| m.name.clone(), |m| {
                let ask = |a: &Ask| user.ask(&m.name, a);
                let (n, missing) = install::refetch_previews(&m.path, replace, paths, &o, Some(&ask), ctx)?;
                if missing.is_empty() { Ok(n > 0) } else { Err(Error::msg(missing.join(", "))) }
            });
            e.reload();
            Ok(e.summary(ctx, result?))
        });
        self.keep(id, self.job_game(), Task::AllPreviews { only_missing, replace });
    }

    pub(super) fn summary(&self, ctx: &JobCtx, s: Summary) -> String {
        let text = self.lang().format("browse.summary", &[&s.ok, &s.skipped, &s.failed.len()]);
        self.sum_up(ctx, text, s.failed)
    }

    pub(super) fn metadata_check_due(&self) -> bool {
        let s = self.settings();
        let days = i64::from(s.game_banana_auto_update_interval_days.clamp(1, 365));
        let last = crate::modjson::parse_date(s.game_banana_last_auto_update.get(..19).unwrap_or_default());
        s.game_banana_auto_update_enabled
            && s.game().is_some()
            && last.is_none_or(|l| (chrono::Local::now().date_naive() - l.date()).num_days() >= days)
    }

    pub fn fetch_metadata(&self) {
        let title = self.lang().get("browse.metadata").to_owned();
        let id = self.job_here(&title, "metadata", |e, ctx, _, dir| {
            let s = install::fetch_metadata(dir, ctx)?;
            e.edit(|s| s.game_banana_last_auto_update = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string());
            e.reload();
            Ok(e.summary(ctx, s))
        });
        self.keep(id, self.job_game(), Task::Metadata);
    }

    pub fn create_character_categories(&self) {
        let title = self.lang().get("categories.create_folders").to_owned();
        let id = self.job_here(&title, "categories", |e, ctx, game, dir| {
            let result = install::create_categories(game, dir, e.settings().image_format(), ctx);
            e.reload();
            let s = result?;
            Ok(e.sum_up(ctx, e.lang().format("categories.create_folders_done", &[&s.ok]), s.failed))
        });
        self.keep(id, self.job_game(), Task::Categories);
    }

    /// Downloads the picture of a character for the category in `dir`.
    pub fn fetch_category_icon(&self, dir: &Path, character: &gamebanana::Category) {
        let (dir, c) = (dir.to_path_buf(), character.clone());
        // Nobody waits for a picture this small until a large download is done.
        let (mut folder, of) = (DefaultHasher::new(), dir.clone());
        dir.hash(&mut folder);
        let id = self.job_alone_on(Some(folder.finish()), &fsx::name_of(&dir), &format!("icon:{}", dir.display()), move |e, _| {
            let lang = e.lang();
            let url = c.icon.as_deref().ok_or_else(|| Error::msg(lang.get("categories.no_icon_url")))?;
            install::save_icon(url, &dir, e.settings().image_format())?;
            e.reload();
            Ok(lang.format("categories.downloaded", &[&fsx::name_of(&dir), &c.name]))
        });
        self.keep(id, self.job_game(), Task::Icon { dir: of, character: character.clone() });
        self.queue().start_now(id);
    }

    pub fn install_starter_pack(&self) {
        let title = self.lang().get("game.starter_pack").to_owned();
        let id = self.job_here(&title, "starter", |e, ctx, game, dir| {
            install::install_starter_pack(game, dir, &e.0.paths, ctx)?;
            e.dismiss_starter_pack(game);
            e.reload();
            Ok(e.lang().get("game.starter_pack_done").to_owned())
        });
        self.keep(id, self.job_game(), Task::Starter);
    }

    /// The pack is offered once, while the library is empty.
    pub fn offers_starter_pack(&self) -> bool {
        let (s, lib) = (self.settings(), self.library());
        s.game().is_some_and(|g| {
            install::has_starter_pack(g)
                && !s.starter_pack_dismissed_games.split(',').any(|t| t == g.tag())
                && lib.game == Some(g)
        }) && lib.mods.is_empty()
            && self.has_library()
    }

    pub fn dismiss_starter_pack(&self, game: Game) {
        self.edit(|s| {
            let mut games: Vec<&str> = s.starter_pack_dismissed_games.split(',').filter(|t| !t.is_empty()).collect();
            if !games.contains(&game.tag()) {
                games.push(game.tag());
            }
            s.starter_pack_dismissed_games = games.join(",");
        });
    }

    pub(super) fn xxmi_root(&self) -> PathBuf {
        let s = self.settings();
        self.job_game().map_or_else(|| self.0.paths.base.join("XXMI"), |g| self.0.paths.xxmi_root(&s, g))
    }

    /// Starts the XXMI launcher in the background. What keeps it from that
    /// comes from [`Self::take_launch`].
    pub fn start_xxmi(&self) {
        let e = self.clone();
        std::thread::spawn(move || {
            if let Some(l) = e.report(e.launch_xxmi()) {
                *e.0.launch.lock() = Some(l);
                e.changed();
            }
        });
    }

    pub fn take_launch(&self) -> Option<Launch> {
        self.0.launch.lock().take()
    }

    pub fn launch_xxmi(&self) -> Result<Launch> {
        let Some(exe) = install::xxmi_launcher(&self.xxmi_root()) else { return Ok(Launch::NoXxmi) };
        let s = self.settings();
        let game = s.game().ok_or_else(|| Error::msg(self.lang().get("game.no_game")))?;
        self.let_the_game_listen();
        self.run_xxmi(&exe, &s, game)
    }

    #[cfg(windows)]
    fn run_xxmi(&self, exe: &Path, s: &Settings, game: Game) -> Result<Launch> {
        let args = if s.skip_xxmi_launcher_enabled { vec!["--nogui", "--xxmi", game.tag()] } else { vec![] };
        platform::launch(exe, &args).map(|()| Launch::Started)
    }

    #[cfg(not(windows))]
    fn run_xxmi(&self, exe: &Path, s: &Settings, game: Game) -> Result<Launch> {
        let (paths, lang) = (&self.0.paths, self.lang());
        let place = Place::of(s, game).ok_or_else(|| Error::msg(lang.get("game.no_prefix")))?;
        if let Some(id) = place.steam() {
            if !s.linux_steam_ready.iter().any(|t| t == game.tag()) {
                return Ok(Launch::AskSteam);
            }
            return platform::open(&format!("steam://rungameid/{id}")).map(|()| Launch::Started);
        }
        if place.needs_umu(paths) {
            return Ok(Launch::NoUmu);
        }
        let log = paths.settings("XXMI.log");
        let out = std::fs::File::create(&log).at(&log)?;
        let mut c = place.command(paths, s, exe)?;
        c.args(proton::xxmi_args(s, game)).current_dir(exe.parent().unwrap_or(exe));
        c.stdin(Stdio::null()).stderr(out.try_clone().at(&log)?).stdout(out);
        let mut child = c.spawn().at(Path::new(c.get_program()))?;
        log::info!("XXMI: {} · {:?}", place.describe(), c.get_program());
        self.notify(NoticeKind::Info, lang.format("game.xxmi_starts", &[&place.describe()]));
        let (e, start) = (self.clone(), Instant::now());
        std::thread::spawn(move || {
            let failed = child.wait().is_ok_and(|s| !s.success());
            // Later on it is the game that ends, in ways of its own.
            if failed && start.elapsed() < Duration::from_secs(120) {
                let text = fsx::read_text(&log).unwrap_or_default();
                let last = text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default().trim().to_owned();
                e.notify(NoticeKind::Error, e.lang().format("game.xxmi_failed", &[&last]));
            }
        });
        Ok(Launch::Started)
    }

    pub fn install_xxmi(&self) {
        let root = self.xxmi_root();
        let id = self.job_alone_on(Some(u64::MAX), "XXMI Launcher", "xxmi", move |e, ctx| {
            install::install_xxmi(&root, &e.0.paths, ctx)?;
            e.start_xxmi();
            Ok(e.lang().get("game.xxmi_done").to_owned())
        });
        self.keep(id, self.job_game(), Task::Xxmi);
    }

    /// Installs umu, and then starts what needed it.
    #[cfg(not(windows))]
    pub fn install_umu(&self) {
        self.job("umu", "umu", |e, ctx| {
            proton::install_umu(&e.0.paths, ctx)?;
            e.start_xxmi();
            Ok(String::new())
        });
    }

    /// The user has set the launch options in Steam.
    #[cfg(not(windows))]
    pub fn steam_is_ready(&self) {
        let Some(game) = self.game() else { return };
        self.edit(|s| {
            s.linux_steam_ready.retain(|t| t != game.tag());
            s.linux_steam_ready.push(game.tag().into());
        });
        self.start_xxmi();
    }

    /// Puts the libraries XXMI is built with into the prefix of the game.
    #[cfg(not(windows))]
    pub fn install_vcrun(&self) {
        let title = self.lang().get("game.vcrun").to_owned();
        self.job_here(&title, "vcrun", |e, _, game, _| {
            let s = e.settings();
            let place = Place::of(&s, game).ok_or_else(|| Error::msg(e.lang().get("game.no_prefix")))?;
            let out = place.winetricks(&e.0.paths, &s)?.stdin(Stdio::null()).output().at(Path::new("winetricks"))?;
            let text = String::from_utf8_lossy(&out.stderr);
            // umu ends so when they are there already.
            if out.status.success() || text.contains("already installed") {
                return Ok(e.lang().get("game.vcrun_done").to_owned());
            }
            log::error!("winetricks: {text}");
            Err(Error::msg(text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("winetricks")))
        });
    }

    pub fn release(&self) -> Option<Release> {
        self.0.release.lock().clone()
    }

    /// Takes over the addresses of the page of FlairX.
    pub(super) fn ask_where_updates_are(&self) {
        match update::Said::ask(&self.settings()) {
            Ok(said) => self.edit(|s| said.apply(s)),
            Err(e) => log::warn!("the page of FlairX: {e}"),
        }
    }

    pub fn check_release(&self) {
        let e = self.clone();
        std::thread::spawn(move || {
            let lang = e.lang();
            match {
                e.ask_where_updates_are();
                update::check(&e.settings())
            } {
                Ok(None) => e.notify(NoticeKind::Info, lang.format("update.up_to_date", &[&crate::APP_VERSION])),
                Ok(r) => {
                    *e.0.release.lock() = r;
                    e.changed();
                }
                Err(err) => e.notify(NoticeKind::Error, err.to_string()),
            }
        });
    }

    /// The start of the program does not speak of this version any more.
    pub fn skip_release(&self) {
        if let Some(r) = self.0.release.lock().take() {
            self.edit(|s| s.skipped_version = Some(r.version));
            self.changed();
        }
    }

    /// `restart` runs once the new version is ready to take over.
    pub fn apply_release(&self, restart: impl Fn() + Send + Sync + 'static) {
        let Some(r) = self.release() else { return };
        self.install_release(&r.version.clone(), move || Ok(r.clone()), restart);
    }

    /// The same with the newest version even if that is this one, for
    /// whoever has broken files.
    pub fn force_release(&self, restart: impl Fn() + Send + Sync + 'static) {
        let e = self.clone();
        self.install_release(crate::APP_VERSION, move || {
            e.ask_where_updates_are();
            update::check_again(&e.settings())
        }, restart);
    }

    fn install_release(
        &self,
        version: &str,
        which: impl Fn() -> Result<Release> + Send + Sync + 'static,
        restart: impl Fn() + Send + Sync + 'static,
    ) {
        self.job(&format!("FlairX {version}"), "update", move |e, ctx| {
            let r = which()?;
            let exe = std::env::current_exe().map_err(|e| Error::msg(e.to_string()))?;
            update::prepare(&r, &e.0.paths, &exe, ctx)?;
            restart();
            Ok(String::new())
        });
    }
}
