//! The page of one mod, from the library or from GameBanana: a pane that
//! grows out of its tile over the whole grid, with a stage for its pictures.

use rust_glass::accessibility::Role;
use rust_glass::input::Key;
use rust_glass::prelude::*;
use rust_glass::widgets::press::PressEffect;

use crate::bar::BELOW;
use crate::components::{self as c, Picture};
use crate::design::{self, CORNER, GAP, PAD};

/// Width of the column beside the pictures.
const SIDE: f32 = 384.0;

/// A pane over the page in `area`. `from` is the tile it grows out of and
/// shrinks back into. `f` gets the places for the pictures and the column
/// beside them; it runs while the page is `open`.
pub fn page<R>(
    ctx: &mut Context,
    id: &str,
    area: Rect,
    from: Rect,
    open: bool,
    f: impl FnOnce(&mut Ui, Rect, Rect) -> R,
) -> Option<R> {
    let id = Id::new(("page", id));
    let t = ctx.animate_bool(id, open, if open { Tuning::new(0.46, 0.80) } else { Tuning::new(0.34, 1.0) });
    if t < 0.004 && !open {
        return None;
    }
    let full = Rect { min: vec2(area.min.x + GAP, BELOW), max: area.max - Vec2::splat(GAP) };
    let from = if from.is_positive() { from } else { full.scale_from_center(0.9, 0.9) };
    // Its glass is all of the window, so nothing looks out around the bars.
    let all = ctx.screen;
    let edge = if ctx.window.maximized { 0.0 } else { design::WINDOW_CORNER };
    let at = |a: f32, b: f32| a + (b - a) * t;
    let r = Rect {
        min: vec2(at(from.min.x, all.min.x), at(from.min.y, all.min.y)),
        max: vec2(at(from.max.x, all.max.x), at(from.max.y, all.max.y)),
    };
    // Under the bars, so the tab bar stays over it.
    let layer = ctx.layer(id, Order::Content);
    // What is below rests while the page is open, also where it looks out
    // around the page and the bars.
    let block = if open { Rect { min: vec2(area.min.x, ctx.screen.min.y), max: area.max } } else { r };
    ctx.interact(id.with("block"), block, Rect::EVERYTHING, layer, Sense::Hover);
    let k = t.clamp(0.0, 1.0);
    let mut glass = Glass::new(r, Corner::Circular(at(CORNER * 1.6, edge).max(0.0)), design::PAGE).presence((k * 4.0).min(1.0));
    let back = ctx.prepare_glass(id, &mut glass, false);
    ctx.painter(layer, Rect::EVERYTHING).glass(&glass);
    if !open {
        return None;
    }
    // The tab bar floats over the bottom of the pane.
    let inner = Rect { min: full.min + Vec2::splat(PAD), max: full.max - vec2(PAD, design::TABS + GAP) };
    let side = SIDE.min(inner.width() * 0.46);
    let column = Rect { min: vec2(inner.max.x - side, inner.min.y), max: inner.max };
    let stage = Rect { min: inner.min, max: vec2(column.min.x - PAD, inner.max.y) };
    let mut ui = Ui::new(ctx, layer, id, inner);
    ui.surface = back.surface();
    ui.clip = r.intersect(full).shrink(1.0);
    ui.opacity = ((k - 0.35) / 0.65).clamp(0.0, 1.0);
    Some(f(&mut ui, stage, column))
}

/// How the picture on the stage is looked at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub at: usize,
    /// 1 shows all of the picture.
    zoom: f32,
    /// The point of the picture in the middle, -0.5 to 0.5 from its center.
    pan: Vec2,
}

impl Default for Look {
    fn default() -> Self {
        Self { at: 0, zoom: 1.0, pan: Vec2::ZERO }
    }
}

impl Look {
    pub fn turn(&mut self, count: usize, forward: bool) {
        if count > 1 {
            *self = Self { at: (self.at + if forward { 1 } else { count - 1 }) % count, ..Self::default() };
        }
    }
}

/// The longest side to decode a picture to, so it is sharp at `points` in
/// size. In steps, so that resizing the window does not decode all the time.
pub fn sharp(ctx: &Context, points: f32) -> u32 {
    (((points * ctx.pixels_per_point / 480.0).ceil() as u32) * 480).clamp(480, 3840)
}

/// Height of the row below the picture, and of the keys in it.
const STRIP: f32 = 62.0;
pub const KEY: f32 = 40.0;

/// Splits the place for the pictures into that of the large one and the row
/// below it.
pub fn split(r: Rect) -> (Rect, Rect) {
    let y = r.max.y - STRIP;
    (Rect { min: r.min, max: vec2(r.max.x, y - 12.0) }, Rect { min: vec2(r.min.x, y), max: r.max })
}

