//! The mark where a click with the wheel was, while lists follow the pointer.

use crate::animation::Tuning;
use crate::context::{Context, Id, Order, PAN_STILL};
use crate::geometry::{Rect, Vec2, vec2};
use crate::icon::Icon;
use crate::material::{Corner, Glass};

const SIZE: f32 = 40.0;

pub(crate) fn show_pan(ctx: &mut Context) {
    let Some(pan) = ctx.pan else { return };
    let id = Id::new("pan");
    let t = ctx.animate_bool(id, !pan.over, Tuning::new(0.26, 0.72));
    if pan.over && t < 0.01 {
        ctx.pan = None;
        return;
    }
    let k = t.clamp(0.0, 1.0);
    let layer = ctx.layer(id, Order::Tooltip);
    let r = Rect::from_center_size(pan.from, Vec2::splat(SIZE * (0.5 + 0.5 * t)));
    let mut glass = Glass::new(r, Corner::drop(r.size()), ctx.theme.regular).presence(k);
    let color = ctx.prepare_glass(id, &mut glass, true).surface().text_color();
    let away = pan.pointer - pan.from;
    let mut p = ctx.painter(layer, Rect::EVERYTHING);
    p.glass(&glass);
    let dot = Rect::from_center_size(pan.from, Vec2::splat(4.0));
    p.fill(dot, Corner::Circular(2.0), color.fade(k));
    // The arrow it goes to is the bright one.
    let mut arrow = |icon: Icon, to: Vec2, far: f32| {
        let lit = if far > PAN_STILL { 1.0 } else { 0.45 };
        p.icon(pan.from + to * (12.0 * k), 11.0, icon, color.fade(k * lit));
    };
    if pan.areas[1].is_some() {
        arrow(Icon::ChevronUp, vec2(0.0, -1.0), -away.y);
        arrow(Icon::ChevronDown, vec2(0.0, 1.0), away.y);
    }
    if pan.areas[0].is_some() {
        arrow(Icon::ChevronLeft, vec2(-1.0, 0.0), -away.x);
        arrow(Icon::ChevronRight, vec2(1.0, 0.0), away.x);
    }
}
