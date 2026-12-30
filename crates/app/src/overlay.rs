//! The switcher over the game: a process of its own, so it can sit on top
//! without the main window, which tells it what to do (see [`overlay_host`]).
//!
//! [`overlay_host`]: crate::overlay_host

use std::collections::HashSet;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(windows)]
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use flairx_core::chord::Pressed;
use flairx_core::engine::Library;
use flairx_core::library::{self, Category, Mod, Query, View};
use flairx_core::platform::pad::{self, Pad, PadEvent, Rumble};
use flairx_core::settings::{CategoryList, Paths, Settings};
use flairx_core::{Engine, Error, NoticeKind, fsx, hotkeys, settings};
use rust_glass::Graphics;
use rust_glass::context::HostCommand;
use rust_glass::input::Key;
use rust_glass::prelude::*;
use rust_glass::widgets::scroll::{scroll_by, scroll_offset, set_scroll_offset};
use rust_glass::winit::window::{Window, WindowLevel};
use serde::{Deserialize, Serialize};

use crate::components::{self as c, Lead, Row, TileView};
use crate::arrive;
use crate::bar::BELOW;
use crate::design::{self, BAR, Behind, CORNER, GAP, PAD};
use crate::library_page::Grid;
use crate::overlay_host::{Order as Told, Report};
use crate::prompts;
use crate::pictures::Pictures;
use crate::side::{self, Ask, Hot, Pane, Shown};
use crate::system::load_preset;
#[cfg(windows)]
use crate::side::{Link, SideWindow};
use crate::window::{Backdrop, Handle, Material, compositor_blurs, place};

/// The overlay hides and waits for the next time, so it opens at once. On
/// Wayland a window cannot be hidden, so on Linux it ends.
pub const STAYS: bool = cfg!(windows);
/// Where the overlay was left. Its own file: the main window writes the
/// settings at the same time.
pub const PLACE: &str = "Overlay.json";

