//! Settings and tools, in one place and grouped by what they are about.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use flairx_core::lang::Lang;
use flairx_core::queue::JobState;
use flairx_core::settings::Settings;
use flairx_core::{Engine, backup, logging, status_keeper};
use rust_glass::input::Key;
use rust_glass::prelude::*;

use crate::bar::BELOW;
use crate::components::{self as c, Lead, Row, setting};
use crate::design::{BESIDE_PAGE, GAP, UNDER};
use crate::dialogs::Dialog;
use crate::later::Later;
use crate::places;
use crate::shell::Shell;

mod admin;
mod advanced;
mod alive;
mod files;
mod general;
mod keys;
mod library;
mod log;
mod online;
mod pictures;
mod web;

use keys::Recording;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    General,
    Library,
    GameBanana,
    Pictures,
    Keys,
    Overlay,
    Web,
    StatusKeeper,
    Backups,
    Log,
    Advanced,
}

pub const TABS: [(Tab, Icon, &str); 11] = [
    (Tab::General, Icon::Sliders, "settings.tab_general"),
    (Tab::Library, Icon::Layers, "common.library"),
    (Tab::GameBanana, Icon::Globe, "common.gamebanana"),
    (Tab::Pictures, Icon::Photo, "common.pictures"),
    (Tab::Keys, Icon::Keyboard, "keys.title"),
    (Tab::Overlay, Icon::Gamepad, "common.overlay"),
    (Tab::Web, Icon::Phone, "panel.title"),
    (Tab::StatusKeeper, Icon::Refresh, "common.status_keeper"),
    (Tab::Backups, Icon::Archive, "backups.title"),
    (Tab::Log, Icon::List, "status_keeper.logs"),
    (Tab::Advanced, Icon::Wrench, "settings.tab_advanced"),
];

#[derive(Default)]
pub struct SettingsPage {
    pub tab: Tab,
    /// To compare with and to go back to.
    defaults: Settings,
    pub recording: Option<Recording>,
    author: String,
    word: String,
    /// What is typed above the categories to mark, while that menu is open.
    category_filter: String,
    picking: bool,
    /// The settings before a slider that is still held was moved.
    before: Option<Arc<Settings>>,
    /// Counts what finished in the background, so it is looked up again.
    done: Arc<AtomicU64>,
    backups: Later<[backup::Generation; 3]>,
    inis: Later<status_keeper::IniBackups>,
    log: Later<Vec<logging::Line>>,
    log_part: log::Part,
    log_search: String,
    log_stamp: u64,
    ini: Later<Option<PathBuf>>,
    root: Later<PathBuf>,
    #[cfg(not(windows))]
    found: Later<flairx_core::proton::Found>,
    screenshots: Later<PathBuf>,
    nets: Later<Vec<flairx_web::Net>>,
    /// The code to pair a device with is on the screen.
    pub shows_code: bool,
    /// Somebody wants the rights of an administrator for the program.
    asks_for_admin: bool,
    /// What is looked for among the settings.
    pub search: String,
    /// The files in `Assets/Logos`, once they were looked for.
    logos: Option<Vec<PathBuf>>,
    /// The page of FlairX, GitHub and GitLab.
    alive: [alive::Alive; 3],
}

impl SettingsPage {
    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    /// Runs something on files in the background.
    fn work<R>(&self, engine: &Engine, f: impl FnOnce(&Engine) -> R + Send + 'static) {
        let (e, done) = (engine.clone(), self.done.clone());
        std::thread::spawn(move || {
            f(&e);
            done.fetch_add(1, Ordering::Relaxed);
            e.wake();
        });
    }

    /// Changes whenever something that writes files has finished.
    fn stamp(&self, engine: &Engine) -> u64 {
        let open = |s: &JobState| matches!(s, JobState::Queued | JobState::Running);
        let finished = engine.queue().jobs().iter().filter(|j| !open(&j.state)).map(|j| j.id + 1).sum::<u64>();
        (finished << 20) + self.done.load(Ordering::Relaxed)
    }
}

