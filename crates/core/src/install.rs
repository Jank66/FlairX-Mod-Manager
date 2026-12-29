//! Installing things: mods from GameBanana, starter packs, the XXMI
//! launcher, preview pictures. Everything is prepared in a temporary folder
//! and swapped in at the end.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::error::{Error, IoContext, Result};
use crate::game::Game;
use crate::gamebanana::{self, Entry, File, Image};
use crate::images::{self, Asker};
use crate::library::{self, DISABLED};
use crate::modjson::{self, ModJson};
use crate::queue::{JobCtx, Summary, parallel};
use crate::settings::{ImageFormat, Paths};
use crate::pack::{self, Pack};
use crate::{archive, fsx, net, platform, status_keeper};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Request {
    pub id: u64,
    pub name: String,
    pub author: String,
    pub url: String,
    pub version: String,
    pub updated: i64,
    pub nsfw: bool,
    pub category: String,
    /// Which copy to update, if there are several.
    pub folder: Option<PathBuf>,
    pub files: Vec<File>,
    /// Addresses of pictures to download. Without any the mod keeps its own.
    pub previews: Vec<String>,
    /// The new pictures take the place of the old ones.
    pub replace_previews: bool,
    /// Remove the old files of the mod first, except for its pictures.
    pub clean: bool,
    /// Zip the old version into `fxmm-backup-NNN.zip` inside the mod.
    pub backup: bool,
    pub connections: usize,
    /// The pictures were made before.
    #[serde(skip)]
    pub prepared: Option<Arc<Prepared>>,
    /// Nothing is asked about pictures, not even about those in the archive.
    pub quiet: bool,
}

impl Request {
    /// All files and pictures of a mod, to choose from.
    pub fn of(e: &Entry, category: String) -> Self {
        Self {
            id: e.id,
            name: fsx::sanitize(&e.name, "Mod"),
            author: e.author().into(),
            url: e.address(),
            version: e.version.clone().unwrap_or_default(),
            updated: e.changed(),
            nsfw: e.is_nsfw(),
            category,
            files: e.files.clone().unwrap_or_default(),
            previews: e.images().iter().map(Image::full).collect(),
            ..Default::default()
        }
    }
}

/// What [`prepare`] made of the pictures of a new mod.
#[derive(Debug)]
pub struct Prepared {
    dir: fsx::TempDir,
    /// There are pictures.
    done: bool,
    /// Why there are fewer than there should be.
    missing: Vec<String>,
}

/// The installed copy of a GameBanana mod: the one in `folder` if that is
/// one, on or off.
pub fn find_installed(mods: &Path, url: &str, id: u64, folder: Option<&Path>) -> Option<PathBuf> {
    let matches = |dir: &PathBuf| {
        ModJson::load(dir).is_ok_and(|j| {
            let have = j.text("url");
            (!url.is_empty() && have.trim_end_matches('/').eq_ignore_ascii_case(url.trim_end_matches('/')))
                || matches!(gamebanana::parse_url(have), Some((kind, n)) if n == id && kind == "Mod")
        })
    };
    let own = folder.and_then(library::locate).filter(matches);
    own.or_else(|| fsx::mod_dirs(mods).into_iter().find(matches))
}

fn pictures(dir: &Path) -> Vec<PathBuf> {
    let mut list = fsx::files(dir);
    list.retain(|p| {
        let name = fsx::stem_lower(p);
        images::is_image(p) && (name.starts_with("preview") || name.starts_with("minitile"))
    });
    list
}

/// Empties a mod folder except for `mod.json`, pictures and backups.
fn clean(dir: &Path) -> Result<()> {
    for d in fsx::subdirs(dir) {
        std::fs::remove_dir_all(&d).at(d)?;
    }
    let keep = pictures(dir);
    for f in fsx::files(dir).into_iter().filter(|f| !keep.contains(f)) {
        let name = fsx::name_of(&f).to_lowercase();
        if name != modjson::FILE && !is_backup(&name) {
            std::fs::remove_file(&f).at(f)?;
        }
    }
    Ok(())
}

fn backup(dir: &Path) -> Result<()> {
    let target = (1..).map(|n| dir.join(format!("fxmm-backup-{n:03}.zip"))).find(|p| !p.exists()).expect("endless");
    let files: Vec<(String, PathBuf)> = walkdir::WalkDir::new(dir)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file() && !is_backup(&e.file_name().to_string_lossy()))
        .filter_map(|e| Some((e.path().strip_prefix(dir).ok()?.to_string_lossy().into_owned(), e.into_path())))
        .collect();
    if files.is_empty() { Ok(()) } else { archive::create_zip(&target, &files) }
}