enum Message {
    Told(Told),
    /// The main window is gone.
    Alone,
    Pad(PadEvent),
    /// How it went with a hotkey of the selected mod.
    Hotkey(usize, Result<Pressed, Error>),
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Place {
    category: Option<String>,
    show: Show,
    selected: Option<String>,
    at: Option<(i32, i32)>,
    size: Option<(u32, u32)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
enum Show {
    #[default]
    All,
    /// The active mods of all categories.
    Active,
    Favorites,
    /// Whole sets of mods.
    Presets,
}

const SHOWS: [(Show, Icon, &str); 4] = [
    (Show::All, Icon::Grid, "overlay.show_all"),
    (Show::Active, Icon::Power, "overlay.show_active"),
    (Show::Favorites, Icon::Star, "overlay.show_favorites"),
    (Show::Presets, Icon::Layers, "common.presets"),
];

/// A saved preset, as its tile shows it.
struct Preset {
    name: String,
    /// The picture of its first mod that has one.
    picture: Option<PathBuf>,
    count: usize,
    in_effect: bool,
}

/// How far the right stick moves the hotkeys at once.
const HOTKEY_STEP: f32 = 60.0;

pub struct Overlay {
    engine: Engine,
    /// The revision of the engine that is shown.
    revision: u64,
    library: Arc<Library>,
    pics: Pictures,
    place: Place,
    categories: Vec<Category>,
    /// Indices into the library of the mods in the grid.
    shown: Vec<usize>,
    /// What is in the grid instead with [`Show::Presets`].
    presets: Vec<Preset>,
    /// Index into `shown`, or into the presets.
    selected: usize,
    columns: usize,
    /// Those of the mod that was selected last, read once.
    hotkeys: Option<Arc<Shown>>,
    /// The pane with them, where the overlay draws it itself.
    pane: Pane,
    /// Pressing them, with the overlay out of the way or not.
    hot: Hot,
    #[cfg(windows)]
    cloaked: bool,
    /// When it was opened.
    #[cfg(windows)]
    since: f64,
    #[cfg(windows)]
    link: Arc<Mutex<Link>>,
    /// What was in the grid in the last frame: a new one flies in.
    was: Option<(Option<String>, Show)>,
    /// A mod to switch on although its category has an active one.
    question: Option<PathBuf>,
    rx: Receiver<Message>,
    tx: Sender<Message>,
    pad: Option<Pad>,
    reveal: bool,
    /// The same for the category in the list on the left.
    reveal_category: bool,
    open: bool,
    /// Until when to ask for the keyboard, and since when it is ours.
    grab: Option<(f64, Option<f64>)>,
    /// The window that had the keyboard before, which is the game.
    before: Option<Handle>,
    backdrop: Backdrop,
    /// Pictures of pages have no window; they say what would be behind it.
    pub pretend: Option<Behind>,
}

/// Runs the overlay until the main window ends it.
pub fn run(paths: Paths) -> Result<(), String> {
    let mut options = Options {
        title: "FlairX Overlay".into(),
        min_size: Some((720.0 + reserve(), 440.0)),
        visible: false,
        decorations: false,
        // The system would not tell of a change of its theme any more.
        title_bar_follows_theme: false,
        see_through: true,
        ..Default::default()
    };
    let graphics = Graphics::prepare(&options, Some(paths.settings(crate::SHADERS)));
    let engine = Engine::start(paths);
    let s = engine.settings();
    options.size = (s.overlay_width as f32 + reserve(), s.overlay_height as f32);
    let overlay = Overlay::new(engine);
    #[cfg(windows)]
    {
        let side = SideWindow::new(overlay.engine.clone(), overlay.link.clone());
        rust_glass::run_beside(graphics, (options, overlay), (side::options(), side))
    }
    #[cfg(not(windows))]
    rust_glass::run_with(graphics, options, overlay)
}

/// The clear part of the window at its right, where the pane with the hotkeys
/// comes out. Not where the system would blur it, and Windows has another
/// window for the pane.
fn reserve() -> f32 {
    if cfg!(windows) || compositor_blurs() { 0.0 } else { side::WIDTH + side::APART }
}

/// The mod that is reached from `at` in a grid of `n`. Past the end of a line
/// it goes on in the next one, past the last line at the top; a short last
/// line gives its last mod.
fn step(at: usize, n: usize, columns: usize, (dx, dy): (i32, i32)) -> usize {
    let (n, columns, at) = (n as i32, columns.max(1) as i32, at as i32);
    if n == 0 {
        return 0;
    }
    if dx != 0 {
        return (at + dx).rem_euclid(n) as usize;
    }
    let lines = (n + columns - 1) / columns;
    let line = (at / columns + dy).rem_euclid(lines);
    (line * columns + at % columns).min(n - 1) as usize
}

impl Overlay {
    pub fn new(engine: Engine) -> Self {
        let (tx, rx) = channel();
        let mut o = Self {
            revision: engine.revision(),
            library: engine.library(),
            pics: Pictures::new(),
            place: settings::load(&engine.paths().settings(PLACE)),
            engine,
            categories: Vec::new(),
            shown: Vec::new(),
            presets: Vec::new(),
            selected: 0,
            columns: 4,
            hotkeys: None,
            pane: Pane::default(),
            hot: Hot::default(),
            #[cfg(windows)]
            cloaked: false,
            #[cfg(windows)]
            since: 0.0,
            #[cfg(windows)]
            link: Arc::default(),
            was: None,
            question: None,
            rx,
            tx,
            pad: None,
            reveal: true,
            reveal_category: true,
            open: false,
            grab: None,
            before: None,
            backdrop: Backdrop::default(),
            pretend: None,
        };
        o.find(o.place.selected.clone());
        o
    }

    /// For a picture of the presets.
    pub fn pretend_presets(&mut self) {
        for name in ["Evening", "Tournament"] {
            self.engine.report(self.engine.save_preset(name));
        }
        self.show(None, Show::Presets);
    }

    /// For a picture of the question.
    pub fn pretend_to_ask(&mut self) {
        self.question = self.selected_mod().map(|m| m.path);
    }

    /// Looks again for what there is to show and selects this mod.
    fn find(&mut self, select: Option<String>) {
        let s = self.engine.settings();
        self.library = self.engine.library();
        let lib = &self.library;
        self.categories = categories(lib.counted_categories(&s), &s);
        if let Some(name) = &self.place.category
            && !self.categories.iter().any(|c| c.name == *name)
        {
            self.place.category = None;
        }
        self.presets.clear();
        if self.place.show == Show::Presets {
            self.presets = presets(&self.engine, &self.library, s.hide_nsfw_mods);
            self.shown.clear();
            self.selected = self.selected.min(self.presets.len().saturating_sub(1));
            return;
        }
        let q = Query {
            view: self.category().map_or(View::All, |c| View::Category(c.to_owned())),
            hide_broken: s.hide_broken_mods,
            hide_nsfw: s.hide_nsfw_mods,
            // Tiles stay where they are while one is switched.
            active_to_top: false,
            ..Default::default()
        };
        self.shown = library::query(&lib.mods, &q);
        match self.place.show {
            Show::All | Show::Presets => {}
            Show::Active => self.shown.retain(|&i| lib.mods[i].active),
            Show::Favorites => self.shown.retain(|&i| lib.mods[i].favorite),
        }
        let at = select.and_then(|key| self.shown.iter().position(|&i| lib.mods[i].key() == key));
        self.selected = at.unwrap_or(self.selected).min(self.shown.len().saturating_sub(1));
    }

    /// Takes over what changed, here or in the main window.
    fn refresh(&mut self) {
        let revision = self.engine.revision();
        if self.revision != revision {
            self.revision = revision;
            self.pics.revalidate();
            self.find(self.selected_mod().map(|m| m.key()));
        }
    }

    /// The category in the grid; `None` for all.
    fn category(&self) -> Option<&str> {
        self.place.category.as_deref().filter(|_| !self.shows_all())
    }

    /// What is shown is of all categories, whichever was chosen.
    fn shows_all(&self) -> bool {
        matches!(self.place.show, Show::Active | Show::Presets)
    }

    /// How many tiles there are.
    fn len(&self) -> usize {
        self.shown.len() + self.presets.len()
    }

    fn selected_mod(&self) -> Option<Mod> {
        self.shown.get(self.selected).map(|&i| self.library.mods[i].clone())
    }

    /// Shows something else in the grid, from its start.
    fn show(&mut self, category: Option<String>, show: Show) {
        (self.place.category, self.place.show) = (category, show);
        self.question = None;
        self.selected = 0;
        self.reveal = true;
        self.find(None);
        // Presets begin at the one that is on.
        self.selected = self.presets.iter().position(|p| p.in_effect).unwrap_or(self.selected);
    }

    /// Goes to a category, which active mods and presets are not about.
    fn show_category(&mut self, category: Option<String>) {
        let show = if self.shows_all() { Show::All } else { self.place.show };
        self.show(category, show);
    }

    fn switch(&mut self, path: &Path, force: bool) {
        self.question = None;
        match self.engine.toggle(path, force) {
            Ok(_) => {
                Report::Switched.send();
                self.shake(Rumble(30_000, 30_000, 300));
            }
            Err(Error::Conflict { .. }) => self.question = Some(path.to_owned()),
            Err(e) => self.engine.notify(NoticeKind::Error, e.to_string()),
        }
    }

    fn load_preset(&mut self, name: &str) {
        if load_preset(&self.engine, name) {
            Report::Switched.send();
            self.shake(Rumble(30_000, 30_000, 300));
        }
    }

    /// Switches the selected mod or to the preset, or says yes to the question.
    fn select(&mut self) {
        if let Some(path) = self.question.take() {
            self.switch(&path, true);
        } else if let Some(name) = self.presets.get(self.selected).map(|p| p.name.clone()) {
            self.load_preset(&name);
        } else if let Some(m) = self.selected_mod() {
            self.switch(&m.path, false);
        }
    }

    /// Says no to the question, or closes.
    fn back(&mut self, ctx: &mut Context) {
        if self.question.take().is_some() {
            return;
        }
        self.hide(ctx);
    }

    fn star(&mut self, m: &Mod) {
        self.engine.toggle_favorite_mod(m);
        Report::Changed.send();
        self.shake(Rumble(if m.favorite { 20_000 } else { 40_000 }, 0, 200));
    }

    fn star_category(&mut self, name: &str) {
        let was = self.categories.iter().any(|c| c.name == name && c.favorite);
        self.engine.toggle_favorite_category(name);
        Report::Changed.send();
        self.shake(Rumble(if was { 20_000 } else { 40_000 }, 0, 200));
    }

    fn mark_broken(&mut self, m: &Mod) {
        if self.engine.report(self.engine.edit_mod(&m.path, |j| j.set("modBroken", !m.broken))).is_some() {
            Report::Changed.send();
        }
    }

    fn shake(&self, r: Rumble) {
        if let Some(p) = &self.pad {
            p.rumble(r);
        }
    }

    fn shake_on_the_way(&self, r: Rumble) {
        if self.engine.settings().gamepad_vibrate_on_navigation {
            self.shake(r);
        }
    }

    fn step_category(&mut self, forward: bool) {
        let names: Vec<Option<String>> =
            std::iter::once(None).chain(self.categories.iter().map(|c| Some(c.name.clone()))).collect();
        let at = names.iter().position(|n| n.as_deref() == self.category()).unwrap_or(0);
        let next = if forward { at + 1 } else { at + names.len() - 1 } % names.len();
        self.show_category(names[next].clone());
        self.reveal_category = true;
        self.shake_on_the_way(Rumble(0, 15_000, 50));
    }

    /// To the next of the tabs above the mods, and round again.
    fn step_view(&mut self, forward: bool) {
        let at = SHOWS.iter().position(|(s, ..)| *s == self.place.show).unwrap_or(0);
        let next = (at + if forward { 1 } else { SHOWS.len() - 1 }) % SHOWS.len();
        self.show(self.place.category.clone(), SHOWS[next].0);
        self.shake_on_the_way(Rumble(0, 15_000, 50));
    }

    fn go(&mut self, by: (i32, i32)) {
        self.question = None;
        self.selected = step(self.selected, self.len(), self.columns, by);
        self.reveal = true;
        self.shake_on_the_way(Rumble(0, 15_000, 50));
    }

    // ---- Controller ----

    #[cfg(test)]
    pub fn press(&mut self, ctx: &mut Context, held: &[&str]) {
        self.pressed(ctx, held[held.len() - 1], held);
    }

    #[cfg(test)]
    pub fn opened(&mut self) -> &mut bool {
        &mut self.open
    }

    /// The hotkey that is chosen, and what went wrong with the last one.
    #[cfg(test)]
    pub fn hotkey(&self) -> (usize, String) {
        (self.hot.at, self.hot.note.clone())
    }

    #[cfg(test)]
    pub fn shown(&self) -> &[usize] {
        &self.shown
    }

    #[cfg(test)]
    pub fn presets(&self) -> Vec<(&str, bool)> {
        self.presets.iter().map(|p| (&*p.name, p.in_effect)).collect()
    }

    fn pressed(&mut self, ctx: &mut Context, name: &str, held: &[&str]) {
        prompts::flash(ctx, name);
        let s = self.engine.settings();
        let is = |buttons: &str| pad::matches(buttons, held);
        if self.hot.on {
            if is(&s.gamepad_toggle_overlay_combo) {
                // The main window closes the overlay.
            } else if is(&s.gamepad_hotkeys_button) {
                self.come_back(ctx);
            } else if is(&s.gamepad_back_button) {
                // All of it closes, without the overlay on the way.
                self.hide(ctx);
            } else if is(&s.gamepad_select_button) {
                let at = self.hot.at;
                self.press_hotkey(ctx, at);
            } else {
                self.moves(name, held);
            }
        } else if is(&s.gamepad_toggle_overlay_combo) {
            // The main window closes the overlay.
        } else if is(&s.gamepad_select_button) {
            self.select();
        } else if is(&s.gamepad_back_button) {
            self.back(ctx);
        } else if is(&s.gamepad_next_view_button) {
            self.step_view(true);
        } else if is(&s.gamepad_prev_view_button) {
            self.step_view(false);
        } else if is(&s.gamepad_mod_favorite_button) {
            if let Some(m) = self.selected_mod() {
                self.star(&m);
            }
        } else if is(&s.gamepad_category_favorite_button) {
            if let Some(c) = self.category().map(str::to_owned) {
                self.star_category(&c);
            }
        } else if is(&s.gamepad_hotkeys_button) {
            self.go_away(ctx);
        } else {
            self.moves(name, held);
        }
    }

    /// What repeats while it is held.
    fn moves(&mut self, name: &str, held: &[&str]) {
        if self.hot.on {
            match name {
                "XB ↑" | "XB L↑" | "XB R↑" => self.step_hotkey(false),
                "XB ↓" | "XB L↓" | "XB R↓" => self.step_hotkey(true),
                _ => {}
            }
            return;
        }
        let s = self.engine.settings();
        if pad::matches(&s.gamepad_next_category_button, held) {
            return self.step_category(true);
        }
        if pad::matches(&s.gamepad_prev_category_button, held) {
            return self.step_category(false);
        }
        match name {
            "XB ↑" | "XB L↑" => self.go((0, -1)),
            "XB ↓" | "XB L↓" => self.go((0, 1)),
            "XB ←" | "XB L←" => self.go((-1, 0)),
            "XB →" | "XB L→" => self.go((1, 0)),
            "XB R↑" => self.scroll_hotkeys(-HOTKEY_STEP),
            "XB R↓" => self.scroll_hotkeys(HOTKEY_STEP),
            _ => {}
        }
    }

    // ---- Hotkeys ----

    /// Leaves nothing but the hotkeys of the selected mod, at the edge of the
    /// screen, to press them while the game is seen.
    fn go_away(&mut self, ctx: &mut Context) {
        let Some(m) = self.selected_mod() else { return };
        let Some(shown) = self.hotkeys.clone().filter(|h| h.path == m.path) else { return };
        let can = |i: &usize| shown.keys.get(*i).is_some_and(|h| h.can_be_pressed());
        if !can(&self.hot.at) {
            self.hot.at = (0..shown.keys.len()).find(can).unwrap_or(0);
        }
        if shown.keys.is_empty() {
            return;
        }
        self.question = None;
        self.hot.on = true;
        #[cfg(windows)]
        {
            // Without the window for the pane the overlay draws it.
            let there = self.link.lock().expect("not poisoned").side.is_some();
            if let Some(h) = self.backdrop.handle.filter(|_| there) {
                h.cloak(true);
                self.cloaked = true;
            }
        }
        self.shake(Rumble(0, 25_000, 120));
        self.tell_pane(ctx);
    }

    /// The overlay is there again, and the pane beside it.
    fn come_back(&mut self, ctx: &mut Context) {
        self.hot.on = false;
        self.reveal = true;
        #[cfg(windows)]
        self.uncloak();
        self.shake(Rumble(0, 25_000, 120));
        self.tell_pane(ctx);
    }

    #[cfg(windows)]
    fn uncloak(&mut self) {
        if std::mem::take(&mut self.cloaked)
            && let Some(h) = self.backdrop.handle
        {
            h.cloak(false);
        }
    }

    /// The overlay may get no frames while it is out of the way, so the pane
    /// is told at once.
    fn tell_pane(&self, ctx: &mut Context) {
        #[cfg(windows)]
        {
            let left = self.engine.settings().overlay_hotkeys_side == "Left";
            let mut l = self.link.lock().expect("not poisoned");
            l.hot = self.hot.clone();
            l.edge = self.hot.on.then_some(left);
        }
        ctx.waker().iter().for_each(rust_glass::Waker::wake);
        ctx.request_repaint();
    }

    /// To the next hotkey that can be pressed, and round again.
    fn step_hotkey(&mut self, forward: bool) {
        let Some(shown) = self.hotkeys.clone() else { return };
        let (at, n) = (self.hot.at, shown.keys.len());
        let next = (1..=n).map(|k| if forward { (at + k) % n } else { (at + n - k) % n });
        if let Some(i) = next.into_iter().find(|i| shown.keys[*i].can_be_pressed()) {
            self.hot.at = i;
            self.shake_on_the_way(Rumble(0, 15_000, 50));
        }
    }

    /// Presses a hotkey of the selected mod for the game, on a thread, as that
    /// takes a moment.
    fn press_hotkey(&mut self, ctx: &mut Context, at: usize) {
        let Some(shown) = self.hotkeys.clone() else { return };
        let Some(id) = hotkeys::ids(&shown.keys).into_iter().nth(at) else { return };
        self.hot.at = at;
        self.hot.pressed = (at, self.hot.pressed.1 + 1);
        self.hot.note.clear();
        let (engine, tx, waker) = (self.engine.clone(), self.tx.clone(), ctx.waker());
        std::thread::spawn(move || {
            let result = engine.press_hotkey(&shown.path, &id);
            let _ = tx.send(Message::Hotkey(at, result));
            waker.iter().for_each(rust_glass::Waker::wake);
        });
        self.tell_pane(ctx);
    }

    fn hotkey_pressed(&mut self, ctx: &mut Context, at: usize, result: Result<Pressed, Error>) {
        let lang = self.engine.lang();
        let note = match result {
            Ok(Pressed::Sent | Pressed::Busy) => String::new(),
            Ok(Pressed::NoKey) => lang.get("phone.press_gone").to_owned(),
            Ok(Pressed::ModOff) => lang.get("phone.press_off").to_owned(),
            Ok(Pressed::NoGame) => lang.get("game.f10_no_game").to_owned(),
            Ok(Pressed::NotInFront) => lang.get("phone.press_front").to_owned(),
            Ok(Pressed::Shielded) => lang.get("errors.needs_admin").to_owned(),
            Err(e) => self.engine.explain(&e),
        };
        if note.is_empty() {
            self.shake(Rumble(20_000, 20_000, 120));
            return;
        }
        self.hot.note = note;
        self.hot.pressed = (at, self.hot.pressed.1 + 1);
        self.tell_pane(ctx);
    }

    fn asked(&mut self, ctx: &mut Context, ask: Ask) {
        match ask {
            Ask::Press(at) => self.press_hotkey(ctx, at),
            Ask::Toggle if self.hot.on => self.come_back(ctx),
            Ask::Toggle => self.go_away(ctx),
        }
    }

    // ---- Window ----

    /// Opens over the game and takes the keyboard, so neither keys nor the
    /// controller reach the game.
    fn open(&mut self, ctx: &mut Context, by_pad: bool) {
        if self.open {
            return;
        }
        self.open = true;
        self.before = Handle::in_front();
        self.grab = Some((ctx.time + 3.0, None));
        self.reveal = true;
        #[cfg(windows)]
        {
            self.uncloak();
            self.since = ctx.time;
        }
        ctx.host_commands.push(HostCommand::Show);
        if self.engine.settings().gamepad_enabled {
            let (tx, waker) = (self.tx.clone(), ctx.waker());
            self.pad = Some(Pad::start(move |e| {
                let _ = tx.send(Message::Pad(e));
                waker.iter().for_each(rust_glass::Waker::wake);
            }));
            if by_pad {
                self.shake(Rumble(0, 25_000, 400));
            }
        }
    }

    fn hide(&mut self, ctx: &mut Context) {
        if !self.open {
            return;
        }
        self.open = false;
        // It stays out of sight until it opens again. Where it ends instead,
        // its last picture is not the whole overlay either.
        if STAYS {
            self.hot = Hot::default();
        }
        #[cfg(windows)]
        {
            let mut l = self.link.lock().expect("not poisoned");
            (l.room, l.shown, l.hot) = (None, None, Hot::default());
            l.asks.clear();
            l.stay();
            l.conceal();
        }
        self.pad = None;
        self.question = None;
        self.place.selected = self.selected_mod().map(|m| m.key());
        let place = ctx.window.place;
        self.place.at = place.at;
        self.place.size = Some(place.size).filter(|s| s.0 > 0);
        if let Err(e) = settings::save(&self.engine.paths().settings(PLACE), &self.place) {
            log::error!("overlay: {e}");
        }
        // First, while the choice is still ours.
        if let Some(game) = self.before.take() {
            game.focus();
        }
        ctx.host_commands.push(if STAYS { HostCommand::Hide } else { HostCommand::Close });
        Report::Hidden.send();
    }

    fn told(&mut self, ctx: &mut Context, order: Told) {
        match order {
            Told::Show | Told::ShowForPad => self.open(ctx, order == Told::ShowForPad),
            Told::Hide => self.hide(ctx),
            // A thread of its own does that.
            Told::Reload => {}
        }
    }
}

fn presets(e: &Engine, lib: &Library, hide_nsfw: bool) -> Vec<Preset> {
    let read = |name: String| {
        let (keys, in_effect) = e.preset(&name);
        let on: HashSet<&str> = keys.iter().map(String::as_str).collect();
        let mut mods = lib.mods.iter().filter(|m| on.contains(&*m.key()) && !(hide_nsfw && m.nsfw));
        Preset { picture: mods.find_map(|m| m.tile.clone()), count: keys.len(), name, in_effect }
    };
    e.presets().into_iter().map(read).collect()
}

/// Categories with mods, the favorite ones first.
fn categories(mut list: Vec<Category>, s: &Settings) -> Vec<Category> {
    let hidden = s.game().map_or(&[][..], |g| s.list(CategoryList::Hidden, g));
    list.retain(|c| c.count > 0 && !fsx::contains_ci(hidden, &c.name));
    list.sort_by_cached_key(|c| (!c.favorite, c.name.to_lowercase()));
    list
}

/// Reads what the main window asks for, until it is gone.
fn listen(engine: Engine, send: impl Fn(Message)) {
    let (tx, changes) = channel::<()>();
    std::thread::spawn(move || {
        while changes.recv().is_ok() {
            // Changes come in groups.
            std::thread::sleep(Duration::from_millis(150));
            while changes.try_recv().is_ok() {}
            engine.catch_up();
        }
    });
    for order in std::io::stdin().lock().lines().map_while(Result::ok).filter_map(|l| Told::read(&l)) {
        if order == Told::Reload {
            let _ = tx.send(());
        } else {
            send(Message::Told(order));
        }
    }
    send(Message::Alone);
}

impl App for Overlay {
    fn setup(&mut self, ctx: &mut Context) {
        crate::fonts::load(ctx, self.engine.paths(), &self.engine.lang().code);
        // Without a window nobody tells it anything.
        let Some(waker) = ctx.waker() else { return };
        let w = waker.clone();
        self.engine.on_change(move || w.wake());
        let (tx, engine) = (self.tx.clone(), self.engine.clone());
        std::thread::spawn(move || {
            listen(engine, |m| {
                let _ = tx.send(m);
                waker.wake();
            });
        });
    }

    fn window_created(&mut self, w: &Window) {
        let s = self.engine.settings();
        // Older versions kept the place in the settings.
        let old = (s.overlay_x >= 0 && s.overlay_y >= 0).then_some((s.overlay_x, s.overlay_y));
        let old_size = old.map(|_| (s.overlay_width.max(0) as u32, s.overlay_height.max(0) as u32));
        place(w, self.place.at.or(old), self.place.size.or(old_size));
        w.set_window_level(WindowLevel::AlwaysOnTop);
        #[cfg(windows)]
        rust_glass::winit::platform::windows::WindowExtWindows::set_skip_taskbar(w, true);
        self.backdrop.handle = Handle::of(w);
        #[cfg(windows)]
        {
            self.link.lock().expect("not poisoned").overlay = self.backdrop.handle;
        }
    }

    #[cfg(windows)]
    fn moved(&mut self, ctx: &mut Context) {
        if !self.open {
            return;
        }
        let room = self.room(ctx);
        let mut l = self.link.lock().expect("not poisoned");
        if std::mem::replace(&mut l.room, room) != room {
            ctx.waker().iter().for_each(rust_glass::Waker::wake);
        }
        l.follow();
    }

    fn close_requested(&mut self, ctx: &mut Context) -> bool {
        self.hide(ctx);
        !STAYS
    }

    fn woken(&mut self, ctx: &mut Context) {
        while let Ok(m) = self.rx.try_recv() {
            self.refresh();
            match m {
                Message::Told(order) => self.told(ctx, order),
                Message::Alone => {
                    self.hide(ctx);
                    flairx_core::instance::end_soon();
                    ctx.host_commands.push(HostCommand::Close);
                }
                Message::Pad(_) if !self.open => {}
                Message::Pad(PadEvent::Pressed { name, held }) => self.pressed(ctx, name, &held),
                Message::Pad(PadEvent::Repeat(name)) => self.moves(name, &[name]),
                // Of the time before it was closed.
                Message::Hotkey(..) if self.hot.pressed.1 == 0 => {}
                Message::Hotkey(at, result) => self.hotkey_pressed(ctx, at, result),
            }
            if self.hot.on {
                self.tell_pane(ctx);
            }
        }
        #[cfg(windows)]
        {
            let asks = std::mem::take(&mut self.link.lock().expect("not poisoned").asks);
            for ask in asks {
                self.asked(ctx, ask);
            }
        }
    }

    fn images_lost(&mut self, _: &mut Context) {
        self.pics.forget();
    }

    fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
        self.pics.begin(ctx);
        self.keep_keyboard(ctx);
        self.refresh();
        let s = self.engine.settings();
        let dark = design::is_dark(&s.overlay_theme, ctx.window.system_dark);
        design::apply(ctx, &s, dark);
        self.keyboard(ctx);
        for n in self.engine.take_notices() {
            ctx.toast(Some(Icon::Info), n.text);
        }
        let system_dark = ctx.window.system_dark;
        let behind = self.pretend.unwrap_or_else(|| self.backdrop.get(Material::of(&s), dark, system_dark));
        let behind = if ctx.window.see_through { behind } else { Behind::Nothing };
        // Nothing but the pane is in the clear part.
        let whole = ctx.screen;
        let clear = if behind == Behind::Nothing || ctx.window.maximized { 0.0 } else { reserve() };
        ctx.screen.max.x -= clear;
        let main = ctx.screen;
        // Out of the way there is nothing but the pane.
        if !self.hot.on || behind == Behind::Nothing {
            design::sheet(ctx, behind, s.glass_clarity);
        }
        if !self.hot.on {
            self.arrive(ctx);
            self.rail(ctx);
            let area = Rect { min: vec2(main.min.x + RAIL + GAP, main.min.y), max: main.max - vec2(GAP, 0.0) };
            region(ctx, "mods", area, |ui| self.mods(ui));
            self.bar(ctx, area);
            self.hints(ctx, area);
        }
        self.hotkeys(ctx, whole, clear > 0.0, behind, s.glass_clarity);
    }
}

const RAIL: f32 = 232.0;
/// Room below the mods for the hints.
const HINTS: f32 = 44.0;

impl Overlay {
    /// Takes the keyboard from the game, which else listens to the controller
    /// as well. Windows may refuse at first, and a window can believe it has
    /// the keyboard while the game is still in front, so the system is asked
    /// which one is, until it is ours and stays so.
    fn keep_keyboard(&mut self, ctx: &mut Context) {
        const SETTLED: f64 = 0.4;
        let (Some((until, ours)), Some(h)) = (self.grab, self.backdrop.handle) else { return };
        let front = Handle::in_front();
        let ours = (front == Some(h)).then(|| ours.unwrap_or(ctx.time));
        if !self.open || ours.is_some_and(|t| ctx.time - t >= SETTLED) {
            self.grab = None;
            return;
        }
        if ctx.time > until {
            log::warn!("overlay: Windows keeps {front:?} in front, the game hears the controller, too");
            self.grab = None;
            return;
        }
        self.grab = Some((until, ours));
        if ours.is_none() {
            h.focus();
        }
        ctx.request_repaint_after(Duration::from_millis(50));
    }

