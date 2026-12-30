//! The key of the queue in the bar. What gets into the queue flies to it from
//! where it was clicked, and the key tells how the work goes and how it ended.

use flairx_core::queue::JobState;
use rust_glass::Painter;
use rust_glass::accessibility::Role;
use rust_glass::animation::Spring;
use rust_glass::prelude::*;

use crate::components::smooth;
use crate::design::{self, CORNER};
use crate::shell::Shell;

/// Width and height of the key.
pub const KEY: f32 = 38.0;
/// Seconds a job flies to the key, and between two that start together.
const FLIGHT: f64 = 0.62;
const APART: f64 = 0.07;
/// More than this are not told apart.
const MOST: u64 = 8;
/// Seconds the key shows that all went well, and that something came in.
const PRAISE: f64 = 2.4;
const RIPPLE: f64 = 0.7;
/// Seconds the check takes to leave.
const LEAVE: f64 = 0.55;

/// How the work ended, which the key shows until it is known.
#[derive(Clone, Copy, PartialEq)]
enum End {
    Good(f64),
    Bad,
}

#[derive(Clone, Default)]
struct State {
    /// The newest job that was seen.
    last: Option<u64>,
    /// Jobs on their way: from where, and when they start.
    flights: Vec<(Vec2, f64)>,
    /// When the last one got in.
    landed: Option<f64>,
    bounce: Spring,
    was_open: usize,
    /// Counts the times work began, as each has a ring of its own.
    round: u32,
    end: Option<End>,
}

