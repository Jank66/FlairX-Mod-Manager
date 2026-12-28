//! Tools.

use flairx_core::lang::Lang;
use flairx_core::{Engine, NoticeKind, platform};
use rust_glass::prelude::*;

use super::action;
use crate::components::{block, setting};
use crate::shell::Shell;

const ISSUES: &str = "https://gitlab.com/Jank8/flairx-mod-manager/-/issues";

impl Shell {
    pub(super) fn advanced_tab(&mut self, ui: &mut Ui, l: &Lang) {
        block(ui, l.get("settings.tools"), |ui| self.tools(ui, l));
    }

    fn tools(&mut self, ui: &mut Ui, l: &Lang) {
        let start = l.get("common.start");
        setting(ui, l.get("settings.folders"), "", |ui| {
            let p = self.engine.paths();
            for (icon, name, path) in [
                (Icon::Folder, "FlairX", Some(p.base.clone())),
                (Icon::Gear, "Settings", Some(p.settings(""))),
                (Icon::Layers, "Mods", self.engine.mods_dir()),
            ] {
                if let Some(path) = path
                    && ui.add(Button::new(name).icon(icon).small()).clicked()
                {
                    self.open_path(&path);
                }
            }
        });
        if action(ui, l.get("keys.search_title"), l.get("keys.hotkeys_about"), Icon::Search, start) {
            self.engine.detect_hotkeys();
        }
        if action(ui, l.get("settings.clean_json"), l.get("settings.clean_json_about"), Icon::Wrench, start) {
            self.spawn(|e| {
                if let Some((changed, seen)) = e.report(e.clean_mod_json()) {
                    e.notify(NoticeKind::Success, e.lang().format("settings.cleaned_json", &[&changed, &seen]));
                }
            });
        }
        if action(ui, "F10", l.get("settings.f10_about"), Icon::Keyboard, l.get("settings.send")) {
            // Holds the key for a moment, several times.
            self.spawn(|e| {
                if e.report(e.press_f10()) == Some(false) {
                    e.notify(NoticeKind::Info, e.lang().get("game.f10_no_game"));
                }
            });
        }
        if action(ui, l.get("settings.report_issue"), "", Icon::External, l.get("common.open")) {
            self.engine.report(platform::open(ISSUES));
        }
        let (title, about) = (l.get("settings.reset"), l.get("settings.reset_about"));
        if action(ui, title, about, Icon::Backward, l.get("common.restore")) {
            self.confirm(title, about.into(), l.get("common.continue"), |s| s.spawn(Engine::reset_settings));
        }
    }
}
