//! Uses the program as a person would: clicks what has a name on the screen,
//! types and presses keys, and looks at what became of the files. No window
//! and no graphics card is needed. The network is the server of the tests of
//! the engine.

use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use flairx_core::library::{self, View};
use flairx_core::modjson::{self, ModJson};
use flairx_core::settings::{CategoryList, Paths};
use flairx_core::{Engine, Game, fsx, hotkeys};
use rust_glass::accessibility::{Node, Role};
use rust_glass::headless::Blind;
use rust_glass::icon::Icon;
use rust_glass::input::{Event, Key, Modifiers};
use rust_glass::{App, Vec2, vec2};

use crate::overlay::Overlay;
use crate::settings_page::Tab;
use crate::shell::{Page, Shell};
use crate::system::System;

#[path = "../../core/tests/games/server.rs"]
#[allow(dead_code)]
mod server;

static SERVER: LazyLock<String> = LazyLock::new(server::start);

struct Robot {
    host: Blind,
    s: Shell,
    home: tempfile::TempDir,
    game: Game,
}

impl Robot {
    fn new(game: Game) -> Self {
        LazyLock::force(&SERVER);
        let home = tempfile::tempdir().unwrap();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for d in ["Language", "Assets"] {
            fsx::copy_tree(&root.join(d), &home.path().join(d)).unwrap();
        }
        let settings = r#"{"LanguageFile":"en.json","AutoCreateModThumbnails":true,"HideNSFWMods":false}"#;
        fsx::write_atomic(&home.path().join("Settings/Settings.json"), settings).unwrap();
        let e = Engine::start(Paths { base: home.path().into() });
        let system = System::new(&e);
        let mut r = Self { host: Blind::new(vec2(1440.0, 860.0)), s: Shell::new(e, system), home, game };
        r.s.setup(&mut r.host.ctx);
        r.run(20);
        r
    }

    fn mods(&self) -> PathBuf {
        self.home.path().join("XXMI").join(self.game.tag()).join("Mods")
    }

    fn step(&mut self, events: &[Event]) {
        self.host.step(&mut self.s, events);
        // `group.name`, as the keys of texts are and no file.
        const FILES: [&str; 8] = ["json", "ini", "zip", "7z", "rar", "png", "jpg", "log"];
        let is_key = |l: &str| {
            let word = |w: &str| !w.is_empty() && w.chars().all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_'));
            l.split_once('.').is_some_and(|(group, name)| word(group) && word(name) && !FILES.contains(&name))
        };
        if let Some(n) = self.host.ctx.access_nodes().iter().find(|n| is_key(&n.label)) {
            self.fail(&format!("no text for {}", n.label));
        }
    }

    fn run(&mut self, frames: usize) {
        for _ in 0..frames {
            self.step(&[]);
        }
    }

    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let start = Instant::now();
        while !done(self) {
            if start.elapsed() > Duration::from_secs(40) {
                self.fail(&format!("waited too long for {what}"));
            }
            std::thread::sleep(Duration::from_millis(2));
            self.step(&[]);
        }
        // What moves comes to rest.
        self.run(50);
    }

    fn fail(&self, why: &str) -> ! {
        let on_screen: Vec<_> = self.host.ctx.access_nodes().iter().map(|n| format!("{:?} {:?}", n.role, n.label)).collect();
        panic!("{:?}: {why}. On the screen: {}\nlog: {:#?}", self.game, on_screen.join(", "), self.s.engine.log_entries().iter().rev().take(8).collect::<Vec<_>>());
    }

    /// The topmost element of that name that does something. More may stand
    /// behind the name, such as a size.
    fn find(&self, label: &str) -> Option<&Node> {
        let passive = |r: Role| matches!(r, Role::Label | Role::Heading);
        let named = |n: &Node| n.label == label || n.label.strip_prefix(label).is_some_and(|rest| rest.starts_with("  ·"));
        self.host.ctx.access_nodes().iter().rev().find(|n| named(n) && !passive(n.role))
    }

    fn sees(&self, label: &str) -> bool {
        self.host.ctx.access_nodes().iter().any(|n| n.label.contains(label))
    }

    fn press(&mut self, at: Vec2, down: Event) {
        self.step(&[Event::PointerMoved(at)]);
        self.run(3);
        self.step(&[down]);
        self.run(1);
        self.step(&[Event::PointerUp]);
        self.run(50);
    }

    fn place(&mut self, label: &str) -> Vec2 {
        self.until(label, |r| r.find(label).is_some());
        self.find(label).unwrap().rect.center()
    }

    fn click(&mut self, label: &str) {
        let at = self.place(label);
        self.press(at, Event::PointerDown);
    }

    /// A click with Ctrl held.
    fn ctrl_click(&mut self, label: &str) {
        let ctrl = Modifiers { ctrl: true, command: true, ..Default::default() };
        self.step(&[Event::Modifiers(ctrl)]);
        self.click(label);
        self.step(&[Event::Modifiers(Modifiers::default())]);
    }

    /// Chooses something in the menu of the bar.
    fn option(&mut self, label: &str) {
        self.click("Options");
        self.click(label);
    }

    fn menu(&mut self, label: &str, entry: &str) {
        let at = self.place(label);
        self.press(at, Event::SecondaryDown);
        self.click(entry);
    }

    fn key(&mut self, k: Key) {
        self.step(&[Event::Key(k)]);
        self.run(50);
    }

    fn text(&mut self, text: &str) {
        self.step(&[Event::Text(text.into())]);
        self.run(5);
    }

    /// Clicks into the field that shows `value` and types something else.
    fn fill(&mut self, value: &str, text: &str) {
        let find = |n: &&Node| n.role == Role::TextInput && n.value.as_deref() == Some(value);
        let Some(at) = self.host.ctx.access_nodes().iter().rev().find(find).map(|n| n.rect.center()) else {
            self.fail(&format!("no field with {value:?}"));
        };
        self.press(at, Event::PointerDown);
        self.key(Key::End);
        for _ in value.chars() {
            self.step(&[Event::Key(Key::Backspace)]);
        }
        self.text(text);
    }

    /// Types into the search field with that hint and presses Enter.
    fn search(&mut self, hint: &str, text: &str) {
        let at = self.place(hint);
        let old = self.find(hint).unwrap().value.clone().unwrap_or_default();
        self.press(at, Event::PointerDown);
        self.key(Key::End);
        for _ in old.chars() {
            self.step(&[Event::Key(Key::Backspace)]);
        }
        self.text(text);
        self.key(Key::Enter);
    }

    fn jobs(&mut self) {
        self.run(5);
        self.until("the queue", |r| !r.s.engine.queue().jobs().iter().any(|j| r.s.engine.queue().is_open(j.id)));
        let bad: Vec<_> = self.s.engine.queue().jobs().into_iter().filter(|j| j.state != flairx_core::queue::JobState::Done).collect();
        if !bad.is_empty() {
            self.fail(&format!("{bad:?}"));
        }
        self.s.engine.queue().clear_finished();
        self.run(5);
    }

    fn has(&self, name: &str) -> Option<library::Mod> {
        self.s.engine.library().mods.iter().find(|m| m.name == name).cloned()
    }

    fn get(&self, name: &str) -> library::Mod {
        self.has(name).unwrap_or_else(|| self.fail(&format!("no mod {name}")))
    }

    fn write(&self, dir: &str) {
        let dir = self.mods().join(dir);
        fsx::write_atomic(&dir.join("a.ini"), "[KeyHat]\nkey = h\n").unwrap();
        hotkeys::detect(&dir).unwrap();
    }
}

fn first_start(r: &mut Robot) {
    // Nothing but the choice of a game and the language.
    for name in ["Library", "GameBanana", "Settings", "Plus", "XXMI"] {
        assert!(r.find(name).is_none(), "{name} without a game");
    }
    r.click(r.game.title());
    r.until("the game", |r| r.s.engine.game() == Some(r.game) && r.s.engine.has_library());
    if r.game == Game::Endfield {
        r.run(60);
        assert!(!r.sees("Starter Pack"));
        r.click("Plus");
        r.click("New category");
        r.text("Amber");
        r.key(Key::Enter);
        r.until("the category", |r| r.mods().join("Amber").is_dir());
    } else {
        r.click("Download & Install");
        r.jobs();
        assert_eq!(r.get("Starter").category, "Amber");
    }
    r.click("Plus");
    r.click("New category");
    r.text("Briar");
    r.click("OK");
    r.until("the category", |r| r.find("Briar").is_some());
}

