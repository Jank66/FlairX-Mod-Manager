//! Shortcuts of the library, the overlay and the buttons of the controller.

use std::time::Duration;

use flairx_core::lang::Lang;
use flairx_core::platform::{self, keys::Shortcut, pad};
use flairx_core::settings::Settings;
use flairx_core::NoticeKind;
use rust_glass::context::HostCommand;
use rust_glass::input::KeyCode;
use rust_glass::prelude::*;

use super::{restore, segments};
use crate::components::{self as c, block, setting, switch};
use crate::design;
use crate::overlay_host::Order;
use crate::shell::{Shell, pressed};
use crate::system::PadRecorder;

/// A setting that holds a shortcut or buttons, and the text it is called by.
type Field = (&'static str, fn(&mut Settings) -> &mut String);

const LIBRARY: [Field; 3] = [
    ("common.reload", |s| &mut s.reload_manager_hotkey),
    ("library.shuffle_active_mods", |s| &mut s.shuffle_active_mods_hotkey),
    ("library.deactivate_all_mods", |s| &mut s.deactivate_all_mods_hotkey),
];
const OVERLAY: [Field; 1] = [
    ("keys.toggle_hotkey", |s| &mut s.toggle_overlay_hotkey),
];
const COMBO: Field = ("keys.toggle_overlay_combo", |s| &mut s.gamepad_toggle_overlay_combo);
const BUTTONS: [Field; 9] = [
    ("keys.select_button", |s| &mut s.gamepad_select_button),
    ("keys.back_button", |s| &mut s.gamepad_back_button),
    ("keys.pad_next_view", |s| &mut s.gamepad_next_view_button),
    ("keys.pad_prev_view", |s| &mut s.gamepad_prev_view_button),
    ("keys.next_category", |s| &mut s.gamepad_next_category_button),
    ("keys.prev_category", |s| &mut s.gamepad_prev_category_button),
    ("keys.mod_favorite", |s| &mut s.gamepad_mod_favorite_button),
    ("keys.category_favorite", |s| &mut s.gamepad_category_favorite_button),
    ("keys.hotkeys_button", |s| &mut s.gamepad_hotkeys_button),
];

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Key,
    Pad,
}

pub struct Recording {
    name: &'static str,
    pad: Option<PadRecorder>,
    /// What is held on the controller so far.
    text: String,
}

/// The other one that has the keys or buttons of `text` already.
fn taken(s: &mut Settings, kind: Kind, own: &str, text: &str) -> Option<&'static str> {
    let same = |other: &str| match kind {
        Kind::Key => Shortcut::parse(other) == Shortcut::parse(text),
        Kind::Pad => pad::combo(other) == pad::combo(text),
    };
    let fields: Vec<Field> = match kind {
        Kind::Key => LIBRARY.into_iter().chain(OVERLAY).collect(),
        Kind::Pad => BUTTONS.into_iter().chain([COMBO]).collect(),
    };
    if text.is_empty() {
        return None;
    }
    fields.into_iter().find(|(name, field)| *name != own && same(field(s))).map(|(name, _)| name)
}

/// The overlay opens while a game is played, which uses single buttons, and
/// the cross chooses a mod.
fn is_free(own: &str, text: &str) -> bool {
    let buttons = pad::combo(text);
    match buttons.len() {
        0 => true,
        1 => own != COMBO.0 && !pad::MOVES.iter().any(|m| buttons.contains(*m)),
        _ => true,
    }
}

/// A key that types something is lost to every other program when it is taken
/// without Ctrl, Alt or Win.
fn takes_a_letter(s: &Shortcut) -> bool {
    let types = s.key.chars().count() == 1 || matches!(&*s.key, "SPACE" | "ENTER" | "BACKSPACE" | "TAB" | "PLUS");
    types && !s.ctrl && !s.alt && !s.win
}

impl Shell {
    pub(super) fn keys_tab(&mut self, ui: &mut Ui, s: &mut Settings, l: &Lang) {
        self.admin_bar(ui, l);
        block(ui, l.get("common.library"), |ui| {
            switch(ui, l.get("keys.on"), "", &mut s.hotkeys_enabled);
            ui.add_enabled(s.hotkeys_enabled, |ui| {
                self.records(ui, l, s, Kind::Key, &LIBRARY);
                if platform::HAS_GLOBAL_KEYS {
                    let global = &mut s.library_hotkeys_global;
                    self.admin_switch(ui, l, l.get("keys.global"), l.get("keys.global_about"), global);
                }
            });
        });
    }

