//! The choice of the game, beside the name of the program: a drop of glass in
//! the color of the game, which pours out into one for each game.

use flairx_core::Game;
use rust_glass::accessibility::Role;
use rust_glass::context::Cursor;
use rust_glass::material::Glass;
use rust_glass::paint::Feather;
use rust_glass::prelude::*;
use rust_glass::widgets::popup::{PopupFrom, popup_cover, popup_from, popup_progress};
use rust_glass::widgets::press::PressEffect;

use crate::bubble::SOAP;
use crate::design::{self, game_color};
use crate::game_effects;
use crate::shell::Shell;

const HEIGHT: f32 = 32.0;
/// A drop in the menu, and the room between two.
const TILE: Vec2 = Vec2 { x: 192.0, y: 58.0 };
pub const SPACE: f32 = 8.0;
/// Seconds the color of another game takes to flood the button.
const FLOOD: f64 = 0.55;
/// How fast it moves in the button when nobody touches it.
const CALM: f32 = 0.7;

/// The glass of the bubble, flatter, so that it leaves what moves in it alone.
pub const GEL: Material = Material { refraction: 9.0, depth: 7.0, dispersion: 0.7, ..SOAP };

/// What players call it, where its name does not fit.
fn nickname(game: Game) -> &'static str {
    match game {
        Game::Zzz => "ZZZ",
        Game::Wuthering => "WuWa",
        Game::StarRail => "HSR",
        Game::Genshin => "Genshin",
        Game::Honkai3 => "HI3",
        Game::Endfield => "Endfield",
    }
}

/// How a drop looks in this frame.
struct Look {
    rect: Rect,
    round: f32,
    /// How much light is in it, from 0 to 1.
    lively: f32,
    /// How far the light in it has moved.
    turn: f32,
    pointer: Option<Vec2>,
    /// How bright the edge is.
    edge: f32,
    /// The game before this one, and how far this one has come.
    before: Option<(Game, f32)>,
}

/// Runs the light of the drop `id`. It moves under the pointer, and one that
/// is `awake` always does, more calmly, while the window is in use.
fn light(ctx: &mut Context, id: Id, hovered: bool, awake: bool) -> (f32, f32) {
    let lively = ctx.animate_bool(id.with("lively"), hovered, Tuning::SMOOTH).clamp(0.0, 1.0);
    let mut turn: f32 = ctx.get(id.with("turn"));
    if lively > 0.01 && !ctx.theme.reduce_motion {
        let calm = if awake { CALM } else { 0.0 };
        turn += ctx.dt * (calm + (1.6 - calm) * lively);
        ctx.set(id.with("turn"), turn);
        ctx.request_repaint();
    } else if awake && ctx.window.focused && !ctx.theme.reduce_motion {
        turn += ctx.dt * CALM;
        ctx.set(id.with("turn"), turn);
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    }
    (lively, turn)
}

