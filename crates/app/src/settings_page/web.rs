//! The panel in the browser: its address, who may use it, and its
//! certificate.

use std::time::Duration;

#[cfg(windows)]
use flairx_core::NoticeKind;
use flairx_core::lang::Lang;
use flairx_core::platform;
use flairx_core::settings::Settings;
use flairx_web::Status;
use rust_glass::prelude::*;

#[cfg(windows)]
use super::action;
use crate::components::{self as c, block, setting};
use crate::shell::Shell;

/// Width of the QR code.
const CODE: f32 = 210.0;

impl Shell {
    pub(super) fn web_tab(&mut self, ui: &mut Ui, s: &mut Settings, l: &Lang) {
        let status = self.panel.status();
        self.admin_bar(ui, l);
        block(ui, l.get("panel.title"), |ui| {
            let (title, about) = (l.get("panel.on"), l.get("panel.on_about"));
            if self.admin_switch(ui, l, title, about, &mut s.web_panel_enabled) && s.web_panel_enabled {
                s.run_as_admin = None;
                self.settings_page.asks_for_admin = platform::lacks_admin();
            }
            if s.web_panel_enabled {
                self.web_address(ui, l, &status);
            }
        });
        if !s.web_panel_enabled {
            return;
        }
        if let Status::On { url, .. } = &status {
            self.web_devices(ui, l, url);
        }
        self.web_certificate(ui, l, &status);
        block(ui, l.get("panel.network"), |ui| {
            let now = ui.ctx.time as u64 / 5;
            let nets = self.settings_page.nets.get(&self.engine, now, |_| flairx_web::nets()).cloned().unwrap_or_default();
            let auto = l.format("common.automatic", &[&nets.first().map_or("–".into(), |n| n.ip.to_string())]);
            let names: Vec<String> = nets.iter().map(|n| format!("{} ({})", n.ip, n.card)).collect();
            let names: Vec<&str> = std::iter::once(&*auto).chain(names.iter().map(|n| &**n)).collect();
            let mut at = nets.iter().position(|n| n.ip.to_string() == s.web_panel_address).map_or(0, |i| i + 1);
            setting(ui, l.get("panel.network"), l.get("panel.network_about"), |ui| {
                if ComboBox::new(&mut at, &names).width(280.0).show(ui) {
                    s.web_panel_address = at.checked_sub(1).map(|i| nets[i].ip.to_string()).unwrap_or_default();
                }
            });
            setting(ui, l.get("panel.port"), "", |ui| {
                ui.label(&s.web_panel_port.to_string());
                ui.add(Stepper::new(&mut s.web_panel_port, 1024..=65535));
            });
        });
    }

    /// Not by opening the file: the wizard of Windows puts it by itself where
    /// nobody trusts it.
    #[cfg(windows)]
    fn trust_here(&self) {
        let panel = self.panel.clone();
        self.spawn(move |e| {
            let Some(der) = panel.authority() else { return };
            if e.report(platform::trust(&der)) == Some(true) {
                e.notify(NoticeKind::Success, e.lang().get("panel.cert_trusted"));
            }
        });
    }

    /// Keys reach the game only from an administrator, see
    /// [`Settings::wants_admin`].
    pub(super) fn ask_for_admin(&mut self, l: &Lang) {
        self.confirm(l.get("settings.as_admin"), l.get("settings.admin_ask").into(), l.get("settings.admin_now"), Shell::become_admin);
    }

    fn web_address(&mut self, ui: &mut Ui, l: &Lang, status: &Status) {
        let text = match status {
            Status::On { url, .. } => url.clone(),
            Status::Off => l.get("panel.starting").to_owned(),
            Status::NoNetwork => l.get("panel.no_network").to_owned(),
            Status::Failed(e) => l.format("panel.failed_start", &[e]),
        };
        ui.space(4.0);
        c::status(ui, matches!(status, Status::On { .. }), &text);
        let Status::On { url, by_name, .. } = status else { return };
        setting(ui, l.get("panel.address"), by_name.as_deref().unwrap_or_default(), |ui| {
            if ui.icon_button(Icon::External).on_hover_text(ui, l.get("common.open")).clicked() {
                // With the code, so this browser is let in at once.
                let code = self.panel.code();
                self.engine.report(platform::open(&format!("{url}/#{}", code.link)));
            }
            if ui.icon_button(Icon::Copy).on_hover_text(ui, l.get("common.copy")).clicked() {
                ui.ctx.copy_text(url.clone());
            }
        });
    }