/// Unpacks as the part of a job from `start` to `end`. Asks for a password
/// where one is needed, until it fits.
fn unpack(file: &Path, dir: &Path, password: Option<&str>, ctx: &JobCtx, start: f32, end: f32) -> Result<()> {
    let mut password = password.map(str::to_owned);
    let mut again = false;
    loop {
        match archive::extract(file, dir, password.as_deref(), &mut |p| ctx.step(start + p * (end - start))) {
            Err(Error::Password(name)) => password = Some(ctx.ask_password(&name, again)?),
            done => return done,
        }
        again = true;
    }
}

fn fetch(files: &[File], dir: &Path, connections: usize, ctx: &JobCtx, share: f32) -> Result<Vec<PathBuf>> {
    let total: u64 = files.iter().map(|f| f.size).sum::<u64>().max(1);
    let mut before = 0;
    let mut used = HashSet::new();
    let mut out = Vec::new();
    for (i, f) in files.iter().enumerate() {
        ctx.check()?;
        let mut name = fsx::sanitize_file(&f.name, "download");
        if !used.insert(name.to_lowercase()) {
            name = format!("{}_{name}", i + 1);
        }
        let path = dir.join(&name);
        let title = format!("{} ({}/{})", f.name, i + 1, files.len());
        ctx.report(&*title, Some(before as f32 / total as f32 * share));
        // When it was shown last, the bytes until then, and bytes per second.
        let shown = Mutex::new((Instant::now(), 0, None));
        let report = |done: u64, _: Option<u64>| {
            let mut s = shown.lock();
            let time = s.0.elapsed();
            if time < Duration::from_millis(200) {
                return;
            }
            let now = done.saturating_sub(s.1) as f64 / time.as_secs_f64();
            let speed = s.2.map_or(now, |before: f64| before + (now - before) * 0.25);
            *s = (Instant::now(), done, Some(speed));
            drop(s);
            let part = (before + done) as f32 / total as f32 * share;
            ctx.report(format!("{:.1} MB/s · {title}", speed / 1e6), Some(part));
        };
        net::download(&f.url, &path, connections, &net::Progress { report: &report, cancelled: &|| ctx.cancelled() })?;
        before += f.size;
        out.push(path);
    }
    Ok(out)
}

/// Downloads pictures as `previewNNN`, a few at a time. Returns what failed.
fn fetch_previews(urls: &[String], dir: &Path, ctx: &JobCtx) -> Result<Vec<String>> {
    let got = parallel(urls, 4, |url| {
        ctx.check()?;
        net::bytes(url).or_else(|_| net::bytes(url))
    });
    ctx.check()?;
    let mut missing = Vec::new();
    for (url, got) in urls.iter().zip(got) {
        match got {
            Ok(data) => {
                let ext = url.rsplit('.').next().filter(|e| e.len() <= 4).unwrap_or("jpg");
                let target = images::free_preview(dir, ext);
                std::fs::write(&target, data).at(target)?;
            }
            Err(e) => missing.push(e.to_string()),
        }
    }
    if missing.len() < urls.len() { Ok(missing) } else { Err(Error::Http(missing.join(", "))) }
}

/// Downloads pictures and finishes them, with their tiles, in the folder
/// `to`: the mod changes only once all is done. `add_to` is the mod whose
/// pictures they join. Returns what failed.
fn prepare_pictures(
    urls: &[String],
    add_to: Option<&Path>,
    to: &Path,
    o: &images::Options,
    ask: Option<Asker>,
    ctx: &JobCtx,
) -> Result<Vec<String>> {
    std::fs::create_dir_all(to).at(to)?;
    for p in add_to.map(pictures).unwrap_or_default() {
        std::fs::copy(&p, to.join(fsx::name_of(&p))).at(p)?;
    }
    let missing = fetch_previews(urls, to, ctx)?;
    images::process_mod(to, &images::Options { redo: false, ..o.clone() }, ask)?;
    Ok(missing)
}

/// Downloads the pictures of a new mod and asks about them, before its files
/// are there. Pictures that fail do not stop it, only the user does.
pub fn prepare(r: &Request, paths: &Paths, o: &images::Options, ask: Option<Asker>, ctx: &JobCtx) -> Result<Prepared> {
    let dir = fsx::TempDir::new(&paths.temp(), "pictures")?;
    match prepare_pictures(&r.previews, None, &dir.0, o, ask, ctx) {
        Ok(missing) => Ok(Prepared { dir, done: true, missing }),
        Err(Error::Cancelled) => Err(Error::Cancelled),
        Err(e) => Ok(Prepared { dir, done: false, missing: vec![e.to_string()] }),
    }
}

/// Moves what [`prepare_pictures`] made into a mod, in place of its pictures.
fn put_pictures(from: &Path, dir: &Path) -> Result<()> {
    let new: Vec<String> = fsx::files(from).iter().map(|p| fsx::name_of(p)).collect();
    let mut old = pictures(dir);
    fsx::move_tree(from, dir)?;
    old.retain(|p| !new.contains(&fsx::name_of(p)));
    old.iter().try_for_each(|p| std::fs::remove_file(p).at(p))
}