fn gamebanana(r: &mut Robot) {
    r.click("GameBanana");
    r.until("the mods", |r| r.find("Coat 1").is_some());
    let hint = "Mods, authors, address or ID";
    r.search(hint, "coat 7");
    r.until("what was found", |r| r.find("Coat 7").is_some() && r.find("Coat 1").is_none());
    r.search(hint, "lum");
    // No mod is called so, but someone is. The mods of the author come with a click.
    r.until("the author", |r| r.find("lumen").is_some());
    assert!(r.sees("Authors") && !r.sees("lumber"));
    r.click("lumen");
    r.until("the mods of the author", |r| r.find("Coat 4").is_some() && r.find("Coat 2").is_none());
    r.click("ChevronLeft");
    r.until("the way back", |r| r.find("lumen").is_some());
    // An address opens the page of the mod.
    r.search(hint, &format!("https://gamebanana.com/mods/{}", server::mod_id(r.game, 9)));
    r.until("the page", |r| r.find("View All Author's Mods").is_some());
    r.key(Key::Escape);
    r.search(hint, "");
    r.until("all mods", |r| r.find("Coat 1").is_some());
    // From page to page, on through all of the list and round to its start.
    r.click("Coat 1");
    let open = |r: &Robot| r.s.browser.details.as_ref().map(|e| e.id);
    r.until("its page", |r| open(r).is_some());
    let first = open(r).unwrap();
    let mut seen = vec![first];
    loop {
        if seen.len() % 2 == 0 { r.key(Key::PageDown) } else { r.click("ChevronRight") }
        let last = *seen.last().unwrap();
        r.until("the next page", |r| open(r).is_some_and(|id| id != last));
        let now = open(r).unwrap();
        if now == first {
            break;
        }
        assert!(!seen.contains(&now), "{now} again after {seen:?}");
        seen.push(now);
    }
    assert!(seen.len() > 5, "{seen:?}");
    r.key(Key::PageDown);
    r.until("the second", |r| open(r) == Some(seen[1]));
    r.key(Key::PageUp);
    r.until("the first", |r| open(r) == Some(first));
    r.key(Key::Escape);
    assert!(!r.s.browser.is_open());
    r.until("the list", |r| r.find("Coat 1").is_some());
    // Those that are here can be left out, but not while one is open.
    let id = server::mod_id(r.game, 1);
    r.click("Options");
    r.click("Hide Installed");
    r.key(Key::Escape);
    assert!(r.s.engine.settings().hide_installed_mods);
    r.run(5);
    r.s.installed.insert(id);
    r.until("the rest", |r| r.find("Coat 1").is_none() && r.find("Coat 2").is_some());
    r.s.installed.clear();
    r.until("all of them", |r| r.find("Coat 1").is_some());
    r.click("Coat 1");
    r.until("its page", |r| open(r) == Some(id));
    r.s.installed.insert(id);
    r.run(5);
    assert!(r.s.beside().is_some(), "it stays while it is open");
    r.key(Key::Escape);
    r.until("the rest", |r| r.find("Coat 1").is_none());
    r.s.installed.clear();
    r.s.engine.edit(|s| s.hide_installed_mods = false);
    r.until("all of them", |r| r.find("Coat 1").is_some());
    // A character, in the order of the menu.
    r.click("Celeste");
    r.until("the character", |r| r.find("Coat 3").is_some() && r.find("Coat 1").is_none());
    r.click("All Mods");
    r.until("all mods", |r| r.find("Coat 1").is_some());

    // Installed from the menu of the tile, without the page of the mod.
    r.menu("Coat 1", "Download and Install");
    r.until("the dialog", |r| r.find("coat.zip").is_some());
    r.click("coat.zip");
    r.click("Download and Install");
    r.jobs();
    let m = r.get("Coat 1");
    assert!(!m.active && m.category == "Amber" && m.tile.is_some() && m.version == "1.0");

    // From the page of a mod.
    r.click("Coat 6");
    r.until("the page", |r| r.find("Open in Browser").is_some());
    r.click("Show Comments (10)");
    r.until("the comments", |r| r.sees("Nice"));
    assert!(!r.sees("Thanks"));
    r.click("Replies (1)");
    r.until("the replies", |r| r.sees("Thanks") && !r.sees("Replies (1)"));
    r.key(Key::Escape);
    if r.find("Open in Browser").is_some() {
        r.key(Key::Escape);
    }
}

fn updating(r: &mut Robot) {
    let m = r.get("Coat 1");
    r.s.engine.edit_mod(&m.path, |j| j.set("dateUpdated", "2020-01-01")).unwrap();
    r.click("Library");
    r.until("the mark", |r| r.find("Outdated Mods").is_some());
    r.click("Outdated Mods");
    r.menu("Coat 1", "Update");
    r.until("the dialog", |r| r.find("coat.7z").is_some());
    r.click("coat.7z");
    r.click("Clean install");
    r.click("Create backup");
    r.click("Download and Update");
    r.jobs();
    let m = r.get("Coat 1");
    assert!(!m.outdated && m.path.join("second.buf").is_file());
    assert!(!m.path.join("first.buf").exists() && m.path.join("fxmm-backup-001.zip").is_file());
}

fn the_library(r: &mut Robot) {
    for d in ["Amber/One", "Amber/DISABLED_Two", "Briar/DISABLED_Three", "Briar/DISABLED_Four"] {
        r.write(d);
    }
    r.click("Library");
    r.click("All Mods");
    r.option("Reload the manager");
    r.until("the mods", |r| r.has("Four").is_some());

    // Searching, while one types.
    r.search("Search...", "thr");
    assert!(r.find("Three").is_some() && r.find("Two").is_none());
    r.search("Search...", "");

    // The settings have a search of their own.
    r.search("Search...", "status keeper");
    assert!(r.find("Dynamic synchronization").is_none());
    r.search("Search...", "");
    r.click("Settings");
    r.search("Search the settings", "status keeper");
    r.click("Dynamic synchronization");
    assert_eq!((r.s.page, r.s.settings_page.tab), (Page::Settings, Tab::StatusKeeper));
    // Several categories at once, without opening the menu again.
    r.search("Search the settings", "conflict excluded categories");
    r.click("Conflict Excluded Categories");
    r.run(60);
    r.click("Choose");
    r.run(60);
    // The last of the four lists.
    let have = |r: &Robot| r.s.engine.settings().list(CategoryList::ConflictExcluded, r.game).to_vec();
    let mark = |r: &mut Robot, name: &str| {
        let nodes = r.host.ctx.access_nodes();
        let item = nodes.iter().rev().find(|n| n.role == Role::MenuItem && n.label == name).map(|n| n.rect.center());
        let Some(at) = item else { r.fail(&format!("no {name} to mark")) };
        r.press(at, Event::PointerDown);
    };
    mark(r, "Amber");
    mark(r, "Briar");
    r.run(20);
    assert_eq!(have(r), ["Amber", "Briar"]);
    mark(r, "Amber");
    r.until("one", |r| have(r) == ["Briar"]);
    mark(r, "Briar");
    r.until("none", |r| have(r).is_empty());
    r.key(Key::Escape);
    r.search("Search the settings", "blacklisted keyw");
    r.click("Blacklisted Keywords");
    r.run(60);
    assert!(r.place("Enter keyword to filter...").y < 860.0, "it is in sight");
    r.click("Library");

    // On and off, with the question about the other one.
    r.s.engine.edit(|s| s.auto_deactivate_conflicting_mods = false);
    r.menu("Two", "Activate");
    r.click("Cancel");
    assert!(!r.get("Two").active);
    r.menu("Two", "Activate");
    r.click("Yes, activate");
    r.until("both", |r| r.get("Two").active && r.get("One").active);
    r.menu("One", "Deactivate");
    r.until("one", |r| !r.get("One").active);
    r.s.engine.edit(|s| s.auto_deactivate_conflicting_mods = true);
    r.menu("One", "Activate");
    r.until("the other", |r| r.get("One").active && !r.get("Two").active);

    r.menu("Two", "Rename");
    r.fill("Two", "Second");
    r.key(Key::Enter);
    r.until("the name", |r| r.has("Second").is_some());
    r.menu("Second", "Move");
    r.click("Briar");
    r.until("the move", |r| r.get("Second").category == "Briar");
    r.menu("Second", "Delete");
    r.click("Cancel");
    assert!(r.has("Second").is_some());
    r.menu("Second", "Delete");
    r.click("Delete");
    r.until("the end of it", |r| r.has("Second").is_none());
    assert!(!r.mods().join("Briar/DISABLED_Second").exists());

    // The categories of the rail.
    r.click("Briar");
    assert!(r.s.view == View::Category("Briar".into()) && r.find("One").is_none());
    r.menu("Briar", "Rename");
    r.fill("Briar", "Bramble");
    r.key(Key::Enter);
    r.until("the name", |r| r.mods().join("Bramble").is_dir() && r.find("Bramble").is_some());
    r.menu("Bramble", "Pin to the top");
    r.until("the pin", |r| r.s.settings.pinned_categories.values().flatten().any(|c| c == "Bramble"));

    // The order and the layout.
    r.click("All Mods");
    let top = |r: &Robot| r.s.library.mods[r.s.shown[0]].name.clone();
    // The order is in a menu of its own, below the one that is in use.
    r.option("Sort by Name: A-Z");
    r.click("Sort by Name: Z-A");
    assert_ne!(top(r), "Coat 1");
    r.option("Sort by Name: Z-A");
    r.click("Sort by Name: A-Z");
    r.click("Options");
    for layout in ["  ", "   ", " "] {
        r.click(layout);
        assert!(r.sees("Three"), "layout {layout:?}");
    }
    r.key(Key::Escape);
    // The categories have them all, too.
    r.click("All Categories");
    r.click("Options");
    for (layout, rows) in [("  ", false), ("   ", true), (" ", false)] {
        r.click(layout);
        let list = r.host.ctx.access_nodes().iter().any(|n| n.label == "Bramble" && n.rect.width() > 500.0);
        assert_eq!(list, rows, "layout {layout:?}");
    }
    r.key(Key::Escape);
    r.click("All Mods");

    // The rail gets wider, and keeps that.
    let mut drag = |from: f32, to: f32| {
        r.step(&[Event::PointerMoved(vec2(from, 400.0))]);
        r.run(3);
        r.step(&[Event::PointerDown]);
        for i in 1..=10 {
            r.step(&[Event::PointerMoved(vec2(from + (to - from) * i as f32 / 10.0, 400.0))]);
        }
        r.step(&[Event::PointerUp]);
        r.run(50);
        r.s.engine.settings().rail_width
    };
    assert_eq!(drag(258.0, 318.0), 312);
    assert_eq!(drag(318.0, 900.0), 420);
    assert_eq!(drag(426.0, 258.0), 252);
}

