//! Everything the engine does, once for each game, against a server that
//! plays GameBanana, GitHub and GitLab. The library is made up.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use flairx_core::engine::{CropAnswer, Launch};
use flairx_core::gamebanana::{self as gb, Browse, Order};
use flairx_core::install::Request;
use flairx_core::library::{self, Query, Sort, View};
use flairx_core::modjson::ModJson;
use flairx_core::queue::JobState;
use flairx_core::settings::{CategoryList, Paths};
use flairx_core::{Engine, Error, Game, NoticeKind, archive, hotkeys, importer};

#[path = "games/server.rs"]
mod server;
use server::{AUTHOR, CHARACTERS, MODS, mod_id};

static SERVER: LazyLock<String> = LazyLock::new(server::start);

struct Home {
    dir: tempfile::TempDir,
    e: Engine,
    game: Game,
}

impl Home {
    fn new(game: Game) -> Self {
        LazyLock::force(&SERVER);
        let dir = tempfile::tempdir().unwrap();
        let text = r#"{"SelectedGameIndex":0,"LanguageFile":"en.json","AutoCreateModThumbnails":true}"#;
        std::fs::create_dir(dir.path().join("Settings")).unwrap();
        std::fs::write(dir.path().join("Settings/Settings.json"), text).unwrap();
        let language = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Language");
        copy(&language, &dir.path().join("Language"));
        let e = Engine::start(Paths { base: dir.path().into() });
        Self { dir, e, game }
    }

    fn mods(&self) -> PathBuf {
        self.dir.path().join("XXMI").join(self.game.tag()).join("Mods")
    }

    /// Waits for all jobs; panics if one failed.
    fn done(&self) {
        let failed = self.finished();
        assert!(failed.is_empty(), "{:?}: {failed:?}", self.game);
    }

    fn finished(&self) -> Vec<String> {
        let start = Instant::now();
        while self.e.queue().jobs().iter().any(|j| self.e.queue().is_open(j.id)) {
            assert!(start.elapsed() < Duration::from_secs(120), "{:?} {:?}", self.e.queue().jobs(), self.e.crop_request());
            std::thread::sleep(Duration::from_millis(5));
        }
        let jobs = self.e.queue().jobs();
        self.e.queue().clear_finished();
        jobs.iter().filter(|j| !matches!(j.state, JobState::Done)).map(|j| format!("{}: {:?}", j.title, j.state)).collect()
    }

    fn get(&self, name: &str) -> library::Mod {
        let lib = self.e.library();
        let names: Vec<_> = lib.mods.iter().map(|m| m.key()).collect();
        lib.mods.iter().find(|m| m.name == name).unwrap_or_else(|| panic!("no {name} in {names:?}")).clone()
    }

    fn category(&self, name: &str) -> library::Category {
        self.e.library().categories.iter().find(|c| c.name == name).unwrap().clone()
    }

    fn active(&self) -> Vec<String> {
        let mut list: Vec<_> = self.e.library().mods.iter().filter(|m| m.active).map(|m| m.name.clone()).collect();
        list.sort();
        list
    }