/// Held from the choice of a free name until the folder is there, as several
/// mods can be installed at a time.
static PLACE: Mutex<()> = Mutex::new(());

/// A folder for a new mod in `dir`, switched off, under a name that is free
/// whether mods are on or off.
fn new_folder(dir: &Path, name: &str) -> PathBuf {
    let base = format!("{DISABLED}{}", fsx::sanitize(name, "mod"));
    let free = |n: &String| !dir.join(n).exists() && !dir.join(library::clean_name(n)).exists();
    dir.join(std::iter::once(base.clone()).chain((1..).map(|n| format!("{base}_{n}"))).find(free).expect("endless"))
}

/// A copy of an old version, which [`Request::backup`] made.
pub fn is_backup(name: &str) -> bool {
    name.starts_with("fxmm-backup")
}

/// Puts a mod into a category, switched off. `copy`: the source stays.
pub fn put_new(content: &Path, category: &Path, name: &str, copy: bool) -> Result<PathBuf> {
    let _place = PLACE.lock();
    let target = new_folder(category, library::clean_name(name));
    let put = if copy { fsx::swap_in } else { fsx::move_in };
    put(content, &target)?;
    find_hotkeys(&target);
    Ok(target)
}

/// Puts a mod in the place of the one in `target`, which goes to the recycle
/// bin. It is on if that one was.
pub fn put_over(content: &Path, target: &Path, copy: bool) -> Result<()> {
    let _place = PLACE.lock();
    let put = if copy { fsx::replace_with_copy } else { fsx::replace_with };
    put(content, target)?;
    find_hotkeys(target);
    Ok(())
}

fn find_hotkeys(dir: &Path) {
    if let Err(e) = crate::hotkeys::detect(dir) {
        log::warn!("hotkeys of {}: {e}", fsx::name_of(dir));
    }
}

/// What a folder or an archive turned out to be.
pub enum Local {
    Mod(PathBuf),
    /// Not installed yet. The files are in `root`, as long as `_work` is
    /// there; without that they are the folder of the user.
    Pack { pack: Pack, root: PathBuf, _work: Option<fsx::TempDir> },
}

/// Installs a folder or an archive that is on this computer already.
pub fn install_local(source: &Path, category: &Path, paths: &Paths, ctx: &JobCtx) -> Result<Local> {
    let name = fsx::name_of(source);
    let job = fsx::TempDir::new(&paths.temp(), "local")?;
    let (content, title) = if source.is_dir() {
        if category.starts_with(source) || source.starts_with(category) {
            return Err(Error::msg("the source and the library overlap"));
        }
        if let Some(pack) = pack::read(source) {
            return Ok(Local::Pack { pack, root: source.into(), _work: None });
        }
        (source.to_path_buf(), name)
    } else if archive::is_archive(&name) {
        let out = job.0.join("x");
        unpack(source, &out, None, ctx, 0.0, 0.8)?;
        // Somebody may have packed it again, in a folder.
        for root in [out.clone(), fsx::content_root(&out)] {
            if let Some(pack) = pack::read(&root) {
                return Ok(Local::Pack { pack, root, _work: Some(job) });
            }
        }
        (fsx::content_root(&out), source.file_stem().unwrap_or_default().to_string_lossy().into_owned())
    } else {
        return Err(Error::msg(format!("{name}: not an archive or a folder")));
    };
    ctx.check()?;
    ctx.set_can_cancel(false);
    put_new(&content, category, &title, source.is_dir()).map(Local::Mod)
}

/// What became of a [`Request`].
#[derive(Debug, Default)]
pub struct Installed {
    pub dir: PathBuf,
    /// Why there are fewer pictures than there should be.
    pub missing: Vec<String>,
    /// Files of a mod that is switched on are new, which the game has to hear.
    pub in_game: bool,
}

