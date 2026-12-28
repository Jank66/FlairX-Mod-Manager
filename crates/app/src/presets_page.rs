//! Presets: the list in the rail, and on the page the mods of the one that is
//! chosen.

use std::collections::HashSet;
use std::sync::Arc;

use flairx_core::library::Mod;
use flairx_core::{NoticeKind, fsx};
use rust_glass::input::Key;
use rust_glass::prelude::*;

use crate::library_page::under_page;
use crate::bar::BELOW;
use crate::components::{self as c, Lead, Options, ROW, Row};
use crate::shell::Shell;
use crate::system::Pick;

const LIST: &str = "presets";

/// A saved preset, as far as the interface has to know.
pub struct Preset {
    pub name: String,
    /// The mods it switches on, as indices into the library, without hidden ones.
    pub mods: Arc<[usize]>,
    /// How many it names. Some may be gone.
    pub count: usize,
    /// The library is that way now.
    pub in_effect: bool,
}

impl Shell {
    /// Reads the presets again after something changed.
    fn read_presets(&mut self) {
        if self.presets.is_some() {
            return;
        }
        let mods: Vec<String> = self.library.mods.iter().map(|m| m.key()).collect();
        let hide = self.settings.hide_nsfw_mods;
        let hides = |m: &Mod| hide && m.nsfw;
        let list: Vec<Preset> = self
            .engine
            .presets()
            .into_iter()
            .map(|name| {
                let (keys, in_effect) = self.engine.preset(&name);
                let count = keys.len();
                let on: HashSet<String> = keys.into_iter().collect();
                let mods = (0..mods.len()).filter(|i| on.contains(&mods[*i]) && !hides(&self.library.mods[*i])).collect();
                Preset { name, mods, count, in_effect }
            })
            .collect();
        if !list.iter().any(|p| p.name == self.preset) {
            let first = list.iter().find(|p| p.in_effect).or(list.first());
            self.preset = first.map_or_else(String::new, |p| p.name.clone());
        }
        self.presets = Some(list.into());
    }

    /// The preset that is chosen.
    pub fn preset(&mut self) -> Option<(Arc<[Preset]>, usize)> {
        self.read_presets();
        let list = self.presets.clone()?;
        let at = list.iter().position(|p| p.name == self.preset)?;
        Some((list, at))
    }

    /// A field to save what is on now, and what was saved.
    pub fn preset_list(&mut self, ui: &mut Ui) {
        let lang = self.lang.clone();
        self.read_presets();
        let list = self.presets.clone().unwrap_or_default();
        let w = ui.available_width();
        ui.horizontal(|ui| {
            ui.spacing = 6.0;
            let hint = lang.get("presets.new_preset");
            let edit = ui.add(TextEdit::new(&mut self.preset_name).hint(hint).width(w - 40.0));
            let enter = edit.focused && ui.ctx.input.key(Key::Enter);
            let named = !self.preset_name.trim().is_empty();
            let b = Button::icon_only(Icon::Plus);
            let save = ui.add(if named { b.prominent() } else { b });
            if (save.on_hover_text(ui, lang.get("presets.save_preset")).clicked || enter) && named {
                let name = std::mem::take(&mut self.preset_name).trim().to_owned();
                // One of that name is not replaced without a question.
                match list.iter().find(|p| fsx::eq_ci(&p.name, &name)) {
                    Some(p) => self.overwrite_preset(&p.name),
                    None => self.save_preset(&name),
                }
            }
        });
        ui.space(6.0);
        if Row::new(Lead::Icon(Icon::Power), lang.get("presets.all_off")).show(ui).0.clicked {
            self.deactivate_all();
        }
        if Row::new(Lead::Icon(Icon::Import), lang.get("presets.get")).show(ui).0.clicked {
            self.system.pick(Pick::Preset);
        }
        let height = ui.available_height();
        ScrollArea::new().id(LIST).height(height).fade(8.0, 14.0).show_rows(ui, ROW, list.len(), |ui, rows| {
            for p in &list[rows] {
                let icon = if p.in_effect { Icon::Check } else { Icon::Layers };
                let on = p.name == self.preset;
                let row = Row::new(Lead::Icon(icon), &p.name).count(p.count).selected(LIST, on).show(ui).0;
                if row.clicked {
                    self.close_detail();
                    self.selection.clear();
                    self.preset = p.name.clone();
                }
                if row.double_clicked {
                    self.apply_preset(&p.name);
                }
                c::menu(ui.ctx, &row, 230.0, |ui, m| {
                    if m.item(ui, Icon::Play, lang.get("presets.load_preset")) {
                        self.apply_preset(&p.name);
                    }
                    if m.item(ui, Icon::Refresh, lang.get("common.overwrite")) {
                        self.overwrite_preset(&p.name);
                    }
                    if m.item(ui, Icon::Share, lang.get("presets.share")) {
                        self.system.pick(Pick::SavePreset(p.name.clone()));
                    }
                    m.split(ui);
                    if m.delete(ui, lang.get("common.delete")) {
                        self.delete_preset(&p.name);
                    }
                });
            }
        });
    }

