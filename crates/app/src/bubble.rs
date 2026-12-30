//! The bubble beside the tab bar that starts XXMI: a drop of glass with colors
//! that turn in it and lights that hang in it. It rests, and draws nothing new, until the pointer is on it.

use rust_glass::accessibility::Role;
use rust_glass::animation::Spring2d;
use rust_glass::context::Cursor;
use rust_glass::material::{Glass, GlassShape, GlassShapes};
use rust_glass::paint::Feather;
use rust_glass::prelude::*;
use rust_glass::widgets::press::PressEffect;

use crate::design;
use crate::sparks::{Sparks, Stir};

pub const SIZE: f32 = 62.0;

/// Clear glass that bends what is in it and splits its light at the edge.
pub const SOAP: Material = Material {
    refraction: 26.0,
    depth: 17.0,
    blur: 0.0,
    dispersion: 1.1,
    light_range: (0.0, 1.0),
    dark_range: (0.0, 1.0),
    saturation: 1.2,
    rim: 0.95,
    rim_base: 0.5,
    inner_glow: 0.2,
    shadow: 0.28,
    shadow_radius: 12.0,
    shadow_y: 4.0,
    glass_tint_response: 0.0,
    liquidity: 0.8,
    ..design::DROP
};

/// A click splashes this many drops, for so many seconds.
const DROPS: usize = 7;
const SPLASH: f64 = 0.7;

/// The pointer pulls a bulge this far out of it, from this far away, and the
/// tip of the bulge is this round, as a part of the bubble.
const PULL: f32 = 14.0;
const REACH: f32 = 58.0;
const TIP: f32 = 0.68;

/// Where a pointer at `d` from the middle pulls the bubble. Strongest at its
/// edge, and fading with the distance.
fn pull(d: Vec2) -> Vec2 {
    let (far, radius) = (d.length(), SIZE * 0.5);
    if far < 0.01 {
        return Vec2::ZERO;
    }
    let k = if far < radius { far / radius } else { (1.0 - (far - radius) / REACH).max(0.0).powi(2) };
    d * (PULL * k / far)
}

/// The circles whose outline is a bubble at `c` that `bulge` pulls into an
/// egg. The first is the bubble itself.
fn egg(c: Vec2, radius: f32, bulge: Vec2) -> Vec<(Vec2, f32)> {
    const STEPS: usize = 7;
    let len = bulge.length();
    if len < 0.05 {
        return vec![(c, radius)];
    }
    // What goes into the bulge is missing from the rest.
    let body = radius - 0.16 * len;
    let c = c - bulge * 0.12;
    let tip = radius * TIP;
    let to = bulge * ((radius + len - tip) / len);
    (0..=STEPS).map(|i| i as f32 / STEPS as f32).map(|t| (c + to * t, body + (tip - body) * t)).collect()
}

fn circle((at, r): (Vec2, f32)) -> Rect {
    Rect::from_center_size(at, Vec2::splat(2.0 * r))
}

/// Round, also where the look limits the corners of buttons.
fn round(r: Rect) -> Corner {
    Corner::Circular(r.width().min(r.height()) * 0.5)
}