/// The part of the row that `keys` round keys take, with the space beside
/// them.
pub fn keys_width(keys: usize) -> f32 {
    keys as f32 * (KEY + 8.0) + 6.0
}

/// Round keys at the right end of the row. Returns the one that was clicked.
pub fn row_keys(ui: &mut Ui, row: Rect, keys: &[(Icon, &str)]) -> Option<usize> {
    let mut clicked = None;
    for (i, (icon, label)) in keys.iter().rev().enumerate() {
        let at = vec2(row.max.x - KEY * 0.5 - (KEY + 8.0) * i as f32, row.center().y);
        let id = ui.make_id(("row key", keys.len() - 1 - i));
        if bubble(ui, id, at, KEY, *icon, true).on_hover_text(ui, label).clicked {
            clicked = Some(keys.len() - 1 - i);
        }
    }
    clicked
}

/// Small pictures in `row` to choose the large one from.
pub fn film(
    ui: &mut Ui,
    row: Rect,
    count: usize,
    look: &mut Look,
    load: &mut dyn FnMut(&Context, usize, u32) -> Picture,
) {
    ui.in_rect("film", row, |ui| {
        let before = look.at;
        c::film_strip(ui, "film", count, &mut look.at, |ctx, n| load(ctx, n, 160));
        if look.at != before {
            *look = Look { at: look.at, ..Look::default() };
        }
    });
}

/// Shows picture `look.at` of `count` as large as `view` allows. The wheel
/// zooms, dragging moves, a double click zooms in and out. `load` gets the
/// number of a picture and the side it is needed at.
pub fn stage(
    ui: &mut Ui,
    view: Rect,
    key: Id,
    count: usize,
    look: &mut Look,
    load: &mut dyn FnMut(&Context, usize, u32) -> Picture,
) {
    let hit = ui.interact(key.with("stage"), view, Sense::Drag);
    look.at = look.at.min(count.saturating_sub(1));

    let side = view.width().max(view.height());
    let small = load(ui.ctx, look.at, 480);
    let large = load(ui.ctx, look.at, sharp(ui.ctx, side * look.zoom.min(2.5)));
    let shown = large.or_else(|| load(ui.ctx, look.at, sharp(ui.ctx, side))).or(small);
    // The next one is ready when it is turned to.
    if count > 1 && large.is_some() {
        load(ui.ctx, (look.at + 1) % count, sharp(ui.ctx, side));
    }

    let clip = ui.clip;
    ui.clip = clip.intersect(view);
    if let Some((image, size)) = shown {
        zoom_and_pan(ui, view, &hit, size, look);
        let fit = (view.width() / size.x).min(view.height() / size.y);
        let zoom = ui.ctx.animate(key.with(("zoom", look.at)), look.zoom, Tuning::new(0.26, 0.9)).max(0.2);
        let pan = ui.ctx.animate_vec2(key.with(("pan", look.at)), look.pan, Tuning::new(0.16, 0.95)).value();
        let drawn = size * fit * zoom;
        let place = Rect::from_center_size(view.center() - vec2(pan.x * drawn.x, pan.y * drawn.y), drawn);
        let place = ui.ctx.morph(key, key.with("large"), place);
        let flying = ui.ctx.is_morphing(key) && look.zoom == 1.0;
        // On the way it may have the shape of the tile.
        let part = crate::design::cover(size, place.size(), Vec2::ZERO, 1.0);
        if flying {
            // On its way from the tile it is above everything in between.
            let layer = ui.ctx.layer(key, Order::Window);
            ui.ctx.painter(layer, Rect::EVERYTHING).image(place, Corner::Circular(CORNER), image, part, Color::WHITE);
        } else {
            // Rounded where it is cut off, too.
            let corner = Corner::Circular(CORNER);
            let whole = place;
            let place = whole.intersect(view);
            let at = |p: Vec2| vec2((p.x - whole.min.x) / whole.width(), (p.y - whole.min.y) / whole.height());
            let (from, to) = (at(place.min), at(place.max));
            let part = Rect {
                min: part.min + vec2(from.x * part.width(), from.y * part.height()),
                max: part.min + vec2(to.x * part.width(), to.y * part.height()),
            };
            ui.painter().image(place, corner, image, part, Color::WHITE);
            come_into_focus(ui, place, key, look.at);
        }
    } else {
        let spinner = Rect::from_center_size(view.center(), Vec2::splat(34.0));
        ui.in_rect("loading", spinner, |ui| ui.add(Spinner::new().size(34.0)));
    }
    if count > 1 {
        turn_keys(ui, view, key, count, look);
    }
    zoom_sign(ui, view, key, count, look);
    ui.clip = clip;
}