    fn overlay_keys(&mut self, ui: &mut Ui, s: &mut Settings, l: &Lang) {
        if platform::HAS_GLOBAL_KEYS {
            self.admin_switch(ui, l, l.get("keys.on"), "", &mut s.overlay_hotkeys_enabled);
            ui.add_enabled(s.overlay_hotkeys_enabled, |ui| self.records(ui, l, s, Kind::Key, &OVERLAY));
        } else {
            // Only the desktop can take a key while a game is in front.
            setting(ui, l.get("keys.overlay_linux"), l.get("keys.overlay_linux_about"), |ui| {
                if ui.icon_button(Icon::Copy).on_hover_text(ui, l.get("common.copy")).clicked() {
                    let exe = std::env::current_exe().unwrap_or_default();
                    ui.ctx.host_commands.push(HostCommand::Copy(format!("\"{}\" --toggle-overlay", exe.display())));
                }
            });
        }
    }

    pub(super) fn overlay_tab(&mut self, ui: &mut Ui, s: &mut Settings, l: &Lang) {
        self.admin_bar(ui, l);
        block(ui, l.get("common.overlay"), |ui| {
            setting(ui, l.get("keys.section_preview"), l.get("keys.overlay_about"), |ui| {
                if ui.add(Button::new(l.get("common.open")).icon(Icon::Window).prominent()).clicked() {
                    self.system.toggle_overlay(&self.engine, Order::Show);
                }
            });
            segments(ui, l, "settings.theme", ["Auto", "Light", "Dark"], "settings.theme_", &mut s.overlay_theme);
            segments(ui, l, "keys.hotkeys_side", ["Left", "Right"], "keys.side_", &mut s.overlay_hotkeys_side);
            self.overlay_keys(ui, s, l);
        });
        block(ui, l.get("keys.section_gamepad"), |ui| {
            let (title, about) = (l.get("keys.gamepad_enabled").to_owned(), l.get("keys.gamepad_enabled_about").to_owned());
            self.admin_switch(ui, l, &title, &about, &mut s.gamepad_enabled);
            if !s.gamepad_enabled {
                return;
            }
            self.pad_status(ui, l);
            if cfg!(windows) {
                switch(ui, l.get("keys.vibrate_on_nav"), "", &mut s.gamepad_vibrate_on_navigation);
            }
            self.record(ui, l, s, Kind::Pad, COMBO);
        });
        if s.gamepad_enabled {
            block(ui, l.get("keys.section_gamepad_hotkeys"), |ui| {
                self.records(ui, l, s, Kind::Pad, &BUTTONS);
                setting(ui, l.get("keys.pad_layout"), l.get("keys.pad_layout_about"), |_| {});
            });
        }
    }

    fn pad_status(&self, ui: &mut Ui, l: &Lang) {
        let on = self.system.pad_connected() == Some(true);
        let state = if on { "keys.controller_connected" } else { "keys.controller_not_connected" };
        let about = if on { "" } else { l.get("keys.steam_warning") };
        setting(ui, l.get(state), about, |ui| {
            if on && cfg!(windows) && ui.add(Button::new(l.get("keys.controller_test"))).clicked() {
                self.system.shake_pad();
            }
            let r = ui.allocate(Vec2::splat(30.0));
            let (icon, color) = if on { (Icon::PadOn, design::GOOD) } else { (Icon::PadOff, ui.surface.secondary_color()) };
            ui.painter().icon(r.center(), r.width(), icon, color);
        });
        // Nothing tells of a controller that comes or goes.
        ui.ctx.request_repaint_after(Duration::from_secs(1));
    }

    fn records(&mut self, ui: &mut Ui, l: &Lang, s: &mut Settings, kind: Kind, fields: &[Field]) {
        for field in fields {
            self.record(ui, l, s, kind, *field);
        }
    }

