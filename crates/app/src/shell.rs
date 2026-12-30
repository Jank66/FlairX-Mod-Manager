//! The main window: what is open, and how the parts fit together.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use flairx_core::engine::{Launch, Library};
use flairx_core::lang::Lang;
use flairx_core::library::{self, Category, Query, Sort, View};
use flairx_core::modjson::web_address;
use flairx_core::platform::HAS_GLOBAL_KEYS;
use flairx_core::platform::keys::Shortcut;
use flairx_core::settings::Settings;
use flairx_core::{Engine, Error, Game, NoticeKind, Result, fsx, gamebanana};
use flairx_web::Panel;
use rust_glass::context::HostCommand;
use rust_glass::input::{Key, KeyCode, Modifiers, Press};
use rust_glass::prelude::*;

use crate::browse::Browser;
use crate::bubble;
use crate::design::{self, GAP};
use crate::detail::Detail;
use crate::crop::CropEdit;
use crate::dialogs::Dialog;
use crate::drop::Drops;
use crate::import_dialog::Importer;
use crate::later::Later;
use crate::library_page::{ADD_BUTTON, Layout};
use crate::overlay_host;
use crate::pictures::Pictures;
use crate::presets_page::Preset;
use crate::rail::{PLACES, PROBLEMS};
use crate::select::Selection;
use crate::settings_page::SettingsPage;
use crate::system::{Action, System, library_keys};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Library,
    Browse,
    Presets,
    Settings,
}

/// What comes back from work on a thread.
type Reply = Box<dyn FnOnce(&mut Shell) + Send>;

pub struct Shell {
    pub engine: Engine,
    pub lang: Arc<Lang>,
    pub library: Arc<Library>,
    pub settings: Arc<Settings>,
    revision: u64,
    pub pics: Pictures,
    pub drops: Drops,
    replies: (Sender<Reply>, Receiver<Reply>),

    pub page: Page,
    pub view: View,
    /// The view of the last time as it is stored, until the library is known.
    place: Option<String>,
    /// What was shown before a category, to go back to.
    before: View,
    pub layout: Layout,
    pub sort: Sort,
    pub search: String,
    applied_search: String,
    /// Indices into `library.mods` of what the view shows.
    pub shown: Arc<[usize]>,
    /// Categories in the order of the rail, without hidden ones.
    pub rail_categories: Arc<[Category]>,
    /// Mods of GameBanana that are in the library.
    pub installed: HashSet<u64>,
    /// How many mods each of [`PLACES`] has.
    counts: [usize; PLACES.len()],
    /// How many mods have something to clean up.
    pub problems: usize,
    pub problems_open: bool,
    /// Every tag, with how many mods have it.
    pub tags: Vec<(String, usize)>,
    pub tags_open: bool,
    /// Bytes the mods take, and what the disk has free and in all.
    pub used: u64,
    pub disk: Later<Option<(u64, u64)>>,
    pub selection: Selection,
    /// Lists of mods that were asked for so far.
    pub batches: u64,
    dock: Dock,
    pub detail: Option<Detail>,
    /// The tile the open page grew out of.
    pub origin: Rect,
    pub browser: Browser,
    pub settings_page: SettingsPage,
    pub dialog: Option<Dialog>,
    pub dialog_open: bool,
    /// It is new: its first field takes the keyboard.
    pub dialog_new: bool,
    /// The release notes of a version, as they are drawn.
    pub notes: (String, Vec<crate::markdown::Document>),
    /// How the calendar writes dates.
    pub dates: DateStyle,
    /// What a question grows out of.
    pub dialog_from: Option<Rect>,
    pub crop: CropEdit,
    pub importer: Importer,
    pub queue_open: bool,
    /// The first page is shown although a game is chosen.
    pub home: bool,
    /// For the clipboard in the next frame.
    to_copy: Option<String>,
    pub preset_name: String,
    /// The name of the preset that is shown.
    pub preset: String,
    /// `None`: read again.
    pub presets: Option<Arc<[Preset]>>,
    /// The search of the page, for Ctrl+F.
    pub find: Option<Id>,
    /// Code and name of every language.
    pub languages: Vec<(String, String)>,
    /// The code of the one that fits the system.
    pub system_language: String,
    pub system: System,
    pub panel: Panel,
    /// Which part is open, and where in the rail what it shows is.
    pub opened: Option<(usize, usize)>,
    /// A text field had the keyboard in the last frame.
    typing: bool,
    restart: Arc<AtomicBool>,
    asked_release: bool,
    asked_starter: Option<Game>,
}

