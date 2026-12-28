//! Which mods are shown, and what happens when they are switched.

use flairx_core::lang::Lang;
use flairx_core::settings::{CategoryList, Settings};
#[cfg(not(windows))]
use flairx_core::{Game, proton};
use flairx_core::fsx;
use rust_glass::prelude::*;

#[cfg(not(windows))]
use super::action;
use super::restore;
use crate::components::{self as c, block, setting, switch};
use crate::shell::Shell;
use crate::system::Pick;

impl Shell {
    pub(super) fn library_tab(&mut self, ui: &mut Ui, s: &mut Settings, l: &Lang) {
        block(ui, l.get("settings_library.folders"), |ui| {
            let root = self.settings_page.root.get(&self.engine, self.engine.revision(), |e| {
                let s = e.settings();
                s.game().map(|g| e.paths().xxmi_root(&s, g)).unwrap_or_default()
            });
            let root = root.map(|r| r.to_string_lossy().into_owned()).unwrap_or_default();
            let own = s.game().is_some_and(|g| s.game_xxmi_root_paths.contains_key(g.tag()));
            setting(ui, l.get("settings_library.xxmi_root"), &root, |ui| {
                if own && restore(ui, l) {
                    self.spawn(|e| e.set_xxmi_root(None));
                }
                if ui.icon_button(Icon::Folder).on_hover_text(ui, l.get("common.select_folder")).clicked() {
                    self.system.pick(Pick::XxmiRoot);
                }
            });
        });
        #[cfg(not(windows))]
        if let Some(game) = s.game() {
            block(ui, l.get("settings_library.linux"), |ui| self.where_games_run(ui, s, game, l));
        }
        block(ui, l.get("settings_library.switching"), |ui| {
            setting(ui, l.get("settings_library.auto_reload_mods"), l.get("settings_library.reload_about"), |ui| {
                self.admin_mark(ui, l);
                let accent = ui.ctx.theme.accent;
                ui.add(Toggle::new(&mut s.send_f10_on_mod_change).tint(accent));
                // What it needs there.
                #[cfg(not(windows))]
                ui.add(Button::icon_only(Icon::Info).small()).on_hover_text(ui, l.get("game.f10_linux"));
            });
            let one = &mut s.auto_deactivate_conflicting_mods;
            switch(ui, l.get("settings_library.auto_deactivate_conflicting_mods"), l.get("settings_library.one_mod_about"), one);
            // Otherwise there is never a second one to ask about.
            if !*one {
                let mut ask = !s.dont_ask_category_conflict_again;
                switch(ui, l.get("settings_library.ask_conflict"), l.get("settings_library.ask_conflict_about"), &mut ask);
                s.dont_ask_category_conflict_again = !ask;
            }
        });
        block(ui, l.get("settings_library.visibility"), |ui| {
            switch(ui, l.get("library.active_mods_to_top"), "", &mut s.active_mods_to_top_enabled);
            switch(ui, l.get("library.hide_broken"), "", &mut s.hide_broken_mods);
            switch(ui, l.get("settings_library.hide_empty_categories"), "", &mut s.hide_empty_categories);
        });
        let Some(game) = s.game() else { return };
        block(ui, l.get("settings_library.category_management"), |ui| {
            let was = std::mem::take(&mut self.settings_page.picking);
            for (which, title, about) in [
                (CategoryList::Pinned, "settings_library.pinned_categories", "settings_library.pinned_about"),
                (CategoryList::Hidden, "settings_library.hidden_categories", "settings_library.hidden_categories_about"),
                (CategoryList::ShuffleExcluded, "settings_library.shuffle_excluded_categories", "settings_library.shuffle_excluded_categories_about"),
                (CategoryList::ConflictExcluded, "settings_library.conflict_excluded_categories", "settings_library.conflict_excluded_categories_about"),
            ] {
                let mut list = s.list(which, game).to_vec();
                self.listed_categories(ui, &mut list, l, [l.get(title), l.get(about)], !was);
                if list != s.list(which, game) {
                    *s.list_mut(which, game) = list;
                }
            }
            if !self.settings_page.picking {
                self.settings_page.category_filter.clear();
            }
        });
    }

