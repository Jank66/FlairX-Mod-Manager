//! The import of mods from a folder, behind the plus of the library.

use flairx_core::importer::Item;
use flairx_core::lang::Lang;
use flairx_core::settings::Settings;
use rust_glass::input::Key;
use rust_glass::prelude::*;

use crate::components::{self as c, block, setting, switch};
use crate::dialogs::buttons;
use crate::shell::Shell;
use crate::system::Pick;

/// What is typed in the dialog.
#[derive(Default)]
pub struct Importer {
    alias: String,
    category: usize,
}

impl Shell {
    /// `Some(true)`: import what was found.
    pub fn import_dialog(&mut self, ui: &mut Ui) -> Option<bool> {
        let lang = self.lang.clone();
        let items = self.engine.import_items();
        ui.subheading(lang.get("import.title"));
        let mut s = (*self.settings).clone();
        // As high as what is in it, if there is room.
        let id = Id::new("import height");
        let high: f32 = ui.ctx.try_get(id).unwrap_or(420.0);
        let most = (ui.ctx.screen.height() - 210.0).max(200.0);
        ScrollArea::new().id("import").height(high.min(most)).fade(6.0, 12.0).show(ui, |ui| {
            let before = ui.available_height();
            self.import_blocks(ui, &mut s, &lang, &items);
            let used = before - ui.available_height() + 8.0;
            if (used - high).abs() > 0.5 {
                ui.ctx.set(id, used);
                ui.ctx.request_relayout();
            }
        });
        self.take_settings(ui.ctx, s);
        if items.is_empty() {
            ui.space(8.0);
            let w = ui.available_width();
            return ui.add(Button::new(lang.get("common.close")).width(w)).clicked().then_some(false);
        }
        let r = buttons(ui, lang.get("common.cancel"), lang.get("import.resolve_and_import"), false);
        if r == Some(false) {
            self.engine.edit_import(Vec::clear);
        }
        r
    }

    fn import_blocks(&mut self, ui: &mut Ui, s: &mut Settings, l: &Lang, items: &[Item]) {
        block(ui, l.get("settings_library.folders"), |ui| {
            setting(ui, l.get("import.source_folder"), l.get("import.about"), |ui| {
                if ui.add(Button::new(l.get("common.select_folder")).icon(Icon::Folder).prominent()).clicked() {
                    self.system.pick(Pick::ImportSource);
                }
            });
            switch(ui, l.get("import.nested_structure"), l.get("import.nested_structure_about"), &mut s.import_nested);
            setting(ui, l.get("settings_gamebanana.create_category_folders"), l.get("settings_gamebanana.create_category_folders_about"), |ui| {
                if ui.add(Button::new(l.get("common.create")).icon(Icon::Folder)).clicked() {
                    self.engine.create_character_categories();
                }
            });
        });
        if !items.is_empty() {
            let (hard, easy): (Vec<usize>, Vec<usize>) = (0..items.len()).partition(|&i| items[i].needs_attention());
            block(ui, l.get("import.scan_results"), |ui| {
                ui.space(6.0);
                c::status(ui, true, &format!("{} {}", l.get("import.auto_assigned"), easy.len()));
                c::status(ui, hard.is_empty(), &format!("{} {}", l.get("import.needs_attention"), hard.len()));
                let categories: Vec<&str> = self.library.categories.iter().map(|c| c.name.as_str()).collect();
                let mut options = vec![l.get("import.not_selected")];
                options.extend(categories);
                for &i in &hard {
                    let item: &Item = &items[i];
                    let about = if item.exists {
                        l.get("import.already_exists")
                    } else if item.matches.is_empty() {
                        l.get("import.no_match")
                    } else {
                        l.get("import.multiple_matches")
                    };
                    setting(ui, &item.name, about, |ui| {
                        let mut at = item.target.as_ref().and_then(|t| options.iter().position(|o| o == t)).unwrap_or(0);
                        let mut over = item.overwrite;
                        if item.exists {
                            ui.add(Checkbox::new(&mut over, l.get("common.overwrite")));
                        }
                        let changed = ComboBox::new(&mut at, &options).width(170.0).show(ui);
                        if changed || over != item.overwrite {
                            let target = (at > 0).then(|| options[at].to_owned());
                            self.engine.edit_import(|list| {
                                (list[i].target, list[i].overwrite) = (target, over);
                            });
                        }
                    });
                }
            });
        }
        block(ui, l.get("import.aliases"), |ui| {
            let names: Vec<&str> = self.library.categories.iter().map(|c| c.name.as_str()).collect();
            if names.is_empty() {
                ui.secondary(l.get("import.no_categories"));
                return;
            }
            let page = &mut self.importer;
            page.category = page.category.min(names.len() - 1);
            let mut aliases = (*self.engine.import_aliases()).clone();
            let mut add = false;
            ui.space(8.0);
            ui.secondary(l.get("import.aliases_about"));
            ui.space(8.0);
            ui.horizontal(|ui| {
                ui.spacing = 8.0;
                ComboBox::new(&mut page.category, &names).width(220.0).show(ui);
                // What the names of the categories leave.
                let w = (ui.available_width() - 54.0).max(120.0);
                let hint = l.get("import.enter_alias");
                let e = ui.add(TextEdit::new(&mut page.alias).hint(hint).width(w));
                add = ui.icon_button(Icon::Plus).clicked() || e.focused && ui.ctx.input.key(Key::Enter);
            });
            ui.space(8.0);
            let mut dirty = false;
            if add && !page.alias.trim().is_empty() {
                aliases.entry(names[page.category].to_owned()).or_default().push(page.alias.trim().to_owned());
                page.alias.clear();
                dirty = true;
            }
            for (category, list) in &mut aliases {
                if list.is_empty() {
                    continue;
                }
                c::group_label(ui, category);
                ui.space(4.0);
                if let Some(i) = c::chips(ui, list) {
                    list.remove(i);
                    dirty = true;
                }
            }
            if dirty {
                aliases.retain(|_, l| !l.is_empty());
                self.engine.save_import_aliases(&aliases);
            }
        });
    }
}