/// The parts of the program, as on the tab bar.
pub const PAGES: [(Page, Icon, &str); 4] = [
    (Page::Library, Icon::Grid, "common.library"),
    (Page::Browse, Icon::Globe, "common.gamebanana"),
    (Page::Presets, Icon::Layers, "common.presets"),
    (Page::Settings, Icon::Gear, "common.settings"),
];

/// Diameter of the plus beside the tab bar.
const PLUS: f32 = 50.0;

/// How much of the tab bar can be seen while it is out of the way.
const PEEK: f32 = 11.0;
/// How far a page scrolls before the bar goes or comes, and how near the
/// pointer has to be for it to come.
const FAR: f32 = 28.0;
const NEAR: f32 = 44.0;

/// The tab bar goes down while a page scrolls down, so it covers nothing.
#[derive(Default)]
pub struct Dock {
    away: bool,
    /// How far the page went in one direction.
    way: f32,
    /// What it was over: another page brings it back.
    over: Option<(Page, bool)>,
}

impl Dock {
    /// `by`: how far the page went down in this frame.
    fn scrolled(&mut self, by: f32) {
        self.way = if self.way * by < 0.0 { by } else { self.way + by };
        if self.way.abs() > FAR {
            self.away = self.way > 0.0;
        }
    }
}

impl Shell {
    pub fn new(engine: Engine, system: System) -> Self {
        let settings = engine.settings();
        let place = settings.last_selected_category.clone();
        let start = if settings.view_mode == "Categories" { View::Categories } else { View::All };
        let layout = if settings.view_mode == "Table" {
            Layout::Table
        } else if settings.use_wide_tile_format {
            Layout::Wide
        } else {
            Layout::Tall
        };
        Self {
            lang: engine.lang(),
            library: engine.library(),
            revision: 0,
            pics: Pictures::new(),
            drops: Drops::default(),
            replies: channel(),
            page: Page::Library,
            place: place.filter(|c| settings.remember_last_position && !c.is_empty()),
            view: start.clone(),
            before: start,
            layout,
            sort: Sort::default(),
            search: String::new(),
            applied_search: String::new(),
            shown: Arc::new([]),
            rail_categories: Arc::new([]),
            installed: HashSet::new(),
            counts: Default::default(),
            problems: 0,
            problems_open: false,
            tags: Vec::new(),
            tags_open: true,
            used: 0,
            disk: Later::default(),
            selection: Selection::default(),
            batches: 0,
            dock: Dock::default(),
            detail: None,
            origin: Rect::NOTHING,
            browser: Browser::default(),
            settings_page: SettingsPage::default(),
            dialog: None,
            dialog_open: false,
            dialog_new: false,
            notes: Default::default(),
            dates: DateStyle::DEFAULT,
            dialog_from: None,
            importer: Importer::default(),
            crop: CropEdit::default(),
            queue_open: false,
            home: false,
            to_copy: None,
            preset_name: String::new(),
            preset: String::new(),
            presets: None,
            find: None,
            languages: Vec::new(),
            system_language: String::new(),
            system,
            panel: Panel::new(engine.clone()),
            opened: None,
            typing: false,
            restart: Arc::default(),
            asked_release: false,
            asked_starter: None,
            settings,
            engine,
        }
    }

    /// Runs something slow off the UI thread.
    pub fn spawn<R>(&self, f: impl FnOnce(&Engine) -> R + Send + 'static) {
        let e = self.engine.clone();
        std::thread::spawn(move || {
            f(&e);
        });
    }