fn the_page_of_a_mod(r: &mut Robot) {
    r.click("Three");
    r.until("the page", |r| r.find("H").is_some());
    r.click("Activate");
    r.until("the switch", |r| r.get("Three").active);
    r.fill("", "someone");
    r.key(Key::Enter);
    r.until("what was typed", |r| {
        let j = ModJson::load(&r.get("Three").path).unwrap();
        ["author", "url", "version"].iter().any(|k| j.text(k) == "someone")
    });
    r.click("NSFW Content");
    r.click("Mod Broken");
    r.until("the marks", |r| r.get("Three").nsfw && r.get("Three").broken);
    r.click("NSFW Content");
    r.click("Mod Broken");
    r.until("the marks", |r| !r.get("Three").nsfw && !r.get("Three").broken);
    r.key(Key::Escape);
    r.until("the way back", |r| r.find("H").is_none());

    r.click("Coat 1");
    r.run(60);
    // The wheel over a picture enlarges it, and a sign says how far.
    assert!(r.find("100%").is_none());
    r.step(&[Event::PointerMoved(vec2(600.0, 400.0))]);
    r.run(3);
    // The picture comes from a thread.
    for _ in 0..200 {
        if r.find("100%").is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
        r.step(&[Event::Scroll(vec2(0.0, 200.0))]);
        r.run(5);
    }
    r.click("100%");
    assert!(r.find("100%").is_none(), "all of it again");
    r.key(Key::Escape);
    r.run(40);
}

fn presets(r: &mut Robot) {
    let on = |r: &Robot| {
        let mut l: Vec<_> = r.s.engine.library().mods.iter().filter(|m| m.active).map(|m| m.name.clone()).collect();
        l.sort();
        l
    };
    assert_eq!(on(r), ["One", "Three"]);
    r.click("Presets");
    r.click("New preset name");
    r.text("Evening");
    r.key(Key::Enter);
    r.until("the preset", |r| r.s.engine.presets() == ["Evening"]);
    r.click("Library");
    r.option("Deactivate all mods");
    r.click("Continue");
    r.until("all off", |r| on(r).is_empty());
    r.option("Shuffle active mods");
    r.click("Continue");
    r.until("one of each", |r| on(r).len() == 2);
    r.click("Presets");
    r.click("Evening");
    // Shuffled, it may be in effect by chance; then there is nothing to load.
    if on(r) != ["One", "Three"] {
        r.click("Load");
    }
    r.until("the preset", |r| on(r) == ["One", "Three"]);
}

fn walk(dir: &Path, name: &str) -> bool {
    std::fs::read_dir(dir).unwrap().flatten().any(|f| f.file_name() == name || f.path().is_dir() && walk(&f.path(), name))
}

fn several_at_once(r: &mut Robot) {
    r.click("Library");
    r.click("All Mods");
    r.ctrl_click("One");
    r.ctrl_click("Four");
    assert!(r.sees("Selected") && r.s.selection.len() == 2);
    r.click("Deactivate");
    r.until("both off", |r| !r.get("One").active && r.get("Three").active);
    r.click("Activate");
    r.until("both on", |r| r.get("One").active && r.get("Four").active && !r.get("Three").active);
    // The menu of one is that of all, and one more click takes it out again.
    r.menu("Four", "Move");
    r.click("Amber");
    r.until("the move", |r| r.get("Four").category == "Amber");
    r.ctrl_click("Four");
    r.menu("Four", "Move");
    r.click("Bramble");
    r.until("the way back", |r| r.get("Four").category == "Bramble");
    r.key(Key::Escape);
    assert!(r.s.selection.is_empty() && r.find("Options").is_some());
    // A click beside the tiles does that as well, but not if it closes a menu.
    r.ctrl_click("One");
    r.ctrl_click("Four");
    let empty = vec2(1390.0, 700.0);
    let at = r.place("Four");
    r.press(at, Event::SecondaryDown);
    r.press(empty, Event::PointerDown);
    assert!(r.s.selection.len() == 2);
    r.press(empty, Event::PointerDown);
    assert!(r.s.selection.is_empty());

    // Of two mods one is from GameBanana and old. It has several files.
    let m = r.get("Coat 1");
    r.s.engine.edit_mod(&m.path, |j| j.set("dateUpdated", "2020-01-01")).unwrap();
    r.run(5);
    r.ctrl_click("Coat 1");
    r.ctrl_click("One");
    std::fs::write(r.get("Coat 1").path.join("left.over"), "x").unwrap();
    let pictures = library::previews(&r.get("Coat 1").path).len();
    r.click("Update mods");
    r.until("the question", |r| r.sees("Choose the files"));
    // Nothing is chosen, and it can be left.
    r.click("Cancel");
    r.until("the way out", |r| r.s.dialog.is_none());
    r.click("Update mods");
    r.until("the question", |r| r.sees("Choose the files"));
    // The mod and a second file with it.
    r.click("coat.zip");
    r.click("coat.7z");
    r.click("Download (1)");
    r.jobs();
    let m = r.get("Coat 1");
    assert!(!m.outdated && r.s.selection.is_empty());
    let has = |name: &str| walk(&m.path, name);
    assert!(has("first.buf") && has("second.buf") && !has("left.over"), "clean, with both files");
    assert!(pictures > 0 && library::previews(&m.path).len() == pictures);
    r.ctrl_click("Coat 1");
    r.click("Update mods");
    r.until("that it is new", |r| r.sees("Up to date"));
    // The dialog, the queue and the selection, one after the other.
    r.key(Key::Escape);
    r.key(Key::Escape);
    assert!(r.s.dialog.is_none() && !r.s.queue_open && r.s.selection.len() == 1);
    r.key(Key::Escape);

    r.write("Amber/DISABLED_Gone A");
    r.write("Amber/DISABLED_Gone B");
    r.option("Reload the manager");
    r.until("the mods", |r| r.has("Gone B").is_some());
    r.ctrl_click("Gone A");
    r.ctrl_click("Gone B");
    r.click("Delete");
    r.click("Delete");
    r.until("the end of them", |r| r.has("Gone A").is_none() && r.has("Gone B").is_none());
    assert!(r.has("One").is_some() && r.s.selection.is_empty());
}