    fn keyboard(&mut self, ctx: &mut Context) {
        // Hotkeys that are pressed for the game arrive here, too.
        if self.engine.is_pressing() {
            ctx.input.keys.clear();
            return;
        }
        // In order, and all of them: a slow frame can hold several.
        for (key, _) in std::mem::take(&mut ctx.input.keys) {
            if self.hot.on {
                let at = self.hot.at;
                match key {
                    Key::Escape => {
                        self.hide(ctx);
                        break;
                    }
                    Key::Enter => self.press_hotkey(ctx, at),
                    Key::Up => self.step_hotkey(false),
                    Key::Down => self.step_hotkey(true),
                    _ => {}
                }
                self.tell_pane(ctx);
                continue;
            }
            match key {
                Key::Escape => self.back(ctx),
                Key::Enter => self.select(),
                Key::Left => self.go((-1, 0)),
                Key::Right => self.go((1, 0)),
                Key::Up => self.go((0, -1)),
                Key::Down => self.go((0, 1)),
                Key::Tab => self.step_view(!ctx.input.modifiers.shift),
                Key::PageDown => self.step_category(true),
                Key::PageUp => self.step_category(false),
                _ => {}
            }
        }
    }

    /// The mods come from the side of the tab or the category they are of.
    fn arrive(&mut self, ctx: &mut Context) {
        arrive::go_on(ctx);
        let now = (self.category().map(str::to_owned), self.place.show);
        let Some(was) = self.was.replace(now.clone()).filter(|was| *was != now) else { return };
        let row = |c: &Option<String>| c.as_ref().map_or(0, |n| 1 + self.categories.iter().position(|c| c.name == *n).unwrap_or(0));
        let from = if was.1 != now.1 {
            vec2(if now.1 as u8 > was.1 as u8 { 1.0 } else { -1.0 }, 0.0)
        } else {
            vec2(0.0, if row(&now.0) > row(&was.0) { 1.0 } else { -1.0 })
        };
        arrive::start(ctx, from);
    }