impl Shell {
    /// The logo of a service: `NAME.svg` in `Assets/Logos`, or `NAME-dark.svg`
    /// where it is `on_dark`. It is shown as it is. Without one an icon of ours
    /// takes its place.
    pub fn logo(&mut self, ctx: &Context, name: &str, on_dark: bool) -> c::Picture {
        let logos = self.settings_page.logos.get_or_insert_with(|| {
            let dir = std::fs::read_dir(self.engine.paths().assets().join("Logos"));
            dir.into_iter().flatten().flatten().map(|e| e.path()).collect()
        });
        let find = |name: &str| logos.iter().find(|p| p.file_name().is_some_and(|f| f.eq_ignore_ascii_case(name)));
        let dark = on_dark.then(|| find(&format!("{name}-dark.svg"))).flatten();
        let file = dark.or_else(|| find(&format!("{name}.svg")))?.clone();
        // As large as the icon of a button, so it is sharp.
        self.pics.file(ctx, &file, (17.0 * ctx.pixels_per_point).ceil() as u32)
    }

    pub fn settings_page(&mut self, ctx: &mut Context, area: Rect) {
        let lang = self.lang.clone();
        let body = Rect { min: vec2(area.min.x + GAP, 0.0), max: vec2(area.max.x - GAP, area.max.y) };
        region(ctx, "settings-body", body, |ui| {
            let searches = !self.settings_page.search.trim().is_empty();
            let tab = TABS.iter().find(|(t, ..)| *t == self.settings_page.tab).map_or("", |t| t.2);
            let id = if searches { "found-settings" } else { tab };
            let width = (ui.available_width() - 20.0).min(860.0);
            let left = ((ui.available_width() - 20.0 - width) * 0.5).max(0.0);
            let scroll = ScrollArea::new().id(id).insets(BELOW - 6.0, UNDER).fade(0.0, 24.0).bar_inset(BESIDE_PAGE);
            places::scroll_to_found(ui, id);
            scroll.show(ui, |ui| ui.horizontal(|ui| {
                ui.space(left);
                ui.vertical(width, |ui| if searches { self.found_settings(ui) } else { self.settings_tab(ui, &lang) });
            }));
        });
        let tab = TABS.iter().find(|(t, ..)| *t == self.settings_page.tab).map_or("", |t| t.2);
        let title = format!("{} · {}", lang.get("common.settings"), lang.get(tab));
        self.bar(ctx, |s, ui, r| {
            let search = (r.width() * 0.40).clamp(160.0, 320.0);
            c::headline(ui, Rect { min: r.min, max: vec2(r.max.x - search - 14.0, r.max.y) }, &title, None);
            let field = Rect { min: vec2(r.max.x - search, r.min.y + 6.0), max: r.max - vec2(0.0, 6.0) };
            ui.row_in_rect("search", field, |ui| {
                let hint = lang.get("settings.search_settings");
                let edited = ui.add(TextEdit::new(&mut s.settings_page.search).hint(hint).search().width(search));
                s.find = Some(edited.id);
                if edited.focused && ui.ctx.input.key(Key::Escape) {
                    s.settings_page.search.clear();
                }
            });
        });
    }

    fn settings_tab(&mut self, ui: &mut Ui, lang: &Lang) {
        let mut s = (*self.settings).clone();
        match self.settings_page.tab {
            Tab::General => self.general_tab(ui, &mut s, lang),
            Tab::Library => self.library_tab(ui, &mut s, lang),
            Tab::GameBanana => self.gamebanana_tab(ui, &mut s, lang),
            Tab::Pictures => self.pictures_tab(ui, &mut s, lang),
            Tab::Keys => self.keys_tab(ui, &mut s, lang),
            Tab::Overlay => self.overlay_tab(ui, &mut s, lang),
            Tab::Web => self.web_tab(ui, &mut s, lang),
            Tab::StatusKeeper => self.status_tab(ui, &mut s, lang),
            Tab::Backups => self.backups_tab(ui, lang),
            Tab::Log => self.log_tab(ui, &mut s, lang),
            Tab::Advanced => self.advanced_tab(ui, lang),
        }
        self.take_settings(ui.ctx, s);
        if std::mem::take(&mut self.settings_page.asks_for_admin) {
            self.ask_for_admin(lang);
        }
    }

