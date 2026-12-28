//! The first start, and the choice of the language.

use flairx_core::lang::Lang;
use flairx_core::Game;
use rust_glass::prelude::*;

use crate::components::ROW;
use crate::design::{self, CORNER, PAD};
use crate::shell::Shell;

impl Shell {
    /// All there is until a game is chosen.
    pub fn welcome(&mut self, ctx: &mut Context, area: Rect) {
        let r = Rect::from_center_size(area.center(), vec2(580.0, 330.0)).clamp_inside(area);
        Panel::new("welcome", r).corner(Corner::Circular(CORNER * 1.7)).padding(PAD * 1.5).show(ctx, |ui| {
            let dim = ui.surface.secondary_color();
            ui.heading("FlairX");
            ui.styled_text(self.lang.get("game.welcome"), TextStyle::new(14.0), dim);
            ui.space(8.0);
            let mut picked = None;
            for pair in Game::ALL.chunks(2) {
                ui.grid(2, 10.0, |ui, i| {
                    let Some(g) = pair.get(i) else { return };
                    let w = ui.available_width();
                    let b = Button::new(g.title()).tinted(design::game_color(*g)).large().width(w);
                    if ui.add(b).clicked() {
                        picked = Some(*g);
                    }
                });
            }
            if picked.is_some() {
                self.pick_game(picked);
            }
            ui.space(ROW * 0.3);
            let w = ui.available_width();
            self.language_picker(ui, w);
        });
    }

    /// True when another language was chosen.
    pub fn language_picker(&mut self, ui: &mut Ui, width: f32) -> bool {
        if self.languages.is_empty() {
            self.languages = Lang::available(&self.engine.paths().language());
        }
        let names: Vec<&str> = self.languages.iter().map(|(_, n)| n.as_str()).collect();
        let mut at = self.languages.iter().position(|(code, _)| *code == self.lang.code).unwrap_or(0);
        let picked = ComboBox::new(&mut at, &names).width(width).show(ui);
        if picked {
            let code = &self.languages[at].0;
            self.engine.set_language(code);
            crate::fonts::load(ui.ctx, self.engine.paths(), code);
        }
        picked
    }
}
