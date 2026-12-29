//! Several mods as one file, for another computer or somebody else.

use super::*;
use crate::pack::{self, Pack};

/// One pack at a time, but beside everything else: it takes long.
const PACKS: u64 = u64::MAX - 1;

/// A pack somebody wants to import.
#[derive(Clone, Debug)]
pub struct Found {
    pub game: Game,
    pub count: usize,
    /// The names of those that are here already.
    pub have: Vec<String>,
}

impl Engine {
    /// Packs these mods into the 7z `to`.
    pub fn export_pack(&self, mods: Vec<PathBuf>, to: &Path) {
        let (place, to) = (self.place(), to.to_path_buf());
        let of = place.as_ref().ok().map(|(game, _)| *game);
        let task = Task::Pack { mods: mods.clone(), to: to.clone() };
        let title = self.lang().format("packs.job", &[&fsx::name_of(&to)]);
        let id = self.job_alone_on(Some(PACKS), &title, &format!("pack:{}", to.display()), move |e, ctx| {
            let (game, dir) = place.as_ref().map_err(Error::msg)?;
            let mods: Vec<PathBuf> = mods.iter().map(|m| e.now_at(m)).collect();
            // Links need the same drive as the mods, which may be another one.
            let beside = dir.parent().unwrap_or(dir).to_path_buf();
            let pack = pack::write(&to, *game, &mods, &[e.0.paths.temp(), beside], ctx)?;
            let mb = std::fs::metadata(&to).map_or(0.0, |m| m.len() as f64 / 1_048_576.0);
            log::info!("packed {} mods, {mb:.1} MB: {}", pack.mods.len(), to.display());
            let size = if mb < 1000.0 { format!("{mb:.1} MB") } else { format!("{:.2} GB", mb / 1024.0) };
            Ok(e.lang().format("packs.exported", &[&fsx::name_of(&to), &pack.mods.len(), &size]))
        });
        self.keep(id, of, task);
    }

    /// Whether this is a pack, and for which game. An error if it is one that
    /// cannot be used.
    pub fn find_pack(&self, source: &Path) -> Result<Option<Found>> {
        let Some(pack) = pack::peek(source) else { return Ok(None) };
        let game = self.game_of(&pack)?;
        let dir = self.dir_of(game)?.1;
        let category = self.categories_in(game, &dir);
        let have = pack.mods.iter().filter(|m| pack::find(&dir.join(category(&m.category)), &m.name, &m.url).is_some());
        Ok(Some(Found { game, count: pack.mods.len(), have: have.map(|m| m.name.clone()).collect() }))
    }

    /// Imports a pack into the library of its game, chosen or not. `replace`:
    /// mods that are there already go to the recycle bin, or else they stay.
    pub fn import_pack(&self, source: &Path, game: Game, replace: bool) {
        self.install_local_in(self.dir_of(game).map_err(|e| self.explain(&e)), source, "", replace);
    }

    /// What a category of a pack is called in the library in `dir`.
    fn categories_in(&self, game: Game, dir: &Path) -> impl Fn(&str) -> String {
        let aliases = importer::load_aliases(&self.0.paths, game, dir);
        let have: Vec<String> = fsx::subdirs(dir).iter().map(|d| fsx::name_of(d)).collect();
        move |name| importer::named(name, &have, &aliases).unwrap_or_else(|| fsx::sanitize(name, "Other"))
    }

    fn game_of(&self, pack: &Pack) -> Result<Game> {
        pack.game().ok_or_else(|| Error::msg(self.lang().get("packs.broken")))
    }