    fn rail(&mut self, ctx: &mut Context) {
        let lang = self.engine.lang();
        let r = rect(GAP, GAP, RAIL - GAP, ctx.screen.height() - 2.0 * GAP);
        let pane = Panel::new("rail", r).corner(Corner::Circular(design::CORNER * 1.6)).material(design::SIDE).padding(8.0);
        pane.show(ctx, |ui| {
            ui.spacing = 2.0;
            let list = self.categories.clone();
            if std::mem::take(&mut self.reveal_category) {
                // Below the row for all mods, with one more in sight on each side.
                let row = c::ROW + ui.spacing;
                let at = list.iter().position(|c| self.category() == Some(&c.name)).unwrap_or(0) as f32 * row;
                let view = ui.available_height() - row;
                let now = scroll_offset(ui, "categories").y;
                let end = (list.len() as f32 * row - ui.spacing - view).max(0.0);
                let least = (at + 2.0 * row - view).clamp(0.0, end);
                let to = now.clamp(least, (at - row).clamp(least, end));
                scroll_by(ui, "categories", vec2(0.0, to - now));
            }
            let all = Row::new(Lead::Icon(Icon::Layers), lang.get("common.all_mods"));
            let none = self.category().is_none() && self.place.show != Show::Presets;
            if all.selected("overlay", none).show(ui).0.clicked {
                self.show_category(None);
            }
            ScrollArea::new().id("categories").fade(6.0, 12.0).show_rows(ui, c::ROW, list.len(), |ui, rows| {
                for cat in &list[rows] {
                    let icon = cat.icon.as_ref().and_then(|p| self.pics.file(ui.ctx, p, 64));
                    let on = self.category() == Some(&cat.name);
                    let row = Row::new(Lead::Picture(icon), &cat.name).count(cat.count).active(cat.active).selected("overlay", on);
                    let (r, star) = row.star(cat.favorite).show(ui);
                    if star {
                        self.star_category(&cat.name);
                    } else if r.clicked {
                        self.show_category(Some(cat.name.clone()));
                    }
                }
            });
        });
    }

