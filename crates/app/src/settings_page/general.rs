//! How the program looks and behaves.

use flairx_core::lang::Lang;
use flairx_core::platform;
use flairx_core::settings::Settings;
use rust_glass::prelude::*;

use super::{choice, number, segments};
use crate::components::{block, setting, switch};
use crate::dialogs::Dialog;
use crate::shell::Shell;
use crate::window::Material;

impl Shell {
    pub(super) fn general_tab(&mut self, ui: &mut Ui, s: &mut Settings, l: &Lang) {
        block(ui, l.get("settings.appearance"), |ui| {
            setting(ui, l.get("settings.language"), "", |ui| {
                self.language_picker(ui, 220.0);
            });
            segments(ui, l, "settings.theme", ["Auto", "Light", "Dark"], "settings.theme_", &mut s.theme);
            let size = s.tile_size.to_string();
            setting(ui, l.get("common.tile_size"), "", |ui| number(ui, &mut s.tile_size, 120, 320, &size));
        });
        block(ui, l.get("settings.glass"), |ui| {
            if ui.ctx.window.see_through {
                let kinds = Material::available();
                choice(ui, l, "settings.material", "settings.material_about", kinds, "settings.material_", &mut s.window_material);
            } else {
                setting(ui, l.get("settings.material"), l.get("settings.material_missing"), |_| {});
            }
            let clear = format!("{}%", s.glass_clarity);
            setting(ui, l.get("settings.clarity"), l.get("settings.clarity_about"), |ui| {
                number(ui, &mut s.glass_clarity, 0, 100, &clear);
            });
            switch(ui, l.get("settings.strong_graphics"), l.get("settings.strong_graphics_about"), &mut s.strong_graphics);
            switch(ui, l.get("settings.reduce_motion"), l.get("settings.reduce_motion_about"), &mut s.reduce_motion);
            if !s.reduce_motion {
                let kinds = ["Off", "Lcd", "Heat", "Wind"];
                segments(ui, l, "settings.trail", kinds, "settings.trail_", &mut s.cursor_trail);
            }
            switch(ui, l.get("settings.hand_cursor"), l.get("settings.hand_cursor_about"), &mut s.hand_cursor);
            switch(ui, l.get("settings.more_contrast"), l.get("settings.more_contrast_about"), &mut s.increase_contrast);
        });
        block(ui, l.get("common.nsfw"), |ui| {
            let hide = &mut s.hide_nsfw_mods;
            switch(ui, l.get("settings.hide_nsfw"), l.get("settings.hide_nsfw_about"), hide);
            // Hidden ones have no picture to blur.
            if !*hide {
                switch(ui, l.get("settings.cover_nsfw"), l.get("settings.cover_nsfw_about"), &mut s.blur_nsfw_thumbnails);
            }
        });
        block(ui, l.get("settings.behavior"), |ui| {
            switch(ui, l.get("settings.remember_place"), l.get("settings.remember_place_about"), &mut s.remember_last_position);
            if platform::HAS_TRAY {
                let tray = &mut s.minimize_to_tray_enabled;
                switch(ui, l.get("settings.minimize_to_tray"), l.get("settings.minimize_to_tray_about"), tray);
            }
            if platform::HAS_ADMIN {
                let mut admin = s.wants_admin();
                if switch(ui, l.get("settings.as_admin"), l.get("settings.as_admin_about"), &mut admin) {
                    s.run_as_admin = Some(admin);
                    // What is on the page is not saved yet.
                    self.settings_page.asks_for_admin = admin && platform::lacks_admin();
                }
            }
            let skip = &mut s.skip_xxmi_launcher_enabled;
            switch(ui, l.get("settings.skip_xxmi_launcher"), l.get("settings.skip_xxmi_launcher_about"), skip);
        });
        block(ui, l.get("update.updates"), |ui| {
            let new = self.engine.release().is_some();
            let about = if new { l.get("update.update_available") } else { "" };
            setting(ui, &format!("FlairX {}", flairx_core::APP_VERSION), about, |ui| {
                if new {
                    if ui.add(Button::new(l.get("common.download_and_install")).icon(Icon::Download).prominent()).clicked() {
                        self.ask(Dialog::Update);
                    }
                } else if ui.add(Button::new(l.get("update.check_for_updates")).icon(Icon::Refresh)).clicked() {
                    self.engine.check_release();
                }
            });
            if !new {
                let about = l.format("update.force_about", &[&flairx_core::APP_VERSION]);
                setting(ui, l.get("update.force"), &about, |ui| {
                    if ui.add(Button::new(l.get("common.download_and_install")).icon(Icon::Download)).clicked() {
                        self.force_release();
                    }
                });
            }
        });
    }
}
