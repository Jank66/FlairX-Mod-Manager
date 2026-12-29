//! One mod: pictures, data, hotkeys.

use std::path::{Path, PathBuf};

use chrono::Datelike;
use flairx_core::lang::Lang;
use flairx_core::library::{self, Mod};
use flairx_core::modjson::{self, ModJson};
use flairx_core::{Engine, hotkeys};
use rust_glass::input::{Key, KeyCode, Modifiers, Press};
use rust_glass::prelude::*;

use crate::browse::size;
use crate::components as c;
use crate::design::{self, CORNER};
use crate::shell::{Shell, gb_id};
use crate::stage::{self, Look};
use crate::system::{PadRecorder, Pick};

pub struct Detail {
    pub path: PathBuf,
    previews: Vec<PathBuf>,
    look: Look,
    viewer: bool,
    /// Author, version, address, checked, updated: as typed.
    fields: [String; 5],
    saved: [String; 5],
    note: String,
    note_saved: String,
    hotkeys: Vec<HotkeyLine>,
    recording: Option<Recording>,
}

/// A hotkey as the page shows it.
struct HotkeyLine {
    id: String,
    key: String,
    about: String,
    /// The folder inside the mod, if its hotkeys are in several.
    folder: String,
    star: bool,
    /// Not as the mod came.
    changed: bool,
}

/// A hotkey that gets the keys that are pressed.
struct Recording {
    id: String,
    keys: String,
    pad: Option<PadRecorder>,
}

const FIELDS: [&str; 5] = ["author", "version", "url", "dateChecked", "dateUpdated"];

/// The hotkeys of the mod in `dir`, folder by folder, favorites first.
fn hotkey_lines(dir: &Path, stars: &[String]) -> Vec<HotkeyLine> {
    let all = hotkeys::load(dir);
    let stars = hotkeys::favorites(stars, &all.hotkeys);
    let folders = all.hotkeys.iter().any(|h| h.folder() != all.hotkeys[0].folder());
    let mut lines: Vec<HotkeyLine> = hotkeys::ids(&all.hotkeys)
        .into_iter()
        .zip(&all.hotkeys)
        .map(|(id, h)| HotkeyLine {
            star: stars.contains(&id),
            changed: all.default(&id).is_some_and(|d| d.key != h.key),
            key: h.key.clone(),
            about: h.description.clone(),
            folder: if folders { h.folder().into() } else { String::new() },
            id,
        })
        .collect();
    lines.sort_by(|a, b| (&a.folder, !a.star).cmp(&(&b.folder, !b.star)));
    lines
}

/// `CTRL+SHIFT+A` for a pressed key.
fn pressed(p: Press, m: Modifiers) -> Option<String> {
    let key = hotkeys::pressed(&format!("{:?}", p.code), p.plain)?;
    let held = [(m.ctrl, "CTRL+"), (m.shift, "SHIFT+"), (m.alt, "ALT+")];
    Some(held.into_iter().filter(|(on, _)| *on).map(|(_, name)| name).collect::<String>() + &key)
}

impl Detail {
    pub fn new(path: &Path, engine: &Engine) -> Self {
        let mut d = Self {
            path: path.into(),
            previews: Vec::new(),
            look: Look::default(),
            viewer: false,
            fields: Default::default(),
            saved: Default::default(),
            note: String::new(),
            note_saved: String::new(),
            hotkeys: Vec::new(),
            recording: None,
        };
        d.refresh(engine);
        d
    }