    /// Whether the buttons of the controller are shown beside what they do.
    fn shows_pad(&self) -> bool {
        self.pad.as_ref().is_some_and(Pad::is_connected) || self.pretend.is_some()
    }

    /// The bar over the mods, as in the main window: what is shown, which of
    /// them, and the buttons of the window.
    fn bar(&mut self, ctx: &mut Context, area: Rect) {
        let lang = self.engine.lang();
        let s = self.engine.settings();
        let r = rect(area.min.x, GAP, area.width(), BAR);
        let pad = self.shows_pad();
        Panel::new("bar", r).corner(Corner::Circular(CORNER * 1.5)).padding(0.0).show(ctx, |ui| {
            let (layer, id) = (ui.layer, ui.make_id("title"));
            c::drag_window(ui.ctx, layer, id, Rect { min: vec2(RAIL, 0.0), max: vec2(ui.ctx.screen.max.x, r.max.y) });
            let w = c::WINDOW_BUTTONS * 2.0 / 3.0;
            let buttons = Rect { min: vec2(r.max.x - w - 4.0, r.min.y), max: vec2(r.max.x - 4.0, r.max.y) };
            c::window_buttons(ui, buttons, &[lang.get("common.maximize"), lang.get("common.close")]);
            let x = buttons.min.x - 5.0;
            let dark = ui.ctx.theme.dark;
            design::groove(&mut ui.painter(), vec2(x, r.min.y + 13.0), vec2(x, r.max.y - 13.0), dark);

            let names = SHOWS.map(|(_, _, key)| lang.get(key));
            let style = TextStyle::new(13.5).weight(Weight::Semibold);
            let widest = names.iter().map(|n| ui.layout_text(n, &style).size.x).fold(0.0, f32::max);
            let beside = if pad { KEY + 8.0 } else { 0.0 };
            let wide = (SHOWS.len() as f32 * (widest + 26.0)).min(x - r.min.x - 2.0 * beside - 28.0);
            let end = x - 12.0 - beside;
            let place = rect(end - wide, r.center().y - 17.0, wide, 34.0);
            if pad {
                let at = |x: f32| Rect::from_center_size(vec2(x, r.center().y), vec2(KEY, 24.0));
                pad_key(ui, at(place.min.x - 8.0 - KEY * 0.5), &s.gamepad_prev_view_button);
                pad_key(ui, at(end + 8.0 + KEY * 0.5), &s.gamepad_next_view_button);
            }
            let mut at = SHOWS.iter().position(|(s, ..)| *s == self.place.show).unwrap_or(0);
            ui.row_in_rect("views", place, |ui| {
                if ui.add(Segmented::new(&mut at, &names).width(wide)).changed() {
                    self.show(self.place.category.clone(), SHOWS[at].0);
                }
            });
            let title = Rect { min: vec2(r.min.x + PAD, r.min.y), max: vec2(place.min.x - beside - 12.0, r.max.y) };
            if title.width() > 90.0 {
                let all = if self.place.show == Show::Presets { "common.presets" } else { "common.all_mods" };
                let name = self.category().unwrap_or(lang.get(all)).to_owned();
                c::headline(ui, title, &name, Some(self.len()));
            }
        });
    }