/// Shows the bubble around `center`. True when it was clicked.
pub fn show(ctx: &mut Context, center: Vec2, about: &str) -> bool {
    let id = Id::new("xxmi");
    let layer = ctx.layer(id, Order::Dock);
    let rest = Rect::from_center_size(center, Vec2::splat(SIZE));
    let mut ui = Ui::new(ctx, layer, id, rest);
    ui.clip = Rect::EVERYTHING;
    let r = ui.interact(id.with("start"), rest, Sense::Click);
    ui.ctx.focusable(r.id);
    if r.hovered {
        ui.ctx.cursor = Cursor::Pointer;
    }
    if let Some(n) = ui.access(r.id, Role::Button, rest) {
        n.label("XXMI");
    }
    let still = ui.ctx.theme.reduce_motion;
    let press = PressEffect::update(ui.ctx, &r, 1.0);
    // Swings a little past its size, as a bubble does.
    let lively = ui.ctx.animate_bool(id.with("lively"), r.hovered || r.focused, Tuning::new(0.5, 0.5)).max(0.0);
    let on = lively.min(1.0);

    let clicked_at: Option<f64> = ui.ctx.get(id.with("clicked"));
    let splash = clicked_at.map(|t| ((ui.ctx.time - t) / SPLASH) as f32).filter(|t| *t < 1.0 && !still);
    if r.clicked {
        ui.ctx.set(id.with("clicked"), Some(ui.ctx.time));
    }
    let mut turn: f32 = ui.ctx.get(id.with("turn"));
    if (on > 0.01 || splash.is_some()) && !still {
        turn += ui.ctx.dt * (1.5 * on + splash.map_or(0.0, |t| 9.0 * (1.0 - t)));
        ui.ctx.set(id.with("turn"), turn);
    }
    if !still && (on > 0.01 || splash.is_some() || r.clicked) {
        ui.ctx.request_repaint();
    }

    // Jelly: it leans to a pointer that comes near, and swings when that goes.
    let mut jelly: Spring2d = ui.ctx.get(id.with("jelly"));
    let to = ui.ctx.input.pointer.map_or(Vec2::ZERO, |p| pull(p - rest.center()));
    let to = if still { Vec2::ZERO } else { to };
    let tuning = ui.ctx.tuning(if to == Vec2::ZERO { Tuning::new(0.42, 0.26) } else { Tuning::new(0.30, 0.42) });
    if jelly.step(to, tuning, ui.ctx.dt) {
        ui.ctx.request_repaint();
    }
    ui.ctx.set(id.with("jelly"), jelly);
    let bulge = jelly.value();

    let wobble = if still { 0.0 } else { 0.022 * on * (turn * 2.6).sin() };
    let grown = if still { 1.0 } else { 1.0 + 0.11 * lively };
    let size = press.rect.size() * grown;
    let body = Rect::from_center_size(press.rect.center(), vec2(size.x * (1.0 + wobble), size.y * (1.0 - wobble)));
    let radius = size.y * 0.5;
    let egg = egg(body.center(), radius, bulge);
    // What is in it goes along, less than the edge.
    let c = body.center() + bulge * 0.3;

    let key = id.with("sparks");
    let mut sparks: Sparks = ui.ctx.try_get(key).unwrap_or_else(|| Sparks::still(SIZE * 0.5));
    if !still {
        // The middle and the bulge of the last frame, to tell how it moved.
        let before: Option<(Vec2, Vec2, Option<Vec2>)> = ui.ctx.try_get(id.with("before"));
        let pointer = ui.ctx.input.pointer.map(|p| p - center);
        ui.ctx.set(id.with("before"), (center, bulge, pointer));
        let mut stir = Stir { current: on, burst: r.clicked, ..Default::default() };
        if let Some((was, bent, from)) = before {
            stir.shake = (center - was) * 0.6 + (bulge - bent);
            stir.pointer = pointer.zip(from).filter(|(p, _)| p.length() < radius + REACH * 0.5).map(|(p, from)| (p, p - from));
        }
        let walls: Vec<_> = egg.iter().map(|e| (e.0 - center, e.1)).collect();
        if sparks.step(&walls, &stir, ui.ctx.dt) {
            ui.ctx.request_repaint();
        }
    }

    let mut shapes = GlassShapes::new();
    if egg.len() == 1 {
        shapes.push(GlassShape::new(body, round(body)));
    } else {
        for part in egg.iter().map(|e| circle(*e)) {
            shapes.push(GlassShape::new(part, round(part)));
        }
    }
    let mut drops = Vec::new();
    if let Some(t) = splash {
        for i in 0..DROPS {
            let i = i as f32;
            let a = (i + 0.3 * (i * 2.4).sin()) * std::f32::consts::TAU / DROPS as f32;
            // They tear off its edge and slow down on the way.
            let far = radius * (0.8 + (0.75 + 0.2 * (i * 1.7).sin()) * (1.0 - (1.0 - t).powi(3)));
            drops.push((c + vec2(a.sin(), -a.cos()) * far, (6.5 + 1.5 * (i * 3.1).sin()) * (1.0 - t).sqrt()));
        }
    }
    drops.retain(|d| d.1 > 0.8);
    for &(at, r) in &drops {
        let drop = circle((at, r));
        shapes.push(GlassShape::new(drop, round(drop)));
    }

    let accent = ui.ctx.theme.accent;
    let dark = ui.ctx.theme.dark;
    let mut glass = Glass::group(shapes, SOAP).fuse(if drops.is_empty() { 0.0 } else { 9.0 });
    press.apply(&mut glass);
    ui.ctx.prepare_glass(id, &mut glass, true);
    let label = ui.layout_text("XXMI", &TextStyle::new(10.5).weight(Weight::Bold));
    let mut p = ui.painter();
    // What is in the bubble lies below the glass, which bends it.
    let deep = accent.lerp(Color::BLACK, if dark { 0.45 } else { 0.25 });
    for &(at, r) in &drops {
        let drop = circle((at, r));
        p.fill(drop, round(drop), accent.fade(0.75));
    }
    let all = Rect::from_center_size(c, Vec2::splat(2.0 * (radius + 2.0 * PULL)));
    for &part in &egg {
        // The same colors in every part, so no seam shows between them.
        let part = if egg.len() == 1 { body } else { circle(part) };
        let mask = p.add_mask(part, round(part), false, Feather::default());
        p.with_mask(mask, |p| {
            p.gradient(all, 0.0, accent, deep, vec2(0.5, 0.9));
            for (i, color) in [design::NEW, design::GET, design::GO].into_iter().enumerate() {
                let a = turn + 0.6 + i as f32 * std::f32::consts::TAU / 3.0;
                let at = c + vec2(a.cos(), a.sin()) * (radius * 0.62) + bulge * 0.4;
                let blob = Rect::from_center_size(at, Vec2::splat(radius * 0.72));
                p.shadow(blob, round(blob), radius * 0.5, color.fade(0.62 + 0.3 * on));
            }
        });
    }
    p.glass(&glass);
    for s in &sparks.all {
        // Warm and cool lights: a halo, a tail behind the fast ones, a core.
        let color = [Color::hex(0xFFE08A), Color::hex(0x9FF3FF), Color::hex(0xFFC2EC)][(s.own * 2.99) as usize];
        let (at, size) = (center + s.at, (0.75 + 0.65 * s.own) * grown);
        let halo = circle((at, size * (1.5 + 1.3 * s.light)));
        p.shadow(halo, round(halo), 4.0 + 3.0 * s.light, color.fade(0.4 + 0.32 * s.light));
        let tail = s.speed * 0.045;
        if s.light > 0.05 && tail.length() > 1.0 {
            p.line(at - tail, at, size * 1.3, color.fade(0.55 * s.light));
        }
        let core = circle((at, size));
        p.fill(core, round(core), color.lerp(Color::WHITE, 0.45 + 0.5 * s.light).fade(0.7 + 0.3 * s.light));
    }
    // The window it reflects.
    let shine = Rect::from_center_size(c + vec2(-0.34, -0.56) * radius, vec2(radius * 0.52, radius * 0.2));
    p.shadow(shine, round(shine), 5.0, Color::white(0.42));
    let k = press.scale * grown;
    // Readable whatever color is behind it.
    let shade = Rect::from_center_size(c + vec2(0.0, 3.0 * k), vec2(26.0, 24.0) * k);
    p.shadow(shade, round(shade), 9.0, Color::black(0.34));
    p.icon(c + vec2(1.0, -6.5) * k, 22.0 * k, Icon::Play, Color::WHITE);
    p.text_centered(Rect::from_center_size(c + vec2(0.0, 12.0 * k), vec2(SIZE, 14.0)), &label, Color::WHITE, k);
    ui.ctx.set(key, sparks);
    if ui.ctx.shows_focus(r.id) {
        let ring = body.expand(3.5);
        ui.painter().stroke(ring, round(ring), 2.5, accent.alpha(0.85));
    }
    r.on_hover_text(&mut ui, about).clicked
}