    fn view(&self, view: View) -> Vec<String> {
        let lib = self.e.library();
        library::query(&lib.mods, &Query { view, ..Default::default() }).iter().map(|&i| lib.mods[i].name.clone()).collect()
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.mods().join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

fn wait(what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(60), "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for f in std::fs::read_dir(from).unwrap().flatten() {
        let to = to.join(f.file_name());
        if f.path().is_dir() {
            copy(&f.path(), &to);
        } else {
            std::fs::copy(f.path(), to).unwrap();
        }
    }
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn quiet(_: usize) {}

/// A mod as the install dialog asks for it.
fn request(game: Game, n: u64, category: &str) -> Request {
    let e = gb::details(mod_id(game, n)).unwrap();
    Request {
        id: e.id,
        name: e.name.clone(),
        author: e.author().into(),
        url: e.url.clone(),
        version: e.version.clone().unwrap_or_default(),
        updated: e.changed(),
        nsfw: e.is_nsfw(),
        category: category.into(),
        files: e.files.clone().unwrap()[..1].to_vec(),
        previews: e.images().iter().map(gb::Image::full).collect(),
        ..Default::default()
    }
}

fn without_a_game(h: &Home) {
    let e = &h.e;
    assert_eq!((e.game(), e.mods_dir()), (None, None));
    assert!(e.library().mods.is_empty() && e.presets().is_empty() && !e.offers_starter_pack());
    assert!(e.shuffle().is_err() && e.deactivate_all().is_err() && e.create_category("A").is_err());
    assert!(e.save_preset("x").is_err() && e.launch_xxmi().unwrap() == Launch::NoXxmi);
    e.create_character_categories();
    assert_eq!(h.finished().len(), 1);
    e.take_notices();
}

fn categories_and_starter_pack(h: &Home) {
    let e = &h.e;
    e.set_game(Some(h.game));
    assert_eq!(e.mods_dir(), Some(h.mods()));
    assert_eq!(e.offers_starter_pack(), h.game != Game::Endfield);
    e.create_character_categories();
    h.done();
    let names: Vec<_> = e.library().categories.iter().map(|c| c.name.clone()).collect();
    assert_eq!(names.len(), CHARACTERS.len(), "{names:?}");
    assert!(names.iter().all(|n| h.mods().join(n).join("gbicon.png").is_file()), "{names:?}");
    assert!(names.iter().all(|n| !n.contains([':', '?', '/'])));
    // Once more changes nothing.
    e.create_character_categories();
    h.done();
    assert_eq!(e.library().categories.len(), CHARACTERS.len());

    e.install_starter_pack();
    if h.game == Game::Endfield {
        assert_eq!(h.finished().len(), 1);
    } else {
        // The one for Zenless Zone Zero has a password the program knows.
        h.done();
        let m = h.get("Starter");
        assert_eq!((m.category.as_str(), m.active), ("Amber", false));
        assert!(!e.offers_starter_pack());
        e.delete_mod(&m.path).unwrap_or_else(|err| panic!("{err}: {:#?}", e.log_entries().iter().rev().take(12).collect::<Vec<_>>()));
    }
    assert!(e.library().mods.is_empty());
    assert!(!e.offers_starter_pack());
}

fn browsing(h: &Home) {
    let g = h.game;
    let people = gb::characters(g).unwrap();
    assert_eq!(people.len(), CHARACTERS.len());
    let pages = |mut b: Browse| {
        let mut all = Vec::new();
        b.page = 1;
        loop {
            let p = gb::browse(g, &b, &quiet).unwrap();
            assert_eq!(p.broken, None);
            all.extend(p.entries);
            assert!(p.next > b.page);
            b.page = p.next;
            if !p.more {
                return all;
            }
        }
    };
    let unique = |l: &[gb::Entry]| l.iter().map(|e| e.id).collect::<HashSet<_>>().len();
    // The feed, page by page to the end.
    let all = pages(Browse::default());
    assert_eq!((all.len(), unique(&all)), (MODS as usize, MODS as usize));
    let own = |e: &gb::Entry| e.id / 1000 == g.index() as u64;
    assert!(all.iter().all(own), "mods of another game");
    let skins = Some(u64::from(g.gamebanana().1));
    for order in Order::ALL {
        let l = pages(Browse { category: skins, order, ..Default::default() });
        assert_eq!(unique(&l), MODS as usize);
        let sorted = match order {
            Order::Updated => l.is_sorted_by_key(|e| std::cmp::Reverse(e.updated)),
            Order::Newest => l.is_sorted_by_key(|e| std::cmp::Reverse(e.added)),
            Order::Oldest => l.is_sorted_by_key(|e| e.added),
            Order::Likes => l.is_sorted_by_key(|e| std::cmp::Reverse(e.likes)),
            Order::Views => l.is_sorted_by_key(|e| std::cmp::Reverse(e.views)),
            Order::Downloads => l.is_sorted_by_key(|e| std::cmp::Reverse(e.downloads)),
            Order::Comments => l.is_sorted_by_key(|e| std::cmp::Reverse(e.posts)),
        };
        assert!(sorted, "{order:?}");
        // The time ranges the menu offers. Mod n was added n days ago.
        for days in [30, 90, 180] {
            let l = pages(Browse { category: skins, order, days: Some(days), ..Default::default() });
            assert_eq!(l.len() as u64, MODS.min(u64::from(days)), "{order:?} {days}");
        }
    }
    let one = pages(Browse { category: Some(people[0].id), ..Default::default() });
    assert_eq!(one.len() as u64, MODS / CHARACTERS.len() as u64);

    // Authors first, and the mods with the word in their name.
    let found = pages(Browse { search: "coat 7".into(), ..Default::default() });
    assert!(!found.is_empty() && found.iter().all(|e| e.name.to_lowercase().contains("coat 7")));
    assert!(pages(Browse { search: "nothing like it".into(), ..Default::default() }).is_empty());
    let authors = gb::authors(g, "lum");
    let names: Vec<_> = authors.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["lumen"], "those without mods are left out");
    let theirs = pages(Browse { author: Some(AUTHOR), ..Default::default() });
    assert_eq!(theirs.len(), authors[0].mods);
    assert!(theirs.iter().all(|e| e.author() == "lumen" && own(e)));

    let d = gb::details(mod_id(g, 1)).unwrap();
    assert_eq!(d.files.as_ref().unwrap().len(), 2, "archived files are left out");
    assert_eq!((d.images().len(), d.game.unwrap().id), (2, u64::from(g.gamebanana().0)));
    let (c, more) = gb::comments(d.id, 1).unwrap();
    assert_eq!((c.len(), c[0].reply_count, more), (1, 1, false));
    assert_eq!(gb::replies(c[0].id).unwrap().len(), 1);
    assert!(matches!(gb::details(999_999_999), Err(Error::Gone(_))));

    // New mods of two authors in one list: those that were never updated, too.
    let followed = Browse { followed: vec![AUTHOR, AUTHOR + 1], page: 1, ..Default::default() };
    let page = gb::browse(h.game, &followed, &quiet).unwrap();
    let ids: Vec<u64> = page.entries.iter().take(6).map(|e| e.id % 1000).collect();
    assert_eq!(ids, [1, 2, 3, 4, 5, 6]);
    assert!(page.more && page.broken.is_none());
}

fn installing(h: &Home) {
    let e = &h.e;
    let r = request(h.game, 1, "Amber");
    let name = r.name.clone();
    e.install(r.clone());
    h.done();
    let m = h.get(&name);
    assert!(!m.active && m.category == "Amber" && m.author == "lumen" && m.version == "1.0");
    assert!(m.tile.is_some() && m.tile_wide.is_some(), "tiles are made");
    assert_eq!(library::previews(&m.path).len(), 2);
    assert_eq!(hotkeys::load(&m.path).hotkeys.len(), 2);
    assert_eq!(library_find(e, r.id), Some(m.path.clone()));

    // An update of an active mod: it stays on, the old version is kept.
    let on = e.toggle(&m.path, false).unwrap();
    std::fs::write(on.join("old.buf"), "old").unwrap();
    let mut r2 = request(h.game, 1, "Amber");
    r2.files = gb::details(r.id).unwrap().files.unwrap()[1..].to_vec();
    (r2.version, r2.clean, r2.backup, r2.previews) = ("2.0".into(), true, true, vec![]);
    e.install(r2);
    h.done();
    let m = h.get(&name);
    assert!(m.active && m.version == "2.0" && !m.outdated);
    assert!(m.path.join("second.buf").is_file() && !m.path.join("old.buf").exists());
    assert!(m.path.join("fxmm-backup-001.zip").is_file());
    assert_eq!(library::previews(&m.path).len(), 2, "the pictures stay");

    // Fast download, in several parts.
    e.edit(|s| (s.fast_download_enabled, s.max_download_connections) = (true, 4));
    let big = Request { previews: vec![], ..request(h.game, 2, "Dan Heng • Lunae") };
    e.install(big.clone());
    h.done();
    let m = h.get(&big.name);
    let size = m.path.join("mesh.buf").metadata().unwrap().len();
    assert_eq!((m.category.as_str(), size), ("Dan Heng • Lunae", server::BIG as u64));
    assert!(std::fs::read(m.path.join("mesh.buf")).unwrap() == server::big());

    // A server that fails leaves nothing behind.
    let mut gone = request(h.game, 3, "Amber");
    gone.files[0].url = "https://gamebanana.com/dl/gone".into();
    e.install(gone.clone());
    assert_eq!(h.finished().len(), 1);
    assert!(!e.library().mods.iter().any(|m| m.name == gone.name));
    let left = std::fs::read_dir(e.paths().temp()).map_or(0, Iterator::count);
    assert_eq!(left, 0, "temporary files are left");

    // Files and folders of this computer, one with a password.
    let from = h.dir.path().join("from");
    std::fs::create_dir(&from).unwrap();
    std::fs::write(from.join("a.ini"), "[KeyA]\nkey = a\n").unwrap();
    let files = [("Inner/a.ini".to_owned(), from.join("a.ini"))];
    archive::create_zip(&from.join("Zipped.zip"), &files).unwrap();
    archive::create(&from.join("Seven.7z"), &[], &files).unwrap();
    archive::create(&from.join("Locked.7z"), &["-psecret", "-mhe=on"], &files).unwrap();
    copy(&h.mods().join("Amber").join(h.get(&name).folder), &from.join("Folder"));
    for f in ["Zipped.zip", "Seven.7z", "Folder"] {
        e.install_local(&from.join(f), "Briar");
    }
    h.done();
    e.install_local(&from.join("Locked.7z"), "Briar");
    for (password, again) in [("wrong", false), ("secret", true)] {
        wait("the question", || e.queue().password_question().is_some_and(|q| q.again == again));
        let q = e.queue().password_question().unwrap();
        assert_eq!(q.file, "Locked.7z");
        e.queue().answer_password(q.id, Some(password.into()));
    }
    h.done();
    e.install_local(&from.join("Locked.7z"), "Briar");
    wait("the question", || e.queue().password_question().is_some());
    e.queue().answer_password(e.queue().password_question().unwrap().id, None);
    assert_eq!(h.finished().len(), 1);
    e.install_local(&from.join("a.ini"), "Briar");
    assert_eq!(h.finished().len(), 1, "that is no archive");
    let names = h.view(View::Category("Briar".into()));
    assert_eq!(names, ["Folder", "Locked", "Seven", "Zipped"]);
    assert!(names.iter().all(|n| !h.get(n).active && !h.get(n).path.join("Inner").exists()));
}

fn library_find(e: &Engine, id: u64) -> Option<PathBuf> {
    flairx_core::install::find_installed(&e.mods_dir().unwrap(), "", id, None)
}

fn switching(h: &Home) {
    let e = &h.e;
    e.edit(|s| s.auto_deactivate_conflicting_mods = false);
    let on = |name: &str, force| e.toggle(&h.get(name).path, force);
    e.deactivate_all().unwrap();
    on("Seven", false).unwrap();
    assert!(matches!(on("Zipped", false), Err(Error::Conflict { active, .. }) if active == ["Seven"]));
    on("Zipped", true).unwrap();
    assert_eq!(h.active(), ["Seven", "Zipped"]);
    e.edit(|s| s.auto_deactivate_conflicting_mods = true);
    on("Folder", false).unwrap();
    assert_eq!(h.active(), ["Folder"]);
    // A category without conflicts.
    e.set_listed(CategoryList::ConflictExcluded, "Briar", true);
    on("Zipped", false).unwrap();
    assert_eq!(h.active(), ["Folder", "Zipped"]);
    e.set_listed(CategoryList::ConflictExcluded, "Briar", false);

    // What is on the disk is what the library says.
    for m in &e.library().mods {
        assert!(m.path.is_dir() && library::is_disabled(&m.folder) != m.active, "{}", m.path.display());
    }

    e.save_preset("Both").unwrap();
    assert!(e.save_preset("a/b").is_err());
    e.set_listed(CategoryList::ShuffleExcluded, "Amber", true);
    for _ in 0..5 {
        assert!(e.shuffle().unwrap().failed.is_empty());
        let lib = e.library();
        let count = |c: &str| lib.mods.iter().filter(|m| m.active && m.category == c).count();
        assert_eq!((count("Briar"), count("Dan Heng • Lunae"), count("Amber")), (1, 1, 0));
    }
    e.set_listed(CategoryList::ShuffleExcluded, "Amber", false);
    assert_eq!(e.deactivate_all().unwrap().count, 2);
    assert!(h.active().is_empty() && !e.preset("Both").1);
    assert!(e.apply_preset("Both").unwrap().is_empty());
    assert_eq!((h.active(), e.preset("Both").1), (vec!["Folder".into(), "Zipped".into()], true));
    assert_eq!(e.presets(), ["Both"]);
}

fn organising(h: &Home) {
    let e = &h.e;
    e.create_category("My Own").unwrap();
    assert!(e.create_category("my own").is_err() || cfg!(not(windows)), "a name in other letters");
    assert!(e.create_category("a:b").is_err() && e.create_category("  ").is_err());
    let p = e.move_mod(&h.get("Zipped").path, "My Own").unwrap();
    assert!(p.ends_with("My Own/Zipped"), "it stays on");
    let p = e.rename_mod(&p, "Renamed ąę 日本").unwrap();
    e.toggle_favorite_mod(&h.get("Renamed ąę 日本"));
    e.rename_category(&h.category("My Own"), "Other Name").unwrap();
    let m = h.get("Renamed ąę 日本");
    assert!(m.favorite && m.active && m.category == "Other Name");
    assert_eq!(e.now_at(&p), m.path, "whoever has the old path finds it");
    assert_eq!(e.preset("Both").0.len(), 2);
    assert!(e.preset("Both").1, "the preset follows");
    assert_eq!(h.view(View::Favorites), ["Renamed ąę 日本"]);

    e.toggle_favorite_category("Other Name");
    for list in [CategoryList::Pinned, CategoryList::Hidden] {
        e.set_listed(list, "Other Name", true);
        assert_eq!(e.settings().list(list, h.game), ["Other Name"]);
    }
    e.delete_category(&h.category("Other Name")).unwrap();
    assert!(!h.mods().join("Other Name").exists() && h.view(View::Favorites).is_empty());
    assert!(e.settings().list(CategoryList::Pinned, h.game).is_empty());
    e.delete_preset("Both").unwrap();
    assert!(e.presets().is_empty());
}

fn several_at_once(h: &Home) {
    let e = &h.e;
    for d in ["Pine/One", "Pine/DISABLED_Two", "Pine/DISABLED_Three", "Quill/Four", "Quill/DISABLED_Five"] {
        h.write(&format!("{d}/x.ini"), "");
    }
    e.reload();
    let paths = |names: &[&str]| names.iter().map(|n| h.get(n).path).collect::<Vec<_>>();
    let on = |names: &[&str]| names.iter().map(|n| h.get(n).active).collect::<Vec<_>>();
    let all = ["One", "Two", "Three", "Four", "Five"];

    // Two of a category that were chosen stay together, the third goes off.
    let r = e.switch_mods(&paths(&["Two", "Three"]), true, false).unwrap();
    assert_eq!((r.count, r.failed.len(), on(&all)), (2, 0, vec![false, true, true, true, false]));
    // With the setting off it is asked for, and nothing happens before that.
    e.edit(|s| s.auto_deactivate_conflicting_mods = false);
    let old = paths(&["One", "Five"]);
    let Err(Error::Conflict { category, active }) = e.switch_mods(&old, true, false) else { panic!("no question") };
    assert_eq!((category.as_str(), active.len()), ("Pine, Quill", 3));
    assert_eq!(on(&all), [false, true, true, true, false]);
    e.switch_mods(&old, true, true).unwrap();
    assert_eq!(on(&all), [true; 5]);
    e.edit(|s| s.auto_deactivate_conflicting_mods = true);
    // The folders have other names by now.
    assert_eq!(e.switch_mods(&old, false, false).unwrap().count, 2);
    assert_eq!(on(&all), [false, true, true, true, false]);

    e.toggle_favorite_mod(&h.get("Two"));
    e.save_preset("Many").unwrap();
    e.create_category("Reed").unwrap();
    let r = e.move_mods(&paths(&["One", "Two", "Four"]), "Reed").unwrap();
    assert_eq!((r.count, h.category("Reed").count, h.category("Reed").active), (3, 3, 2));
    assert!(h.get("Two").favorite && e.preset("Many").1, "favorites and presets follow");
    assert_eq!(e.move_mods(&paths(&["One"]), "Reed").unwrap().count, 0, "it is there already");
    assert!(e.move_mods(&paths(&["One"]), "No such").unwrap().failed == ["One"]);

    let gone = paths(&all);
    assert_eq!(e.delete_mods(&gone).unwrap().count, 5);
    assert!(gone.iter().all(|p| !p.exists()) && !e.library().mods.iter().any(|m| all.contains(&&*m.name)));
    for c in ["Pine", "Quill", "Reed"] {
        e.delete_category(&h.category(c)).unwrap();
    }
    e.delete_preset("Many").unwrap();
}

fn tags_and_sizes(h: &Home) {
    let e = &h.e;
    h.write("Pine/DISABLED_One/mesh.buf", &"x".repeat(5000));
    h.write("Pine/DISABLED_Two/sub/mesh.buf", &"x".repeat(70_000));
    e.reload();
    wait("the sizes", || e.library().mods.iter().all(|m| m.size > 0));
    let (one, two) = (h.get("One"), h.get("Two"));
    assert!((5000..7000).contains(&one.size) && (70_000..72_000).contains(&two.size), "{} {}", one.size, two.size);
    let (free, all) = e.disk().unwrap();
    assert!(free > 0 && free <= all);

    let both = [one.path.clone(), two.path.clone()];
    e.tag_mods(&both, " #Winter coat ", true).unwrap();
    e.tag_mods(&both[..1], "WINTER COAT", true).unwrap();
    e.tag_mods(&both[..1], "blue", true).unwrap();
    e.edit_mod(&both[1], |j| j.set("note", "needs the hat")).unwrap();
    assert_eq!(library::tags(&e.library().mods), [("blue".into(), 1), ("Winter coat".into(), 2)]);
    let find = |search: &str| {
        let lib = e.library();
        let q = Query { search: search.into(), ..Default::default() };
        library::query(&lib.mods, &q).iter().map(|&i| lib.mods[i].name.clone()).collect::<Vec<_>>()
    };
    assert_eq!((find("#winter"), find("#winter #blue"), find("#blue two")), (vec!["One".into(), "Two".into()], vec!["One".into()], vec![]));
    assert_eq!((find("the HAT"), h.view(View::Tag("BLUE".into()))), (vec!["Two".to_owned()], vec!["One".to_owned()]));
    // They stay with the mod, and so does its size.
    let now = e.toggle(&two.path, false).unwrap();
    assert!(h.get("Two").size == two.size && h.get("Two").note == "needs the hat" && h.get("Two").tags == ["Winter coat"]);
    // By hand all is measured again.
    std::fs::write(now.join("more.buf"), vec![0; 10_000]).unwrap();
    e.reload_all();
    wait("the new size", || h.get("Two").size > two.size + 9_000);
    let lib = e.library();
    let sorted = library::query(&lib.mods, &Query { sort: Sort::Largest, ..Default::default() });
    assert!(sorted.windows(2).all(|w| lib.mods[w[0]].size >= lib.mods[w[1]].size));
    e.tag_mods(&both, "winter coat", false).unwrap();
    e.tag_mods(&both, "blue", false).unwrap();
    assert!(library::tags(&e.library().mods).is_empty());
    e.delete_category(&h.category("Pine")).unwrap();

    // Another mod in the same folder does not get the size of the one that
    // was there, however far that was measured.
    for i in 0..150 {
        h.write(&format!("Pine/Again/{}.buf", i % 7), "");
        e.reload();
        std::thread::sleep(Duration::from_micros(i * 37 % 1500));
        std::fs::remove_dir_all(h.mods().join("Pine/Again")).unwrap();
        h.write("Pine/Again/mesh.buf", &"x".repeat(50_000));
        e.reload();
        wait("the size", || h.get("Again").size > 0);
        assert!(h.get("Again").size > 50_000, "round {i}: {}", h.get("Again").size);
        std::fs::remove_dir_all(h.mods().join("Pine/Again")).unwrap();
    }
    e.reload();
    e.delete_category(&h.category("Pine")).unwrap();
}

fn presets_of_others(h: &Home) {
    let e = &h.e;
    // One from GameBanana, one of another place.
    let mut r = request(h.game, 20, "Pine");
    r.name = "Shared".into();
    let file = r.files[0].name.clone();
    e.install(r);
    h.done();
    h.write("Quill/Own/x.ini", "");
    e.reload();
    e.toggle(&h.get("Shared").path, true).unwrap();
    e.save_preset("Mine").unwrap();
    let to = h.dir.path().join("Mine.flairx");
    assert_eq!(e.export_preset("Mine", &to).unwrap(), ["Own"]);

    // Here it is all there.
    let i = e.read_shared(&to).unwrap();
    assert!(i.missing.is_empty() && i.lost.is_empty() && i.have == i.shared.mods.len());
    // Somebody else has nothing of it, and calls another mod the same.
    e.delete_mods(&[h.get("Shared").path, h.get("Own").path]).unwrap();
    let i = e.read_shared(&to).unwrap();
    assert_eq!((i.missing.len(), i.lost.as_slice()), (1, &["Own".to_owned()][..]));
    let (id, m) = &i.missing[0];
    assert_eq!((*id, &m.files, m.category.as_str()), (mod_id(h.game, 20), &vec![file], "Pine"));
    // The mod comes first, then the preset, which finds it.
    let mut r = request(h.game, 20, "Pine");
    r.name = "Another name".into();
    e.install(r);
    e.take_shared(i.shared.clone());
    h.done();
    let mut names = e.presets();
    names.sort();
    assert_eq!(names, ["Mine", "Mine (2)"]);
    assert!(e.preset("Mine (2)").0.contains(&"Pine|Another name".to_owned()));
    e.apply_preset("Mine (2)").unwrap();
    assert!(h.get("Another name").active && e.preset("Mine (2)").1);

    // Files that are none, and those of another game.
    std::fs::write(&to, "{}").unwrap();
    assert!(e.read_shared(&to).is_err());
    let other = Game::ALL.into_iter().find(|g| *g != h.game).unwrap();
    let mut theirs = i.shared.clone();
    theirs.game = other.tag().into();
    flairx_core::presets::write_shared(&to, &theirs).unwrap();
    assert!(e.read_shared(&to).unwrap_err().to_string().contains(other.title()));
    for name in e.presets() {
        e.delete_preset(&name).unwrap();
    }
    for c in ["Pine", "Quill"] {
        e.delete_category(&h.category(c)).unwrap();
    }
}

fn hotkeys_and_status(h: &Home) {
    let e = &h.e;
    h.write("Celeste/Hat/hat.ini", "namespace = Lumen\\Hat\r\n[Constants]\r\nglobal persist $hat = 0\r\n[KeyHat]\r\nkey = no_modifiers h\r\nback = VK_UP\r\ntype = cycle\r\n$hat = 0,1\r\n");
    h.write("Celeste/Hat/hat_LOD1.ini", "[Constants]\n");
    h.write("Celeste/DISABLED_Bow/sub/bow.ini", "[Constants]\nglobal persist $bow = 0\n[KeyBow]\nkey = CTRL VK_F5\n");
    e.reload();
    let hat = h.get("Hat");
    wait("the hotkeys", || hotkeys::load(&hat.path).hotkeys.len() == 2);
    wait("the namespace", || h.get("Hat").namespaces.len() == 1);
    let id = "hat.ini|keyhat|key";
    e.set_hotkey(&hat.path, Some(id), Some("CTRL+J")).unwrap();
    e.star_hotkey(&hat.path, id, true).unwrap();
    let text = read(&hat.path.join("hat.ini"));
    assert!(text.to_lowercase().contains("ctrl j") || text.to_lowercase().contains("ctrl vk_j"), "{text}");
    assert!(text.contains("$hat = 0,1\r\n") && !text.replace("\r\n", "").contains('\n'), "the line ends stay");
    assert_eq!(ModJson::load(&hat.path).unwrap().favorite_hotkeys(), [id]);
    e.set_hotkey(&hat.path, None, None).unwrap();
    assert!(read(&hat.path.join("hat.ini")).contains("key = no_modifiers h\r\n"));
    e.detect_hotkeys();
    h.done();

    // Values the game has saved, by path and by namespace.
    let ini = h.mods().with_file_name("d3dx_user.ini");
    std::fs::write(&ini, "[Constants]\n$\\lumen\\hat\\hat = 1\n$\\mods\\celeste\\disabled_bow\\sub\\bow.ini\\bow = 3\n").unwrap();
    assert_eq!(e.user_ini(), Some(ini));
    e.sync_status(true);
    assert!(e.take_notices().iter().any(|n| matches!(n.kind, NoticeKind::Success)));
    assert!(read(&hat.path.join("hat.ini")).contains("$hat = 1"));
    assert!(read(&hat.path.join("hat_LOD1.ini")).contains("$hat = 1"), "the copy for lower detail follows");
    assert!(read(&h.get("Bow").path.join("sub/bow.ini")).contains("$bow = 3"));
    assert!(e.last_sync().is_some());

    // The line in d3dx.ini that lets the game hear F10.
    let d3dx = h.mods().with_file_name("d3dx.ini");
    std::fs::write(&d3dx, "[System]\r\ncheck_foreground_window = 1\r\n").unwrap();
    assert!(flairx_core::d3dx::listen_in_background(&h.mods(), true).unwrap());
    assert!(read(&d3dx).contains("check_foreground_window = 0"));
}

/// Asked what the tiles of `name` show, the user takes what is proposed.
fn agree(h: &Home, name: &str) {
    wait("the question", || h.e.crop_request().is_some());
    let q = h.e.crop_request().unwrap();
    assert_eq!(q.name, name);
    h.e.answer_crop(q.id, CropAnswer::Use(q.plan.clone()));
    h.done();
}

fn metadata_and_pictures(h: &Home) {
    let e = &h.e;
    let name = request(h.game, 1, "").name;
    let first = h.get(&name);
    // The service says it changed after this copy came.
    e.edit_mod(&first.path, |j| j.set("dateUpdated", "2020-01-01")).unwrap();
    e.edit_mod(&h.get("Bow").path, |j| {
        j.set("modBroken", true);
        j.set("isNSFW", true);
    })
    .unwrap();
    // One that was removed, about which only we know something.
    let hat = h.get("Hat");
    let json = |h: &Home| flairx_core::modjson::ModJson::load(&h.get("Hat").path).unwrap();
    let url = json(h).text("url").to_owned();
    e.edit_mod(&hat.path, |j| {
        j.set("url", format!("https://gamebanana.com/mods/{}", server::REMOVED));
        j.set("version", "1.4");
        j.set("gbChangeDate", "2030-01-01");
    })
    .unwrap();
    e.fetch_metadata();
    h.done();
    assert!(h.get("Hat").gone && !h.get("Bow").gone);
    let gone = h.view(View::Gone);
    assert!(gone.contains(&"Hat".into()) && !gone.contains(&name), "{gone:?}");
    assert!(gone.contains(&"Bow".into()), "one without a link has no page either");
    assert_eq!(json(h).text("version"), "1.4", "what is known stays");
    assert!(!h.get("Hat").outdated, "there is nothing to update to");
    e.edit_mod(&hat.path, |j| {
        j.set("url", url);
        j.set_gone(false);
        j.set("gbChangeDate", "");
    })
    .unwrap();
    assert!(!h.get("Hat").gone);
    assert!(h.view(View::Outdated).contains(&name), "{:?}", h.view(View::Outdated));
    assert_eq!(h.view(View::Broken), ["Bow"]);
    e.mark_checked(&first.path);

    let big = h.get(&request(h.game, 2, "").name);
    assert!(h.view(View::NoPreview).contains(&big.name));
    e.fetch_all_previews(true, false);
    h.done();
    let big = h.get(&big.name);
    assert!(big.tile.is_some() && library::previews(&big.path).len() == 2);
    e.refetch_previews(&big.path, true);
    h.done();
    assert_eq!(library::previews(&big.path).len(), 2, "replaced, not added");

    // Pictures of the user, for a mod and for a category.
    let shot = h.dir.path().join("shot.png");
    std::fs::write(&shot, server::png(900, 700)).unwrap();
    let bow = h.get("Bow").path;
    e.add_previews(&bow, vec![shot.clone()], false);
    h.done();
    e.add_previews(&h.category("Celeste").path, vec![shot.clone()], true);
    agree(h, "Celeste");
    assert!(h.get("Bow").tile.is_some() && h.category("Celeste").path.join("catmini.jpg").is_file());

    e.edit(|s| s.auto_create_mod_thumbnails = false);
    e.remake_tiles(&bow, false);
    agree(h, "Bow");
    e.edit(|s| s.auto_create_mod_thumbnails = true);

    // All pictures to WebP and back.
    for (format, ext) in [("WebP", "webp"), ("JPEG", "jpg")] {
        e.edit(|s| s.image_format = format.into());
        e.convert_pictures();
        h.done();
        let tile = h.get("Bow").tile.unwrap();
        assert_eq!(tile.extension().unwrap(), ext);
        assert!(image::open(&tile).is_ok());
    }
    e.optimize_all();
    h.done();
    let preview = library::previews(&bow).remove(0);
    e.delete_preview(&preview).unwrap();
    assert!(!preview.exists());
    assert!(e.clean_mod_json().unwrap().1 >= 5);
}

fn views_and_sorting(h: &Home) {
    let lib = h.e.library();
    let all = lib.mods.len();
    let ask = |q: Query| library::query(&lib.mods, &q);
    use Sort::*;
    for sort in [NameAz, NameZa, CategoryAz, CategoryZa, CheckedNewest, CheckedOldest, UpdatedNewest, UpdatedOldest, Largest, LongestUnused, ActiveFirst, InactiveFirst] {
        for plain in [false, true] {
            let got: HashSet<_> = ask(Query { sort, plain, active_to_top: true, ..Default::default() }).into_iter().collect();
            assert_eq!(got.len(), all, "{sort:?}");
        }
    }
    assert_eq!(ask(Query { hide_nsfw: true, ..Default::default() }).len(), lib.mods.iter().filter(|m| !m.nsfw).count());
    assert_eq!(ask(Query { hide_broken: true, ..Default::default() }).len(), all - 1);
    assert!(!ask(Query { search: "LUMEN".into(), ..Default::default() }).is_empty());
    assert!(ask(Query { search: "zzzz".into(), ..Default::default() }).is_empty());
    let counted: usize = lib.categories.iter().map(|c| c.count).sum();
    assert_eq!(counted, all);
}

fn backups_and_import(h: &Home) {
    let e = &h.e;
    let hat = h.get("Hat").path;
    e.backup_create();
    h.done();
    assert!(e.backup_info().iter().any(|g| g.count > 0));
    let before = read(&hat.join("mod.json"));
    std::fs::write(hat.join("mod.json"), "{}").unwrap();
    e.backup_restore(1);
    h.done();
    let same = |a: &str, b: &str| serde_json::from_str::<serde_json::Value>(a).unwrap() == serde_json::from_str::<serde_json::Value>(b).unwrap();
    assert!(same(&before, &read(&hat.join("mod.json"))));
    assert!(e.backup_delete(1).unwrap() > 0);

    let from = h.dir.path().join("import");
    for d in ["Amber_Summer", "Hat Celeste", "Mystery", "Shogun red"] {
        std::fs::create_dir_all(from.join(d)).unwrap();
        std::fs::write(from.join(d).join("x.ini"), d).unwrap();
    }
    let aliases = importer::Aliases::from([("Briar".into(), vec!["Shogun".into()])]);
    e.save_import_aliases(&aliases);
    assert_eq!(*e.import_aliases(), aliases);
    e.import_scan(&from, false).unwrap();
    let targets: BTreeMap<_, _> = e.import_items().into_iter().map(|i| (i.name, i.target)).collect();
    let to = |c: &str| Some(c.to_owned());
    let want = [("Amber_Summer", to("Amber")), ("Hat Celeste", to("Celeste")), ("Mystery", None), ("Shogun red", to("Briar"))];
    assert_eq!(targets, want.map(|(n, t)| (n.to_owned(), t)).into());
    e.edit_import(|l| l.iter_mut().filter(|i| i.name == "Mystery").for_each(|i| i.target = to("Amber")));
    e.import_run();
    h.done();
    assert!(["Amber_Summer", "Hat Celeste", "Mystery", "Shogun red"].iter().all(|n| h.get(n).path.join("x.ini").is_file()));
    assert!(from.join("Mystery/x.ini").is_file(), "the source stays");
}

fn launcher(h: &Home) {
    let e = &h.e;
    assert_eq!(e.launch_xxmi().unwrap(), Launch::NoXxmi);
    e.edit(|s| s.skip_xxmi_launcher_enabled = true);
    e.install_xxmi();
    h.done();
    assert!(h.dir.path().join("XXMI/Resources/Bin/XXMI Launcher.exe").is_file());
    #[cfg(not(windows))]
    launcher_on_linux(h);
}

#[cfg(not(windows))]
fn launcher_on_linux(h: &Home) {
    use flairx_core::proton;
    let (e, tag) = (&h.e, h.game.tag());
    let choose = |prefix: &Path| e.edit(|s| drop(s.linux_prefixes.insert(tag.into(), prefix.to_string_lossy().into_owned())));
    wait("the first answer", || e.take_notices().iter().any(|n| n.text.contains("prefix")));
    assert!(e.launch_xxmi().is_err(), "nobody knows where the game is");

    let prefix = h.dir.path().join("prefix");
    choose(&prefix.join("pfx"));
    assert_eq!(e.launch_xxmi().unwrap(), Launch::NoUmu);
    e.install_umu();
    h.done();
    let ran = h.dir.path().join("Settings/umu/ran.txt");
    let calls = || std::fs::read_to_string(&ran).unwrap_or_default().lines().map(str::to_owned).collect::<Vec<_>>();
    wait("XXMI", || calls().len() == 1);
    let call = calls().remove(0);
    assert!(call.starts_with(&format!("{}|GE-Proton|umu-", prefix.display())), "{call}");
    assert!(call.ends_with(&format!("XXMI Launcher.exe --nogui --xxmi {tag}")), "{call}");
    assert_eq!(call.contains("d3dcompiler_47=n,b"), h.game == Game::Wuthering);
    e.edit(|s| s.skip_xxmi_launcher_enabled = false);
    assert_eq!(e.launch_xxmi().unwrap(), Launch::Started);
    wait("XXMI", || calls().len() == 2);
    assert!(calls()[1].ends_with("XXMI Launcher.exe"));
    e.install_vcrun();
    h.done();
    assert!(calls()[2].ends_with("|winetricks vcrun2022"));

    // What goes wrong is told.
    e.take_notices();
    choose(&h.dir.path().join("broken"));
    e.launch_xxmi().unwrap();
    wait("the error", || e.take_notices().iter().any(|n| n.text.contains("no such luck")));
    assert!(read(&h.dir.path().join("Settings/XXMI.log")).contains("no such luck"));

    // A game of Steam: FlairX does not start it past Steam.
    for id in ["3513350", "4162040", "4732690", "1671200"] {
        choose(&h.dir.path().join("steamapps/compatdata").join(id));
        let place = proton::Place::of(&e.settings(), h.game).unwrap();
        if place.steam() == Some(id) {
            assert_eq!(e.launch_xxmi().unwrap(), Launch::AskSteam);
            assert_eq!(calls().len(), 4);
        }
    }
    e.edit(|s| drop(s.linux_prefixes.remove(tag)));
}

/// What is done for one game leaves the others alone, and all of it is
/// still there after a new start.
fn games_apart_and_a_new_start(h: &Home) {
    let e = &h.e;
    let mine: Vec<_> = e.library().mods.iter().map(|m| (m.key(), m.active, m.favorite)).collect();
    e.toggle_favorite_mod(&h.get("Hat"));
    e.save_preset("Mine").unwrap();
    e.set_listed(CategoryList::Hidden, "Briar", true);
    for other in Game::ALL.into_iter().filter(|g| *g != h.game) {
        e.set_game(Some(other));
        assert!(e.library().mods.is_empty() && e.presets().is_empty() && e.import_aliases().is_empty(), "{other:?}");
        assert!(e.settings().list(CategoryList::Hidden, other).is_empty());
        std::fs::create_dir_all(e.mods_dir().unwrap().join("Celeste/Hat")).unwrap();
        e.reload();
        assert!(!e.library().mods[0].favorite, "{other:?}");
    }
    e.set_game(Some(h.game));
    assert_eq!(e.library().mods.len(), mine.len());

    let again = Engine::start(Paths { base: h.dir.path().into() });
    assert_eq!(again.game(), Some(h.game));
    let lib = again.library();
    let now: Vec<_> = lib.mods.iter().map(|m| (m.key(), m.active)).collect();
    assert_eq!(now, mine.iter().map(|(k, a, _)| (k.clone(), *a)).collect::<Vec<_>>());
    assert!(lib.mods.iter().find(|m| m.name == "Hat").unwrap().favorite && again.presets() == ["Mine"]);

    // A folder of its own for this game, elsewhere.
    let own = h.dir.path().join("Elsewhere");
    std::fs::create_dir_all(own.join(h.game.tag()).join("Mods/Solo/One")).unwrap();
    e.set_xxmi_root(Some(&own));
    e.reload();
    assert_eq!(e.library().mods.iter().map(|m| m.key()).collect::<Vec<_>>(), ["Solo|One"]);
    e.set_xxmi_root(None);
    e.reload();
    assert_eq!(e.library().mods.len(), mine.len());
}

fn everything(game: Game) {
    let h = Home::new(game);
    without_a_game(&h);
    h.e.start_background();
    type Step = (&'static str, fn(&Home));
    let steps: [Step; 14] = [
        ("categories and starter pack", categories_and_starter_pack),
        ("browsing", browsing),
        ("installing", installing),
        ("switching", switching),
        ("organising", organising),
        ("several at once", several_at_once),
        ("tags and sizes", tags_and_sizes),
        ("presets of others", presets_of_others),
        ("hotkeys and status", hotkeys_and_status),
        ("metadata and pictures", metadata_and_pictures),
        ("views and sorting", views_and_sorting),
        ("backups and import", backups_and_import),
        ("launcher", launcher),
        ("games apart and a new start", games_apart_and_a_new_start),
    ];
    for (name, step) in steps {
        let start = Instant::now();
        println!("{game:?}: {name}");
        step(&h);
        println!("{game:?}: {name} ok, {} ms", start.elapsed().as_millis());
    }
    let errors: Vec<_> = h.e.log_entries().into_iter().filter(|l| l.text.contains("panic")).collect();
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn genshin() {
    everything(Game::Genshin);
}

#[test]
fn honkai_3() {
    everything(Game::Honkai3);
}

#[test]
fn star_rail() {
    everything(Game::StarRail);
}

#[test]
fn wuthering() {
    everything(Game::Wuthering);
}

#[test]
fn zenless() {
    everything(Game::Zzz);
}

#[test]
fn endfield() {
    everything(Game::Endfield);
}

/// The password is needed, so the test above did not pass without it.
#[test]
fn the_pack_of_zenless_is_locked() {
    let key = flairx_core::install::starter_pack_key(Game::Zzz).unwrap();
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("p.7z"), server::starter_pack(Some(&key))).unwrap();
    let open = |key| archive::extract(&t.path().join("p.7z"), &t.path().join("x"), key, &mut |_| Ok(()));
    assert!(open(None).is_err() && open(Some(&*key)).is_ok());
}

/// A library far larger than most: reading, searching and switching.
#[test]
fn three_thousand_mods() {
    let h = Home::new(Game::Genshin);
    for c in 0..60 {
        for m in 0..50 {
            let state = if m == 0 { "" } else { "DISABLED_" };
            h.write(&format!("Category {c:02}/{state}Mod {c:02} {m:02}/m.ini"), "[KeyA]\nkey = a\n");
        }
    }
    let timed = |what: &str, most: u64, f: &mut dyn FnMut()| {
        let start = Instant::now();
        f();
        println!("{what}: {} ms", start.elapsed().as_millis());
        assert!(start.elapsed() < Duration::from_millis(most), "{what}");
    };
    timed("first read", 20_000, &mut || h.e.set_game(Some(Game::Genshin)));
    assert_eq!(h.e.library().mods.len(), 3000);
    timed("read again", 3_000, &mut || h.e.reload());
    let lib = h.e.library();
    timed("search", 200, &mut || {
        let q = Query { search: "mod 59 4".into(), ..Default::default() };
        assert_eq!(library::query(&lib.mods, &q).len(), 10);
    });
    timed("switch", 1_000, &mut || drop(h.e.toggle(&h.get("Mod 30 30").path, false).unwrap()));
    assert_eq!(h.active().len(), 60);
    timed("shuffle", 10_000, &mut || assert_eq!(h.e.shuffle().unwrap().count, 60));
}

/// Every language has every text, with the same places for numbers and names.
#[test]
fn languages() {
    use flairx_core::lang::Lang;
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Language");
    let holes = |t: &str| (0..9).filter(|i| t.contains(&format!("{{{i}}}"))).collect::<Vec<_>>();
    let load = |code: &str| -> BTreeMap<String, serde_json::Value> {
        serde_json::from_str(&read(&dir.join(format!("{code}.json")))).unwrap()
    };
    let texts = |code: &str| -> BTreeMap<String, String> {
        let groups = load(code).into_iter().filter(|(group, _)| group != "language");
        groups
            .flat_map(|(group, texts)| {
                let texts: BTreeMap<String, String> = serde_json::from_value(texts).unwrap();
                texts.into_iter().map(move |(name, text)| (format!("{group}.{name}"), text))
            })
            .collect()
    };
    let list = Lang::available(&dir);
    assert!(list.len() >= 41);
    let en = texts("en");
    let mut wrong = Vec::new();
    for (code, name) in &list {
        assert_ne!(code, name, "a language is listed by its own name");
        let have = texts(code);
        wrong.extend(en.keys().filter(|k| !have.contains_key(*k)).map(|k| format!("{code} lacks {k}")));
        for (k, v) in &have {
            match en.get(k) {
                None => wrong.push(format!("{code}: nothing is called {k}")),
                Some(e) if holes(v) != holes(e) || v.trim().is_empty() => wrong.push(format!("{code}: {k}")),
                _ => {}
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The code asks for no text that is missing, and no text is left behind
/// that nothing asks for.
#[test]
fn the_code_and_the_texts_fit() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let en: BTreeMap<String, serde_json::Value> =
        serde_json::from_str(&read(&root.join("Language/en.json"))).unwrap();
    let mut asked = std::collections::BTreeSet::new();
    let mut folders = ["core", "web", "app"].map(|c| root.join("crates").join(c).join("src")).to_vec();
    while let Some(folder) = folders.pop() {
        for e in std::fs::read_dir(folder).unwrap().flatten() {
            let path = e.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                asked.extend(read(&path).split('"').map(str::to_owned));
            }
        }
    }
    // The end of these comes from a value.
    let open = ["settings.theme_", "settings.trail_", "settings.material_", "pictures.crop_type_", "log.level_", "about.poke_", "backups.place_", "keys.side_"];
    let mut left: Vec<String> = Vec::new();
    for (group, texts) in en.iter().filter_map(|(g, t)| Some((g, t.as_object()?))) {
        let keys: Vec<_> = texts.keys().map(|name| format!("{group}.{name}")).collect();
        left.extend(keys.iter().filter(|k| !asked.contains(*k) && !open.iter().any(|o| k.starts_with(o))).cloned());
        let start = format!("{group}.");
        // Not the name of a file, nor only the start of a key.
        let word = |n: &str| !n.is_empty() && !n.ends_with('_') && n.chars().all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_')) && !["json", "ini"].contains(&n);
        let missing = |a: &&String| {
            a.strip_prefix(&start).is_some_and(word) && !keys.contains(a) && !open.contains(&a.as_str())
        };
        left.extend(asked.iter().filter(missing).map(|a| format!("missing: {a}")));
    }
    assert!(left.is_empty(), "{left:#?}");
}

/// Jobs belong to the game they were started for, whatever game is chosen
/// by the time it is their turn.
#[test]
fn a_change_of_the_game_does_not_misplace_jobs() {
    let h = Home::new(Game::Genshin);
    let e = &h.e;
    e.set_game(Some(Game::Genshin));
    h.write("Amber/DISABLED_Mine/a.ini", "[KeyA]\nkey = a\n");
    h.write("Amber/DISABLED_Mine/preview.png", "");
    std::fs::write(h.mods().join("Amber/DISABLED_Mine/preview.png"), server::png(900, 700)).unwrap();
    e.reload();
    let mine = h.get("Mine").path;
    let zip = h.dir.path().join("Local.zip");
    archive::create_zip(&zip, &[("a.ini".into(), mine.join("a.ini"))]).unwrap();
    // Everything waits behind this one.
    let hold = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let wait_for = hold.clone();
    e.queue().push("hold", "hold", move |_| {
        while wait_for.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(())
    });
    e.install(Request { previews: vec![], ..request(Game::Genshin, 1, "Amber") });
    e.install_local(&zip, "Amber");
    e.create_character_categories();
    e.install_starter_pack();
    e.optimize_one(&mine, false);
    e.backup_create();
    e.optimize_all();
    e.set_game(Some(Game::Zzz));
    hold.store(false, std::sync::atomic::Ordering::Relaxed);
    h.done();
    assert!(e.library().mods.is_empty(), "{:?}", e.library().mods);
    let zzz = h.dir.path().join("XXMI/ZZMI");
    assert!(!zzz.exists(), "something went to the other game");
    assert!(e.offers_starter_pack(), "the pack of the other game was dismissed");
    e.set_game(Some(Game::Genshin));
    assert!(e.backup_info()[0].count > 0);
    assert_eq!(e.library().categories.len(), CHARACTERS.len());
    for name in ["Coat 1", "Local", "Mine", "Starter"] {
        assert!(!h.get(name).active, "{name}");
    }
    assert!(h.get("Mine").tile.is_some());
}

/// While the library of another game is read, the old one is not taken for
/// it, and no starter pack is offered to someone who has mods.
#[test]
fn nothing_is_offered_before_the_library_is_read() {
    let h = Home::new(Game::Genshin);
    for i in 0..300 {
        h.write(&format!("Amber/DISABLED_M{i}/a.ini"), "[KeyA]\nkey = a\n");
    }
    let e = h.e.clone();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let end = stop.clone();
    let look = std::thread::spawn(move || {
        let mut wrong = 0;
        while !end.load(std::sync::atomic::Ordering::Relaxed) {
            wrong += usize::from(e.game() == Some(Game::Genshin) && e.offers_starter_pack());
        }
        wrong
    });
    for _ in 0..20 {
        h.e.set_game(Some(Game::Genshin));
        h.e.set_game(Some(Game::Endfield));
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    assert_eq!(look.join().unwrap(), 0);
}