    /// The same, with something to do with the result.
    pub fn work<R: Send + 'static>(
        &self,
        f: impl FnOnce(&Engine) -> R + Send + 'static,
        then: impl FnOnce(&mut Shell, R) + Send + 'static,
    ) {
        let replies = self.replies.0.clone();
        self.spawn(move |e| {
            let result = f(e);
            let _ = replies.send(Box::new(move |s| then(s, result)));
            e.wake();
        });
    }

    fn query(&self, view: View, search: &str) -> Vec<usize> {
        let q = Query {
            view,
            search: search.into(),
            sort: self.sort,
            hide_broken: self.settings.hide_broken_mods,
            hide_nsfw: self.settings.hide_nsfw_mods,
            active_to_top: self.settings.active_mods_to_top_enabled,
            plain: self.layout == Layout::Table,
        };
        library::query(&self.library.mods, &q)
    }

    pub fn count(&self, view: &View) -> usize {
        PLACES.iter().position(|(v, ..)| v == view).map_or(0, |i| self.counts[i])
    }

    /// Finds again what the view shows.
    pub fn requery(&mut self) {
        self.shown = self.query(self.view.clone(), &self.applied_search).into();
    }

    pub fn apply_search(&mut self) {
        if self.applied_search != self.search {
            self.applied_search = self.search.clone();
            self.requery();
        }
    }

    pub fn show(&mut self, view: View) {
        self.page = Page::Library;
        self.place = None;
        if !matches!(self.view, View::Category(_)) {
            self.before = self.view.clone();
        }
        self.view = view;
        self.selection.clear();
        self.clear_search();
        let stored = self.view.stored();
        let categories = self.view == View::Categories;
        self.engine.edit(|s| {
            s.last_selected_category = stored;
            if s.view_mode != "Table" {
                s.view_mode = if categories { "Categories" } else { "Mods" }.into();
            }
        });
    }

    pub fn is_searching(&self) -> bool {
        !self.applied_search.trim().is_empty()
    }

    fn clear_search(&mut self) {
        self.search.clear();
        self.applied_search.clear();
        self.requery();
    }

    /// The tab bar at the bottom, between the parts of the program.
    fn sections(&mut self, ctx: &mut Context, area: Rect) {
        let lang = self.lang.clone();
        let tabs = PAGES.map(|(_, icon, key)| (icon, lang.get(key)));
        let mut at = PAGES.iter().position(|(p, ..)| *p == self.page).unwrap_or(0);
        // Some languages have long names for them.
        // Beside a wide column the plus and the bubble still need their room.
        let sides = 2.0 * (bubble::SIZE + 2.0 * GAP);
        let least = TabBar::size(tabs.len()).x;
        let most = 86.0 + ((area.width() - sides - least) / tabs.len() as f32).max(0.0);
        let pitch = TabBar::pitch_of(ctx, &tabs).min(most);
        let bar = TabBar::size_with(tabs.len(), pitch);
        let rest = vec2(area.center().x, area.max.y - GAP - bar.y * 0.5);
        let adds = self.page == Page::Library && self.detail.is_none();
        let shown = self.dock_shown(ctx, area, Rect::from_center_size(rest, bar), adds);
        let center = rest + vec2(0.0, (1.0 - shown) * (bar.y + GAP - PEEK));
        let start = center + vec2((bar.x + bubble::SIZE) * 0.5 + GAP, 0.0);
        if bubble::show(ctx, start, lang.get("game.start")) {
            self.launch();
        }
        // In the library a drop parts from the bar and becomes the plus.
        let plus = Rect::from_center_size(center - vec2((bar.x + PLUS) * 0.5 + GAP, 0.0), Vec2::splat(PLUS));
        let tuning = if adds { Tuning::new(0.46, 0.70) } else { Tuning::new(0.28, 1.0) };
        let t = ctx.animate_bool(Id::new("plus"), adds, tuning);
        let mut again = false;
        let tab = TabBar::new(&mut at, &tabs).pitch(pitch).again(&mut again).bud(Icon::Plus, plus, t);
        let changed = tab.show_at(ctx, Id::new("sections"), center);
        if adds && (t - 1.0).abs() <= 0.002 {
            self.add_button(ctx, plus);
        }
        let away = 1.0 - shown.clamp(0.0, 1.0);
        if away > 0.01 {
            // Something to reach for.
            let layer = ctx.layer(Id::new("sections"), Order::Dock);
            let grip = Rect::from_center_size(vec2(center.x, center.y - bar.y * 0.5 + PEEK * 0.5), vec2(44.0, 4.0));
            let color = if ctx.theme.dark { Color::white(0.75) } else { Color::black(0.55) };
            ctx.painter(layer, Rect::EVERYTHING).fill(grip, Corner::Capsule, color.fade(away));
        }
        if changed {
            self.close_detail();
            self.selection.clear();
            self.page = PAGES[at].0;
        } else if again {
            // Back to the start of the part that is open.
            self.close_detail();
            if self.page == Page::Browse {
                self.browser.close();
            }
        }
    }

    /// How much of the tab bar is there, from 0 to 1. It leaves its place, at
    /// `bar`, to a page that scrolls down, and comes back when that scrolls up
    /// or the pointer is near.
    fn dock_shown(&mut self, ctx: &mut Context, area: Rect, bar: Rect, adds: bool) -> f32 {
        let over = Some((self.page, self.detail.is_some()));
        if self.dock.over != over {
            self.dock = Dock { over, ..Default::default() };
        } else if let Some((view, by)) = ctx.scrolled
            // A page, and no list or menu on it.
            && view.min.x >= area.min.x - 1.0
            && view.height() > ctx.screen.height() * 0.5
        {
            self.dock.scrolled(by);
        }
        let id = Id::new("dock");
        let was: bool = ctx.get(id.with("near"));
        let reach = if was { NEAR + 16.0 } else { NEAR };
        let zone = Rect {
            min: bar.min - vec2(reach + if adds { PLUS + GAP } else { 0.0 }, reach),
            max: vec2(bar.max.x + reach + bubble::SIZE + GAP, area.max.y + 1.0),
        };
        let near = ctx.input.pointer.is_some_and(|p| zone.contains(p));
        ctx.set(id.with("near"), near);
        let open = adds && SplitButton::is_open(ctx, Id::new(ADD_BUTTON));
        let there = !self.dock.away || near || open;
        ctx.animate_bool(id, there, if there { Tuning::new(0.36, 0.78) } else { Tuning::new(0.34, 1.0) })
    }

    /// The mods on the page that is open, in order.
    pub fn listed(&mut self) -> Arc<[usize]> {
        match self.page {
            Page::Presets => self.preset().map_or_else(Default::default, |(list, at)| list[at].mods.clone()),
            _ => self.shown.clone(),
        }
    }

    /// Opens the page of a mod, out of its tile in `from`.
    pub fn open_mod(&mut self, path: &Path, from: Rect) {
        self.close_detail();
        self.origin = from;
        self.detail = Some(Detail::new(path, &self.engine));
    }

    pub fn mod_name(&self, path: &Path) -> String {
        library::clean_name(&fsx::name_of(path)).to_owned()
    }

    /// Switches a mod and asks if that would leave two active in a category.
    pub fn toggle(&mut self, path: &Path, force: bool) {
        let (path, at) = (path.to_path_buf(), path.to_path_buf());
        self.work(
            move |e| e.toggle(&at, force),
            move |s, result| match result {
                Err(Error::Conflict { category, active }) => {
                    let again: Box<dyn FnOnce(&mut Shell)> = Box::new(move |s| s.toggle(&path, true));
                    s.ask(Dialog::Conflict { category, active, never_again: false, again: Some(again) });
                }
                result => drop(s.or_retry(result, move |s| s.toggle(&path, force))),
            },
        );
    }

    /// Reports an error. If a folder is held by another program, `again` can
    /// be tried once that is closed.
    pub fn or_retry<T>(&mut self, result: Result<T>, again: impl FnOnce(&mut Shell) + 'static) -> Option<T> {
        if let Err(Error::Locked(name)) = result {
            self.ask(Dialog::Locked { name, again: Some(Box::new(again)) });
            return None;
        }
        self.engine.report(result)
    }

    pub fn ask(&mut self, d: Dialog) {
        self.dialog = Some(d);
        (self.dialog_open, self.dialog_new) = (true, true);
    }

    pub fn confirm(&mut self, title: &str, text: String, button: &str, action: impl FnOnce(&mut Shell) + 'static) {
        self.ask(Dialog::Confirm {
            title: title.into(),
            text,
            button: button.into(),
            action: Some(Box::new(action)),
        });
    }

    /// Starts again as administrator, from now on every time. Windows asks the
    /// user first, and if he says no all stays as it is.
    pub fn become_admin(&mut self) {
        self.engine.edit(|s| s.run_as_admin = Some(true));
        #[cfg(windows)]
        if self.engine.report(flairx_core::platform::start_as_admin(crate::ADMIN)) == Some(true) {
            self.system.remote().quit();
        }
    }

    pub fn prompt(&mut self, title: &str, value: &str, action: impl FnOnce(&mut Shell, String) + 'static) {
        self.ask(Dialog::Prompt { title: title.into(), value: value.into(), action: Some(Box::new(action)) });
    }

    /// Takes over what the engine changed since the last frame.
    fn refresh(&mut self, ctx: &mut Context) {
        let revision = self.engine.revision();
        if revision == self.revision {
            return;
        }
        self.revision = revision;
        self.settings = self.engine.settings();
        self.lang = self.engine.lang();
        self.dates = crate::dates::style(&self.lang.code);
        self.library = self.engine.library();
        self.presets = None;
        self.pics.revalidate();
        if self.engine.has_library()
            && let Some(view) = self.place.take().and_then(|p| View::from_stored(&p, &self.library.categories))
        {
            self.view = view;
        }
        if let View::Category(name) = &self.view
            && !self.library.categories.iter().any(|c| c.name == *name)
        {
            self.view = View::All;
        }
        self.selection.keep(&self.library.mods);
        self.used = self.library.mods.iter().map(|m| m.size).sum();
        let shown = self.query(View::All, "");
        self.tags = library::tags(shown.iter().map(|i| &self.library.mods[*i]));
        if let View::Tag(t) = &self.view
            && !self.tags.iter().any(|(tag, _)| fsx::eq_ci(tag, t))
        {
            self.view = View::All;
        }
        self.rail_categories = self.library.visible_categories(&self.settings).into();
        self.counts = PLACES.map(|(view, ..)| match view {
            View::Categories => self.rail_categories.len(),
            view => self.query(view, "").len(),
        });
        // A mod with several of them counts once.
        let problems = PLACES[PROBLEMS..].iter().flat_map(|(view, ..)| self.query(view.clone(), "").iter().copied().collect::<Vec<_>>());
        self.problems = problems.collect::<HashSet<_>>().len();
        self.installed = self.library.mods.iter().filter_map(|m| gb_id(&m.url)).collect();
        self.requery();
        if let Some(d) = &mut self.detail
            && !d.refresh(&self.engine)
        {
            self.detail = None;
            self.engine.end_capture(true);
        }
        self.offer();
        if let Some(l) = self.engine.take_launch() {
            self.launched(l);
        }
        if let Some(text) = self.to_copy.take() {
            ctx.copy_text(text);
        }
        for n in self.engine.take_notices() {
            let icon = match n.kind {
                NoticeKind::Success => Icon::Check,
                NoticeKind::Info => Icon::Info,
                NoticeKind::Warning | NoticeKind::Error => Icon::Warning,
            };
            ctx.toast(Some(icon), n.text);
        }
    }

    /// Asks about the starter pack and a new version, once each.
    fn offer(&mut self) {
        let game = self.settings.game();
        if game != self.asked_starter && self.engine.offers_starter_pack() && self.dialog.is_none() {
            self.asked_starter = game;
            self.ask(Dialog::StarterPack { never_again: false });
        }
        if !self.asked_release && self.engine.release().is_some() && self.dialog.is_none() {
            self.asked_release = true;
            self.ask(Dialog::Update);
        }
    }

    pub fn apply_release(&mut self) {
        let restart = self.restart.clone();
        self.engine.apply_release(move || restart.store(true, Ordering::Relaxed));
        self.queue_open = true;
    }

    /// Puts the newest version in place even if it is this one.
    pub fn force_release(&mut self) {
        let restart = self.restart.clone();
        self.engine.force_release(move || restart.store(true, Ordering::Relaxed));
        self.queue_open = true;
    }

    /// Keys are being recorded, so they must not do anything.
    pub fn recording(&self) -> bool {
        self.settings_page.is_recording() || self.detail.as_ref().is_some_and(Detail::is_recording)
    }

    fn shortcuts(&mut self, ctx: &mut Context) {
        if self.recording() || self.settings.game().is_none() {
            return;
        }
        let st = self.settings.clone();
        let presses = ctx.input.presses.iter().filter(|(p, _)| !p.repeat);
        for s in presses.filter_map(|(p, m)| pressed(p, *m)).collect::<Vec<_>>() {
            // A letter alone is text while something is being typed.
            if self.typing && !s.ctrl && !s.alt {
                continue;
            }
            let is = |text: &str| Shortcut::parse(text) == s;
            if st.hotkeys_enabled
                && self.dialog.is_none()
                && let Some((_, action)) = library_keys(&st).into_iter().find(|(text, _)| is(text))
            {
                action.run(&self.engine);
            }
            if st.overlay_hotkeys_enabled && !HAS_GLOBAL_KEYS && is(&st.toggle_overlay_hotkey) {
                self.system.toggle_overlay(&self.engine, overlay_host::Order::Show);
            }
        }
        for (key, m) in ctx.input.keys.clone() {
            if key == Key::Escape {
                self.escape(ctx);
            }
            if !m.command || m.alt || m.shift || self.dialog.is_some() || self.crop_open() {
                continue;
            }
            match key {
                // To the parts of the program, as on the tab bar.
                Key::Char(c @ '1'..='4') => {
                    self.close_detail();
                    self.selection.clear();
                    self.page = PAGES[c as usize - '1' as usize].0;
                }
                Key::Char('a') if self.shows_mods() && !self.typing => self.select_all(),
                Key::Char('a') if self.page == Page::Browse && !self.typing => self.select_all_found(),
                Key::Char('f') if self.find.is_some() => ctx.set_focus(self.find),
                _ => {}
            }
        }
    }

    /// Closes the topmost thing that is open.
    fn escape(&mut self, ctx: &mut Context) {
        if !self.is_busy(ctx) && ctx.input.take_key(Key::Escape) && !self.close_top() && self.page == Page::Library {
            self.clear_search();
        }
    }

    /// The back button of the mouse: like Escape, and out of a category.
    fn back(&mut self, ctx: &Context) {
        if !ctx.input.back || self.recording() || self.is_busy(ctx) || self.close_top() || self.page != Page::Library {
            return;
        }
        if self.is_searching() {
            self.clear_search();
        } else if matches!(self.view, View::Category(_)) {
            self.show(self.before.clone());
        }
    }

    /// Dialogs and menus close themselves.
    fn is_busy(&self, ctx: &Context) -> bool {
        self.dialog.is_some() || self.crop_open() || ctx.popup_is_open()
    }

    /// Mods that can be selected are on the page.
    fn shows_mods(&self) -> bool {
        let categories = self.view == View::Categories && !self.is_searching();
        self.detail.is_none() && (self.page == Page::Presets || self.page == Page::Library && !categories)
    }

    /// Closes the topmost thing that is open; false if nothing is.
    fn close_top(&mut self) -> bool {
        if let Some(d) = &mut self.detail {
            if !d.close_viewer() {
                self.close_detail();
            }
            return true;
        }
        if std::mem::take(&mut self.queue_open) {
            return true;
        }
        if !self.selection.is_empty() {
            self.selection.clear();
            return true;
        }
        let open = self.page == Page::Browse && self.browser.is_open();
        if open && !self.browser.close_viewer() {
            self.browser.close();
        }
        if self.page == Page::Browse && !open && !self.browser.selection.is_empty() {
            self.browser.selection.clear();
            return true;
        }
        open
    }

    pub fn reload(&self) {
        Action::Reload.run(&self.engine);
    }

    pub fn shuffle(&self) {
        Action::Shuffle.run(&self.engine);
    }

    pub fn deactivate_all(&self) {
        Action::DeactivateAll.run(&self.engine);
    }

    pub fn launch(&mut self) {
        self.engine.start_xxmi();
    }

    /// Asks for what XXMI needs before it can start.
    fn launched(&mut self, launch: Launch) {
        let lang = self.lang.clone();
        match launch {
            Launch::NoXxmi => {
                let text = lang.get("game.launcher_not_found_about").to_owned();
                self.confirm(lang.get("game.launcher_not_found"), text, lang.get("game.download_xxmi"), |s| {
                    s.engine.install_xxmi();
                    s.queue_open = true;
                });
            }
            #[cfg(not(windows))]
            Launch::NoUmu => {
                let text = lang.get("game.umu_about").to_owned();
                self.confirm(lang.get("game.umu_missing"), text, lang.get("common.download_and_install"), |s| {
                    s.engine.install_umu();
                    s.queue_open = true;
                });
            }
            #[cfg(not(windows))]
            Launch::AskSteam => {
                let Some(game) = self.settings.game() else { return };
                let options = flairx_core::proton::steam_options(game);
                let text = lang.format("game.steam_about", &[&options]);
                self.to_copy = Some(options);
                let done = lang.get("game.steam_done");
                self.confirm(lang.get("game.steam_options"), text, done, |s| s.engine.steam_is_ready());
            }
            _ => {}
        }
    }

    pub fn open_path(&self, path: &Path) {
        self.engine.report(flairx_core::platform::open(&path.to_string_lossy()));
    }

    /// Opens the page of a mod: one of GameBanana here, others in the browser
    /// of the system.
    pub fn open_address(&mut self, url: &str, folder: &Path) {
        if let Some(id) = gb_id(url) {
            self.browse_to(id, folder);
        } else if let Some(url) = web_address(url) {
            self.spawn(move |e| e.report(flairx_core::platform::open(&url)));
        } else {
            self.engine.notify(NoticeKind::Info, self.lang.get("errors.no_address"));
        }
    }

    /// Opens a page of GameBanana inside the program.
    pub fn browse_to(&mut self, id: u64, folder: &Path) {
        self.browser.open(&self.engine, id, Rect::NOTHING, Some(folder));
        self.page = Page::Browse;
        self.close_detail();
    }
}