    fn web_devices(&mut self, ui: &mut Ui, l: &Lang, url: &str) {
        let devices = self.panel.devices();
        block(ui, l.get("panel.devices"), |ui| {
            // Who has none came for the code.
            let shows = self.settings_page.shows_code || devices.is_empty();
            let about = if shows { "" } else { l.get("panel.firewall") };
            setting(ui, l.get("panel.new_device"), about, |ui| {
                if shows && ui.icon_button(Icon::Copy).on_hover_text(ui, l.get("panel.copy_code")).clicked() {
                    ui.ctx.copy_text(self.panel.code().digits);
                }
                let key = if shows { "panel.hide_code" } else { "panel.show_code" };
                if !devices.is_empty() && ui.add(Button::new(l.get(key))).clicked() {
                    self.settings_page.shows_code ^= true;
                }
            });
            if shows {
                self.web_code(ui, l, url);
            }
            for d in &devices {
                let about = l.format("panel.last_seen", &[&d.seen]);
                setting(ui, &d.name, &about, |ui| {
                    if ui.icon_button(Icon::Trash).clicked() {
                        self.panel.send_away(d);
                    }
                });
            }
        });
    }

    fn web_code(&mut self, ui: &mut Ui, l: &Lang, url: &str) {
        let code = self.panel.code();
        // It is good only while it is shown, so say that it is.
        ui.ctx.request_repaint_after(Duration::from_secs(20));
        let w = ui.available_width();
        let r = ui.allocate(vec2(w, CODE + 16.0));
        let square = Rect::from_min_size(r.min + vec2(0.0, 6.0), Vec2::splat(CODE));
        let rows = flairx_web::qr(&format!("{url}/#{}", code.link));
        {
            // Dark on white with a margin, or cameras do not see it.
            let ppp = ui.ctx.pixels_per_point;
            let mut p = ui.painter();
            p.fill(square, 10.0, Color::WHITE);
            let size = CODE / (rows.len() as f32 + 6.0);
            let px = |v: f32| (v * ppp).round() / ppp;
            for (y, row) in rows.iter().enumerate() {
                let mut x = 0;
                for part in row.chunk_by(|a, b| a == b) {
                    if part[0] {
                        let at = |x: usize, y: usize| {
                            square.min + vec2(px((x as f32 + 3.0) * size), px((y as f32 + 3.0) * size))
                        };
                        p.fill(Rect { min: at(x, y), max: at(x + part.len(), y + 1) }, 0.0, Color::BLACK);
                    }
                    x += part.len();
                }
            }
        }
        let side = Rect { min: vec2(square.max.x + 20.0, square.min.y), max: vec2(r.max.x, square.max.y) };
        ui.in_rect("web code", side, |ui| {
            let digits = format!("{} {}", &code.digits[..4], &code.digits[4..]);
            let color = ui.surface.text_color();
            ui.styled_text(&digits, TextStyle::new(30.0).weight(Weight::Bold).mono(), color);
            ui.secondary(url);
            ui.space(8.0);
            ui.secondary(l.get("panel.scan"));
            ui.space(6.0);
            ui.secondary(l.get("panel.firewall"));
        });
    }

    fn web_certificate(&mut self, ui: &mut Ui, l: &Lang, status: &Status) {
        let Status::On { fingerprint, .. } = status else { return };
        block(ui, l.get("panel.cert"), |ui| {
            let dir = self.panel.dir().to_path_buf();
            if let Some(print) = fingerprint {
                #[cfg(windows)]
                {
                    let (title, about) = (l.get("panel.cert_here"), l.get("panel.cert_here_about"));
                    if action(ui, title, about, Icon::Check, l.get("panel.cert_trust")) {
                        self.trust_here();
                    }
                }
                setting(ui, l.get("panel.cert_print"), print, |ui| {
                    if ui.icon_button(Icon::Copy).on_hover_text(ui, l.get("common.copy")).clicked() {
                        ui.ctx.copy_text(print.clone());
                    }
                });
            }
            let used = if fingerprint.is_none() { l.get("panel.cert_own_used") } else { l.get("panel.cert_own_about") };
            setting(ui, l.get("panel.cert_own"), used, |ui| {
                if ui.icon_button(Icon::Folder).on_hover_text(ui, l.get("common.open_folder")).clicked() {
                    self.open_path(&dir);
                }
            });
        });
    }

    /// Starts and stops the panel as the settings say.
    pub fn keep_panel(&mut self, ctx: &Context) {
        let s = &self.settings;
        self.panel.configure(s.web_panel_enabled, s.web_panel_port, &s.web_panel_address);
        if s.web_panel_enabled {
            let c = ctx.theme.accent;
            self.panel.set_accent([c.r, c.g, c.b].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
        }
    }
}