    /// Follows the mod after a change; false when it is gone.
    pub fn refresh(&mut self, engine: &Engine) -> bool {
        self.path = engine.now_at(&self.path);
        if !engine.library().mods.iter().any(|m| m.path == self.path) {
            return false;
        }
        self.previews = library::previews(&self.path);
        let Ok(j) = ModJson::load(&self.path) else { return true };
        self.hotkeys = hotkey_lines(&self.path, &j.favorite_hotkeys());
        let now = FIELDS.map(|f| match j.text(f) {
            date if f.starts_with("date") => {
                modjson::parse_date(date).map_or_else(String::new, |d| d.format("%Y-%m-%d").to_string())
            }
            text => text.into(),
        });
        for ((field, saved), now) in self.fields.iter_mut().zip(&self.saved).zip(&now) {
            // Keep what is being typed.
            if field == saved {
                field.clone_from(now);
            }
        }
        self.saved = now;
        let note = j.text("note");
        if self.note == self.note_saved {
            self.note = note.into();
        }
        self.note_saved = note.into();
        true
    }

    /// Writes a field that was changed. A date that is none goes back to what
    /// it was.
    fn commit(&mut self, i: usize, engine: &Engine) {
        let (field, saved) = (&mut self.fields[i], &mut self.saved[i]);
        if field == saved {
            return;
        }
        if FIELDS[i].starts_with("date") && !field.is_empty() && modjson::parse_date(field).is_none() {
            field.clone_from(saved);
            return;
        }
        saved.clone_from(field);
        let value = field.clone();
        engine.report(engine.edit_mod(&self.path, |j| {
            j.set(FIELDS[i], value);
            if FIELDS[i] == "url" {
                // Another page: the next check looks at it.
                j.set_gone(false);
            }
        }));
    }

    fn commit_note(&mut self, engine: &Engine) {
        if self.note != self.note_saved {
            self.note_saved.clone_from(&self.note);
            let note = self.note.trim().to_owned();
            engine.report(engine.edit_mod(&self.path, |j| j.set("note", note)));
        }
    }

    /// True if the large view was open.
    pub fn close_viewer(&mut self) -> bool {
        std::mem::take(&mut self.viewer)
    }

    pub fn is_recording(&self) -> bool {
        self.recording.is_some()
    }
}

/// The picture of a mod, which flies from its tile onto the stage.
pub fn cover_key(m: &Mod) -> Id {
    Id::new(("cover", m.key()))
}

/// A button with a calendar for the date in `field`, which is empty or as
/// typed. True while it is open.
fn calendar(ui: &mut Ui, lang: &Lang, field: &mut String) -> bool {
    let button = ui.icon_button(Icon::Calendar).on_hover_text(ui, lang.get("mod.pick_date"));
    let id = button.id.with("calendar");
    if button.clicked {
        ui.ctx.toggle_popup(id);
    }
    let day = |text: &str| modjson::parse_date(text).map(|d| Date::new(d.year(), d.month(), d.day()));
    let now = modjson::today();
    let today = day(&now).unwrap_or(Date::new(2026, 1, 1));
    let mut done = false;
    let from = PopupFrom::Fill { rect: button.rect, corner: Corner::Circular(CORNER) };
    popup_from(ui.ctx, id, from, 300.0, |ui| {
        let mut date = day(field).unwrap_or(today);
        ui.padded(vec2(8.0, 4.0), |ui| {
            let picked = ui.add(DatePicker::new(&mut date).today(today).years(2000..=today.year + 1));
            if picked.changed || picked.clicked {
                *field = format!("{:04}-{:02}-{:02}", date.year, date.month, date.day);
            }
            // A click on a day is the choice. The wheels and keys go on.
            done |= picked.clicked;
            ui.space(6.0);
            let w = ui.available_width();
            if ui.add(Button::new(lang.get("mod.set_today")).width(w)).clicked() {
                field.clone_from(&now);
                done = true;
            }
        });
    });
    if done {
        ui.ctx.set_popup(id, false);
    }
    ui.ctx.popup_open(id)
}

/// What a click on the page does once the page is drawn.
enum After {
    Close,
    /// To the next mod of the list, or the one before.
    Go(bool),
    Toggle,
    Delete,
    /// Shows where the mod is from.
    Address,
    /// Installs the mod again from GameBanana.
    Update(u64),
}

/// The id of the plus beside the small pictures.
pub const ADD_PICTURES: &str = "add pictures";