/// The stage over the whole window, until it is closed.
pub fn viewer(
    ctx: &mut Context,
    open: &mut bool,
    count: usize,
    look: &mut Look,
    load: &mut dyn FnMut(&Context, usize, u32) -> Picture,
) {
    let id = Id::new("viewer");
    let t = ctx.animate_bool(id, *open, Tuning::new(0.30, 1.0));
    if t < 0.004 || count == 0 {
        return;
    }
    let layer = ctx.layer(id, Order::Modal);
    let screen = ctx.screen;
    ctx.interact(id.with("back"), screen, Rect::EVERYTHING, layer, Sense::Click);
    let mut p = ctx.painter(layer, screen);
    p.blur(screen, 0.0, 40.0 * t);
    p.fill(screen, 0.0, Color::black(0.45 * t));
    let mut ui = Ui::new(ctx, layer, id, screen);
    ui.surface = Surface::Glass { dark: 1.0 };
    ui.opacity = t;
    let all = screen.shrink(GAP);
    let (view, row) = split(all);
    let view = if count > 1 { view } else { all };
    stage(&mut ui, view, id.with("stage"), count, look, load);
    if count > 1 {
        film(&mut ui, row, count, look, load);
    }
    let corner = vec2(all.max.x - 26.0, all.min.y + 26.0);
    if bubble(&mut ui, id.with("close"), corner, 42.0, Icon::Close, true).clicked {
        *open = false;
    }
}

/// A new picture starts blurred and clears up.
fn come_into_focus(ui: &mut Ui, view: Rect, key: Id, at: usize) {
    let id = key.with("focus");
    let mut s: (usize, Spring) = ui.ctx.try_get(id).unwrap_or((at, Spring::new(0.0)));
    if s.0 != at {
        s = (at, Spring::new(if ui.ctx.theme.reduce_motion { 0.0 } else { 1.0 }));
    }
    if s.1.step(0.0, Tuning::new(0.28, 1.0), ui.ctx.dt) {
        ui.ctx.request_repaint();
    }
    ui.ctx.set(id, s);
    ui.painter().blur(view, Corner::Circular(CORNER), 20.0 * s.1.value.max(0.0));
}

fn zoom_and_pan(ui: &mut Ui, view: Rect, hit: &Response, size: Vec2, look: &mut Look) {
    let fit = (view.width() / size.x).min(view.height() / size.y);
    let from_middle = |p: Vec2, zoom: f32| {
        let d = (p - view.center()) / (fit * zoom);
        vec2(d.x / size.x, d.y / size.y)
    };
    let wheel = ui.scroll_wheel(hit.id.with("wheel"), view, false, true).y;
    let mut zoom = (look.zoom * (wheel * 0.0035).exp()).clamp(1.0, 8.0);
    if hit.double_clicked {
        zoom = if look.zoom > 1.0 { 1.0 } else { 2.5 };
    }
    if zoom != look.zoom {
        // What is under the pointer stays there.
        if let Some(p) = hit.pointer {
            look.pan += from_middle(p, look.zoom) - from_middle(p, zoom);
        }
        look.zoom = zoom;
    }
    if look.zoom > 1.0 {
        if hit.held {
            let d = hit.delta / (fit * look.zoom);
            look.pan -= vec2(d.x / size.x, d.y / size.y);
        }
        if hit.hovered {
            ui.ctx.cursor = rust_glass::context::Cursor::Grab;
        }
    }
    // Never past the edge of the picture.
    let room = |view: f32, size: f32| (0.5 - view / (size * fit * look.zoom) * 0.5).max(0.0);
    let (x, y) = (room(view.width(), size.x), room(view.height(), size.y));
    look.pan = vec2(look.pan.x.clamp(-x, x), look.pan.y.clamp(-y, y));
}

/// How much larger the picture is than the whole of it, over the dots. A click
/// shows all of it again.
fn zoom_sign(ui: &mut Ui, view: Rect, key: Id, count: usize, look: &mut Look) {
    let id = key.with("zoom sign");
    let shows = look.zoom > 1.0;
    let t = ui.ctx.animate_bool(id, shows, Tuning::new(0.32, 0.72));
    let zoom = ui.ctx.animate(id.with("value"), look.zoom, Tuning::new(0.22, 1.0));
    let k = t.clamp(0.0, 1.0);
    if k < 0.01 {
        return;
    }
    let style = TextStyle::new(13.0).weight(Weight::Semibold);
    let text = ui.layout_text(&format!("{:.0}%", zoom * 100.0), &style);
    // As wide as the longest one, so it does not tremble while it counts.
    let w = ui.layout_text("888%", &style).size.x + 48.0;
    let middle = vec2(view.center().x, view.max.y - if count > 1 { 64.0 } else { 27.0 });
    let r = Rect::from_center_size(middle, vec2(w, 32.0) * (0.6 + 0.4 * t));
    let hit = ui.interact(id.with("hit"), if shows { r } else { Rect::NOTHING }, Sense::Click);
    if hit.hovered {
        ui.ctx.cursor = rust_glass::context::Cursor::Pointer;
    }
    let press = PressEffect::update(ui.ctx, &Response { rect: r, ..hit }, 1.0);
    let mut glass = Glass::new(press.rect, Corner::drop(press.rect.size()), design::DROP).presence(k);
    press.apply(&mut glass);
    ui.ctx.prepare_glass(id.with("glass"), &mut glass, false);
    let color = ui.surface.text_color().fade(k);
    let r = press.rect;
    {
        let mut p = ui.painter();
        p.glass(&glass);
        let left = r.center().x - (text.size.x + 20.0) * 0.5;
        p.icon(vec2(left + 7.0, r.center().y), 14.0, Icon::Search, color);
        p.text(vec2(left + 20.0, r.center().y - text.size.y * 0.5), &text, color);
    }
    if let Some(n) = ui.access(hit.id, Role::Button, r) {
        n.label("100%");
    }
    if hit.clicked {
        (look.zoom, look.pan) = (1.0, Vec2::ZERO);
    }
}