/// Draws the drop of a game, with what moves in it.
fn drop(ui: &mut Ui, id: Id, game: Game, look: &Look) {
    let color = game_color(game);
    let Look { rect: r, round, lively, turn, pointer, edge, before } = *look;
    let corner = Corner::Circular(round);
    let mut glass = Glass::new(r, corner, Material { shadow: 0.16 + 0.12 * lively, shadow_radius: 8.0, ..GEL });
    ui.ctx.prepare_glass(id.with("glass"), &mut glass, true);
    let mut p = ui.painter();
    let ends = |c: Color| (c.lerp(Color::WHITE, 0.10 + 0.08 * lively), c.lerp(Color::BLACK, 0.36));
    let (from, to) = ends(before.map_or(color, |b| game_color(b.0)));
    p.gradient(r, corner, from, to, vec2(0.7, 0.7));
    let mask = p.add_mask(r, corner, false, Feather::default());
    let mut lamps = Vec::new();
    p.with_mask(mask, |p| {
        if let Some((_, t)) = before {
            // The new color spreads from the left like ink.
            let size = (r.width() + r.height()) * 2.0 * t;
            let ink = Rect::from_center_size(vec2(r.min.x, r.center().y), Vec2::splat(size));
            let c = ends(color).0.lerp(ends(color).1, 0.35);
            p.fill(ink, Corner::Circular(size * 0.5), c);
        }
        let (c, half) = (r.center(), r.size() * 0.5);
        let glows = [color.lerp(Color::WHITE, 0.45), color.lerp(design::NEW, 0.55), color.lerp(design::GO, 0.55)];
        for (i, glow) in glows.into_iter().enumerate() {
            let i = i as f32;
            let at = c + vec2(half.x * 0.78 * (turn + i * 2.1).cos(), half.y * 0.7 * (turn * 1.3 + i * 2.6).sin());
            let blob = Rect::from_center_size(at, vec2(half.x * 0.5, half.y * 0.8));
            p.shadow(blob, Corner::Circular(half.y * 0.4), half.y * 0.9, glow.fade(0.30 + 0.32 * lively));
        }
        lamps = game_effects::draw(p, game, r, turn, lively, pointer, before.map_or(1.0, |b| b.1));
        if let Some(at) = pointer.filter(|_| lively > 0.01) {
            let spot = Rect::from_center_size(at, Vec2::splat(18.0));
            p.shadow(spot, Corner::Circular(9.0), 22.0, Color::white(0.42 * lively));
        }
    });
    p.glass(&glass);
    game_effects::edge(&mut p, color, r, round, &lamps, edge);
}

impl Shell {
    /// Shows the choice in `r`, at its right end.
    pub fn game_picker(&mut self, ui: &mut Ui, r: Rect) {
        let Some(now) = self.settings.game() else { return };
        let r = Rect { min: vec2(r.min.x, r.center().y - HEIGHT * 0.5), max: vec2(r.max.x, r.center().y + HEIGHT * 0.5) };
        let id = ui.make_id("game");
        let hit = ui.interact(id, r, Sense::Click);
        ui.ctx.focusable(id);
        if hit.hovered {
            ui.ctx.cursor = Cursor::Pointer;
        }
        if hit.clicked && !ui.ctx.popup_open(id) {
            ui.ctx.set_popup(id, true);
        }
        let open = ui.ctx.popup_open(id);
        if let Some(n) = ui.access(id, Role::ComboBox, r) {
            n.label(now.title()).expanded(open);
        }
        let press = PressEffect::update(ui.ctx, &hit, 1.0);

        // Another game floods it with its color.
        let key = id.with("flood");
        let (mut last, mut from, mut since): (Option<Game>, Option<Game>, f64) = ui.ctx.get(key);
        if last != Some(now) {
            (from, since) = (last, ui.ctx.time);
            last = Some(now);
            ui.ctx.set(key, (last, from, since));
        }
        let t = ((ui.ctx.time - since) / FLOOD) as f32;
        let before = from.filter(|_| t < 1.0 && !ui.ctx.theme.reduce_motion).map(|g| {
            ui.ctx.request_repaint();
            (g, 1.0 - (1.0 - t.max(0.0)).powi(3))
        });

        let (lively, turn) = light(ui.ctx, id, hit.hovered || hit.focused || before.is_some(), true);
        let left = 1.0 - popup_cover(ui.ctx, id);
        let shown = ui.opacity;
        ui.opacity *= left;
        let pointer = ui.ctx.input.pointer;
        let round = press.rect.height() * 0.5;
        drop(ui, id, now, &Look { rect: press.rect, round, lively, turn, pointer, edge: 1.0, before });
        let style = TextStyle::new(13.5).weight(Weight::Bold);
        let room = r.width() - 14.0 - 28.0;
        let full = ui.layout_text(now.title(), &style);
        let fits = full.size.x <= room;
        let name = if fits { full } else { ui.layout_text(nickname(now), &style.truncate(room)) };
        let (b, k) = (press.rect, press.scale);
        let mut p = ui.painter();
        let place = Rect::from_center_size(vec2(b.min.x + 14.0 + name.size.x * 0.5 * k, b.center().y), name.size);
        p.shadow(place.shrink(3.0), Corner::Circular(5.0), 8.0, Color::black(0.30));
        p.text_centered(place, &name, Color::WHITE, k);
        p.icon(vec2(b.max.x - 16.0, b.center().y), 14.0 * k, Icon::ChevronsUpDown, Color::white(0.8));
        ui.focus_ring(id, b, Corner::Circular(round));
        ui.opacity = shown;
        if !fits && !open {
            hit.on_hover_text(ui, now.title());
        }

        let mut picked = None;
        let from = PopupFrom::Fill { rect: press.rect, corner: Corner::Circular(round) };
        popup_from(ui.ctx, id, from, TILE.x * 2.0 + SPACE * 3.0 + 6.0, |ui| {
            let t = popup_progress(ui.ctx, id);
            let start = ui.next_pos() + Vec2::splat((SPACE + 6.0) * 0.5 - 1.0);
            picked = game_tiles(ui, start, TILE, Some(now), t);
            let rows = Game::ALL.len().div_ceil(2) as f32;
            ui.space(rows * (TILE.y + SPACE) + 4.0);
        });
        if let Some(game) = picked {
            ui.ctx.set_popup(id, false);
            if game != now {
                self.pick_game(Some(game));
            }
        }
    }
}