/// The shortcut that was pressed, from the key and not from what it types:
/// Shift+1 is not "!". `None` for a modifier alone.
pub fn pressed(p: &Press, m: Modifiers) -> Option<Shortcut> {
    let code = format!("{:?}", p.code);
    let sign = p.plain.filter(|c| !c.is_whitespace() && !c.is_control());
    let key = match p.code {
        KeyCode::ControlLeft | KeyCode::ControlRight | KeyCode::ShiftLeft | KeyCode::ShiftRight => return None,
        KeyCode::AltLeft | KeyCode::AltRight | KeyCode::SuperLeft | KeyCode::SuperRight => return None,
        KeyCode::NumpadEnter => "ENTER".into(),
        _ => match (sign, code.strip_prefix("Key"), code.strip_prefix("Digit"), code.strip_prefix("Numpad")) {
            (.., Some(numpad)) => format!("NUM{}", numpad.to_uppercase()),
            (_, _, Some(digit), _) => digit.into(),
            // Letters of other scripts are on keys that have a Latin one too.
            (Some(c), Some(letter), ..) if !c.is_ascii() => letter.into(),
            (Some('+'), ..) => "PLUS".into(),
            (Some(c), ..) => c.to_uppercase().to_string(),
            (None, Some(letter), ..) => letter.into(),
            (None, ..) => code.strip_prefix("Arrow").unwrap_or(&code).to_uppercase(),
        },
    };
    Some(Shortcut { ctrl: m.ctrl, alt: m.alt, shift: m.shift, win: false, key })
}