    pub(super) fn take_pack(
        &self,
        pack: &Pack,
        root: &Path,
        (copy, replace): (bool, bool),
        game: Game,
        dir: &Path,
        ctx: &JobCtx,
    ) -> Result<String> {
        let l = self.lang();
        let theirs = self.game_of(pack)?;
        if theirs != game {
            // Only behind a password, or the user would have been asked.
            return Err(Error::msg(l.format("packs.other_game", &[&theirs.title(), &game.title()])));
        }
        let done = pack::take(pack, root, dir, self.categories_in(game, dir), copy, replace, ctx);
        // What was done before a cancel is there as well.
        self.reload();
        let done = done?;
        let o = self.image_options();
        let put: Vec<&PathBuf> = done.new.iter().chain(&done.replaced).collect();
        for m in put.iter().filter(|m| !library::previews(m).is_empty() && !images::is_mod_done(m, o.format)) {
            // The tiles were made by the one who packed it: nothing to ask.
            if let Err(e) = images::process_mod(m, &o, None) {
                log::warn!("{}: {e}", m.display());
            }
        }
        self.reload();
        if done.replaced.iter().any(|m| !library::is_disabled(&fsx::name_of(m))) {
            self.mods_changed();
        }
        if !done.had.is_empty() {
            self.notify(NoticeKind::Info, l.format("packs.had", &[&crate::lang::few(&done.had)]));
        }
        if put.is_empty() && done.failed.is_empty() {
            return Ok(String::new());
        }
        Ok(self.sum_up(ctx, l.format("packs.imported", &[&put.len(), &game.title()]), done.failed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine() -> (tempfile::TempDir, Engine) {
        let t = tempfile::tempdir().unwrap();
        let paths = Paths { base: t.path().into() };
        let settings = r#"{"SelectedGameIndex":1,"LanguageFile":"en.json"}"#;
        fsx::write_atomic(&paths.settings("Settings.json"), settings).unwrap();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Language");
        fsx::copy_tree(&root, &paths.language()).unwrap();
        (t, Engine::start(paths))
    }

    fn mods(t: &tempfile::TempDir, game: Game) -> PathBuf {
        t.path().join("XXMI").join(game.tag()).join("Mods")
    }

    fn put(dir: &Path, page: &str) {
        std::fs::create_dir_all(dir.join("sub/empty")).unwrap();
        std::fs::write(dir.join("mod.json"), format!(r#"{{"url":"{page}","tags":["blue"]}}"#)).unwrap();
        std::fs::write(dir.join("sub/ż 雷 [1].ini"), page).unwrap();
        std::fs::write(dir.join("fxmm-backup-001.zip"), "old").unwrap();
    }

    fn end(e: &Engine) -> Vec<(NoticeKind, String)> {
        while e.queue().jobs().iter().any(|j| e.queue().is_open(j.id)) {
            std::thread::sleep(Duration::from_millis(5));
        }
        e.take_notices().into_iter().map(|n| (n.kind, n.text)).collect()
    }

    const PAGE: &str = "https://gamebanana.com/mods/";

    #[test]
    fn a_pack_goes_to_its_game() {
        let (t, e) = engine();
        let from = mods(&t, Game::Genshin);
        put(&from.join("Raiden/Casual"), &format!("{PAGE}1"));
        put(&from.join("Raiden/DISABLED_Red"), &format!("{PAGE}2"));
        put(&from.join("Nahida/DISABLED_Leaf @a"), "");
        e.reload();
        let list: Vec<PathBuf> = e.library().mods.iter().map(|m| m.path.clone()).collect();
        // Switched after it was chosen.
        e.toggle(&from.join("Raiden/DISABLED_Red"), true).unwrap();
        let file = t.path().join("My pack.7z");
        e.export_pack(list.clone(), &file);
        let said = end(&e);
        assert!(matches!(&said[..], [(NoticeKind::Success, s)] if s.contains("mods: 3")), "{said:?}");
        let left = std::fs::read_dir(t.path()).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().contains("tmp"));
        assert_eq!(left.count() + fsx::subdirs(&t.path().join("Settings/Temp")).len(), 0);

        // Off in the archive, also the one that is on here.
        let out = t.path().join("by hand");
        crate::archive::extract(&file, &out, None, &mut |_| Ok(())).unwrap();
        let mut names: Vec<String> = fsx::mod_dirs(&out).iter().map(|d| fsx::name_of(d)).collect();
        names.sort();
        assert_eq!(names, ["DISABLED_Casual", "DISABLED_Leaf @a", "DISABLED_Red"]);

        // The same mods are here already.
        let found = e.find_pack(&file).unwrap().unwrap();
        assert_eq!((found.game, found.count), (Game::Genshin, 3));
        e.import_pack(&file, found.game, false);
        let said = end(&e);
        assert!(matches!(&said[..], [(NoticeKind::Info, s)] if s.contains("Casual") && s.contains("Leaf @a")), "{said:?}");

        // Or they give way, and one that is on stays on.
        assert_eq!((found.have.len(), from.join("Raiden/Red").is_dir()), (3, true));
        std::fs::write(from.join("Raiden/Red/mine.txt"), "").unwrap();
        e.import_pack(&file, found.game, true);
        let said = end(&e);
        assert!(matches!(&said[..], [(NoticeKind::Success, s)] if s.contains("mods: 3")), "{said:?}");
        let red = from.join("Raiden/Red");
        assert!(red.join("mod.json").is_file() && !red.join("mine.txt").exists());
        assert_eq!(fsx::mod_dirs(&from).len(), 3);

        // Another game is shown: they come to theirs, and that one stays.
        std::fs::remove_dir_all(&from).unwrap();
        put(&from.join("Raiden/DISABLED_Casual"), &format!("{PAGE}9"));
        assert!(e.find_pack(&file).unwrap().unwrap().have.is_empty(), "of that name, but from another page");
        e.set_game(Some(Game::Zzz));
        e.import_pack(&file, found.game, false);
        let said = end(&e);
        assert!(matches!(&said[..], [(NoticeKind::Success, s)] if s.contains("Genshin")), "{said:?}");
        assert_eq!((e.game(), e.library().mods.len()), (Some(Game::Zzz), 0));
        for (name, page) in [("Raiden/DISABLED_Red", "2"), ("Raiden/DISABLED_Casual_1", "1")] {
            let text = std::fs::read_to_string(from.join(name).join("sub/ż 雷 [1].ini")).unwrap();
            assert_eq!(text, format!("{PAGE}{page}"));
        }
        let leaf = from.join("Nahida/DISABLED_Leaf @a");
        assert!(leaf.join("sub/empty").is_dir() && leaf.join("mod.json").is_file());
        assert!(!leaf.join("fxmm-backup-001.zip").exists());
        assert!(!mods(&t, Game::Zzz).join("Raiden").exists());
    }

    #[test]
    fn packed_again_by_somebody() {
        let (t, e) = engine();
        let src = t.path().join("src/Pack");
        put(&src.join("Raiden/One"), "");
        put(&src.join("out"), "");
        let manifest = |game: &str, form: u32| {
            let list = r#"{"category":"Raiden","name":"One"},{"category":"..","name":"out"},{"category":"Raiden","name":"../out"}"#;
            std::fs::write(src.join(pack::FILE), format!(r#"{{"flairx_pack":{form},"game":"{game}","mods":[{list}]}}"#)).unwrap();
        };
        let files = |root: &Path| -> Vec<(String, PathBuf)> {
            let all = walkdir::WalkDir::new(root).into_iter().flatten().filter(|f| f.file_type().is_file());
            all.map(|f| (f.path().strip_prefix(root).unwrap().to_string_lossy().into_owned(), f.path().into())).collect()
        };
        // In a folder of its own: it shows once it is unpacked. Nothing gets
        // out of the library.
        manifest("GIMI", 1);
        let zip = t.path().join("again.zip");
        crate::archive::create_zip(&zip, &files(src.parent().unwrap())).unwrap();
        assert!(e.find_pack(&zip).unwrap().is_none());
        e.install_local(&zip, "Other");
        let said = end(&e);
        assert!(matches!(&said[..], [(NoticeKind::Warning, s)] if s.contains("Imported mods: 1")), "{said:?}");
        let to = mods(&t, Game::Genshin);
        assert!(to.join("Raiden/DISABLED_One").is_dir() && !to.join("Other").exists());
        assert!(!to.join("DISABLED_out").exists() && !to.parent().unwrap().join("DISABLED_out").exists());

        // As a folder it stays where it is.
        std::fs::remove_dir_all(to.join("Raiden")).unwrap();
        e.install_local(&src, "Other");
        end(&e);
        assert!(to.join("Raiden/DISABLED_One").is_dir() && src.join("Raiden/One").is_dir());

        // Of another game behind a password, and from the future.
        manifest("WWMI", 1);
        assert_eq!(e.find_pack(&src).unwrap().unwrap().game, Game::Wuthering);
        e.install_local(&src, "Other");
        assert!(matches!(&end(&e)[..], [(NoticeKind::Error, s)] if s.contains("Wuthering")));
        for (game, form) in [("GIMI", 2), ("NEW", 1)] {
            manifest(game, form);
            assert!(e.find_pack(&src).is_err());
        }
        std::fs::write(src.join(pack::FILE), "{").unwrap();
        assert!(e.find_pack(&src).is_err());
    }
}