    /// A pill below the mods: what the buttons of the controller do. The
    /// question about a second mod of a category takes its place.
    fn hints(&mut self, ctx: &mut Context, area: Rect) {
        let (lang, s) = (self.engine.lang(), self.engine.settings());
        let asks = self.question.is_some();
        let pad = self.shows_pad();
        let id = Id::new("hints");
        let out = ctx.animate_bool(id.with("out"), asks || pad, Tuning::new(0.34, 0.80));
        if out < 0.01 {
            return;
        }
        let presets = self.place.show == Show::Presets;
        // Presets have neither a category nor a star.
        let of_mods = |button| if presets { "" } else { button };
        let has_keys = !presets && self.hotkeys.as_ref().is_some_and(|h| !h.keys.is_empty());
        let list: [(&[&str], &str); 5] = [
            (&[&s.gamepad_prev_category_button, &s.gamepad_next_category_button], "common.category"),
            (&[&s.gamepad_select_button], if presets { "presets.load_preset" } else { "overlay.hint_switch" }),
            (&[of_mods(&s.gamepad_mod_favorite_button)], "common.favorite"),
            (&[if has_keys { s.gamepad_hotkeys_button.as_str() } else { "" }], "keys.title"),
            (&[&s.gamepad_back_button], "common.close"),
        ];
        let style = TextStyle::new(13.0).weight(Weight::Medium);
        // Before the first frame of it nobody knows how wide it is.
        let want: f32 = ctx.try_get(id.with("want")).unwrap_or(420.0);
        let wide = ctx.animate(id.with("wide"), want.min(area.width()), Tuning::new(0.36, 0.78));
        let high = ctx.animate(id.with("high"), if asks { 52.0 } else { HINTS }, Tuning::new(0.36, 0.78));
        let y = ctx.screen.max.y - GAP - high * 0.5 + (1.0 - out) * (high + 2.0 * GAP);
        let r = Rect::from_center_size(vec2(area.center().x, y), vec2(wide, high));
        let round = Corner::Circular(high * 0.5);
        Panel::new("hints", r).corner(round).padding(0.0).order(Order::Dock).show(ctx, |ui| {
            let mut x = r.min.x + 18.0;
            let text = |ui: &mut Ui, x: &mut f32, text: &str| {
                let l = ui.layout_text(text, &style);
                let color = ui.surface.text_color();
                ui.painter().text(vec2(*x, r.center().y - l.size.y * 0.5), &l, color);
                *x += l.size.x;
            };
            if asks {
                {
                    ui.painter().icon(vec2(x + 9.0, r.center().y), 18.0, Icon::Warning, design::OPEN);
                    x += 28.0;
                    text(ui, &mut x, lang.get("overlay.question"));
                    x += 18.0;
                    let mut press = |ui: &mut Ui, label: &str, main: bool| {
                        let l = ui.layout_text(lang.get(label), &TextStyle::new(13.5).weight(Weight::Semibold));
                        let place = rect(x, r.center().y - 17.0, l.size.x + 32.0, 34.0);
                        x = place.max.x + 8.0;
                        let b = Button::new(lang.get(label)).width(place.width());
                        ui.row_in_rect(label, place, |ui| ui.add(if main { b.prominent() } else { b }).clicked())
                    };
                    if press(ui, "library.conflict_activate", true) {
                        self.select();
                    }
                    if press(ui, "common.cancel", false) {
                        self.question = None;
                    }
                    x -= 8.0;
                }
                x += 9.0;
            } else {
                for (keys, what) in list {
                    let keys: Vec<&str> = keys.iter().copied().filter(|k| !pad::button(k).is_empty()).collect();
                    if keys.is_empty() {
                        continue;
                    }
                    for k in keys {
                        let w = pad_key_width(ui, k);
                        pad_key(ui, rect(x, r.center().y - 12.0, w, 24.0), k);
                        x += w + 5.0;
                    }
                    x += 3.0;
                    text(ui, &mut x, lang.get(what));
                    x += 20.0;
                }
                x -= 2.0;
            }
            let need = x - r.min.x;
            if (need - want).abs() > 0.5 {
                ui.ctx.set(id.with("want"), need);
                ui.ctx.request_repaint();
            }
        });
    }