/// With more pictures than this a number says more than dots.
const MOST_DOTS: usize = 24;

/// Round keys at the sides, the arrow keys, and a dot for each picture.
fn turn_keys(ui: &mut Ui, view: Rect, key: Id, count: usize, look: &mut Look) {
    let near = ui.ctx.input.pointer.is_some_and(|p| view.contains(p)) && ui.ctx.pointer_on(ui.layer);
    let typing = ui.ctx.ime_area.is_some();
    if !typing && ui.ctx.input.take_key(Key::Right) {
        look.turn(count, true);
    }
    if !typing && ui.ctx.input.take_key(Key::Left) {
        look.turn(count, false);
    }
    let y = view.center().y;
    for (x, icon, forward) in
        [(view.min.x + 34.0, Icon::ChevronLeft, false), (view.max.x - 34.0, Icon::ChevronRight, true)]
    {
        if bubble(ui, key.with(("turn", forward)), vec2(x, y), 42.0, icon, near).clicked {
            look.turn(count, forward);
        }
    }
    let seen = ui.ctx.animate_bool(key.with("counted"), near, Tuning::SMOOTH).clamp(0.0, 1.0);
    if seen < 0.01 {
        return;
    }
    if count <= MOST_DOTS {
        let w = (50.0 + 18.0 * (count - 1) as f32).min(view.width() - 20.0);
        let r = Rect::from_center_size(vec2(view.center().x, view.max.y - 25.0), vec2(w, 30.0));
        let mut at = look.at;
        let opacity = ui.opacity;
        ui.opacity = opacity * seen;
        ui.in_rect("dots", r, |ui| ui.add(PageDots::new(&mut at, count).height(r.height()).material(design::DROP)));
        ui.opacity = opacity;
        if at != look.at {
            *look = Look { at, ..Look::default() };
        }
        return;
    }
    let text = ui.layout_text(&format!("{} / {count}", look.at + 1), &TextStyle::new(12.0).weight(Weight::Semibold));
    let r = Rect::from_center_size(vec2(view.center().x, view.max.y - 22.0), text.size + vec2(22.0, 10.0));
    let mut glass = Glass::new(r, Corner::drop(r.size()), design::DROP).presence(seen);
    ui.ctx.prepare_glass(key.with("count"), &mut glass, false);
    let color = ui.surface.text_color();
    let mut p = ui.painter();
    p.glass(&glass);
    p.text_centered(r, &text, color.fade(seen), 1.0);
}

/// A round key of clear glass. It forms while `show` is set.
pub fn bubble(ui: &mut Ui, id: Id, center: Vec2, size: f32, icon: Icon, show: bool) -> Response {
    let t = ui.ctx.animate_bool(id.with("form"), show, Tuning::new(0.34, 0.68));
    let r = Rect::from_center_size(center, Vec2::splat(size * (0.5 + 0.5 * t)));
    let hit = ui.interact(id, if show { r } else { Rect::NOTHING }, Sense::Click);
    if hit.hovered {
        ui.ctx.cursor = rust_glass::context::Cursor::Pointer;
    }
    let k = t.clamp(0.0, 1.0);
    if k > 0.01 {
        let press = PressEffect::update(ui.ctx, &Response { rect: r, ..hit }, 1.0);
        let mut glass = Glass::new(press.rect, Corner::drop(press.rect.size()), design::DROP).presence(k);
        press.apply(&mut glass);
        ui.ctx.prepare_glass(id.with("glass"), &mut glass, false);
        let color = ui.surface.text_color().fade(k);
        let mut p = ui.painter();
        p.glass(&glass);
        p.icon(press.rect.center(), size * 0.44 * press.scale, icon, color);
    }
    hit
}