/// Installs or updates a mod. New mods arrive switched off, updates keep
/// their state.
pub fn install(
    r: &Request,
    mods: &Path,
    paths: &Paths,
    o: &images::Options,
    ask: Option<Asker>,
    ctx: &JobCtx,
) -> Result<Installed> {
    if r.files.is_empty() && r.previews.is_empty() {
        return Err(Error::msg("nothing was selected"));
    }
    let job = fsx::TempDir::new(&paths.temp(), "install")?;
    let (work, new_pictures) = (job.0.join("work"), job.0.join("pictures"));
    let installed = find_installed(mods, &r.url, r.id, r.folder.as_deref());
    let ask = ask.filter(|_| !r.quiet);

    // The user is asked about the tiles while the files are on their way.
    let (files, prepared) = std::thread::scope(|s| {
        // Whatever fails first stops the other.
        let files = s.spawn(|| fetch(&r.files, &job.0.join("downloads"), r.connections, ctx, 0.5).inspect_err(|_| ctx.stop()));
        let prepared = (!r.previews.is_empty() && r.prepared.is_none()).then(|| {
            let add_to = installed.as_deref().filter(|_| !r.replace_previews);
            let done = prepare_pictures(&r.previews, add_to, &new_pictures, o, ask, ctx);
            done.inspect_err(|e| if matches!(e, Error::Cancelled) { ctx.stop() })
        });
        (files.join().unwrap_or_else(|_| Err(Error::msg("the download stopped"))), prepared)
    });
    let files = files?;
    // Pictures that fail must not cost the user the mod.
    let (has_pictures, missing) = match prepared {
        None => match &r.prepared {
            Some(p) => {
                // A copy, as the job may be started again.
                fsx::copy_tree(&p.dir.0, &new_pictures)?;
                (p.done, p.missing.clone())
            }
            None => (false, Vec::new()),
        },
        Some(Ok(missing)) => (true, missing),
        Some(Err(e)) if files.is_empty() || matches!(e, Error::Cancelled) => return Err(e),
        Some(Err(e)) => (false, vec![e.to_string()]),
    };

    // It may have been switched on or off in the meantime.
    let old = installed.as_deref().and_then(library::locate);
    std::fs::create_dir_all(&work).at(&work)?;
    if let Some(old) = &old {
        fsx::copy_tree(old, &work)?;
        if r.backup {
            backup(&work)?;
        }
        if r.clean && !files.is_empty() {
            clean(&work)?;
        }
    }
    unpack_all(&files, &work, &job.0, ctx)?;
    if let Some(old) = &old {
        status_keeper::drop_old_backups(old, &work);
    }
    if has_pictures {
        put_pictures(&new_pictures, &work)?;
    } else if let Some(old) = &old {
        // Archives may bring pictures of their own; those of the user win.
        pictures(old).iter().try_for_each(|p| std::fs::copy(p, work.join(fsx::name_of(p))).at(p).map(drop))?;
    } else if let Err(e) = images::process_mod(&work, o, ask) {
        ctx.check()?;
        log::warn!("pictures of {}: {e}", r.name);
    }
    describe(r, &work, old.as_deref(), files.is_empty())?;

    ctx.check()?;
    ctx.set_can_cancel(false);
    ctx.report(&r.name, Some(0.95));
    let _place = PLACE.lock();
    let target = match installed.as_deref().and_then(library::locate) {
        Some(dir) => {
            if has_pictures && r.replace_previews {
                recycle_pictures(&dir);
            }
            dir
        }
        None => new_folder(&mods.join(fsx::sanitize(&r.category, "Other")), &r.name),
    };
    fsx::move_in(&work, &target)?;
    if let Err(e) = crate::hotkeys::detect(&target) {
        log::warn!("hotkeys of {}: {e}", r.name);
    }
    let in_game = !files.is_empty() && library::clean_name(&fsx::name_of(&target)) == fsx::name_of(&target);
    Ok(Installed { dir: target, missing, in_game })
}

fn unpack_all(files: &[PathBuf], work: &Path, job: &Path, ctx: &JobCtx) -> Result<()> {
    let several = files.iter().filter(|f| archive::is_archive(&fsx::name_of(f))).count() > 1;
    for (i, file) in files.iter().enumerate() {
        ctx.check()?;
        let name = fsx::name_of(file);
        let at = |p: f32| 0.5 + (i as f32 + p) / files.len() as f32 * 0.4;
        ctx.report(&name, Some(at(0.0)));
        if archive::is_later_part(&name) {
            continue;
        }
        if archive::is_archive(&name) {
            let out = job.join(format!("x{i}"));
            unpack(file, &out, None, ctx, at(0.0), at(1.0))?;
            let stem = file.file_stem().unwrap_or_default().to_string_lossy();
            let into = if several { work.join(fsx::sanitize(&stem, "files")) } else { work.to_path_buf() };
            fsx::move_tree(&fsx::content_root(&out), &into)?;
        } else {
            std::fs::rename(file, work.join(&name)).at(file)?;
        }
    }
    Ok(())
}

/// Writes `mod.json`. An archive may bring one of its own; ours wins.
fn describe(r: &Request, work: &Path, old: Option<&Path>, only_pictures: bool) -> Result<()> {
    let mut json = match old {
        Some(old) => ModJson::load(old).unwrap_or_default(),
        None => ModJson::new_default(),
    };
    if !only_pictures || old.is_none() {
        json.set("author", r.author.as_str());
        json.set("url", r.url.as_str());
        json.set("version", r.version.as_str());
        json.set("dateChecked", modjson::today());
        json.set("dateUpdated", modjson::today());
        json.set("gbChangeDate", modjson::unix_date(r.updated).unwrap_or_else(|| "0000-00-00".into()));
        json.set("isNSFW", r.nsfw);
        json.set_gone(false);
        json.set("gbFiles", r.files.iter().map(|f| f.name.clone()).collect::<Vec<_>>());
    }
    json.save(work)
}