impl Shell {
    pub fn queue_key(&mut self, ui: &mut Ui) {
        let jobs = self.engine.queue().jobs();
        let is_open = |s: &JobState| matches!(s, JobState::Queued | JobState::Running);
        let open = jobs.iter().filter(|j| is_open(&j.state)).count();
        let whole = ui.available();
        let id = ui.make_id("queue key");
        let hit = ui.interact(id, whole, Sense::Click);
        let place = Rect::from_center_size(whole.center(), Vec2::splat(KEY));
        let c = place.center();
        let r = Response { rect: place, ..hit };
        ui.ctx.focusable(id);
        let (now, still) = (ui.ctx.time, ui.ctx.theme.reduce_motion);

        let key = id.with("state");
        let mut s: State = ui.ctx.get(key);
        // Those that were there at the start do not fly.
        let last = self.engine.queue().last();
        let new = last.saturating_sub(s.last.unwrap_or(last)).min(MOST);
        s.last = Some(last);
        if new > 0 {
            let screen = ui.ctx.screen;
            let from = ui.ctx.input.pointer.filter(|p| (*p - c).length() > 70.0);
            let from = from.unwrap_or(vec2(screen.center().x, screen.max.y - 90.0));
            let wait = s.flights.iter().map(|f| f.1 + APART).fold(now, f64::max);
            s.flights.extend((0..new).map(|i| (from, if still { now - FLIGHT } else { wait + APART * i as f64 })));
        }
        let before = s.flights.len();
        s.flights.retain(|f| now - f.1 < FLIGHT);
        if s.flights.len() < before {
            s.landed = Some(now);
            if !still {
                s.bounce.velocity = 5.5;
            }
        }
        // Told once all is done, and bad news until someone looks.
        if open > 0 {
            // New work sends the check away, but not at once.
            s.end = match s.end {
                Some(End::Good(at)) => Some(End::Good(at.min(now - PRAISE + LEAVE))),
                _ => None,
            };
            s.round += u32::from(s.was_open == 0);
        } else if s.was_open > 0 && s.flights.is_empty() {
            let bad = jobs.iter().any(|j| matches!(j.state, JobState::Failed(_)) || !j.failed.is_empty());
            let good = jobs.iter().any(|j| j.state == JobState::Done);
            s.end = if bad { Some(End::Bad) } else { good.then_some(End::Good(now)) };
        }
        // Short work can be done before it has landed.
        if open > 0 || s.flights.is_empty() {
            s.was_open = open;
        }
        let over = s.end == Some(End::Bad) && (self.queue_open || jobs.is_empty());
        if over || matches!(s.end, Some(End::Good(at)) if now - at > PRAISE) {
            s.end = None;
        }
        if s.bounce.step(0.0, ui.ctx.tuning(Tuning::new(0.36, 0.42)), ui.ctx.dt) || !s.flights.is_empty() {
            ui.ctx.request_repaint();
        }

        let asks = self.crop.aside && self.engine.crop_request().is_some();
        let hover = ui.ctx.animate_bool(id.with("hover"), r.hovered || self.queue_open, Tuning::SNAP);
        let press = ui.ctx.animate_bool(id.with("press"), r.held, Tuning::SNAP);
        let k = 1.0 + s.bounce.value + 0.05 * hover - 0.08 * press;
        let (text, fill) = (ui.surface.text_color(), ui.surface.strong_fill_color());
        let accent = ui.ctx.theme.accent.lerp(Color::WHITE, 0.3 * ui.surface.darkness());
        let busy = ui.ctx.animate_bool(id.with("busy"), open > 0, Tuning::SMOOTH).clamp(0.0, 1.0);
        ui.painter().fill(place.shrink(2.0), CORNER, fill.fade(hover));

        // How far the work is, on a ring around the tray.
        if busy > 0.01 {
            let radius = 16.0 * k;
            let known: Vec<f32> = jobs.iter().filter(|j| j.state == JobState::Running).filter_map(|j| j.progress).collect();
            let top = -std::f32::consts::FRAC_PI_2;
            let all = std::f32::consts::TAU;
            ui.painter().arc(c, radius, 2.4, 0.0, all, text.fade(0.16 * busy), text.fade(0.16 * busy));
            if known.is_empty() {
                let a = if still { top } else { (now * 3.6 % f64::from(all)) as f32 };
                ui.painter().arc(c, radius, 2.4, a, 1.7, accent.fade(0.0), accent.fade(busy));
                if open > 0 && !still {
                    ui.ctx.request_repaint();
                }
            } else {
                let part = known.iter().sum::<f32>() / known.len() as f32;
                let part = ui.ctx.animate(id.with(("part", s.round)), part, Tuning::SMOOTH).clamp(0.0, 1.0);
                ui.painter().arc(c, radius, 2.4, top, all * part, accent.fade(busy), accent.fade(busy));
            }
        }

        // The key itself.
        let size = k * (1.0 - 0.20 * busy);
        match s.end {
            _ if asks => ui.painter().icon(c, 19.0 * size, Icon::Photo, design::WARN),
            Some(End::Good(at)) => {
                let age = (now - at) as f32;
                // The tray makes room for the check, and comes back as it goes.
                let gone = smooth(PRAISE as f32 - LEAVE as f32, PRAISE as f32, age);
                let rest = (1.0 - smooth(0.0, 0.2, age)).max(gone);
                let mut p = ui.painter();
                tray(&mut p, c, size * (0.6 + 0.4 * rest), 0.0, text.fade(rest));
                praise(&mut p, c, size, age, gone, still);
                ui.ctx.request_repaint();
            }
            _ => {
                let glow = s.landed.map_or(0.0, |at| 1.0 - ((now - at) / 0.9).min(1.0) as f32);
                // The sheets are thrown up a little as another one gets in.
                tray(&mut ui.painter(), c, size, (s.bounce.value * 9.0).clamp(-1.5, 3.0), text.lerp(accent, glow));
            }
        }

        // Something came in.
        if let Some(at) = s.landed.filter(|at| now - at < RIPPLE && !still) {
            let t = ((now - at) / RIPPLE) as f32;
            let ring = accent.fade((1.0 - t).powi(2) * 0.9);
            ui.painter().arc(c, 14.0 + 15.0 * (1.0 - (1.0 - t).powi(3)), 2.2 * (1.0 - t) + 0.4, 0.0, std::f32::consts::TAU, ring, ring);
            ui.ctx.request_repaint();
        }

        // How many there are, or that something went wrong.
        let bad = s.end == Some(End::Bad);
        let shown = ui.ctx.animate_bool(id.with("badge"), open > 0 || bad, Tuning::new(0.34, 0.55)).max(0.0);
        if shown > 0.01 {
            let many: usize = ui.ctx.get(id.with("many"));
            let many = if open > 0 { open } else { many };
            ui.ctx.set(id.with("many"), many);
            let (label, color) = if bad { ("!".to_owned(), design::BAD) } else { (many.min(99).to_string(), ui.ctx.theme.accent) };
            let l = ui.layout_text(&label, &TextStyle::new(10.0).weight(Weight::Bold));
            let grow = shown * (1.0 + 1.6 * s.bounce.value.max(0.0));
            let b = Rect::from_center_size(c + vec2(12.5, -11.5), vec2((l.size.x + 8.0).max(16.0), 16.0) * grow);
            let mut p = ui.painter();
            p.shadow(b.translate(vec2(0.0, 1.0)), Corner::Circular(b.height() * 0.5), 5.0, Color::black(0.35));
            p.fill(b, Corner::Circular(b.height() * 0.5), color);
            p.text_centered(b, &l, Color::WHITE, grow);
        }

        fly(ui.ctx, id, &s.flights, c, now, accent);
        ui.ctx.set(key, s);
        ui.focus_ring(id, place, CORNER);
        let label = self.lang.get("queue.title");
        if let Some(n) = ui.access(id, Role::Button, place) {
            n.label(label);
        }
        if r.on_hover_text(ui, label).clicked() {
            self.queue_open ^= true;
        }
    }
}