impl Shell {
    /// The page of the open mod, over the grid in `area`.
    pub fn detail_page(&mut self, ctx: &mut Context, area: Rect) {
        let mod_of = |s: &Self, d: &Detail| s.library.mods.iter().find(|m| m.path == d.path).cloned();
        let open = self.detail.take().and_then(|d| mod_of(self, &d).map(|m| (d, m)));
        let Some((mut d, m)) = open else {
            // The pane alone goes back into the tile.
            stage::page(ctx, "detail", area, self.origin, false, |_, _, _| {});
            return;
        };
        let after = stage::page(ctx, "detail", area, self.origin, true, |ui, pictures, side| {
            // First what takes keys, then the stage, which wants the arrows.
            let after = ui.in_rect("side", side, |ui| self.detail_content(ui, &mut d, &m));
            self.gallery(ui, pictures, &mut d, &m);
            after
        });
        let (files, pics) = (&d.previews, &mut self.pics);
        stage::viewer(ctx, &mut d.viewer, files.len(), &mut d.look, &mut |ctx, n, max| pics.file(ctx, &files[n], max));
        self.detail = Some(d);
        match after.flatten() {
            Some(After::Close) => self.close_detail(),
            Some(After::Go(next)) => self.step(&m.path, next),
            Some(After::Toggle) => self.toggle(&m.path, ctx.input.modifiers.shift),
            Some(After::Delete) => self.delete_mod(&m),
            Some(After::Address) => self.open_address(&m.url, &m.path),
            Some(After::Update(id)) => self.install(id, &m.name, Some(&m.path)),
            None => {}
        }
    }

    /// Opens the mod after or before `path` on the page below.
    fn step(&mut self, path: &std::path::Path, next: bool) {
        let list = self.listed();
        let library = self.library.clone();
        let mods = &library.mods;
        let Some(at) = list.iter().position(|i| mods[*i].path == path) else { return };
        let to = if next { at + 1 } else { at + list.len() - 1 } % list.len();
        // It closes to wherever its tile is, if that can be seen.
        self.open_mod(&mods[list[to]].path, Rect::NOTHING);
    }

    /// Closes the page. What was typed last is saved, and a capture that
    /// could not be seen any more ends with the pictures it has.
    pub fn close_detail(&mut self) {
        if let Some(mut d) = self.detail.take() {
            (0..FIELDS.len()).for_each(|i| d.commit(i, &self.engine));
            d.commit_note(&self.engine);
            self.engine.end_capture(true);
        }
    }

    /// While a hotkey is recorded every key goes to it, before anything else
    /// can react to one.
    pub fn record_hotkey(&mut self, ctx: &mut Context) {
        let Some(d) = &mut self.detail else { return };
        let Some(r) = &mut d.recording else { return };
        ctx.input.keys.clear();
        ctx.input.text.clear();
        let presses = std::mem::take(&mut ctx.input.presses);
        for (p, m) in presses.into_iter().filter(|(p, _)| !p.repeat) {
            if p.code == KeyCode::Escape {
                d.recording = None;
                return;
            }
            r.keys = pressed(p, m).unwrap_or(std::mem::take(&mut r.keys));
        }
        if let Some(keys) = r.pad.as_mut().and_then(PadRecorder::poll) {
            r.keys = keys;
        }
    }

    fn detail_content(&mut self, ui: &mut Ui, d: &mut Detail, m: &Mod) -> Option<After> {
        let lang = self.lang.clone();
        let mut after = self.detail_title(ui, m);
        let dim = ui.surface.secondary_color();
        let room = if m.size > 0 { format!("{}  ·  {}", m.category, size(m.size)) } else { m.category.clone() };
        c::line(ui, &room, TextStyle::new(12.5), dim);
        after = self.detail_actions(ui, m).or(after);
        ScrollArea::new().id("detail").fade(6.0, 16.0).bar_inset(-10.0).show(ui, |ui| {
            self.capture_note(ui, m);
            c::block(ui, lang.get("mod.details"), |ui| self.fields(ui, d, m));
            c::block(ui, lang.get("mod.own_words"), |ui| self.own_words(ui, d, m));
            self.hotkey_list(ui, d);
            ui.space(12.0);
        });
        after
    }