fn recycle_pictures(dir: &Path) {
    for p in pictures(dir) {
        if let Err(e) = platform::trash(&p) {
            log::warn!("{}: {e}", p.display());
        }
    }
}

/// Downloads the pictures of an installed mod from its GameBanana page, to
/// join those that are there or, with `replace`, to take their place.
/// Returns how many arrived, and what failed.
pub fn refetch_previews(
    dir: &Path,
    replace: bool,
    paths: &Paths,
    o: &images::Options,
    ask: Option<Asker>,
    ctx: &JobCtx,
) -> Result<(usize, Vec<String>)> {
    let place = || library::locate(dir).ok_or_else(|| Error::msg(format!("\"{}\" is gone", fsx::name_of(dir))));
    let urls = gamebanana::screenshots(ModJson::load(&place()?)?.text("url"))?;
    if urls.is_empty() {
        return Ok((0, Vec::new()));
    }
    let job = fsx::TempDir::new(&paths.temp(), "previews")?;
    let dir = place()?;
    let missing = prepare_pictures(&urls, (!replace).then_some(&*dir), &job.0, o, ask, ctx)?;
    // Asking can take a while.
    let dir = place()?;
    if replace {
        recycle_pictures(&dir);
    }
    put_pictures(&job.0, &dir)?;
    Ok((urls.len() - missing.len(), missing))
}

/// Updates author, version and change date of every mod with an address.
pub fn fetch_metadata(mods: &Path, ctx: &JobCtx) -> Result<Summary> {
    let name = |dir: &PathBuf| library::clean_name(&fsx::name_of(dir)).to_owned();
    ctx.each(&fsx::mod_dirs(mods), 3, name, |dir| {
        let Ok(json) = ModJson::load(dir) else { return Ok(false) };
        if gamebanana::parse_url(json.text("url")).is_none() {
            return Ok(false);
        }
        // The API is shared and free: stay polite.
        std::thread::sleep(Duration::from_millis(500));
        let found = gamebanana::metadata(json.text("url"))?;
        // Read again: the answer took its time.
        let Some(dir) = library::locate(dir) else { return Ok(false) };
        let mut json = ModJson::load(&dir)?;
        json.set_gone(found.is_none());
        let Some(e) = found else {
            // What is known about it stays: nobody can tell us again.
            json.save(&dir)?;
            return Ok(true);
        };
        if !e.author().is_empty() {
            json.set("author", e.author());
        }
        json.set("version", e.version.unwrap_or_default());
        for (key, date) in [("dateAdded", e.added), ("gbChangeDate", e.updated)] {
            if let Some(d) = modjson::unix_date(date) {
                json.set(key, d);
            }
        }
        json.save(&dir)?;
        Ok(true)
    })
}

/// Creates a folder with an icon for every character of the game.
pub fn create_categories(game: Game, mods: &Path, format: ImageFormat, ctx: &JobCtx) -> Result<Summary> {
    ctx.each(&gamebanana::characters(game)?, 4, |c| c.name.clone(), |c| {
        let dir = mods.join(fsx::sanitize(&c.name, "Other"));
        std::fs::create_dir_all(&dir).at(&dir)?;
        if let Some(icon) = c.icon.as_ref().filter(|_| !dir.join(icon_name(format)).exists()) {
            save_icon(icon, &dir, format)?;
        }
        Ok(true)
    })
}

fn icon_name(format: ImageFormat) -> &'static str {
    if format == ImageFormat::Webp { "gbicon.webp" } else { "gbicon.png" }
}

/// Downloads the icon of a category in place of the one it has.
pub fn save_icon(url: &str, dir: &Path, format: ImageFormat) -> Result<()> {
    let img = image::load_from_memory(&net::bytes(url)?)?;
    let target = dir.join(icon_name(format));
    match format {
        ImageFormat::Webp => images::save(&img, &target, format, images::LOSSLESS)?,
        ImageFormat::Jpeg => {
            let mut png = std::io::Cursor::new(Vec::new());
            img.to_rgba8().write_to(&mut png, image::ImageFormat::Png)?;
            fsx::write_atomic(&target, png.into_inner())?;
        }
    }
    // One in the other format would be shown instead.
    let _ = std::fs::remove_file(dir.join(icon_name(format.other())));
    Ok(())
}

