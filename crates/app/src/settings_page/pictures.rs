//! How pictures are made and kept.

use flairx_core::Engine;
use flairx_core::images::LOSSLESS;
use flairx_core::lang::Lang;
use flairx_core::settings::Settings;
use rust_glass::prelude::*;

use super::{choice, number, restore};
use crate::components::{block, setting, switch};
use crate::shell::Shell;
use crate::system::Pick;

impl Shell {
    pub(super) fn pictures_tab(&mut self, ui: &mut Ui, s: &mut Settings, l: &Lang) {
        block(ui, l.get("pictures.manual_mode"), |ui| {
            setting(ui, l.get("pictures.optimize_previews"), l.get("pictures.manual_mode_about"), |ui| {
                if ui.add(Button::new(l.get("common.start")).icon(Icon::Play).prominent()).clicked() {
                    self.engine.optimize_all();
                }
            });
        });
        block(ui, l.get("pictures.quality"), |ui| {
            let before = s.image_format();
            setting(ui, l.get("pictures.image_format"), l.get("pictures.image_format_about"), |ui| {
                // The first one is called "Classic" in the file.
                let mut at = usize::from(s.image_format.eq_ignore_ascii_case("webp"));
                if ComboBox::new(&mut at, &["JPEG", "WebP"]).width(220.0).show(ui) {
                    s.image_format = ["Classic", "WebP"][at].into();
                }
            });
            if s.image_format() != before {
                self.confirm(l.get("pictures.convert_title"), l.get("pictures.convert_ask").into(), l.get("pictures.convert"), |s| {
                    s.engine.convert_pictures();
                });
            }
            let webp = s.image_format.eq_ignore_ascii_case("webp");
            let q = if webp { &mut s.image_optimizer_webp_quality } else { &mut s.image_optimizer_jpeg_quality };
            // One more than the best is WebP without any loss.
            let most = if webp { i32::from(LOSSLESS) } else { 100 };
            let value = if *q >= i32::from(LOSSLESS) { l.get("pictures.lossless").to_owned() } else { format!("{q}%") };
            let (title, about) = (l.get("pictures.conversion_quality"), l.get("pictures.quality_about"));
            setting(ui, title, about, |ui| number(ui, q, 1, most, &value));
        });
        block(ui, l.get("pictures.cropping"), |ui| {
            let (title, about) = ("pictures.auto_create_mod_thumbnails", "pictures.auto_create_mod_thumbnails_about");
            switch(ui, l.get(title), l.get(about), &mut s.auto_create_mod_thumbnails);
            let kinds = ["Center", "Smart", "Entropy", "Attention"];
            let title = "pictures.image_crop_type";
            choice(ui, l, title, "", &kinds, "pictures.crop_type_", &mut s.image_crop_type);
            switch(ui, l.get("pictures.preview_before_crop"), l.get("pictures.preview_before_crop_about"), &mut s.preview_before_crop);
        });
        block(ui, l.get("pictures.performance"), |ui| {
            let t = &mut s.image_optimizer_thread_count;
            let value = if *t == 0 { l.get("settings.theme_auto").to_owned() } else { t.to_string() };
            let most = std::thread::available_parallelism().map_or(8, usize::from) as i32;
            let about = l.get("pictures.thread_count_about").to_owned().replace("{0}", &most.to_string());
            setting(ui, l.get("pictures.thread_count"), &about, |ui| number(ui, t, 0, most, &value));
            switch(ui, l.get("pictures.reoptimize"), l.get("pictures.reoptimize_about"), &mut s.image_optimizer_reoptimize);
        });
        block(ui, l.get("pictures.backup"), |ui| {
            switch(ui, l.get("pictures.create_backups"), l.get("pictures.create_backups_about"), &mut s.image_optimizer_create_backups);
            switch(ui, l.get("pictures.keep_originals"), l.get("pictures.keep_originals_about"), &mut s.image_optimizer_keep_originals);
        });
        block(ui, l.get("pictures.screenshot_capture"), |ui| {
            let dir = self.settings_page.screenshots.get(&self.engine, self.engine.revision(), Engine::screenshots_dir);
            let dir = dir.map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
            setting(ui, l.get("pictures.screenshot_directory"), &dir, |ui| {
                if !s.screenshot_capture_directory.is_empty() && restore(ui, l) {
                    s.screenshot_capture_directory.clear();
                }
                if ui.icon_button(Icon::Folder).on_hover_text(ui, l.get("common.select_folder")).clicked() {
                    self.system.pick(Pick::Screenshots);
                }
            });
        });
    }
}