    /// The name, and the way to the mods beside it.
    fn detail_title(&mut self, ui: &mut Ui, m: &Mod) -> Option<After> {
        let w = ui.available_width();
        let mut after = None;
        ui.horizontal(|ui| {
            let style = TextStyle::new(18.0).weight(Weight::Bold);
            let title = c::fit(ui, &m.name, &style, w - 118.0);
            let color = ui.surface.text_color();
            ui.styled_text(&title, style, color);
            ui.horizontal_right(|ui| {
                ui.spacing = 6.0;
                let mut key = |ui: &mut Ui, icon: Icon, label: &str, then: After| {
                    if ui.add(Button::icon_only(icon).small()).on_hover_text(ui, label).clicked {
                        after = Some(then);
                    }
                };
                key(ui, Icon::ChevronLeft, self.lang.get("mod.mod_before"), After::Go(false));
                key(ui, Icon::ChevronRight, self.lang.get("mod.mod_next"), After::Go(true));
                key(ui, Icon::Close, self.lang.get("common.close"), After::Close);
            });
        });
        if ui.ctx.ime_area.is_none() {
            if ui.ctx.input.take_key(Key::PageDown) {
                after = Some(After::Go(true));
            }
            if ui.ctx.input.take_key(Key::PageUp) {
                after = Some(After::Go(false));
            }
        }
        after
    }

    /// The switch, the update, and what can be done with the folder.
    fn detail_actions(&mut self, ui: &mut Ui, m: &Mod) -> Option<After> {
        let lang = self.lang.clone();
        let w = ui.available_width();
        let gb = gb_id(&m.url);
        let mut items = vec![
            (Icon::Folder, lang.get("common.open_folder")),
            (Icon::Globe, lang.get("mod.open_url")),
            (Icon::Trash, lang.get("common.delete")),
        ];
        if gb.is_some() && !m.outdated && !m.gone {
            items.insert(2, (Icon::Download, lang.get("mod.update_mod")));
        }
        let mut after = None;
        ui.horizontal(|ui| {
            ui.spacing = 8.0;
            let key = if m.active { "common.deactivate" } else { "common.activate" };
            let b = Button::new(lang.get(key)).icon(Icon::Power).width(w - items.len() as f32 * 42.0 - 50.0);
            if ui.add(if m.active { b } else { b.prominent() }).clicked() {
                after = Some(After::Toggle);
            }
            if ui.add(Button::icon_only(Icon::Star).selected(m.favorite)).clicked() {
                self.engine.toggle_favorite_mod(m);
            }
            match ButtonGroup::new(&items).show(ui) {
                Some(0) => self.open_path(&m.path),
                Some(1) => after = Some(After::Address),
                Some(i) if i + 1 == items.len() => after = Some(After::Delete),
                Some(_) => after = gb.map(After::Update),
                None => {}
            }
        });
        // A new version is worth more than a small key.
        if let Some(id) = gb.filter(|_| m.outdated)
            && ui.add(Button::new(lang.get("mod.update_mod")).icon(Icon::Download).width(w).prominent()).clicked()
        {
            after = Some(After::Update(id));
        }
        if m.gone {
            ui.caption(lang.get("errors.mod_gone"));
        }
        after
    }