fn tags_and_a_note(r: &mut Robot) {
    // The program does this in the background.
    r.s.engine.measure();
    r.until("the room on the disk", |r| r.sees("Mods: ") && r.sees(" free"));
    r.ctrl_click("One");
    r.ctrl_click("Three");
    r.menu("One", "Tags");
    r.text("winter");
    r.key(Key::Enter);
    r.until("the tag", |r| r.get("One").tags == ["winter"] && r.get("Three").tags == ["winter"]);
    r.click("Close");
    r.key(Key::Escape);
    r.click("winter");
    assert!(r.s.view == View::Tag("winter".into()) && r.find("One").is_some() && r.find("Coat 1").is_none());
    // On the page of the mod a click on the tag takes it off.
    r.click("Three");
    r.until("the page", |r| r.find("Add a tag").is_some());
    // The last calendar is that of the update.
    let updated = |r: &Robot| ModJson::load(&r.get("Three").path).unwrap().text("dateUpdated").to_owned();
    r.click("Calendar");
    r.click("Set to today");
    r.until("today", |r| updated(r).starts_with(&modjson::today()));
    r.click("Calendar");
    r.click("Previous month");
    let month = r.s.dates.months;
    let day = r.host.ctx.access_nodes().iter().find(|n| n.label.starts_with("15 ") && month.iter().any(|m| n.label.contains(m)));
    let at = day.map(|n| n.rect.center());
    let Some(at) = at else { r.fail("no 15th") };
    r.press(at, Event::PointerDown);
    r.until("the 15th", |r| updated(r).contains("-15") && r.find("Set to today").is_none());
    let at = r.place("Note");
    r.press(at, Event::PointerDown);
    r.text("needs the hat");
    r.key(Key::Escape);
    r.until("the note", |r| r.get("Three").note == "needs the hat");
    r.s.close_detail();
    // The menu of a mod has the tags as well, and stays open for more.
    r.click("All Mods");
    r.menu("One", "Tags");
    assert!(r.sees("New tag"));
    let at = r.find("winter").unwrap().rect.center();
    r.press(at, Event::PointerDown);
    r.until("no tag on it", |r| r.get("One").tags.is_empty());
    r.press(at, Event::PointerDown);
    r.until("the tag again", |r| r.get("One").tags == ["winter"]);
    r.key(Key::Escape);
    r.key(Key::Escape);
    r.click("winter");
    r.menu("winter", "Delete the tag");
    r.click("Delete");
    r.until("no tag", |r| r.get("One").tags.is_empty() && r.get("Three").tags.is_empty());
    assert!(r.s.view == View::All, "the view of a tag that is gone");
}

fn a_preset_of_somebody_else(r: &mut Robot) {
    let e = r.s.engine.clone();
    if !r.get("Coat 1").active {
        e.switch_mods(&[r.get("Coat 1").path], true, true).unwrap();
    }
    e.save_preset("Shared").unwrap();
    let file = r.home.path().join("Shared.flairx");
    e.export_preset("Shared", &file).unwrap();
    e.delete_mods(&[r.get("Coat 1").path]).unwrap();
    // As when it is dropped on the window.
    r.s.take_files(vec![file], None);
    r.until("the question", |r| r.sees("Preset: Shared") && r.find("coat.7z").is_some());
    r.click("coat.7z");
    r.click("Download (1)");
    r.jobs();
    r.until("the preset", |r| r.s.engine.presets().iter().any(|p| p == "Shared (2)"));
    assert!(r.s.engine.preset("Shared (2)").0.contains(&r.get("Coat 1").key()));
    if r.find("Operation queue").is_some() {
        r.key(Key::Escape);
    }
    r.click("Presets");
    assert!(r.find("Import a preset").is_some());
    r.click("Shared (2)");
    r.click("Load");
    r.until("the mod", |r| r.get("Coat 1").active);
}

fn followed_authors(r: &mut Robot) {
    r.click("GameBanana");
    r.click("Followed authors");
    r.until("the hint", |r| r.sees("New mods of authors you follow"));
    r.click("All Mods");
    r.until("all mods", |r| r.find("Coat 1").is_some());
    r.menu("Coat 1", "Follow the author");
    r.click("Followed authors");
    r.until("his mods", |r| r.find("Coat 4").is_some() && r.find("Coat 2").is_none());
    assert_eq!(r.s.engine.settings().followed_authors[0].name, "lumen");
    // However many authors there are, the last mod can be reached.
    let real = r.s.engine.settings().followed_authors.clone();
    r.s.engine.edit(|s| {
        for id in 1..60 {
            let name = format!("Someone {id}");
            s.followed_authors.push(flairx_core::gamebanana::Author { id: 990_000 + id, name, ..real[0].clone() });
        }
    });
    r.run(5);
    r.press(vec2(700.0, 400.0), Event::PointerMoved(vec2(700.0, 400.0)));
    let down = |r: &mut Robot| {
        for _ in 0..30 {
            r.step(&[Event::Scroll(vec2(0.0, -400.0))]);
            r.run(5);
        }
        r.run(60);
    };
    // Coming near the end loads more.
    while !r.s.browser.has_all() {
        down(r);
        std::thread::sleep(Duration::from_millis(5));
    }
    down(r);
    let coats = r.host.ctx.access_nodes().iter().filter(|n| n.label.starts_with("Coat"));
    let end = coats.map(|n| n.rect.max.y).fold(0.0, f32::max);
    let under = r.host.ctx.screen.max.y - crate::design::UNDER;
    assert!(end > 100.0 && end <= under + 1.0, "the last mod ends at {end}, the bar begins at {under}");
    r.s.engine.edit(|s| s.followed_authors = real);
    r.run(60);
    // The next time new ones are counted.
    r.s.engine.edit(|s| s.followed_seen.values_mut().for_each(|t| *t = 0));
    r.s.browser = crate::browse::Browser::default();
    let tag = r.game.tag();
    r.until("the news", |r| r.s.browser.news() > 0);
    r.click("Followed authors");
    r.until("his mods", |r| r.find("Coat 4").is_some());
    assert!(r.s.engine.settings().followed_seen[tag] > 0 && r.s.browser.news() == 0);
    r.menu("lumen", "Stop following");
    r.until("nobody", |r| r.s.engine.settings().followed_authors.is_empty());
}

fn many_from_gamebanana(r: &mut Robot) {
    r.click("GameBanana");
    r.click("All Mods");
    r.until("all mods", |r| r.find("Coat 4").is_some() && r.find("Coat 1").is_some());
    let m = r.get("Coat 1");
    r.s.engine.edit_mod(&m.path, |j| j.set("dateUpdated", "2020-01-01")).unwrap();
    r.run(5);
    let before = r.s.engine.library().mods.len();
    // One that is here, two that are new.
    r.ctrl_click("Coat 1");
    r.ctrl_click("Coat 4");
    r.ctrl_click("Coat 5");
    assert!(r.s.browser.selection.len() == 3 && !r.s.browser.is_open() && r.sees("Selected"));
    r.key(Key::Escape);
    assert!(r.s.browser.selection.is_empty());
    r.ctrl_click("Coat 1");
    r.ctrl_click("Coat 4");
    r.ctrl_click("Coat 5");
    r.menu("Coat 5", "Download and Install");
    r.until("the files", |r| r.sees("Choose the files"));
    // Each has the same files, so they are taken from the top down.
    for n in 0..3 {
        let nodes = r.host.ctx.access_nodes();
        let mut rows: Vec<_> = nodes.iter().filter(|n| n.label == "coat.zip").map(|n| n.rect).collect();
        rows.sort_by(|a, b| a.min.y.total_cmp(&b.min.y));
        let Some(at) = rows.get(n) else { r.fail(&format!("{} files", rows.len())) };
        r.press(at.center(), Event::PointerDown);
    }
    // Then the tiles of the two that are new, and only after that the rest.
    r.s.engine.edit(|s| (s.auto_create_mod_thumbnails, s.preview_before_crop) = (false, true));
    r.click("Download (3)");
    let (mut asked, mut kept) = (Vec::new(), 0);
    for n in 1..=2 {
        r.until("the tiles", |r| r.s.engine.crop_request().is_some_and(|q| !asked.contains(&q.name)) && r.find("Done").is_some());
        let q = r.s.engine.crop_request().unwrap();
        assert!(q.nth == (n, 2) && !r.sees("Do the rest without asking"));
        assert_eq!(r.s.engine.library().mods.len(), before);
        assert!(r.get("Coat 1").outdated, "nothing is installed yet");
        assert!(q.previews && q.sources.len() > 1, "the pictures are there to be cut, too");
        asked.push(q.name.clone());
        kept = q.sources.len() - 1;
        r.click(&fsx::name_of(&q.sources[kept]));
        r.click("Leave this picture out");
        r.click("Done");
    }
    assert_eq!(asked, ["Coat 4", "Coat 5"]);
    r.jobs();
    r.s.engine.edit(|s| (s.auto_create_mod_thumbnails, s.preview_before_crop) = (true, false));
    assert!(!r.get("Coat 1").outdated && r.s.browser.selection.is_empty());
    assert_eq!(r.s.engine.library().mods.len(), before + 2, "the one that was here is updated");
    for name in ["Coat 4", "Coat 5"] {
        let m = r.get(name);
        assert!(!m.active && !m.category.is_empty() && m.tile.is_some() && walk(&m.path, "first.buf"), "{name}");
        assert_eq!(library::previews(&m.path).len(), kept, "{name}");
    }
    // The queue came up with them, and would lie over what is next.
    assert!(r.s.queue_open);
    r.key(Key::Escape);
    assert!(!r.s.queue_open);
}