    /// A shortcut or buttons, which a click records anew.
    fn record(&mut self, ui: &mut Ui, l: &Lang, s: &mut Settings, kind: Kind, (name, field): Field) {
        let now = field(s).clone();
        let recording = self.settings_page.recording.as_ref().is_some_and(|r| r.name == name);
        let refused = kind == Kind::Key && !recording && self.system.is_refused(&now);
        let about = if refused { l.get("keys.refused") } else { "" };
        setting(ui, l.get(name), about, |ui| {
            ui.spacing = 6.0;
            if recording {
                return self.recorder(ui, l, s, kind, (name, field));
            }
            let first = field(&mut self.settings_page.defaults).clone();
            if now != first && restore(ui, l) {
                self.set_key(l, s, kind, (name, field), first);
            }
            if !now.is_empty() {
                let none = ui.add(Button::icon_only(Icon::Close).small());
                if none.on_hover_text(ui, l.get("keys.none")).clicked() {
                    field(s).clear();
                }
            }
            let shown = if now.is_empty() { "–" } else { &now };
            if c::key_button(ui, shown).on_hover_text(ui, l.get("keys.change")).clicked() {
                let pad = (kind == Kind::Pad).then(|| PadRecorder::start(ui.ctx.waker()));
                self.settings_page.recording = Some(Recording { name, pad, text: String::new() });
            }
        });
    }

    /// Waits for what is pressed. One key is enough; buttons are taken
    /// once the user says so.
    fn recorder(&mut self, ui: &mut Ui, l: &Lang, s: &mut Settings, kind: Kind, field: Field) {
        let Some(r) = &mut self.settings_page.recording else { return };
        let presses = std::mem::take(&mut ui.ctx.input.presses);
        ui.ctx.input.keys.clear();
        ui.ctx.input.text.clear();
        let mut stop = presses.iter().any(|(p, _)| p.code == KeyCode::Escape);
        let mut done = None;
        if let Some(p) = &mut r.pad {
            if let Some(text) = p.poll() {
                r.text = text;
            }
        } else if !stop {
            done = presses.iter().find_map(|(p, m)| pressed(p, *m)).map(|k| k.to_string());
        }
        let hint = l.get(if r.pad.is_some() { "mod.press_buttons" } else { "common.press_keys" });
        c::keycap(ui, if r.text.is_empty() { hint } else { &r.text });
        if !r.text.is_empty() && ui.add(Button::icon_only(Icon::Check).small().prominent()).clicked() {
            done = Some(r.text.clone());
        }
        stop |= ui.add(Button::icon_only(Icon::Close).small()).clicked();
        if stop || done.is_some_and(|text| self.set_key(l, s, kind, field, text)) {
            self.settings_page.recording = None;
        }
    }

    /// Stores it, or says why not.
    fn set_key(&self, l: &Lang, s: &mut Settings, kind: Kind, (name, field): Field, text: String) -> bool {
        let problem = if kind == Kind::Key && takes_a_letter(&Shortcut::parse(&text)) {
            l.get("keys.alone").to_owned()
        } else if kind == Kind::Pad && !is_free(name, &text) {
            l.get("keys.combo_used").to_owned()
        } else if let Some(other) = taken(s, kind, name, &text) {
            l.format("keys.taken", &[&text, &l.get(other)])
        } else {
            *field(s) = text;
            return true;
        };
        self.engine.notify(NoticeKind::Warning, problem);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_is_taken() {
        let mut s = Settings::default();
        assert_eq!(taken(&mut s, Kind::Key, LIBRARY[0].0, "ctrl+shift+m"), Some(LIBRARY[1].0));
        assert_eq!(taken(&mut s, Kind::Key, LIBRARY[1].0, "Ctrl+Shift+M"), None);
        assert_eq!(taken(&mut s, Kind::Pad, COMBO.0, "XB RB"), Some(BUTTONS[4].0));
        assert_eq!(taken(&mut s, Kind::Pad, BUTTONS[0].0, "XB LT"), Some(BUTTONS[3].0));
        assert_eq!(taken(&mut s, Kind::Pad, BUTTONS[0].0, ""), None);
        let (combo, select) = (COMBO.0, BUTTONS[0].0);
        assert!(is_free(combo, "XB Back+XB Start") && is_free(combo, "") && is_free(select, "XB LS"));
        assert!(!is_free(combo, "XB LS") && !is_free(select, "XB ↑") && is_free(select, "XB Back+XB ↑"));
        // As they come, no two are the same.
        for (name, field) in BUTTONS {
            let text = field(&mut s).clone();
            assert!(is_free(name, &text) && taken(&mut s, Kind::Pad, name, &text).is_none(), "{name}");
        }
    }

    #[test]
    fn letters_need_a_modifier() {
        let bad = |t: &str| takes_a_letter(&Shortcut::parse(t));
        assert!(bad("W") && bad("Shift+1") && bad("SPACE"));
        assert!(!bad("Alt+W") && !bad("F5") && !bad("NUM7") && !bad("INSERT"));
    }
}