    /// The pictures of the mod. What can be done with them is in the row
    /// below, so nothing covers the picture.
    fn gallery(&mut self, ui: &mut Ui, r: Rect, d: &mut Detail, m: &Mod) {
        let lang = self.lang.clone();
        let (view, row) = stage::split(r);
        let count = d.previews.len();
        if count == 0 {
            let fill = ui.surface.fill_color();
            ui.painter().fill(view, Corner::Circular(CORNER), fill);
            let middle = Rect::from_center_size(view.center(), vec2(view.width() - 40.0, 160.0));
            ui.in_rect("no-picture", middle, |ui| c::empty(ui, Icon::Photo, lang.get("mod.drop_pictures")));
        } else {
            let keys = [
                (Icon::Crop, lang.get("categories.regenerate_thumbnails")),
                (Icon::Trash, lang.get("common.delete")),
                (Icon::External, lang.get("common.full_screen")),
            ];
            let (files, pics) = (&d.previews, &mut self.pics);
            let mut load = |ctx: &Context, n: usize, max: u32| pics.file(ctx, &files[n], max);
            stage::stage(ui, view, cover_key(m), count, &mut d.look, &mut load);
            let strip = Rect {
                min: vec2(row.min.x + stage::keys_width(1), row.min.y),
                max: vec2(row.max.x - stage::keys_width(keys.len()), row.max.y),
            };
            stage::film(ui, strip, count, &mut d.look, &mut load);
            match stage::row_keys(ui, row, &keys) {
                Some(0) => self.engine.remake_tiles(&m.path, false),
                Some(1) => {
                    let file = d.previews[d.look.at.min(count - 1)].clone();
                    let text = lang.format("mod.delete_preview_ask", &[&flairx_core::fsx::name_of(&file)]);
                    self.confirm(lang.get("mod.delete_preview"), text, lang.get("common.delete"), move |s| {
                        s.spawn(move |e| e.report(e.delete_preview(&file)));
                    });
                }
                Some(_) => d.viewer = true,
                None => {}
            }
        }
        self.add_pictures(ui, row, m);
    }

    /// The plus at the left end of the row. Its drops rise with their names, so
    /// they leave the small pictures alone.
    fn add_pictures(&mut self, ui: &mut Ui, row: Rect, m: &Mod) {
        let lang = self.lang.clone();
        let mut items = vec![(Icon::Folder, design::OPEN), (Icon::Camera, design::NEW)];
        let mut labels = vec![lang.get("mod.add_pictures"), lang.get("mod.capture_screenshot")];
        if gb_id(&m.url).is_some() {
            items.push((Icon::Download, design::GET));
            labels.push(lang.get("mod.download_previews"));
        }
        let home = row.center().y + stage::KEY * 0.5;
        let high = stage::KEY * (1.0 + 1.23 * items.len() as f32);
        let place = Rect { min: vec2(row.min.x, home - high), max: vec2(row.max.x, home) };
        let split = SplitButton::new(Icon::Plus, &items).labels(&labels).size(stage::KEY).material(design::DROP);
        let split = split.upward().id(Id::new(ADD_PICTURES));
        match ui.in_rect("add", place, |ui| split.show(ui)) {
            Some(0) => self.system.pick(Pick::Pictures(m.path.clone())),
            Some(1) => self.engine.capture_into(&m.path),
            Some(_) => self.fetch_pictures(&m.path),
            None => {}
        }
    }

    /// While screenshots are taken for the mod.
    fn capture_note(&mut self, ui: &mut Ui, m: &Mod) {
        let Some(n) = self.engine.capture_count(&m.path) else { return };
        let lang = self.lang.clone();
        ui.caption(lang.get("mod.capture_waits"));
        let done = format!("{}  {n}", lang.get("mod.capture_finish"));
        ui.horizontal(|ui| {
            let w = ui.available_width();
            if ui.add(Button::new(&done).icon(Icon::Camera).width(w - 42.0).prominent()).clicked() {
                self.engine.end_capture(true);
            }
            if ui.add(Button::icon_only(Icon::Close)).on_hover_text(ui, lang.get("common.cancel")).clicked {
                self.engine.end_capture(false);
            }
        });
    }