fn settings(r: &mut Robot) {
    r.click("Settings");
    // The search there knows only settings, and gives way to what is chosen.
    r.search("Search the settings", "sync");
    assert!(r.find("Three").is_none() && r.find("Reduce motion").is_none());
    r.click("Dynamic synchronization");
    r.run(60);
    assert_eq!(r.s.settings_page.tab, Tab::StatusKeeper);
    assert!(r.s.settings_page.search.is_empty() && r.find("Dynamic synchronization").is_some());
    let tabs = [
        "General", "Library", "GameBanana", "Pictures", "Hotkeys", "Overlay", "Panel in the browser", "StatusKeeper", "Backups",
        "Logs", "Advanced",
    ];
    for tab in tabs {
        // Pages of mods have settings, too.
        crate::places::SEEN.with(|s| s.borrow_mut().clear());
        // The pages of the program have the same names, further down.
        let nodes = r.host.ctx.access_nodes();
        let at = nodes.iter().find(|n| n.role == Role::Tab && n.label == tab && n.rect.min.x < 260.0);
        let Some(at) = at.map(|n| n.rect.center()) else { r.fail(&format!("no tab {tab}")) };
        r.press(at, Event::PointerDown);
        // The search knows every setting. Some are about what is there now.
        let lang = r.s.engine.lang();
        let now = ["backups.no_backups", "keys.controller_connected", "keys.controller_not_connected"];
        let mut titles = crate::places::SEEN.with(|s| s.borrow_mut().split_off(0));
        titles.retain(|t| !t.is_empty() && !t.starts_with("FlairX ") && !now.iter().any(|k| lang.get(k) == t));
        titles.retain(|t| !crate::places::knows(&lang, t));
        titles.dedup();
        assert!(titles.is_empty(), "{tab}: the search does not know {titles:?}");
        // Every switch goes over and back, and what it says is stored.
        let switches: Vec<_> = r.host.ctx.access_nodes().iter().filter(|n| n.role == Role::Switch && !n.disabled).cloned().collect();
        for s in switches.iter().filter(|s| s.rect.max.y < 780.0) {
            // Some have the same name, one for the library and one for the overlay.
            let state = |r: &Robot| {
                let mut same = r.host.ctx.access_nodes().iter().filter(|n| n.role == Role::Switch);
                same.find(|n| n.label == s.label && n.rect.contains(s.rect.center())).and_then(|n| n.toggled)
            };
            let before = r.s.engine.settings();
            r.press(s.rect.center(), Event::PointerDown);
            assert_eq!(state(r), s.toggled.map(|t| !t), "{tab}: {}", s.label);
            assert_ne!(r.s.engine.settings(), before, "{tab}: {} is not stored", s.label);
            r.press(s.rect.center(), Event::PointerDown);
            assert_eq!(state(r), s.toggled, "{tab}: {} back", s.label);
        }
    }
    let nodes = r.host.ctx.access_nodes();
    let at = nodes.iter().find(|n| n.label == "Backups" && n.role == Role::Tab).unwrap().rect.center();
    r.press(at, Event::PointerDown);
    r.click("Create");
    r.jobs();
    assert!(r.s.engine.backup_info()[0].count > 0);
}

/// The way from the button to XXMI, with all it needs on Linux.
#[cfg(not(windows))]
fn starting_xxmi(r: &mut Robot) {
    r.click("XXMI");
    r.click("Download XXMI");
    r.until("XXMI", |r| r.home.path().join("XXMI/Resources/Bin/XXMI Launcher.exe").is_file());
    r.jobs();
    if r.find("Operation queue").is_some() {
        r.key(Key::Escape);
    }
    let (tag, prefix) = (r.game.tag(), r.home.path().join("prefix"));
    r.s.engine.edit(|s| drop(s.linux_prefixes.insert(tag.into(), prefix.to_string_lossy().into_owned())));
    r.click("XXMI");
    r.until("the question", |r| r.sees("umu-launcher is needed"));
    r.click("Download and Install");
    let ran = r.home.path().join("Settings/umu/ran.txt");
    r.until("XXMI", |_| std::fs::read_to_string(&ran).is_ok_and(|t| t.contains("XXMI Launcher.exe")));
    r.jobs();
    r.key(Key::Escape);
    if r.game == Game::Zzz {
        let steam = r.home.path().join("steamapps/compatdata/4162040");
        r.s.engine.edit(|s| drop(s.linux_prefixes.insert(tag.into(), steam.to_string_lossy().into_owned())));
        r.click("XXMI");
        r.until("the way through Steam", |r| r.find("Done, start").is_some());
        r.click("Cancel");
        assert!(r.s.engine.settings().linux_steam_ready.is_empty());
    }
    r.click("Settings");
    let nodes = r.host.ctx.access_nodes();
    let at = nodes.iter().find(|n| n.role == Role::Tab && n.label == "Library" && n.rect.min.x < 260.0);
    let at = at.unwrap().rect.center();
    r.press(at, Event::PointerDown);
    r.click("Automatic");
    r.click("Wine");
    r.until("the choice", |r| r.s.engine.settings().linux_protons.get(tag).is_some_and(|p| p == "wine"));
}

#[cfg(windows)]
fn starting_xxmi(_: &mut Robot) {}

fn another_game_and_language(r: &mut Robot) {
    let count = r.s.engine.library().mods.len();
    r.click("Library");
    let mine = r.game;
    for other in Game::ALL.into_iter().filter(|g| *g != mine) {
        let now = r.s.engine.game().unwrap().title();
        r.click(now);
        r.click(other.title());
        r.until("the other game", |r| r.s.engine.game() == Some(other) && r.s.engine.has_library());
        if other != Game::Endfield {
            r.click("No, thanks");
        }
        assert!(r.find("One").is_none() && r.s.library.mods.is_empty());
    }
    let now = r.s.engine.game().unwrap().title();
    r.click(now);
    r.click(r.game.title());
    r.until("the library", |r| r.s.engine.library().mods.len() == count);
    assert!(!r.sees("Starter Pack"), "offered to someone who has mods");

    r.click("Settings");
    r.click("General");
    r.click("English");
    r.click("Polski");
    r.until("Polish", |r| r.find("Biblioteka").is_some());
    assert_eq!(r.s.engine.settings().language_file.as_deref(), Some("pl.json"));
    // The language of the system, whichever that is, is the first choice.
    let code = r.s.system_language.clone();
    let name = r.s.languages.iter().find(|(c, _)| *c == code).unwrap().1.clone();
    r.click("Polski");
    r.click(&format!("Automatycznie: {name}"));
    r.until("the language of the system", |r| r.s.engine.settings().language_of_system && r.s.lang.code == code);
    let auto = r.s.lang.format("common.automatic", &[&name]);
    r.click(&auto);
    r.click("Polski");
    r.until("Polish", |r| r.find("Biblioteka").is_some());
    assert!(!r.s.engine.settings().language_of_system);
}