    pub fn presets_page(&mut self, ctx: &mut Context, area: Rect) {
        let lang = self.lang.clone();
        let chosen = self.preset();
        let main = under_page(area, self.detail.is_some());
        region(ctx, "presets", main, |ui| {
            match &chosen {
                Some((list, at)) if !list[*at].mods.is_empty() => self.tiles(ui, "preset-tiles", &list[*at].mods),
                Some(_) => {
                    ui.space(BELOW + ui.available_height() * 0.18);
                    c::empty(ui, Icon::Layers, lang.get("presets.empty"));
                }
                None => {
                    ui.space(BELOW + ui.available_height() * 0.18);
                    c::empty(ui, Icon::Layers, lang.get("presets.about"));
                }
            }
        });
        self.detail_page(ctx, area);
        self.bar(ctx, |s, ui, r| match &chosen {
            Some((list, at)) => s.preset_bar(ui, r, &list[*at]),
            None => c::headline(ui, r, lang.get("common.presets"), None),
        });
    }

    fn preset_bar(&mut self, ui: &mut Ui, r: Rect, p: &Preset) {
        if !self.selection.is_empty() {
            self.selection_bar(ui, r);
            return;
        }
        let lang = self.lang.clone();
        let options = Options::new(ui, lang.get("common.options"), Icon::Sliders, r.width());
        let load = 170.0;
        let wide = load + 8.0 + options.width;
        let keys = Rect { min: vec2(r.max.x - wide, r.min.y + 6.0), max: r.max - vec2(0.0, 6.0) };
        c::headline(ui, Rect { min: r.min, max: vec2(keys.min.x - 12.0, r.max.y) }, &p.name, Some(p.count));
        ui.row_in_rect("preset", keys, |ui| {
            ui.spacing = 8.0;
            let b = if p.in_effect {
                Button::new(lang.get("presets.on")).icon(Icon::Check)
            } else {
                Button::new(lang.get("presets.load_preset")).icon(Icon::Play).prominent()
            };
            if ui.add(b.width(load)).clicked {
                self.apply_preset(&p.name);
            }
            options.show(ui, 280.0, |ui, m| {
                if m.item(ui, Icon::Refresh, lang.get("common.overwrite")) {
                    self.overwrite_preset(&p.name);
                }
                if m.item(ui, Icon::Share, lang.get("presets.share")) {
                    self.system.pick(Pick::SavePreset(p.name.clone()));
                }
                m.split(ui);
                if m.delete(ui, lang.get("common.delete")) {
                    self.delete_preset(&p.name);
                }
            });
        });
    }

    fn save_preset(&self, name: &str) {
        let (name, new) = (name.to_owned(), name.to_owned());
        self.work(
            move |e| e.save_preset(&name),
            move |s, result| {
                if s.engine.report(result).is_some() {
                    s.engine.notify(NoticeKind::Success, s.lang.get("presets.saved"));
                    s.close_detail();
                    s.preset = new;
                    s.presets = None;
                }
            },
        );
    }

    fn overwrite_preset(&mut self, name: &str) {
        let lang = self.lang.clone();
        let text = lang.format("presets.overwrite", &[&name]);
        let name = name.to_owned();
        self.confirm(name.clone().as_str(), text, lang.get("common.overwrite"), move |s| s.save_preset(&name));
    }

    fn delete_preset(&mut self, name: &str) {
        let lang = self.lang.clone();
        let text = lang.format("presets.delete", &[&name]);
        let name = name.to_owned();
        self.confirm(lang.get("presets.delete_preset"), text, lang.get("common.delete"), move |s| {
            if s.engine.report(s.engine.delete_preset(&name)).is_some() {
                s.engine.notify(NoticeKind::Success, s.lang.get("presets.deleted"));
            }
        });
    }

    fn apply_preset(&self, name: &str) {
        let name = name.to_owned();
        self.spawn(move |e| {
            let Some(failed) = e.report(e.apply_preset(&name)) else { return };
            let l = e.lang();
            if failed.is_empty() {
                e.notify(NoticeKind::Success, l.get("presets.loaded"));
            } else {
                e.notify(NoticeKind::Warning, format!("{}: {}", l.get("presets.apply_failed"), failed.join(", ")));
            }
        });
    }
}