/// The number of a mod on GameBanana, from its address.
pub fn gb_id(url: &str) -> Option<u64> {
    gamebanana::parse_url(url).filter(|(k, _)| k == "Mod").map(|(_, id)| id)
}

impl App for Shell {
    fn setup(&mut self, ctx: &mut Context) {
        crate::fonts::load(ctx, self.engine.paths(), &self.lang.code);
        self.engine.on_change({
            let waker = ctx.waker();
            move || {
                if let Some(w) = &waker {
                    w.wake();
                }
            }
        });
        // It is nearly always there by now. If not, the window comes first.
        self.engine.wait_for_library(Duration::from_millis(200));
    }

    fn window_created(&mut self, window: &rust_glass::winit::window::Window) {
        self.system.window(window, &self.settings);
    }

    fn takes_keys(&mut self) -> bool {
        !self.engine.is_pressing()
    }

    fn close_requested(&mut self, ctx: &mut Context) -> bool {
        self.close_detail();
        self.system.close(ctx, &self.engine);
        self.engine.leave_queue();
        flairx_core::instance::end_soon();
        true
    }

    fn woken(&mut self, ctx: &mut Context) {
        for path in self.system.take_dropped() {
            self.file_dropped(ctx, &path);
        }
        let recording = self.recording();
        self.system.woken(ctx, &self.engine, recording);
    }