/// The check that tells all went well, `age` seconds after that: it jumps out
/// with sparks, is written by hand, and shrinks away as `gone` goes to 1.
fn praise(p: &mut Painter, c: Vec2, k: f32, age: f32, gone: f32, still: bool) {
    let good = design::GOOD.lerp(Color::WHITE, 0.15);
    let show = smooth(0.0, 0.12, age) * (1.0 - gone);
    // Past its size and back.
    let x = (age / 0.42).min(1.0) - 1.0;
    let jump = if still { 1.0 } else { 1.0 + 3.2 * x * x * x + 2.2 * x * x };
    let size = (k * jump * (1.0 - 0.6 * gone)).max(0.0);
    let ball = |r: f32| Rect::from_center_size(c, Vec2::splat(2.0 * r * size));

    let burst = (age - 0.10) / 0.75;
    if !still && (0.0..1.0).contains(&burst) {
        let far = 1.0 - (1.0 - burst).powi(3);
        let left = (1.0 - burst).powi(2);
        let ring = good.fade(0.8 * left);
        p.arc(c, 11.0 + 13.0 * far, 2.6 * left + 0.3, 0.0, std::f32::consts::TAU, ring, ring);
        const SPARKS: usize = 10;
        for i in 0..SPARKS {
            let a = (i as f32 + 0.3 * (i as f32 * 2.4).sin()) * std::f32::consts::TAU / SPARKS as f32;
            let way = vec2(a.cos(), a.sin());
            let reach = 11.0 + (9.0 + 6.0 * (i % 3) as f32) * far;
            let color = if i % 2 == 0 { good.lerp(Color::WHITE, 0.6) } else { good };
            p.line(c + way * (reach - 5.0 * left), c + way * reach, 1.9 * left + 0.3, color.fade(left.sqrt()));
        }
    }

    // It glows most as it lands.
    let glow = (0.35 + 0.55 * (1.0 - smooth(0.25, 1.1, age))) * show;
    p.shadow(ball(11.0), Corner::Circular(11.0 * size), 13.0, good.fade(glow));
    p.fill(ball(12.5), Corner::Circular(12.5 * size), good.fade(show));

    let points = [vec2(-5.0, 0.4), vec2(-1.5, 3.9), vec2(5.4, -3.8)];
    let (first, second) = ((points[1] - points[0]).length(), (points[2] - points[1]).length());
    let written = if still { 1.0 } else { smooth(0.16, 0.50, age) };
    let done = written * (first + second);
    let at = |v: Vec2| c + v * size;
    let ink = Color::white(show);
    if done > 0.05 {
        p.line(at(points[0]), at(points[0].lerp(points[1], (done / first).min(1.0))), 2.3 * size, ink);
    }
    if done > first {
        p.line(at(points[1]), at(points[1].lerp(points[2], (done - first) / second)), 2.3 * size, ink);
    }
}

