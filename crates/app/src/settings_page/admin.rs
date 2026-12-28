//! Tells where the rights of an administrator are missing. Games run with
//! them, and Windows keeps what other programs do from such a game.

use flairx_core::lang::Lang;
use flairx_core::platform;
use rust_glass::prelude::*;

use crate::arrive;
use crate::components::setting;
use crate::design;
use crate::shell::Shell;

const YELLOW: Color = Color::hex(0xF5C02E);
const BADGE: f32 = 34.0;

impl Shell {
    /// Above a page with settings that need them, while they are missing.
    pub(super) fn admin_bar(&mut self, ui: &mut Ui, l: &Lang) {
        if !platform::lacks_admin() {
            return;
        }
        ui.space(10.0);
        let r = Rect::from_min_size(ui.next_pos(), vec2(ui.available_width(), 60.0));
        arrive::piece(ui, r, |ui| self.draw_admin_bar(ui, l));
    }

    fn draw_admin_bar(&mut self, ui: &mut Ui, l: &Lang) {
        let w = ui.available_width();
        let button = Button::new(l.get("settings.admin_now")).icon(Icon::Refresh);
        let side = 190.0;
        let left = w - side - BADGE - 42.0;
        let style = TextStyle::new(13.5).weight(Weight::Semibold).wrap(left);
        let title = ui.layout_text(l.get("settings.admin_bar"), &style);
        let about = ui.layout_text(l.get("settings.admin_bar_about"), &TextStyle::new(12.0).wrap(left));
        let high = title.size.y + 3.0 + about.size.y;
        let r = ui.allocate(vec2(w, (high + 24.0).max(BADGE + 20.0)));
        let id = Id::new("admin bar");
        let material = design::BLOCK.tinted(YELLOW.alpha(0.22));
        ui.glass(id, r, Corner::Circular(design::CORNER * 1.4), material, false);
        let badge = Rect::from_center_size(vec2(r.min.x + 14.0 + BADGE * 0.5, r.center().y), Vec2::splat(BADGE));
        let (text, dim) = (ui.surface.text_color(), ui.surface.secondary_color());
        let at = vec2(badge.max.x + 14.0, r.center().y - high * 0.5);
        let mut p = ui.painter();
        p.fill(badge, Corner::Circular(BADGE * 0.5), YELLOW);
        p.icon(badge.center() - vec2(0.0, 1.0), 19.0, Icon::Warning, Color::hex(0x2A2000));
        p.text(at, &title, text);
        p.text(at + vec2(0.0, title.size.y + 3.0), &about, dim);
        let place = rect(r.max.x - side - 14.0, r.center().y - 17.0, side, 34.0);
        ui.in_rect("admin now", place, |ui| {
            ui.horizontal_right(|ui| self.settings_page.asks_for_admin |= ui.add(button).clicked());
        });
    }

    /// The yellow sign beside the control of a setting that needs them.
    pub(super) fn admin_mark(&mut self, ui: &mut Ui, l: &Lang) {
        if platform::lacks_admin() {
            let mark = Button::icon_only(Icon::Warning).small().tinted(YELLOW);
            self.settings_page.asks_for_admin |= ui.add(mark).on_hover_text(ui, l.get("settings.admin_mark")).clicked();
        }
    }

    /// A switch for something that needs them.
    pub(super) fn admin_switch(&mut self, ui: &mut Ui, l: &Lang, title: &str, about: &str, on: &mut bool) -> bool {
        let before = *on;
        setting(ui, title, about, |ui| {
            self.admin_mark(ui, l);
            let accent = ui.ctx.theme.accent;
            ui.add(Toggle::new(on).tint(accent));
        });
        *on != before
    }
}