    fn minimized(&mut self, ctx: &mut Context) {
        self.system.minimized(ctx, &self.engine);
    }

    fn file_dropped(&mut self, ctx: &mut Context, path: &Path) {
        // Several files dropped at once come one by one.
        self.drops.dropped.push(path.into());
        self.drops.at = self.system.pointer(ctx);
    }

    fn images_lost(&mut self, _: &mut Context) {
        self.pics.forget();
    }

    fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
        if self.restart.swap(false, Ordering::Relaxed) {
            let started = self.system.update(&self.engine);
            if self.engine.report(started).is_some() {
                flairx_core::instance::end_soon();
                ctx.host_commands.push(HostCommand::Close);
            }
        }
        self.pics.begin(ctx);
        self.take_dropped();
        self.drops.begin();
        while let Ok(reply) = self.replies.1.try_recv() {
            reply(self);
        }
        self.refresh(ctx);
        self.system.configure(self.recording());
        self.keep_panel(ctx);
        let dark = design::is_dark(&self.settings.theme, ctx.window.system_dark);
        design::apply(ctx, &self.settings, dark);
        ctx.theme.trail = design::trail(&self.settings.cursor_trail);
        ctx.theme.dates = self.dates;
        // Everything in the program is about a game, so without one there is
        // only the choice.
        let home = self.home;
        if home && !self.is_busy(ctx) && (ctx.input.take_key(Key::Escape) || ctx.input.back) {
            self.home = false;
            ctx.request_repaint();
        }
        let has_game = self.settings.game().is_some() && !home;
        if !has_game {
            self.close_detail();
            (self.page, self.queue_open) = (Page::Library, false);
            self.drops.dropped.clear();
        }
        let picked = self.system.take_picked(&self.engine);
        if has_game {
            self.take_files(picked, None);
        }
        self.record_hotkey(ctx);
        if !home {
            self.shortcuts(ctx);
            self.back(ctx);
        }
        self.find = None;
        self.keep_settings(ctx);