    fn fields(&mut self, ui: &mut Ui, d: &mut Detail, m: &Mod) {
        let lang = self.lang.clone();
        let names = [
            lang.get("mod.author"),
            lang.get("common.version"),
            lang.get("mod.url"),
            lang.get("library.col_checked"),
            lang.get("library.col_updated"),
        ];
        let w = ui.available_width();
        for (i, name) in names.into_iter().enumerate() {
            let is_date = i >= 3;
            ui.horizontal(|ui| {
                let s = TextStyle::new(12.5);
                let dim = ui.surface.secondary_color();
                let r = ui.allocate(vec2(92.0, 40.0));
                let name = c::fit(ui, name.trim_end_matches(':'), &s, 88.0);
                c::text_at(ui, r.min + vec2(0.0, 12.0), &name, s, dim);
                ui.spacing = 6.0;
                let width = w - 98.0 - if is_date { 42.0 } else { 0.0 };
                let hint = if is_date { "YYYY-MM-DD" } else { "" };
                let edit = ui.add(TextEdit::new(&mut d.fields[i]).hint(hint).width(width));
                let open = is_date && calendar(ui, &lang, &mut d.fields[i]);
                // Not every month that a wheel passes.
                if !open && !edit.focused || ui.ctx.input.key(Key::Enter) {
                    d.commit(i, &self.engine);
                }
            });
        }
        let flag = |ui: &mut Ui, key: &'static str, title: &str, about: &str, now: bool| {
            let mut on = now;
            if c::switch(ui, title, about, &mut on) {
                self.engine.report(self.engine.edit_mod(&m.path, |j| j.set(key, on)));
            }
        };
        flag(ui, "statusKeeperSync", lang.get("mod.status_keeper_sync"), "", m.status_sync);
        flag(ui, "isNSFW", lang.get("common.nsfw"), "", m.nsfw);
        flag(ui, "modBroken", lang.get("mod.broken"), "", m.broken);
    }

    /// Tags and a note of the user.
    fn own_words(&mut self, ui: &mut Ui, d: &mut Detail, m: &Mod) {
        let lang = self.lang.clone();
        ui.space(4.0);
        if let Some(i) = c::chips(ui, &m.tags) {
            self.tag(std::slice::from_ref(&m.path), &m.tags[i], false);
        }
        if ui.add(Button::new(lang.get("mod.add_tag")).icon(Icon::Tag).small()).clicked() {
            self.ask_tags(&m.path);
        }
        ui.space(8.0);
        let w = ui.available_width();
        let edit = ui.add(TextEdit::new(&mut d.note).hint(lang.get("common.note")).rows(3).width(w));
        if !edit.focused {
            d.commit_note(&self.engine);
        }
        ui.space(4.0);
    }

    fn hotkey_list(&mut self, ui: &mut Ui, d: &mut Detail) {
        if d.hotkeys.is_empty() {
            return;
        }
        let lang = self.lang.clone();
        c::block(ui, lang.get("mod.hotkeys").trim_end_matches(':'), |ui| {
            let mut folder = "";
            for h in &d.hotkeys {
                if h.folder != folder {
                    folder = &h.folder;
                    c::group_label(ui, folder);
                }
                c::setting(ui, &h.about, "", |ui| {
                    ui.spacing = 6.0;
                    if d.recording.as_ref().is_some_and(|r| r.id == h.id) {
                        self.hotkey_recorder(ui, &d.path, &mut d.recording);
                    } else {
                        self.hotkey_keys(ui, &d.path, h, &mut d.recording);
                    }
                });
            }
            if d.hotkeys.iter().any(|h| h.changed) {
                ui.space(4.0);
                let b = Button::new(lang.get("mod.restore_default_hotkeys")).icon(Icon::Refresh).small();
                if ui.horizontal_right(|ui| ui.add(b).clicked()) {
                    self.set_hotkey(&d.path, None, None);
                }
            }
        });
    }

    /// The key, which is clicked to change it, and what else can be done.
    fn hotkey_keys(&mut self, ui: &mut Ui, path: &Path, h: &HotkeyLine, recording: &mut Option<Recording>) {
        let lang = self.lang.clone();
        let star = Button::icon_only(Icon::Star).small().selected(h.star);
        if c::key_button(ui, &h.key).on_hover_text(ui, lang.get("mod.edit_hotkey")).clicked {
            *recording = Some(Recording { id: h.id.clone(), keys: String::new(), pad: None });
        }
        if ui.add(star).on_hover_text(ui, c::star_label(&lang, h.star)).clicked {
            let (path, id, on) = (path.to_path_buf(), h.id.clone(), !h.star);
            self.spawn(move |e| e.report(e.star_hotkey(&path, &id, on)));
        }
        let restore = "mod.restore_default_hotkey";
        if h.changed && ui.add(Button::icon_only(Icon::Refresh).small()).on_hover_text(ui, lang.get(restore)).clicked {
            self.set_hotkey(path, Some(&h.id), None);
        }
    }

    /// What was pressed so far, to take it or leave it.
    fn hotkey_recorder(&mut self, ui: &mut Ui, path: &Path, recording: &mut Option<Recording>) {
        let lang = self.lang.clone();
        let Some(r) = recording else { return };
        c::keycap(ui, if r.keys.is_empty() { lang.get("common.press_keys") } else { &r.keys });
        let pad = Button::icon_only(Icon::Gamepad).small().selected(r.pad.is_some());
        if ui.add(pad).on_hover_text(ui, lang.get("mod.record_hotkey")).clicked {
            r.pad = if r.pad.is_some() { None } else { Some(PadRecorder::start(ui.ctx.waker())) };
        }
        let save = Button::icon_only(Icon::Check).small();
        let save = if r.keys.is_empty() { save } else { save.prominent() };
        let save = ui.add(save).on_hover_text(ui, lang.get("mod.save_hotkey")).clicked;
        let cancel = ui.add(Button::icon_only(Icon::Close).small()).on_hover_text(ui, lang.get("common.cancel")).clicked;
        if save && !r.keys.is_empty() {
            self.set_hotkey(path, Some(&r.id), Some(&r.keys));
        }
        if save || cancel {
            *recording = None;
        }
    }

    /// Without `keys` it goes back to what the mod came with, without `id`
    /// every hotkey does.
    fn set_hotkey(&self, path: &Path, id: Option<&str>, keys: Option<&str>) {
        let (path, id, keys) = (path.to_path_buf(), id.map(str::to_owned), keys.map(str::to_owned));
        self.spawn(move |e| e.report(e.set_hotkey(&path, id.as_deref(), keys.as_deref())));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pressed_key_with_what_is_held() {
        let one = Press { code: KeyCode::Digit1, plain: Some('1'), repeat: false };
        let held = Modifiers { ctrl: true, shift: true, ..Default::default() };
        assert_eq!(pressed(one, held).as_deref(), Some("CTRL+SHIFT+1"));
        assert_eq!(pressed(Press { code: KeyCode::ShiftLeft, plain: None, ..one }, held), None);
        assert_eq!(pressed(Press { code: KeyCode::NumpadAdd, plain: Some('+'), ..one }, held).as_deref(), Some("CTRL+SHIFT+NUM +"));
    }

    #[test]
    fn hotkeys_go_by_folder_and_favorites_come_first() {
        let t = tempfile::tempdir().expect("a folder");
        let ini = |file: &str, text: &str| {
            flairx_core::fsx::write_atomic(&t.path().join(file), text).expect("written");
        };
        ini("a/x.ini", "[KeyHat]\nkey = h\n[KeyCoat]\nkey = c\n");
        ini("b/x.ini", "[KeyHat]\nkey = h\n");
        hotkeys::detect(t.path()).expect("read");
        hotkeys::change(t.path(), "b/x.ini|keyhat|key", "J").expect("changed");
        let lines = hotkey_lines(t.path(), &["a/x.ini|keycoat|key".into()]);
        let shown: Vec<_> = lines.iter().map(|l| (&*l.folder, &*l.key, l.star, l.changed)).collect();
        assert_eq!(shown, [("a", "C", true, false), ("a", "H", false, false), ("b", "J", false, true)]);
    }
}
