//! A page that is opened puts itself together: its tiles and blocks fly in
//! one after the other, as a wave from the side the page is on. The parts of
//! the program are to the left and right, as on the tab bar, and what the
//! rail has is above and below. Whatever has arrived rests, so every frame of
//! it draws less than the one before.

use flairx_core::library::View;
use rust_glass::paint::Tilt;
use rust_glass::prelude::*;

use crate::components::smooth;
use crate::rail::PLACES;
use crate::settings_page::TABS;
use crate::shell::{PAGES, Page, Shell};

/// Seconds from the first to the last one, and that each of them takes.
const WAVE: f32 = 0.16;
const EACH: f32 = 0.36;

#[derive(Clone, Copy)]
struct Arrival {
    from: Vec2,
    age: f32,
    /// The place in the wave of the first piece there is.
    first: f32,
}

fn key() -> Id {
    Id::new("arrival")
}

/// Lets the page come in that is drawn from now on.
pub fn start(ctx: &mut Context, from: Vec2) {
    if !ctx.theme.reduce_motion {
        ctx.set(key(), Arrival { from, age: 0.0, first: 1.0 });
        ctx.request_repaint();
    }
}

/// Goes on with it, once a frame and before the pages are drawn.
pub fn go_on(ctx: &mut Context) {
    let Some(mut a) = ctx.try_get::<Arrival>(key()) else { return };
    if a.age > WAVE + EACH || ctx.theme.reduce_motion {
        return;
    }
    a.age += ctx.dt;
    ctx.set(key(), a);
    ctx.request_repaint();
}

/// How far a piece at `r` has come: how much of it is seen, and what is left
/// of its way, which goes a little below 0. `None` once it is there.
fn way(ctx: &mut Context, r: Rect) -> Option<(Arrival, f32, f32)> {
    if ctx.theme.reduce_motion {
        return None;
    }
    let mut a = ctx.try_get::<Arrival>(key())?;
    let at = r.center() - ctx.screen.min;
    let (u, v) = (at.x / ctx.screen.width(), at.y / ctx.screen.height());
    // The first ones are those that go the farthest.
    let along = |at: f32, from: f32| if from < 0.0 { 1.0 - at } else { at };
    let turn = if a.from.x != 0.0 { along(u, a.from.x) * 0.7 + v * 0.3 } else { along(v, a.from.y) * 0.75 + u * 0.25 };
    let turn = turn.clamp(0.0, 1.0);
    if turn < a.first {
        // Found out in the first frame, when nothing has moved yet.
        a.first = turn;
        ctx.set(key(), a);
    }
    let t = (a.age - WAVE * (turn - a.first)) / EACH;
    if t >= 1.0 {
        return None;
    }
    let left = 1.0 - t.max(0.0);
    // Out of its place, a little over it, and back.
    let left = left * left * (2.5 * left - 1.5);
    Some((a, smooth(-0.04, 0.34, t), left))
}

/// How much of a piece at `r` is seen, for what is drawn apart from it.
pub fn seen(ctx: &mut Context, r: Rect) -> f32 {
    way(ctx, r).map_or(1.0, |(_, seen, _)| seen)
}

/// Draws a piece of the page at `r` on its way there.
pub fn piece<R>(ui: &mut Ui, r: Rect, f: impl FnOnce(&mut Ui) -> R) -> R {
    let Some((a, seen, left)) = way(ui.ctx, r) else { return f(ui) };
    let (mask, opacity) = (ui.mask, ui.opacity);
    ui.opacity *= seen;
    // It is on a large card with its middle on the side it comes from. What
    // is far away there is smaller and nearer to that middle, and leans.
    const FAR: f32 = 520.0;
    let away = r.center() + a.from * FAR;
    let card = Rect::from_center_size(away, r.size() + Vec2::splat(2.0 * FAR + 200.0));
    let tilt = Tilt { at: a.from, lean: 0.10 * left, light: 0.0 };
    ui.mask = ui.painter().add_card(card, tilt, 1.0 - 0.10 * left);
    let out = f(ui);
    (ui.mask, ui.opacity) = (mask, opacity);
    out
}

impl Shell {
    fn place_in_rail(&self) -> usize {
        match self.page {
            Page::Settings => TABS.iter().position(|(t, ..)| *t == self.settings_page.tab).unwrap_or(0),
            Page::Library => match &self.view {
                View::Category(name) => 1000 + self.rail_categories.iter().position(|c| c.name == *name).unwrap_or(0),
                View::Tag(tag) => 100 + self.tags.iter().position(|(t, _)| t == tag).unwrap_or(0),
                view => PLACES.iter().position(|(v, ..)| v == view).unwrap_or(0),
            },
            Page::Browse | Page::Presets => 0,
        }
    }

    /// Runs before the pages are drawn.
    pub fn arrive(&mut self, ctx: &mut Context) {
        let part = PAGES.iter().position(|(p, ..)| *p == self.page).unwrap_or(0);
        let now = (part, self.place_in_rail());
        go_on(ctx);
        let Some(was) = self.opened.replace(now).filter(|was| *was != now) else { return };
        let side = |was: usize, now: usize| if now > was { 1.0 } else { -1.0 };
        let other = was.0 != now.0;
        start(ctx, if other { vec2(side(was.0, now.0), 0.0) } else { vec2(0.0, side(was.1, now.1)) });
    }
}