        let behind = self.system.behind(ctx, &self.settings, dark);
        design::sheet(ctx, behind, self.settings.glass_clarity);
        if !has_game {
            self.window_bar(ctx);
            self.welcome(ctx, ctx.screen.shrink(GAP));
            self.dialogs(ctx);
            return;
        }
        self.arrive(ctx);
        self.rail(ctx);
        let area = Rect { min: vec2(self.rail_width() + 1.0, 0.0), max: ctx.screen.max };
        match self.page {
            Page::Library => self.library_page(ctx, area),
            Page::Browse => self.browse_page(ctx, area),
            Page::Presets => self.presets_page(ctx, area),
            Page::Settings => self.settings_page(ctx, area),
        }
        self.rail_edge(ctx);
        self.sections(ctx, area);
        self.queue_window(ctx);
        self.dialogs(ctx);
        self.carried(ctx);
        self.typing = ctx.ime_area.is_some();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tab_bar_follows_the_page() {
        let mut d = Dock::default();
        let mut go = |by: &[f32]| {
            by.iter().for_each(|b| d.scrolled(*b));
            d.away
        };
        assert!(!go(&[10.0, 10.0]) && go(&[10.0]), "down far enough");
        assert!(go(&[-20.0, 5.0, -20.0]), "a little up and down");
        assert!(!go(&[-15.0]));
    }