/// GameBanana tool with the starter pack of a game, and its archive key.
fn starter_pack(game: Game) -> Option<(u32, Option<String>)> {
    let tool = match game {
        Game::Zzz => 20322,
        Game::Wuthering => 20485,
        Game::StarRail => 20487,
        Game::Genshin => 20486,
        Game::Honkai3 => 20491,
        Game::Endfield => return None,
    };
    let key = (game == Game::Zzz).then(|| from_base64("SjRtQjc1dDMwQGpISTZCREBYZyFIMlNUIU1CYk8="));
    Some((tool, key))
}

fn from_base64(text: &str) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bits: Vec<usize> = text.bytes().filter_map(|b| ABC.iter().position(|a| *a == b)).collect();
    let bytes: Vec<u8> = bits
        .chunks(4)
        .flat_map(|c| {
            let n = c.iter().enumerate().fold(0, |n, (i, b)| n | b << (18 - 6 * i));
            [(n >> 16) as u8, (n >> 8) as u8, n as u8].into_iter().take(c.len() - 1)
        })
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The password of the starter pack, if it has one.
pub fn starter_pack_key(game: Game) -> Option<String> {
    starter_pack(game)?.1
}

pub fn has_starter_pack(game: Game) -> bool {
    starter_pack(game).is_some()
}

pub fn install_starter_pack(game: Game, mods: &Path, paths: &Paths, ctx: &JobCtx) -> Result<()> {
    let (tool, key) = starter_pack(game).ok_or_else(|| Error::msg("there is no starter pack for this game"))?;
    let job = fsx::TempDir::new(&paths.temp(), "starter")?;
    let files = fetch(&gamebanana::tool_files(tool)?, &job.0.join("downloads"), 4, ctx, 0.5)?;
    if files.is_empty() {
        return Err(Error::msg("the starter pack has no files"));
    }
    let out = job.0.join("x");
    for (i, f) in files.iter().enumerate() {
        ctx.check()?;
        let at = |p: f32| 0.5 + (i as f32 + p) / files.len() as f32 * 0.4;
        ctx.report(fsx::name_of(f), Some(at(0.0)));
        unpack(f, &out, key.as_deref(), ctx, at(0.0), at(1.0))?;
    }
    ctx.set_can_cancel(false);
    fsx::copy_tree(&out, mods)
}

/// The program inside an XXMI launcher installation.
pub fn xxmi_launcher(root: &Path) -> Option<PathBuf> {
    let exe = root.join("Resources").join("Bin").join("XXMI Launcher.exe");
    exe.is_file().then_some(exe)
}

/// The file of the newest release of a project on GitHub that has `word` in
/// its name and ends so.
pub(crate) fn release_file(project: &str, word: &str, end: &str) -> Result<File> {
    let release: serde_json::Value = net::json(&format!("https://api.github.com/repos/{project}/releases/latest"))?;
    let named = |a: &&serde_json::Value| {
        let name = a["name"].as_str().unwrap_or_default().to_lowercase();
        name.contains(word) && name.ends_with(end)
    };
    let asset = release["assets"].as_array().into_iter().flatten().find(named);
    let asset = asset.ok_or_else(|| Error::msg(format!("{project}: the release has no {word}{end}")))?;
    Ok(File {
        name: asset["name"].as_str().unwrap_or(word).into(),
        url: asset["browser_download_url"].as_str().unwrap_or_default().into(),
        size: asset["size"].as_u64().unwrap_or(0),
        ..Default::default()
    })
}

/// Returns the folder with what was in the file, inside of `job`.
pub(crate) fn fetch_and_unpack(file: &File, job: &Path, ctx: &JobCtx) -> Result<PathBuf> {
    let files = fetch(std::slice::from_ref(file), job, 4, ctx, 0.7)?;
    let out = job.join("x");
    unpack(&files[0], &out, None, ctx, 0.7, 0.9)?;
    Ok(out)
}