/// A tray with sheets above it, which are `up` from where they rest.
fn tray(p: &mut Painter, c: Vec2, k: f32, up: f32, color: Color) {
    let at = |x: f32, y: f32| c + vec2(x, y) * k;
    let wide = 1.7 * k.max(0.7);
    let line = |p: &mut Painter, points: &[(f32, f32)], color: Color| {
        for w in points.windows(2) {
            p.line(at(w[0].0, w[0].1), at(w[1].0, w[1].1), wide, color);
        }
    };
    line(p, &[(-4.6, -7.6 - 1.5 * up), (4.6, -7.6 - 1.5 * up)], color.fade(0.55));
    line(p, &[(-6.2, -3.9 - up), (6.2, -3.9 - up)], color.fade(0.8));
    line(p, &[(-8.2, 1.0), (-8.2, 6.2), (-6.9, 7.5), (6.9, 7.5), (8.2, 6.2), (8.2, 1.0)], color);
    line(p, &[(-8.2, 0.4), (-3.4, 0.4), (-2.2, 3.0), (2.2, 3.0), (3.4, 0.4), (8.2, 0.4)], color);
}

/// Draws jobs on their way to the key at `to`, over everything.
fn fly(ctx: &mut Context, id: Id, flights: &[(Vec2, f64)], to: Vec2, now: f64, color: Color) {
    if flights.is_empty() {
        return;
    }
    let layer = ctx.layer(id.with("flights"), Order::Tooltip);
    let mut p = ctx.painter(layer, Rect::EVERYTHING);
    for (i, (from, start)) in flights.iter().enumerate() {
        let t = ((now - start) / FLIGHT) as f32;
        if t < 0.0 {
            continue;
        }
        // In an arc, each on one of its own, faster and faster.
        let side = if i % 2 == 0 { 1.0 } else { -1.0 } * (24.0 + 13.0 * (i % 4) as f32);
        let bend = vec2(from.x + (to.x - from.x) * 0.25 + side, from.y.min(to.y) + (from.y - to.y).abs() * 0.12 - 30.0);
        let at = |t: f32| {
            let t = t.clamp(0.0, 1.0).powf(1.5);
            let (a, b) = (from.lerp(bend, t), bend.lerp(to, t));
            a.lerp(b, t)
        };
        const PARTS: usize = 16;
        for s in 0..PARTS {
            let k = s as f32 / PARTS as f32;
            let (a, b) = (at(t - 0.26 * k), at(t - 0.26 * (k + 1.0 / PARTS as f32)));
            if (a - b).length() > 0.05 {
                p.line(a, b, 6.0 * (1.0 - k) + 0.5, color.fade(0.42 * (1.0 - k) * (1.0 - k)));
            }
        }
        let head = at(t);
        let grow = (t * 7.0).min(1.0) * (1.0 - 0.45 * t * t);
        let ball = |r: f32| Rect::from_center_size(head, Vec2::splat(2.0 * r * grow));
        p.shadow(ball(9.0), Corner::Circular(9.0 * grow), 14.0, color.fade(0.8));
        p.fill(ball(7.5), Corner::Circular(7.5 * grow), color);
        p.fill(ball(3.6), Corner::Circular(3.6 * grow), Color::WHITE);
    }
}