fn everything(game: Game) {
    let mut r = Robot::new(game);
    type Step = (&'static str, fn(&mut Robot));
    let steps: [Step; 14] = [
        ("first start", first_start),
        ("GameBanana", gamebanana),
        ("updating", updating),
        ("the library", the_library),
        ("the page of a mod", the_page_of_a_mod),
        ("presets", presets),
        ("several at once", several_at_once),
        ("tags and a note", tags_and_a_note),
        ("a preset of somebody else", a_preset_of_somebody_else),
        ("followed authors", followed_authors),
        ("many from GameBanana", many_from_gamebanana),
        ("settings", settings),
        ("starting XXMI", starting_xxmi),
        ("another game and language", another_game_and_language),
    ];
    for (name, step) in steps {
        let start = Instant::now();
        println!("{game:?}: {name}");
        step(&mut r);
        println!("{game:?}: {name} ok, {} ms", start.elapsed().as_millis());
    }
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

/// The key of the queue can be clicked all over while something runs.
#[test]
fn the_queue_opens_while_it_works() {
    let mut r = Robot::new(Game::Genshin);
    // Nothing asks, or the question would lie above.
    r.s.engine.dismiss_starter_pack(Game::Genshin);
    r.s.engine.set_game(Some(Game::Genshin));
    r.run(20);
    for known in [None, Some(0.4)] {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let s = stop.clone();
        r.s.engine.queue().push("Long", "long", move |ctx| {
            ctx.report("works", known);
            while !s.load(std::sync::atomic::Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(2));
            }
            Ok(())
        });
        r.until("the job", |r| r.s.engine.queue().jobs().iter().any(|j| j.progress == known && j.detail == "works"));
        let key = r.find("Operation queue").unwrap().rect;
        for x in [-16.0, 0.0, 16.0] {
            for y in [-20.0, 0.0, 20.0] {
                let before = r.s.queue_open;
                r.press(key.center() + vec2(x, y), Event::PointerDown);
                assert_ne!(r.s.queue_open, before, "{known:?} at {x}, {y}");
            }
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        r.jobs();
    }
}

/// The dots of a waiting job, which can be dragged as well.
#[test]
fn a_waiting_job_can_be_moved_started_and_cancelled() {
    use flairx_core::queue::JobState;
    let mut r = Robot::new(Game::Genshin);
    r.s.engine.dismiss_starter_pack(Game::Genshin);
    r.s.engine.set_game(Some(Game::Genshin));
    r.s.engine.edit(|s| s.max_download_jobs = 1);
    r.run(20);
    let ids = [1, 2, 3, 4].map(|n| {
        r.s.engine.queue().push_alone_on(format!("Job {n}"), format!("job {n}"), Some(n), |ctx| {
            while !ctx.cancelled() {
                std::thread::sleep(Duration::from_millis(2));
            }
            ctx.check()
        })
    });
    let state = |r: &Robot, i: usize| r.s.engine.queue().jobs().into_iter().find(|j| j.id == ids[i]).unwrap().state;
    r.until("the first job", |r| state(r, 0) == JobState::Running);
    r.s.queue_open = true;
    r.run(30);
    // The dots are those of the last job on the page.
    let mut pick = |label: &str| {
        r.click(Icon::Ellipsis.name());
        r.click(label);
    };
    pick("To the top");
    pick("Start now");
    pick("Stop");
    // The fourth is before the others now, so it was the third that started,
    // and the second that was cancelled.
    let order: Vec<u64> = r.s.engine.queue().jobs().iter().map(|j| j.id).collect();
    assert_eq!(order, [0, 3, 1, 2].map(|i| ids[i]));
    let states = [1, 2, 3].map(|i| state(&r, i));
    assert_eq!(states, [JobState::Cancelled, JobState::Running, JobState::Queued]);
    // The one that was cancelled is the last on the page now.
    let mut pick = |label: &str| {
        r.click(Icon::Ellipsis.name());
        r.click(label);
    };
    pick("Retry");
    pick("Stop");
    pick("Remove from the list");
    assert!(!r.s.engine.queue().jobs().iter().any(|j| j.id == ids[1]));
    ids.iter().for_each(|id| r.s.engine.queue().cancel(*id));
    r.until("the end", |r| !ids.iter().any(|id| r.s.engine.queue().is_open(*id)));
}

/// The pane with the hotkeys parts from the mods of the overlay when the
/// selected one has some, holds all of them, and goes back when it has none.
#[test]
fn many_hotkeys_in_the_overlay() {
    let mut r = Robot::new(Game::Genshin);
    r.write("Briar/Two");
    let dir = r.mods().join("Amber/One");
    let keys: String = ('a'..='z').map(|k| format!("[KeyNumber{k}]\nkey = ctrl {k}\n")).collect();
    fsx::write_atomic(&dir.join("a.ini"), keys).unwrap();
    hotkeys::detect(&dir).unwrap();
    r.click(Game::Genshin.title());
    r.until("the library", |r| r.has("One").is_some());
    let mut o = Overlay::new(Engine::start(Paths { base: r.home.path().into() }));
    let mut h = Blind::new(vec2(900.0, 700.0));
    o.setup(&mut h.ctx);
    let mut run = |o: &mut Overlay, button: &str, times: usize| {
        for _ in 0..times {
            o.press(&mut h.ctx, &[button]);
            h.step(o, &[]);
        }
        (0..200).for_each(|_| h.step(o, &[]));
        let nodes = h.ctx.access_nodes();
        let seen = |r: &rust_glass::geometry::Rect| r.min.y > 0.0 && r.max.y < 700.0;
        nodes.iter().filter(|n| n.label.starts_with("CTRL+") && seen(&n.rect)).map(|n| n.label.clone()).collect::<Vec<_>>()
    };
    let first = run(&mut o, "", 0);
    assert!(first[0].starts_with("CTRL+A") && !first.iter().any(|k| k.starts_with("CTRL+Z")), "{first:?}");
    let last = run(&mut o, "XB R↓", 30);
    assert!(last.last().is_some_and(|k| k.starts_with("CTRL+Z")), "{last:?}");
    // The next mod has none.
    let none = run(&mut o, "XB L→", 1);
    assert!(none.is_empty(), "{none:?}");
    assert_eq!(run(&mut o, "XB L←", 1), first);
}

/// With the right stick only the hotkeys are left, at the edge that was
/// chosen. The controller goes through those that can be pressed, and a press
/// that does nothing says why.
#[test]
fn hotkeys_are_pressed_from_the_overlay() {
    let mut r = Robot::new(Game::Genshin);
    let dir = r.mods().join("Amber/One");
    fsx::write_atomic(&dir.join("a.ini"), "[KeyA]\nkey = ctrl a\n[KeyB]\nkey = b\n[KeyC]\nkey = c\n").unwrap();
    hotkeys::detect(&dir).unwrap();
    r.write("Briar/Two");
    r.click(Game::Genshin.title());
    r.until("the library", |r| r.has("One").is_some());
    let e = Engine::start(Paths { base: r.home.path().into() });
    let mut o = Overlay::new(e.clone());
    let mut h = Blind::new(vec2(1000.0, 700.0));
    o.setup(&mut h.ctx);
    let run = |o: &mut Overlay, h: &mut Blind, button: &str| {
        if !button.is_empty() {
            o.press(&mut h.ctx, &[button]);
        }
        for _ in 0..120 {
            std::thread::sleep(Duration::from_millis(1));
            h.step(o, &[]);
            o.woken(&mut h.ctx);
        }
        h.ctx.access_nodes().to_vec()
    };
    let key = |nodes: &[Node]| nodes.iter().find(|n| n.label.starts_with("CTRL+A")).map(|n| n.rect);
    let sees = |nodes: &[Node], label: &str| nodes.iter().any(|n| n.label == label);
    let nodes = run(&mut o, &mut h, "");
    assert!(key(&nodes).is_some() && sees(&nodes, "Two"));

    let nodes = run(&mut o, &mut h, "XB RS");
    assert!(!sees(&nodes, "Two") && !sees(&nodes, "All Mods"), "the rest is gone");
    assert!(key(&nodes).unwrap().max.x > 960.0, "at the right: {:?}", key(&nodes));
    assert_eq!(o.hotkey(), (0, String::new()));
    for (button, at) in [("XB ↓", 1), ("XB L↓", 2), ("XB R↓", 0), ("XB ↑", 2)] {
        run(&mut o, &mut h, button);
        assert_eq!(o.hotkey().0, at, "{button}");
    }
    run(&mut o, &mut h, "XB A");
    assert_eq!(o.hotkey(), (2, "The game is not running.".into()));
    e.edit(|s| s.overlay_hotkeys_side = "Left".into());
    let nodes = run(&mut o, &mut h, "");
    assert!(key(&nodes).unwrap().min.x < 60.0, "at the left: {:?}", key(&nodes));

    // Back with the same button.
    let nodes = run(&mut o, &mut h, "XB RS");
    assert!(sees(&nodes, "Two") && key(&nodes).is_some());
    // A click presses one without that.
    let at = nodes.iter().find(|n| n.label.starts_with("CTRL+A")).unwrap().rect.center();
    for e in [Event::PointerMoved(at), Event::PointerDown, Event::PointerUp] {
        h.step(&mut o, &[e]);
    }
    assert!(sees(&run(&mut o, &mut h, ""), "Two"));
    assert_eq!(o.hotkey().0, 0);

    // Closed from there, by key or button, it does not come back on the way.
    for by_key in [true, false] {
        *o.opened() = true;
        run(&mut o, &mut h, "XB RS");
        if by_key {
            h.step(&mut o, &[Event::Key(Key::Escape)]);
        } else {
            o.press(&mut h.ctx, &["XB B"]);
            h.step(&mut o, &[]);
        }
        assert!(!*o.opened() && !sees(h.ctx.access_nodes(), "Two"), "{by_key}");
        run(&mut o, &mut h, "XB RS");
    }
}

/// The logo leads to the first page, and the way back is a game or Escape.
#[test]
fn the_logo_leads_home() {
    let mut r = Robot::new(Game::Genshin);
    r.write("Amber/One");
    r.click(Game::Genshin.title());
    r.until("the library", |r| r.has("One").is_some());
    for by_key in [true, false] {
        r.press(vec2(60.0, 40.0), Event::PointerDown);
        r.run(20);
        assert!(r.find("One").is_none() && r.find(Game::Zzz.title()).is_some(), "the first page");
        assert_eq!(r.s.engine.game(), Some(Game::Genshin), "the game stays");
        if by_key {
            r.key(Key::Escape);
        } else {
            r.click(Game::Genshin.title());
        }
        r.run(20);
        assert!(r.find("One").is_some() && r.find(Game::Zzz.title()).is_none(), "{by_key}");
    }
}

/// The list of categories goes along with the controller, both ways round.
#[test]
fn the_list_of_the_overlay_follows() {
    let mut r = Robot::new(Game::Genshin);
    for n in 10..60 {
        r.write(&format!("Hero {n}/Mod {n}"));
    }
    r.click(Game::Genshin.title());
    r.until("the library", |r| r.has("Mod 59").is_some());
    let mut o = Overlay::new(Engine::start(Paths { base: r.home.path().into() }));
    let mut h = Blind::new(vec2(900.0, 700.0));
    o.setup(&mut h.ctx);
    let mut at = |button: &str, times: usize, name: &str| {
        for _ in 0..times {
            o.press(&mut h.ctx, &[button]);
            h.step(&mut o, &[]);
        }
        (0..200).for_each(|_| h.step(&mut o, &[]));
        let n = h.ctx.access_nodes().iter().find(|n| n.label == name && n.rect.max.x < 240.0);
        let r = n.unwrap_or_else(|| panic!("no {name}")).rect;
        assert!(r.min.y > 40.0 && r.max.y < 690.0, "{name}: {r:?}");
    };
    at("XB RB", 30, "Hero 39");
    at("XB RB", 20, "Hero 59");
    at("XB LB", 45, "Hero 14");
    // From all of them to the last.
    at("XB LB", 6, "Hero 59");
}

/// The overlay is a program of its own beside the window: what is done in
/// one shows in the other, for every game.
#[test]
fn the_overlay() {
    for game in Game::ALL {
        let mut r = Robot::new(game);
        for d in ["Amber/One", "Amber/DISABLED_Two", "Briar/DISABLED_Three"] {
            r.write(d);
        }
        r.click(game.title());
        r.until("the library", |r| r.has("Two").is_some());
        let e = Engine::start(Paths { base: r.home.path().into() });
        let mut o = Overlay::new(e.clone());
        let mut h = Blind::new(vec2(900.0, 700.0));
        o.setup(&mut h.ctx);
        let mut act = |events: &[&[Event]]| {
            for one in events {
                h.step(&mut o, one);
                h.step(&mut o, &[]);
            }
            for _ in 0..60 {
                std::thread::sleep(Duration::from_millis(1));
                h.step(&mut o, &[]);
            }
            h.ctx.access_nodes().to_vec()
        };
        let at = |nodes: &[Node], label: &str| {
            let n = nodes.iter().find(|n| n.label == label && n.role != Role::Label);
            n.unwrap_or_else(|| panic!("{game:?}: no {label}")).rect.center()
        };
        let sees = |nodes: &[Node], label: &str| nodes.iter().any(|n| n.label == label && n.role == Role::Button);
        let on = |name: &str| e.library().mods.iter().any(|m| m.name == name && m.active);
        let nodes = act(&[]);
        let click = |p: Vec2| [vec![Event::PointerMoved(p)], vec![Event::PointerDown], vec![Event::PointerUp]];
        // By mouse, by category, and with the keys.
        let c = click(at(&nodes, "Two"));
        act(&[&c[0], &c[1], &c[2]]);
        assert!(on("Two") && !on("One"), "{game:?}: one of a category");
        let c = click(at(&nodes, "Briar"));
        let nodes = act(&[&c[0], &c[1], &c[2]]);
        assert!(sees(&nodes, "Three") && !sees(&nodes, "Two"));
        act(&[&[Event::Key(Key::Enter)]]);
        assert!(on("Three"), "{game:?}: Enter switches");
        let c = click(at(&nodes, "All Mods"));
        let nodes = act(&[&c[0], &c[1], &c[2]]);
        let c = click(at(&nodes, "Active"));
        let nodes = act(&[&c[0], &c[1], &c[2]]);
        assert!(sees(&nodes, "Three") && sees(&nodes, "Two") && !sees(&nodes, "One"));

        // The controller goes through the tabs, with the buttons of the settings.
        let mut press = |held: &[&'static str]| {
            o.press(&mut h.ctx, held);
            o.shown().len()
        };
        assert_eq!(press(&["XB RT"]), 0, "favorites");
        assert_eq!(press(&["XB RT"]), 0, "presets");
        assert_eq!(press(&["XB RT"]), 3, "all");
        assert_eq!((press(&["XB LT"]), press(&["XB LT"])), (0, 0));
        assert_eq!(press(&["XB LT"]), 2, "active");
        assert_eq!((press(&["XB LT"]), press(&["XB Back"])), (3, 3));
        e.edit(|s| (s.gamepad_next_view_button, s.gamepad_prev_view_button) = ("XB RS".into(), String::new()));
        assert_eq!((press(&["XB RT"]), press(&["XB RS"])), (3, 2), "changed by the user");
        assert_eq!(press(&["XB RS"]), 0);

        // A preset, with the controller. Favorites are shown, then presets.
        e.save_preset("Two of them").unwrap();
        o.press(&mut h.ctx, &["XB RS"]);
        assert_eq!(o.presets(), [("Two of them", true)]);
        e.deactivate_all().unwrap();
        (0..5).for_each(|_| h.step(&mut o, &[]));
        assert_eq!(o.presets(), [("Two of them", false)], "{game:?}: follows");
        o.press(&mut h.ctx, &["XB A"]);
        (0..5).for_each(|_| h.step(&mut o, &[]));
        assert_eq!(o.presets(), [("Two of them", true)], "{game:?}: loaded");

        r.s.engine.overlay_changed(true);
        r.run(5);
        assert!(r.get("Two").active && r.get("Three").active && !r.get("One").active);
    }
}

/// Without motion all is in its place at once, whatever is opened.
#[test]
fn less_motion_is_none() {
    let mut r = Robot::new(Game::Genshin);
    for i in 0..12 {
        r.write(&format!("Amber/DISABLED_Mod {i}"));
    }
    r.write("Briar/Two");
    r.click(Game::Genshin.title());
    r.until("the library", |r| r.has("Two").is_some());
    let frames = |r: &mut Robot, label: &str| {
        let nodes = r.host.ctx.access_nodes();
        let at = nodes.iter().find(|n| n.label == label && n.role == Role::Tab).map(|n| n.rect.center());
        let at = at.unwrap_or_else(|| r.fail(&format!("no {label}")));
        r.step(&[Event::PointerMoved(at)]);
        r.step(&[Event::PointerDown]);
        r.step(&[Event::PointerUp]);
        (1..200).find(|_| {
            r.step(&[]);
            !r.host.ctx.wants_repaint()
        })
    };
    // One after the other: parts of the program, places in the rail, a menu.
    let ways = ["Settings", "Presets", "Library", "Briar", "All Mods", "Settings", "Overlay", "Library"];
    let lively: Vec<_> = ways.iter().map(|w| frames(&mut r, w)).collect();
    assert!(lively.iter().all(|n| n.is_none_or(|n| n > 12)), "{lively:?}");
    r.s.engine.edit(|s| s.reduce_motion = true);
    r.run(30);
    let calm: Vec<_> = ways.iter().map(|w| frames(&mut r, w)).collect();
    assert!(calm.iter().all(|n| n.is_some_and(|n| n <= 4)), "{calm:?}");
    // The wheel moves the page in one step, too.
    r.step(&[Event::Scroll(vec2(0.0, -200.0))]);
    r.run(3);
    assert!(!r.host.ctx.wants_repaint());
}

/// A tile leans under the pointer, and its star with it. A click anywhere on
/// the star, and beside it in the corner, stars the mod and does not open it.
#[test]
fn the_star_is_clicked_where_it_is_seen() {
    let mut r = Robot::new(Game::Genshin);
    for i in 0..12 {
        r.write(&format!("Amber/DISABLED_Mod {i}"));
    }
    r.click(Game::Genshin.title());
    r.until("the library", |r| r.has("Mod 7").is_some());
    for size in [120, 186, 320] {
        r.s.engine.edit(|s| s.tile_size = size);
        r.run(60);
        for (x, y) in [(0.5, 0.5), (0.1, 0.1), (0.9, 0.1), (0.1, 0.9), (0.9, 0.9), (1.2, -0.2), (-0.15, 0.5)] {
            let was = r.get("Mod 1").favorite;
            let tile = r.find("Mod 1").unwrap().rect;
            // Follows it until it rests, as the eye does.
            let mut at = vec2(tile.max.x - 20.0, tile.min.y + 20.0);
            for _ in 0..80 {
                r.step(&[Event::PointerMoved(at)]);
                let label = if was { "Remove from favorites" } else { "Add to favorites" };
                let star = r.find(label).unwrap_or_else(|| r.fail("no star")).rect;
                at = star.min + vec2(star.width() * x, star.height() * y);
            }
            r.press(at, Event::PointerDown);
            assert!(r.s.detail.is_none(), "{size} {x} {y}: opened the mod");
            r.until("the star", |r| r.get("Mod 1").favorite != was);
            r.step(&[Event::PointerMoved(vec2(5.0, 5.0))]);
            r.run(60);
        }
    }
}

/// The tab bar goes down with the page and comes back to the pointer.
#[test]
fn the_tab_bar_makes_room() {
    let mut r = Robot::new(Game::Genshin);
    for i in 0..60 {
        r.write(&format!("Amber/DISABLED_Mod {i}"));
    }
    r.click(Game::Genshin.title());
    r.until("the library", |r| r.has("Mod 59").is_some());
    let bar = |r: &Robot| {
        let n = r.host.ctx.access_nodes().iter().find(|n| n.label == "Presets" && n.role == Role::Tab);
        n.unwrap_or_else(|| r.fail("no tab bar")).rect.max.y
    };
    let wheel = |r: &mut Robot, by: f32| {
        r.step(&[Event::PointerMoved(vec2(800.0, 300.0))]);
        r.step(&[Event::Scroll(vec2(0.0, by))]);
        r.run(80);
    };
    let there = bar(&r);
    assert!(there < 860.0);
    wheel(&mut r, -300.0);
    assert!(bar(&r) > there + 40.0, "out of the way: {} {there}", bar(&r));
    // Near it, but not on it.
    r.step(&[Event::PointerMoved(vec2(850.0, 770.0))]);
    r.run(80);
    assert!((bar(&r) - there).abs() < 1.0, "comes to the pointer");
    r.click("Presets");
    assert_eq!(r.s.page, Page::Presets);
    r.click("Library");
    wheel(&mut r, -300.0);
    assert!(bar(&r) > there + 40.0);
    wheel(&mut r, 100.0);
    assert!((bar(&r) - there).abs() < 1.0, "comes back when it goes up");
}

/// A tile grows to where there is room, and never over a bar.
#[test]
fn a_large_tile_covers_no_bar() {
    let mut r = Robot::new(Game::Genshin);
    for i in 0..60 {
        r.write(&format!("Amber/DISABLED_Mod {i}"));
    }
    r.click(Game::Genshin.title());
    r.until("the library", |r| r.has("Mod 59").is_some());
    let tiles = |r: &Robot| -> Vec<(String, rust_glass::geometry::Rect)> {
        let nodes = r.host.ctx.access_nodes().iter().filter(|n| n.label.starts_with("Mod "));
        nodes.map(|n| (n.label.clone(), n.rect)).collect()
    };
    r.step(&[Event::PointerMoved(vec2(5.0, 5.0))]);
    r.run(80);
    let all: Vec<_> = tiles(&r).into_iter().filter(|t| t.1.max.y < 780.0).collect();
    let left = all.iter().map(|t| t.1.min.x).fold(f32::MAX, f32::min);
    let right = all.iter().map(|t| t.1.max.x).fold(0.0, f32::max);
    let mut free = 0;
    for (name, small) in &all {
        r.step(&[Event::PointerMoved(small.center())]);
        let now = |r: &Robot| tiles(r).into_iter().find(|t| t.0 == *name).unwrap().1;
        for _ in 0..60 {
            r.run(1);
            let n = now(&r);
            assert!(n.min.x > left - 0.5 && n.max.x < right + 0.5 && n.min.y > 62.0, "{name}: {small:?} {n:?}");
        }
        let n = now(&r);
        assert!(n.width() > small.width() * 1.1, "it grows: {small:?} {n:?}");
        free += i32::from((n.center() - small.center()).length() < 1.0);
    }
    assert!(free > 0, "with room all around they stay where they are");

    // One that is partly under the bar comes out below it.
    r.step(&[Event::PointerMoved(vec2(5.0, 5.0))]);
    r.run(80);
    let place = all[0].1;
    r.step(&[Event::PointerMoved(vec2(place.center().x, 400.0))]);
    r.step(&[Event::Scroll(vec2(0.0, -90.0))]);
    r.run(100);
    r.step(&[Event::PointerMoved(vec2(5.0, 5.0))]);
    r.run(80);
    let under: Vec<_> = tiles(&r).into_iter().filter(|t| t.1.min.y < 60.0 && t.1.max.y > 90.0).collect();
    let (name, small) = under.first().expect("a tile under the bar").clone();
    r.step(&[Event::PointerMoved(vec2(small.center().x, small.max.y - 12.0))]);
    r.run(100);
    let now = tiles(&r).into_iter().find(|t| t.0 == name).unwrap().1;
    assert!(now.min.y > 62.0 && now.width() > small.width() * 1.1, "{name}: {small:?} {now:?}");
}

/// Tiles look out above the page of a mod, and rest there.
#[test]
fn tiles_rest_under_an_open_page() {
    let mut r = Robot::new(Game::Genshin);
    for i in 0..60 {
        r.write(&format!("Amber/DISABLED_Mod {i}"));
    }
    r.click(Game::Genshin.title());
    r.until("the library", |r| r.has("Mod 59").is_some());
    r.step(&[Event::PointerMoved(vec2(400.0, 300.0))]);
    r.step(&[Event::Scroll(vec2(0.0, -300.0))]);
    r.run(80);
    let hot = |r: &mut Robot, y: f32| {
        r.step(&[Event::PointerMoved(vec2(400.0, y))]);
        r.run(5);
        let hot: crate::components::Hot = r.host.ctx.get(rust_glass::Id::new("hot tile"));
        hot.0
    };
    let gaps = [4.0, 67.0];
    assert!(gaps.iter().any(|y| hot(&mut r, *y).is_some()), "a tile is there");
    let first = r.s.library.mods[0].path.clone();
    r.s.open_mod(&first, rust_glass::Rect::NOTHING);
    r.run(60);
    for y in gaps {
        assert_eq!(hot(&mut r, y), None, "at {y}");
    }
    r.key(Key::Escape);
    r.run(60);
    assert!(hot(&mut r, 300.0).is_some(), "and are back after it");
}

/// The importer is behind the plus and takes a folder with mods.
#[test]
fn mods_from_a_folder() {
    let mut r = Robot::new(Game::Genshin);
    r.write("Amber/One");
    r.click(Game::Genshin.title());
    r.until("the library", |r| r.has("One").is_some());
    let from = tempfile::tempdir().unwrap();
    for d in ["Amber/Red", "Amber/Blue"] {
        fsx::write_atomic(&from.path().join(d).join("mod.ini"), "").unwrap();
    }
    r.click("Plus");
    r.click("Mod Importer");
    r.until("the dialog", |r| r.find("Mods are in category subfolders").is_some());
    r.click("Mods are in category subfolders");
    r.until("the switch", |r| r.s.engine.settings().import_nested);
    r.s.engine.import_scan(from.path(), true).unwrap();
    r.click("Resolve & Import");
    r.jobs();
    r.until("the mods", |r| r.has("Red").is_some() && r.has("Blue").is_some());
    assert!(from.path().join("Amber/Red/mod.ini").is_file(), "the source stays");
}

/// Exports two mods, and imports them while another game is chosen.
#[test]
fn a_pack_for_another_game() {
    let mut r = Robot::new(Game::Wuthering);
    let e = r.s.engine.clone();
    for g in [Game::Wuthering, Game::Zzz] {
        e.dismiss_starter_pack(g);
    }
    for d in ["Camellya/One", "Camellya/DISABLED_Two", "Jinhsi/DISABLED_Three"] {
        fsx::write_atomic(&r.mods().join(d).join("mod.json"), "{}").unwrap();
    }
    e.set_game(Some(Game::Wuthering));
    r.until("the library", |r| r.s.library.mods.len() == 3);
    let file = r.home.path().join("pack.7z");
    let mods = vec![r.get("One").path, r.get("Three").path];
    e.export_pack(mods.clone(), &file);
    r.jobs();
    e.delete_mods(&mods).unwrap();
    e.set_game(Some(Game::Zzz));
    r.run(50);
    // As when it is chosen in the dialog or dropped on the window.
    r.s.take_files(vec![file.clone()], None);
    r.until("the question", |r| r.sees("This pack is for Wuthering Waves, but Zenless Zone Zero is selected."));
    r.click("Import");
    r.jobs();
    assert_eq!((e.game(), r.s.library.mods.len()), (Some(Game::Zzz), 0), "that one stays as it is");
    e.set_game(Some(Game::Wuthering));
    r.until("the mods", |r| r.s.library.mods.len() == 3);
    assert!(!r.get("One").active && r.get("Three").category == "Jinhsi");
    // Again: they are here, so which ones are to stay is a question.
    let before = e.queue().last();
    r.s.take_files(vec![file], None);
    r.until("the question", |r| r.sees("You already have these mods: One, Three"));
    r.click("Skip");
    r.until("the job", |r| r.s.engine.queue().last() != before);
    r.jobs();
    assert_eq!(e.library().mods.len(), 3);
}