    fn scroll_hotkeys(&mut self, by: f32) {
        #[cfg(windows)]
        {
            self.link.lock().expect("not poisoned").by += by;
        }
        self.pane.by += by;
    }

    /// The hotkeys of the selected mod, in a pane that comes out from behind
    /// the overlay. With no room beside it the pane is over the mods.
    fn hotkeys(&mut self, ctx: &mut Context, whole: Rect, clear: bool, behind: Behind, clarity: i32) {
        let m = self.selected_mod();
        if let Some(m) = m.as_ref().filter(|m| self.hotkeys.as_ref().is_none_or(|h| h.path != m.path)) {
            let keys = hotkeys::load(&m.path).hotkeys;
            self.hotkeys = Some(Arc::new(Shown { path: m.path.clone(), name: m.name.clone(), keys }));
            self.hot.at = 0;
        }
        let shown = self.hotkeys.clone().filter(|h| m.is_some() && !h.keys.is_empty());
        if self.hot.on && shown.is_none() {
            self.come_back(ctx);
        }
        let s = self.engine.settings();
        self.hot.button = if self.shows_pad() { pad::button(&s.gamepad_select_button) } else { String::new() };
        #[cfg(windows)]
        let shown = if self.pass_on(ctx, &shown) { None } else { shown };

        let main = ctx.screen;
        let high = main.height() - 2.0 * side::LOWER;
        let (out, high) = self.pane.step(ctx, shown.as_ref(), if clear { high } else { high - BAR - 2.0 * GAP });
        if out < 0.004 {
            return;
        }
        let id = Id::new("side");
        let hot = self.hot.clone();
        let away = ctx.animate_bool(id.with("away"), hot.on && shown.is_some(), Tuning::new(0.58, 0.82));
        if away > 0.002 {
            // On its way to the edge of the window, or there.
            let from = if clear {
                vec2(main.max.x + side::APART, side::LOWER)
            } else {
                vec2(main.max.x - side::WIDTH - GAP, GAP + BAR + GAP)
            };
            let left = s.overlay_hotkeys_side == "Left";
            let x = if left { whole.min.x + side::APART } else { whole.max.x - side::WIDTH - side::APART };
            let at = from.lerp(vec2(x, (whole.height() - high) * 0.5), away);
            let r = rect(at.x, at.y, side::WIDTH, high);
            let layer = ctx.layer(id.with("away"), Order::Window);
            let mut ui = Ui::new(ctx, layer, id, r);
            ui.clip = whole;
            let glass = design::sheet_at(ui.ctx, r, behind, clarity, true);
            ui.painter().glass(&glass);
            if let Some(ask) = self.pane.show(&mut ui, r, &hot) {
                self.asked(ctx, ask);
            }
            return;
        }
        let ask = if clear {
            // Only what has come out from behind the overlay is seen.
            let x = main.max.x - side::WIDTH + (side::WIDTH + side::APART) * out;
            let r = rect(x, side::LOWER, side::WIDTH, high);
            let seen = Rect { min: vec2(main.max.x, 0.0), max: whole.max };
            let layer = ctx.layer(id, Order::Background);
            let mut ui = Ui::new(ctx, layer, id, r);
            ui.clip = seen;
            let glass = design::sheet_at(ui.ctx, r, behind, clarity, true);
            ui.painter().glass(&glass);
            self.pane.show(&mut ui, r, &hot)
        } else {
            let x = main.max.x + GAP - (side::WIDTH + 2.0 * GAP) * out;
            let r = rect(x, GAP + BAR + GAP, side::WIDTH, high);
            let pane = Panel::new("side", r).corner(Corner::Circular(CORNER * 1.6)).padding(0.0);
            pane.material(ctx.theme.thick).show(ctx, |ui| self.pane.show(ui, r, &hot))
        };
        if let Some(ask) = ask {
            self.asked(ctx, ask);
        }
    }