    /// Pages edit a copy; this is the one place that saves it. While a
    /// slider is held the change only shows, and is saved once it is let go.
    pub fn take_settings(&mut self, ctx: &Context, s: Settings) {
        if s != *self.settings {
            self.settings_page.before.get_or_insert_with(|| self.settings.clone());
            self.settings = Arc::new(s);
        }
        self.keep_settings(ctx);
    }

    /// Saves what only showed so far, once nothing is held any more.
    pub fn keep_settings(&mut self, ctx: &Context) {
        if !ctx.any_active()
            && let Some(before) = self.settings_page.before.take()
        {
            let after = self.settings.clone();
            self.engine.edit(|now| now.merge(&before, &after));
        }
    }

    pub fn settings_nav(&mut self, ui: &mut Ui) {
        let lang = self.lang.clone();
        ScrollArea::new().id("settings-nav").fade(4.0, 14.0).show(ui, |ui| {
            ui.spacing = 2.0;
            for (tab, icon, key) in TABS {
                let row = Row::new(Lead::Icon(icon), lang.get(key)).selected("settings", self.settings_page.tab == tab);
                if row.show(ui).0.clicked {
                    self.settings_page.tab = tab;
                    self.settings_page.search.clear();
                    self.settings_page.recording = None;
                    self.settings_page.shows_code = false;
                }
            }
            ui.space(14.0);
            if Row::new(Lead::Icon(Icon::Info), lang.get("settings.about")).show(ui).0.clicked {
                self.ask(Dialog::About);
            }
        });
    }
}

/// The key of the text for one of the values a setting can have. Without a
/// `prefix` the value is a name that reads the same in every language.
fn text_of(prefix: &str, value: &str) -> String {
    if prefix.is_empty() { value.to_owned() } else { format!("{prefix}{}", value.to_lowercase()) }
}

/// Picks one of `values`; texts are `prefix` + value.
fn choice(ui: &mut Ui, l: &Lang, title: &str, about: &str, values: &[&str], prefix: &str, value: &mut String) {
    let keys: Vec<String> = values.iter().map(|v| text_of(prefix, v)).collect();
    let names: Vec<&str> = keys.iter().map(|k| l.get(k)).collect();
    let mut at = values.iter().position(|v| v.eq_ignore_ascii_case(value)).unwrap_or(0);
    let about = if about.is_empty() { "" } else { l.get(about) };
    setting(ui, l.get(title), about, |ui| {
        if ComboBox::new(&mut at, &names).width(220.0).show(ui) {
            *value = values[at].to_owned();
        }
    });
}

/// The same with all of them in sight.
fn segments<const N: usize>(ui: &mut Ui, l: &Lang, title: &str, values: [&str; N], prefix: &str, value: &mut String) {
    let keys = values.map(|v| text_of(prefix, v));
    let names = keys.each_ref().map(|k| l.get(k));
    let mut at = values.iter().position(|v| v.eq_ignore_ascii_case(value)).unwrap_or(0);
    setting(ui, l.get(title), "", |ui| {
        if ui.add(Segmented::new(&mut at, &names).fit().width(300.0)).changed() {
            *value = values[at].to_owned();
        }
    });
}

/// A slider with its value, written as `text`, beside it.
fn number(ui: &mut Ui, v: &mut i32, min: i32, max: i32, text: &str) {
    let mut f = *v as f32;
    let tint = ui.ctx.theme.accent;
    ui.secondary(text);
    ui.add(Slider::new(&mut f, min as f32..=max as f32).width(220.0).tint(tint));
    *v = f.round() as i32;
}

/// A setting that is a button. True when it was clicked.
fn action(ui: &mut Ui, title: &str, about: &str, icon: Icon, label: &str) -> bool {
    let mut hit = false;
    setting(ui, title, about, |ui| hit = ui.add(Button::new(label).icon(icon)).clicked());
    hit
}

/// The small button that takes a change back.
fn restore(ui: &mut Ui, l: &Lang) -> bool {
    ui.icon_button(Icon::Backward).on_hover_text(ui, l.get("common.restore_default")).clicked()
}