    #[test]
    fn shortcuts_are_keys_and_not_signs() {
        let name = |code, plain, shift| {
            let m = Modifiers { shift, ctrl: true, ..Default::default() };
            pressed(&Press { code, plain, repeat: false }, m).map(|s| s.to_string())
        };
        for (code, plain, shift, text) in [
            (KeyCode::Digit1, Some('1'), true, "Ctrl+Shift+1"),
            (KeyCode::Digit1, Some('&'), false, "Ctrl+1"),
            (KeyCode::KeyQ, Some('a'), false, "Ctrl+A"),
            (KeyCode::KeyQ, Some('й'), false, "Ctrl+Q"),
            (KeyCode::Numpad1, Some('1'), false, "Ctrl+NUM1"),
            (KeyCode::BracketRight, Some('+'), false, "Ctrl+PLUS"),
            (KeyCode::Semicolon, Some(';'), false, "Ctrl+;"),
            (KeyCode::ArrowLeft, None, false, "Ctrl+LEFT"),
            (KeyCode::F13, None, false, "Ctrl+F13"),
            (KeyCode::Space, Some(' '), false, "Ctrl+SPACE"),
        ] {
            assert_eq!(name(code, plain, shift).as_deref(), Some(text));
            // The settings give the same shortcut back.
            assert_eq!(Shortcut::parse(text).to_string(), text);
        }
        assert_eq!(name(KeyCode::ShiftLeft, None, true), None);
    }
}
