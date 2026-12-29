//! Toasts: short messages at the top of the window.

use crate::animation::{POINTS, Spring, Tuning};
use crate::context::{Context, Id, Order, Sense};
use crate::geometry::{Rect, Vec2, lerp, smoothstep, vec2};
use crate::icon::Icon;
use crate::material::{Corner, Glass, GlassShape};
use crate::text::{TextStyle, Weight};

#[derive(Clone, Debug)]
pub(crate) struct ToastState {
    icon: Option<Icon>,
    text: String,
    born: Option<f64>,
    t: Spring,
    y: Spring,
    key: u64,
    closed: bool,
}

impl ToastState {
    pub(crate) fn new(icon: Option<Icon>, text: String) -> Self {
        Self { icon, text, born: None, t: Spring::new(0.0), y: Spring::default(), key: 0, closed: false }
    }

    /// Seconds it is shown, longer for longer texts.
    fn stay(&self) -> f64 {
        (2.6 + (self.text.chars().count() as f64 - 30.0).max(0.0) * 0.045).min(12.0)
    }
}

pub(crate) fn show_toasts(ctx: &mut Context) {
    let mut list = ctx.take_toasts();
    if list.is_empty() {
        return;
    }
    let layer = ctx.layer(Id::new("toasts"), Order::Toast);
    let now = ctx.time;
    let mut y = ctx.theme.toast_top;
    let widest = (ctx.screen.width() * 0.6).clamp(200.0, 560.0);
    let n = list.len();
    let mut shapes = Vec::new();
    let mut faces = Vec::new();
    let mut moving = false;
    let mut next_hide = f64::MAX;
    for (i, t) in list.iter_mut().enumerate() {
        if t.born.is_none() {
            t.born = Some(now);
            t.key = (now * 1000.0) as u64 + i as u64;
        }
        let age = now - t.born.unwrap_or(now);
        let stay = t.stay();
        let show = age < stay && i + 4 > n && !t.closed;
        let tune = ctx.tuning(if show { Tuning::APPEAR } else { Tuning::LEAVE });
        moving |= t.t.step(show as u32 as f32, tune, ctx.dt);
        moving |= t.y.step_within(y, ctx.tuning(Tuning::SMOOTH), ctx.dt, POINTS);
        if show {
            next_hide = next_hide.min(stay - age);
        }
        let iw = if t.icon.is_some() { 28.0 } else { 0.0 };
        // A long text takes more lines and stays inside the window.
        let room = widest.min(ctx.screen.width() - iw - 72.0).max(60.0);
        let l = ctx.text.layout(&t.text, &TextStyle::new(14.0).weight(Weight::Semibold).wrap(room));
        let full = vec2(l.size.x + iw + 40.0, (l.size.y + 26.0).max(46.0));
        // Starts as a small drop at the top edge.
        let size = vec2(lerp(46.0, full.x, t.t.value), lerp(34.0, full.y, t.t.value.min(1.1)));
        let cy = lerp(-30.0, t.y.value + full.y * 0.5, t.t.value);
        let r = Rect::from_center_size(vec2(ctx.screen.center().x, cy), size.max(Vec2::splat(8.0)));
        if show {
            // A click puts it away, and it waits for the pointer to leave.
            let on = ctx.interact(Id::new("toast").with(t.key), r, Rect::EVERYTHING, layer, Sense::Click);
            if on.clicked {
                t.closed = true;
                moving = true;
            } else if on.hovered && age > 0.3 {
                t.born = t.born.map(|b| b + ctx.dt as f64);
                moving = true;
            }
        }
        shapes.push(GlassShape::new(r, Corner::Capsule));
        faces.push((r, l, t.icon, t.t.value, iw));
        if show {
            y += full.y + 8.0;
        }
    }
    list.retain(|t| !t.closed && t.born.is_some_and(|b| now - b < t.stay()) || t.t.value > 0.01);
    // A toast that rests needs no frames until it leaves.
    if moving || next_hide == f64::MAX {
        ctx.request_repaint();
    } else {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(next_hide.max(0.001)));
    }
    let mut g = Glass::group(shapes, ctx.theme.thick).fuse(5.0);
    g.material.shadow_radius = 22.0;
    g.material.blur = 6.0;
    let a = ctx.prepare_glass(Id::new("toasts"), &mut g, false);
    let c = a.surface().text_color();
    let mut p = ctx.painter(layer, Rect::EVERYTHING);
    p.glass(&g);
    for (r, l, icon, t, iw) in faces {
        let k = smoothstep(0.45, 0.95, t);
        let x = r.center().x - (l.size.x + iw) * 0.5;
        if let Some(i) = icon {
            p.icon(vec2(x + 9.0, r.center().y), 19.0, i, c.fade(k));
        }
        p.text(vec2(x + iw, r.center().y - l.size.y * 0.5), &l, c.fade(k));
    }
    ctx.put_toasts(list);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::Event;

    #[test]
    fn a_click_puts_it_away() {
        let mut c = Context::new();
        let run = |c: &mut Context, n: usize, e: &[Event]| {
            for _ in 0..n {
                c.begin_frame(vec2(600.0, 400.0), 1.0, c.time + 1.0 / 60.0, e);
                c.end_frame();
            }
            let list = c.take_toasts();
            let n = list.len();
            c.put_toasts(list);
            n
        };
        c.toast(None, "x".repeat(900));
        assert_eq!(run(&mut c, 60, &[]), 1);
        // It stays for as long as the pointer is on it.
        assert_eq!(run(&mut c, 1200, &[Event::PointerMoved(vec2(300.0, 60.0))]), 1);
        run(&mut c, 1, &[Event::PointerDown]);
        run(&mut c, 1, &[Event::PointerUp]);
        assert_eq!(run(&mut c, 60, &[]), 0);
        c.toast(None, "x".repeat(900));
        run(&mut c, 1, &[Event::PointerMoved(vec2(3.0, 390.0))]);
        assert_eq!(run(&mut c, 780, &[]), 0, "nor does it stay forever");
    }
}