/// The games in two columns from `start`, one after the other as `t` goes from
/// 0 to 1. Returns the one that was clicked.
pub fn game_tiles(ui: &mut Ui, start: Vec2, size: Vec2, now: Option<Game>, t: f32) -> Option<Game> {
    let mut picked = None;
    for (i, game) in Game::ALL.into_iter().enumerate() {
        let at = start + vec2((i % 2) as f32 * (size.x + SPACE), (i / 2) as f32 * (size.y + SPACE));
        let up = ((t - 0.25 - i as f32 * 0.05) / 0.45).clamp(0.0, 1.0);
        if game_tile(ui, Rect::from_min_size(at, size), game, now == Some(game), up * up * (3.0 - 2.0 * up)) {
            picked = Some(game);
        }
    }
    picked
}

/// One game in the menu, which has come up by `up`. True when it was clicked.
fn game_tile(ui: &mut Ui, r: Rect, game: Game, now: bool, up: f32) -> bool {
    let id = ui.make_id(("game", game.tag()));
    let hit = ui.interact(id, r, Sense::Click);
    ui.ctx.focusable(id);
    if hit.hovered {
        ui.ctx.cursor = Cursor::Pointer;
    }
    if let Some(n) = ui.access(id, Role::MenuItem, r) {
        n.label(game.title()).selected(now);
    }
    let press = PressEffect::update(ui.ctx, &hit, 1.0);
    let (lively, turn) = light(ui.ctx, id, hit.hovered || hit.focused, false);
    let still = ui.ctx.theme.reduce_motion;
    let (rise, grow) = if still { (0.0, 0.0) } else { (16.0 * (1.0 - up), 2.5 * lively) };
    let b = press.rect.translate(vec2(0.0, rise)).expand(grow);
    let shown = ui.opacity;
    ui.opacity *= up;
    let pointer = ui.ctx.input.pointer;
    drop(ui, id, game, &Look { rect: b, round: 16.0, lively, turn, pointer, edge: lively, before: None });
    let name = ui.layout_text(game.title(), &TextStyle::new(14.0).weight(Weight::Bold).truncate(r.width() - 42.0));
    let tag = ui.layout_text(game.tag(), &TextStyle::new(11.0).weight(Weight::Medium));
    let mut p = ui.painter();
    let (x, y) = (b.min.x + 14.0 + grow, b.center().y);
    let text = Rect::from_min_size(vec2(x, y - 13.0), vec2(name.size.x, 24.0));
    p.shadow(text, Corner::Circular(8.0), 10.0, Color::black(0.28));
    p.text(vec2(x, y - name.size.y + 1.5), &name, Color::WHITE);
    p.text(vec2(x, y + 3.0), &tag, Color::white(0.78));
    if now {
        p.icon(vec2(b.max.x - 18.0, y), 16.0, Icon::Check, Color::WHITE);
    }
    ui.focus_ring(id, b, Corner::Circular(16.0));
    ui.opacity = shown;
    hit.clicked
}
