//! What comes from GameBanana.

use flairx_core::lang::Lang;
use flairx_core::settings::Settings;
use flairx_core::{fsx, modjson};
use rust_glass::input::Key;
use rust_glass::prelude::*;

use super::action;
use crate::components::{self as c, block, setting, switch};
use crate::shell::Shell;

impl Shell {
    pub(super) fn gamebanana_tab(&mut self, ui: &mut Ui, s: &mut Settings, l: &Lang) {
        block(ui, l.get("settings_gamebanana.actions"), |ui| {
            let go = |ui: &mut Ui, icon: Icon, title: &str, about: &str| {
                action(ui, title, about, icon, l.get("common.start"))
            };
            if go(ui, Icon::Refresh, l.get("settings_gamebanana.fetch_authors"), l.get("settings_gamebanana.fetch_authors_about")) {
                self.engine.fetch_metadata();
            }
            if go(ui, Icon::Photo, l.get("settings_gamebanana.fetch_missing_previews"), l.get("settings_gamebanana.fetch_missing_previews_about")) {
                self.confirm(l.get("settings_gamebanana.fetch_missing_previews"), l.get("settings_gamebanana.fetch_missing_previews_ask").to_owned(), l.get("common.continue"), |s| {
                    s.engine.fetch_all_previews(true, false);
                });
            }
            if go(ui, Icon::Photo, l.get("settings_gamebanana.fetch_all_previews"), l.get("settings_gamebanana.fetch_all_previews_about")) {
                self.ask_pictures(l.get("settings_gamebanana.fetch_all_previews"), |s, replace| s.engine.fetch_all_previews(false, replace));
            }
            if go(ui, Icon::Folder, l.get("settings_gamebanana.create_category_folders"), l.get("settings_gamebanana.create_category_folders_about")) {
                let text = l.get("settings_gamebanana.create_category_folders_ask").to_owned().replace("{0}", s.game().map_or("", |g| g.title()));
                self.confirm(l.get("settings_gamebanana.create_category_folders"), text, l.get("common.continue"), |s| {
                    s.engine.create_character_categories();
                });
            }
            if s.game().is_some_and(flairx_core::install::has_starter_pack)
                && go(ui, Icon::Download, l.get("game.starter_pack_get"), l.get("game.starter_pack_get_about"))
            {
                self.engine.install_starter_pack();
            }
        });
        block(ui, l.get("settings_gamebanana.auto_update_settings"), |ui| {
            switch(ui, l.get("settings_gamebanana.auto_update_enabled"), l.get("settings_gamebanana.auto_update_enabled_about"), &mut s.game_banana_auto_update_enabled);
            let last = modjson::parse_date(s.game_banana_last_auto_update.get(..19).unwrap_or_default());
            let last = last.filter(|d| d.and_utc().timestamp() > 0).map_or("–".into(), |d| d.format("%Y-%m-%d %H:%M").to_string());
            setting(ui, l.get("settings.auto_update_interval"), &l.format("settings_gamebanana.last_check", &[&last]), |ui| {
                ui.label(&s.game_banana_auto_update_interval_days.to_string());
                ui.add(Stepper::new(&mut s.game_banana_auto_update_interval_days, 1..=365));
            });
        });
        block(ui, l.get("settings_gamebanana.downloading"), |ui| {
            switch(ui, l.get("settings_gamebanana.fast_download"), l.get("settings_gamebanana.fast_download_about"), &mut s.fast_download_enabled);
            if s.fast_download_enabled {
                setting(ui, l.get("settings_gamebanana.max_connections"), l.get("settings_gamebanana.max_connections_about"), |ui| {
                    ui.label(&s.max_download_connections.to_string());
                    ui.add(Stepper::new(&mut s.max_download_connections, 1..=8));
                });
            }
            setting(ui, l.get("settings_gamebanana.max_jobs"), l.get("settings_gamebanana.max_jobs_about"), |ui| {
                ui.label(&s.max_download_jobs.to_string());
                ui.add(Stepper::new(&mut s.max_download_jobs, 1..=8));
            });
        });
        let page = &mut self.settings_page;
        for (title, hint, list, text) in [
            ("settings_gamebanana.blacklisted_authors", "settings_gamebanana.blacklisted_authors_hint", &mut s.game_banana_blacklisted_authors, &mut page.author),
            ("settings_gamebanana.blacklisted_keywords", "settings_gamebanana.blacklisted_keywords_hint", &mut s.game_banana_blacklisted_tags, &mut page.word),
        ] {
            block(ui, l.get(title), |ui| {
                let w = ui.available_width();
                let mut add = false;
                ui.horizontal(|ui| {
                    ui.spacing = 8.0;
                    let e = ui.add(TextEdit::new(text).hint(l.get(hint)).width(w - 46.0));
                    add = ui.icon_button(Icon::Plus).clicked() || e.focused && ui.ctx.input.key(Key::Enter);
                });
                ui.space(8.0);
                if add && !text.trim().is_empty() && !fsx::contains_ci(list, text.trim()) {
                    list.push(text.trim().to_owned());
                    text.clear();
                }
                if let Some(i) = c::chips(ui, list) {
                    list.remove(i);
                }
            });
        }
    }
}