/// Installs the newest portable XXMI launcher into `root`.
pub fn install_xxmi(root: &Path, paths: &Paths, ctx: &JobCtx) -> Result<()> {
    let file = release_file("SpectrumQT/XXMI-Launcher", "portable", ".zip")?;
    let job = fsx::TempDir::new(&paths.temp(), "xxmi")?;
    let out = fetch_and_unpack(&file, &job.0, ctx)?;
    ctx.set_can_cancel(false);
    fsx::copy_tree(&fsx::content_root(&out), root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64() {
        assert_eq!(from_base64("SGVsbG8h"), "Hello!");
        assert_eq!(from_base64("SGVsbG8="), "Hello");
    }

    #[test]
    fn clean_keeps_what_it_promises() {
        let t = tempfile::tempdir().unwrap();
        for f in ["mod.json", "a.ini", "preview.jpg", "fxmm-backup-001.zip"] {
            std::fs::write(t.path().join(f), "{}").unwrap();
        }
        std::fs::create_dir(t.path().join("textures")).unwrap();
        clean(t.path()).unwrap();
        let names: Vec<_> = fsx::files(t.path()).iter().map(|p| fsx::name_of(p)).collect();
        assert_eq!(names, ["fxmm-backup-001.zip", "mod.json", "preview.jpg"]);
        assert!(fsx::subdirs(t.path()).is_empty());
    }

    /// Answers each path with its bytes, anything else with 404.
    fn serve(files: Vec<(&'static str, Vec<u8>)>) -> String {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map_while(std::result::Result::ok);
                let path = lines.next().and_then(|l| l.split(' ').nth(1).map(str::to_owned)).unwrap_or_default();
                while lines.next().is_some_and(|l| !l.is_empty()) {}
                let body = files.iter().find(|(p, _)| *p == path).map(|(_, b)| b);
                let status = if body.is_some() { "200 OK" } else { "404 Not Found" };
                let body = body.map_or(&[][..], Vec::as_slice);
                let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(body));
            }
        });
        address
    }

    fn zipped(dir: &Path, files: &[(&str, &str)]) -> Vec<u8> {
        let files: Vec<_> = files
            .iter()
            .enumerate()
            .map(|(i, (name, text))| {
                let p = dir.join(format!("{i}"));
                std::fs::write(&p, text).unwrap();
                ((*name).to_owned(), p)
            })
            .collect();
        let target = dir.join("out.zip");
        let _ = std::fs::remove_file(&target);
        archive::create_zip(&target, &files).unwrap();
        std::fs::read(target).unwrap()
    }

    /// Runs `r` as a job and waits for it.
    fn run(r: Request, base: &Path) -> std::result::Result<(), String> {
        use crate::queue::{JobState, Queue};
        let (mods, paths) = (base.join("mods"), Paths { base: base.into() });
        let queue = Queue::new(std::sync::Arc::new(|| {}));
        let id = queue.push("test", "test", move |ctx| {
            let o = images::Options::from_settings(&crate::settings::Settings::default());
            let done = install(&r, &mods, &paths, &o, None, ctx)?;
            assert_eq!(done.in_game, !fsx::name_of(&done.dir).starts_with(DISABLED));
            Ok(())
        });
        loop {
            match queue.jobs().iter().find(|j| j.id == id).map(|j| j.state.clone()) {
                Some(JobState::Done) => return Ok(()),
                Some(JobState::Failed(e)) => return Err(e),
                _ => std::thread::sleep(std::time::Duration::from_millis(10)),
            }
        }
    }

    #[test]
    fn installs_and_updates_over_http() {
        let t = tempfile::tempdir().unwrap();
        let scratch = t.path().join("scratch");
        std::fs::create_dir_all(&scratch).unwrap();
        let one = zipped(&scratch, &[("Coat/coat.ini", "[KeyHat]\nkey = h\n"), ("Coat/old.buf", "1")]);
        let two = zipped(&scratch, &[("Coat/coat.ini", "[KeyHat]\nkey = j\n"), ("Coat/new.buf", "2")]);
        let mut png = Vec::new();
        image::RgbImage::from_pixel(64, 48, image::Rgb([200, 90, 40]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let at = serve(vec![("/1.zip", one), ("/2.zip", two), ("/a.png", png)]);
        let request = |n: u32| Request {
            id: 42,
            name: "Coat: long".into(),
            author: "lumen".into(),
            url: "https://gamebanana.com/mods/42".into(),
            version: format!("{n}.0"),
            category: "Amber".into(),
            files: vec![File { name: format!("coat{n}.zip"), url: format!("{at}/{n}.zip"), size: 1, ..Default::default() }],
            previews: vec![format!("{at}/a.png")],
            connections: 1,
            ..Default::default()
        };
        run(request(1), t.path()).unwrap();
        let dir = find_installed(&t.path().join("mods"), "", 42, None).unwrap();
        assert!(dir.parent().unwrap().ends_with("Amber"));
        assert!(fsx::name_of(&dir).starts_with(DISABLED), "new mods are off");
        assert!(dir.join("old.buf").is_file(), "the folder inside the archive is left out");
        assert_eq!(library::previews(&dir).len(), 1);

        // Switched on and with a note of the user, then updated.
        let on = dir.with_file_name(library::clean_name(&fsx::name_of(&dir)));
        std::fs::rename(&dir, &on).unwrap();
        let mut j = ModJson::load(&on).unwrap();
        j.set("statusKeeperSync", false);
        j.save(&on).unwrap();
        // This time there are no pictures to be had. The old one stays.
        let update = Request { clean: true, backup: true, previews: vec![format!("{at}/gone.png")], ..request(2) };
        run(update, t.path()).unwrap();
        assert!(on.join("new.buf").is_file() && !on.join("old.buf").exists());
        assert!(on.join("fxmm-backup-001.zip").is_file());
        assert_eq!(library::previews(&on).len(), 1);
        let j = ModJson::load(&on).unwrap();
        assert_eq!(j.text("version"), "2.0");
        assert!(!j.status_keeper_sync(), "what the user set stays");

        // A file that is gone leaves everything as it was.
        assert!(run(request(3), t.path()).is_err());
        assert!(on.join("new.buf").is_file());
    }

    #[test]
    fn finds_by_address_and_id() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("A/DISABLED_X");
        std::fs::create_dir_all(&dir).unwrap();
        let mut j = ModJson::new_default();
        j.set("url", "https://gamebanana.com/mods/42/");
        j.save(&dir).unwrap();
        let find = |url: &str, id| find_installed(t.path(), url, id, None);
        assert_eq!(find("", 42), Some(dir.clone()));
        assert_eq!(find("https://gamebanana.com/mods/42", 0), Some(dir.clone()));
        assert_eq!(find("", 43), None);
        // Another copy, which was off when its page was opened.
        let copy = t.path().join("B/X two");
        std::fs::create_dir_all(&copy).unwrap();
        j.save(&copy).unwrap();
        let noted = t.path().join("B/DISABLED_X two");
        assert_eq!(find_installed(t.path(), "", 42, Some(&noted)), Some(copy));
        assert_eq!(find_installed(t.path(), "", 42, Some(&t.path().join("B/gone"))), Some(dir));
    }

    #[test]
    fn pictures_join_or_replace_those_of_the_mod() {
        let t = tempfile::tempdir().unwrap();
        let png = |w: u32| {
            let mut data = std::io::Cursor::new(Vec::new());
            image::RgbImage::from_pixel(w, 40, image::Rgb([200, 90, 40])).write_to(&mut data, image::ImageFormat::Png).unwrap();
            data.into_inner()
        };
        // The archive brings a picture that must not win over the user's.
        let zip = zipped(t.path(), &[("coat.ini", "a"), ("preview.jpg", "not even a picture")]);
        let at = serve(vec![("/1.zip", zip), ("/a.png", png(50)), ("/b.png", png(60))]);
        let file = File { name: "coat.zip".into(), url: format!("{at}/1.zip"), size: 1, ..Default::default() };
        let base = Request { id: 7, name: "Coat".into(), url: "https://gamebanana.com/mods/7".into(), category: "A".into(), ..Default::default() };
        let mods = t.path().join("mods");
        let widths = || {
            let dir = find_installed(&mods, "", 7, None).unwrap();
            library::previews(&dir).iter().map(|p| images::dimensions(p).unwrap().0).collect::<Vec<_>>()
        };
        let with = |names: &[&str]| names.iter().map(|n| format!("{at}/{n}.png")).collect::<Vec<_>>();
        run(Request { files: vec![file.clone()], previews: with(&["a", "gone"]), ..base.clone() }, t.path()).unwrap();
        assert_eq!(widths(), [50]);
        run(Request { files: vec![file.clone()], clean: true, ..base.clone() }, t.path()).unwrap();
        assert_eq!(widths(), [50], "an update leaves the pictures alone");
        run(Request { previews: with(&["b"]), ..base.clone() }, t.path()).unwrap();
        assert_eq!(widths(), [50, 60]);
        run(Request { previews: with(&["b"]), replace_previews: true, ..base }, t.path()).unwrap();
        assert_eq!(widths(), [60]);
    }

    #[test]
    fn asks_for_the_password_until_it_fits() {
        use crate::queue::{JobState, Queue};
        let t = tempfile::tempdir().unwrap();
        let (file, out) = (t.path().join("a.7z"), t.path().join("out"));
        std::fs::write(t.path().join("x.ini"), "x").unwrap();
        archive::create(&file, &["-psecret"], &[("x.ini".into(), t.path().join("x.ini"))]).unwrap();
        let queue = Queue::new(std::sync::Arc::new(|| {}));
        let go = |answers: &[Option<&str>]| {
            let (file, out) = (file.clone(), out.clone());
            let id = queue.push("t", "t", move |ctx| unpack(&file, &out, None, ctx, 0.0, 1.0));
            for (i, answer) in answers.iter().enumerate() {
                let q = loop {
                    if let Some(q) = queue.password_question() { break q }
                    std::thread::sleep(std::time::Duration::from_millis(5));
                };
                assert_eq!((q.file.as_str(), q.again), ("a.7z", i > 0));
                queue.answer_password(q.id, answer.map(Into::into));
            }
            while queue.is_open(id) {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            queue.jobs().into_iter().find(|j| j.id == id).unwrap().state
        };
        assert_eq!(go(&[Some("wrong"), None]), JobState::Cancelled);
        assert!(!out.exists());
        assert_eq!(go(&[Some("wrong"), Some("secret")]), JobState::Done);
        assert_eq!(std::fs::read_to_string(out.join("x.ini")).unwrap(), "x");
    }
}
