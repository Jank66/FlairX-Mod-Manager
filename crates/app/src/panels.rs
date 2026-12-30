//! The first start, and the choice of the language.

use flairx_core::lang::Lang;
use rust_glass::prelude::*;

use crate::components::ROW;
use crate::design::{CORNER, PAD};
use crate::game_picker::{SPACE, game_tiles};
use crate::shell::Shell;

impl Shell {
    /// All there is until a game is chosen. A click on the logo comes back to
    /// it.
    pub fn welcome(&mut self, ctx: &mut Context, area: Rect) {
        let r = Rect::from_center_size(area.center(), vec2(580.0, 368.0)).clamp_inside(area);
        Panel::new("welcome", r).corner(Corner::Circular(CORNER * 1.7)).padding(PAD * 1.5).show(ctx, |ui| {
            let dim = ui.surface.secondary_color();
            ui.heading("FlairX");
            ui.styled_text(self.lang.get("game.welcome"), TextStyle::new(14.0), dim);
            ui.space(8.0);
            let size = vec2((ui.available_width() - SPACE) * 0.5, 64.0);
            let (start, now) = (ui.next_pos(), self.settings.game());
            let picked = game_tiles(ui, start, size, now, 1.0);
            ui.space(3.0 * size.y + 2.0 * SPACE);
            if picked.is_some() {
                self.home = false;
                ui.ctx.request_repaint();
                if picked != now {
                    self.pick_game(picked);
                }
            }
            ui.space(ROW * 0.3);
            let w = ui.available_width();
            self.language_picker(ui, w);
        });
    }

    /// True when another language was chosen.
    pub fn language_picker(&mut self, ui: &mut Ui, width: f32) -> bool {
        if self.languages.is_empty() {
            let dir = self.engine.paths().language();
            self.languages = Lang::available(&dir);
            self.system_language = Lang::detect(&dir, &flairx_core::platform::locale());
        }
        // The language of the system comes first, then all by name.
        let system = self.languages.iter().position(|(code, _)| *code == self.system_language).unwrap_or(0);
        let auto = self.languages.get(system).map_or("–", |(_, n)| n);
        let auto = self.lang.format("common.automatic", &[&auto]);
        let names: Vec<&str> = std::iter::once(&auto).chain(self.languages.iter().map(|(_, n)| n)).map(|n| n.as_str()).collect();
        let now = self.languages.iter().position(|(code, _)| *code == self.lang.code).unwrap_or(0);
        let mut at = if self.engine.settings().language_of_system { 0 } else { now + 1 };
        let picked = ComboBox::new(&mut at, &names).width(width).columns(196.0).show(ui);
        if picked && let Some((code, _)) = self.languages.get(if at == 0 { system } else { at - 1 }) {
            self.engine.set_language(code, at == 0);
            crate::fonts::load(ui.ctx, self.engine.paths(), code);
        }
        picked
    }
}