    /// Gives the hotkeys to the window beside the overlay. False if there is
    /// none, or no room for it on the screen: then they are shown in here.
    #[cfg(windows)]
    fn pass_on(&mut self, ctx: &mut Context, shown: &Option<Arc<Shown>>) -> bool {
        let room = self.room(ctx);
        let mut l = self.link.lock().expect("not poisoned");
        if room.is_none() && !l.is_away() || shown.is_none() {
            // Nobody would take it.
            l.by = 0.0;
        }
        if (l.room, &l.shown, &l.hot) != (room, shown, &self.hot) || l.by != 0.0 {
            (l.room, l.shown, l.hot) = (room, shown.clone(), self.hot.clone());
            ctx.waker().iter().for_each(rust_glass::Waker::wake);
        }
        // The window for the pane is made a moment after this one, and before
        // this one is shown nobody knows how much room there is. The pane does
        // not come out in here meanwhile.
        let waits = !self.open || l.side.is_none() && ctx.time - self.since < 10.0;
        let passed = room.is_some() || l.is_away() || waits;
        drop(l);
        if passed {
            self.pane = Pane::default();
        }
        passed
    }

    /// Whether the window with the hotkeys has room beside the overlay, and
    /// then whether that is on its left. On the right if it can be.
    #[cfg(windows)]
    fn room(&self, ctx: &Context) -> Option<bool> {
        let there = self.link.lock().expect("not poisoned").side.is_some();
        let h = self.backdrop.handle.filter(|_| there && self.open && !ctx.window.maximized)?;
        let (own, screen, k) = (h.rect()?, h.screen()?, h.scale()?);
        let need = ((side::WIDTH + side::APART) * k) as i32;
        if own.2 + need <= screen.2 { Some(false) } else { (own.0 - need >= screen.0).then_some(true) }
    }

    fn mods(&mut self, ui: &mut Ui) {
        let lang = self.engine.lang();
        if self.len() == 0 {
            ui.space(BELOW + 70.0);
            let why = if self.place.show == Show::Presets { "presets.about" } else { "common.no_results" };
            c::empty(ui, Icon::Layers, lang.get(why));
            return;
        }
        let lib = self.library.clone();
        let shown = self.shown.clone();
        let grid = Grid::new(ui.available_width(), 170.0, 1.16);
        self.columns = grid.columns();
        // The last line can be seen above the hints.
        let below = if self.shows_pad() || self.question.is_some() { HINTS + 2.0 * GAP } else { GAP };
        if std::mem::take(&mut self.reveal) {
            let r = grid.place(self.selected);
            let view = ui.available_height() - BELOW - below;
            let at = scroll_offset(ui, "grid").y;
            set_scroll_offset(ui, "grid", vec2(0.0, at.clamp((r.max.y + GAP - view).max(0.0).min(r.min.y), r.min.y)));
        }
        let scroll = ScrollArea::new().id("grid").insets(BELOW, below).fade(0.0, 24.0);
        scroll.bar_inset(design::BESIDE_PAGE).show(ui, |ui| {
            let mut places = grid.visible(ui, self.len());
            c::before_tiles(ui, &mut places, c::ZOOM_FRAMED);
            if self.place.show == Show::Presets {
                self.preset_tiles(ui, &places);
                return;
            }
            for (k, r) in places {
                let m = &lib.mods[shown[k]];
                let view = TileView {
                    picture: m.tile.as_ref().and_then(|p| self.pics.file(ui.ctx, p, 480)),
                    title: &m.name,
                    active: m.active,
                    favorite: Some((m.favorite, c::star_label(&lang, m.favorite))),
                    marks: if m.broken { vec![(Icon::Warning, design::BAD)] } else { vec![] },
                    framed: k == self.selected,
                    drops: &[(Icon::Warning, lang.get("mod.broken"), m.broken.then_some(design::BAD))],
                    ..Default::default()
                };
                let (hit, clicks) = c::tile(ui, Id::new(("mod", m.key())), r, &view);
                if clicks.star {
                    self.star(m);
                } else if clicks.drop.is_some() {
                    self.mark_broken(m);
                } else if clicks.open {
                    self.selected = k;
                    self.switch(&m.path, false);
                } else if hit.hovered && self.question.is_none() && ui.ctx.input.delta.length() > 0.0 {
                    self.selected = k;
                }
            }
        });
    }
}

impl Overlay {
    fn preset_tiles(&mut self, ui: &mut Ui, places: &[(usize, Rect)]) {
        let lang = self.engine.lang();
        let mut load = None;
        for &(k, r) in places {
            let p = &self.presets[k];
            let note = lang.format("common.mods", &[&p.count]);
            let view = TileView {
                picture: p.picture.as_ref().and_then(|f| self.pics.file(ui.ctx, f, 480)),
                title: &p.name,
                note: &note,
                active: p.in_effect,
                marks: if p.in_effect { vec![(Icon::Check, design::GOOD)] } else { vec![] },
                framed: k == self.selected,
                switch: Some(lang.get(if p.in_effect { "presets.on" } else { "presets.load_preset" })),
                ..Default::default()
            };
            let (hit, clicks) = c::tile(ui, Id::new(("preset", &p.name)), r, &view);
            if clicks.open || clicks.switch {
                load = Some((k, p.name.clone()));
            } else if hit.hovered && ui.ctx.input.delta.length() > 0.0 {
                self.selected = k;
            }
        }
        if let Some((k, name)) = load {
            self.selected = k;
            self.load_preset(&name);
        }
    }
}

const KEY: f32 = 34.0;

/// Height of a button of the controller in a bar.
const BUTTON: f32 = 28.0;

fn pad_key_width(ui: &mut Ui, button: &str) -> f32 {
    prompts::width_of(ui, &pad::button(button), BUTTON)
}

/// A button of the controller in the middle of `r`, as it looks there.
fn pad_key(ui: &mut Ui, r: Rect, button: &str) {
    let name = pad::button(button);
    if prompts::parse(&name).is_some() {
        let size = vec2(pad_key_width(ui, button), BUTTON);
        prompts::draw_one(ui, Rect::from_center_size(r.center(), size), &name, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mod_can_be_reached() {
        // Four columns: 0 1 2 3 / 4 5 6 7 / 8 9
        let go = |at, by| step(at, 10, 4, by);
        assert_eq!([go(7, (1, 0)), go(8, (-1, 0)), go(9, (1, 0)), go(0, (-1, 0))], [8, 7, 0, 9]);
        assert_eq!([go(1, (0, 1)), go(7, (0, 1)), go(9, (0, 1)), go(2, (0, -1))], [5, 9, 1, 9]);
        assert_eq!([step(0, 0, 4, (0, 1)), step(0, 1, 4, (0, -1)), step(5, 3, 0, (1, 0))], [0, 0, 0]);
    }

    #[test]
    fn reads_what_earlier_versions_saved() {
        let p: Place = serde_json::from_str(r#"{"category":"Amber","show":"Active","selected":null}"#).unwrap();
        assert_eq!((p.category.as_deref(), p.show, p.at), (Some("Amber"), Show::Active, None));
    }
}