    /// The prefix and the Proton of the game, found or chosen.
    #[cfg(not(windows))]
    fn where_games_run(&mut self, ui: &mut Ui, s: &mut Settings, game: Game, l: &Lang) {
        let found = self.settings_page.found.get(&self.engine, game.index() as u64, move |_| proton::find(game));
        let found = found.cloned().unwrap_or_default();
        let (tag, none) = (game.tag(), l.get("common.nothing_found").to_owned());
        let auto = found.prefixes.first().filter(|_| found.fit > 0);
        let auto = auto.map_or(none, |p| l.format("common.automatic", &[&short(p)]));
        let paths = found.prefixes.iter().map(|p| (short(p), p.to_string_lossy().into_owned()));
        if place(ui, l, ["game.prefix", "game.prefix_about"], auto, paths.collect(), &mut s.linux_prefixes, tag) {
            self.system.pick(Pick::Prefix);
        }
        let mut list: Vec<_> =
            found.protons.iter().map(|p| (fsx::name_of(p), p.to_string_lossy().into_owned())).collect();
        list.push(("Wine".into(), proton::WINE.into()));
        let auto = l.get("settings.theme_auto").to_owned();
        if place(ui, l, ["game.proton", "game.proton_about"], auto, list, &mut s.linux_protons, tag) {
            self.system.pick(Pick::Proton);
        }
        if action(ui, l.get("game.vcrun"), l.get("game.vcrun_about"), Icon::Download, l.get("common.install")) {
            self.engine.install_vcrun();
            self.queue_open = true;
        }
        if action(ui, l.get("game.steam_options"), l.get("game.steam_options_about"), Icon::Copy, l.get("common.copy_line")) {
            ui.ctx.copy_text(proton::steam_options(game));
        }
    }

    /// Categories of a list, and a menu to mark them in, which stays open.
    fn listed_categories(&mut self, ui: &mut Ui, have: &mut Vec<String>, l: &Lang, [title, about]: [&str; 2], new: bool) {
        setting(ui, title, about, |ui| {
            let button = MenuButton::new(l.get("common.choose")).icon(Icon::Check).menu_width(280.0);
            c::menu_button(ui, button, |ui, m| {
                let page = &mut self.settings_page;
                page.picking = true;
                let w = ui.available_width();
                let hint = l.get("common.search");
                ui.add(TextEdit::new(&mut page.category_filter).hint(hint).search().width(w).grab(new));
                ui.space(6.0);
                let needle = page.category_filter.trim().to_lowercase();
                let all = self.library.categories.iter().map(|c| &c.name);
                let found: Vec<&String> = all.filter(|n| n.to_lowercase().contains(&needle)).collect();
                // As high as the whole list, so typing does not move it.
                let height = (self.library.categories.len() as f32 * 36.0).clamp(36.0, 324.0);
                let scroll = ScrollArea::new().id("all").height(height).fade(4.0, 8.0).row_gap(0.0);
                scroll.show_rows(ui, 36.0, found.len(), |ui, rows| {
                    for n in &found[rows] {
                        let at = have.iter().position(|h| fsx::eq_ci(h, n));
                        if m.switch(ui, n, at.is_some()) {
                            match at {
                                Some(i) => drop(have.remove(i)),
                                None => have.push((*n).clone()),
                            }
                        }
                    }
                });
            });
        });
        if let Some(i) = c::chips(ui, have) {
            have.remove(i);
        }
    }
}

/// The end of a path, which tells more than its start.
#[cfg(not(windows))]
fn short(path: &std::path::Path) -> String {
    let parts: Vec<_> = path.iter().map(|p| p.to_string_lossy()).collect();
    let from = parts.len().saturating_sub(2);
    parts[from..].join("/")
}

/// A folder for the game: found by itself, one of a list of names and paths,
/// or another one. True if the user wants to look for it.
#[cfg(not(windows))]
fn place(
    ui: &mut Ui,
    l: &Lang,
    [title, about]: [&str; 2],
    auto: String,
    mut list: Vec<(String, String)>,
    chosen: &mut std::collections::BTreeMap<String, String>,
    tag: &str,
) -> bool {
    if let Some(own) = chosen.get(tag).filter(|own| !list.iter().any(|(_, p)| p == *own)) {
        list.push((short(own.as_ref()), own.clone()));
    }
    let mut names = vec![auto.as_str()];
    names.extend(list.iter().map(|(n, _)| n.as_str()));
    let mut at = chosen.get(tag).and_then(|own| list.iter().position(|(_, p)| p == own)).map_or(0, |i| i + 1);
    let mut look = false;
    setting(ui, l.get(title), l.get(about), |ui| {
        look = ui.icon_button(Icon::Folder).on_hover_text(ui, l.get("common.select_folder")).clicked();
        if ComboBox::new(&mut at, &names).width(260.0).show(ui) {
            match at.checked_sub(1) {
                Some(i) => drop(chosen.insert(tag.into(), list[i].1.clone())),
                None => drop(chosen.remove(tag)),
            }
        }
    });
    look
}
