//! An arrow and hands as the mouse pointer: one that points at what can be clicked, an open
//! one over what can be dragged and a closed one that drags it. Filled from
//! their paths at the size of the screen, so they are sharp at any scale.

use winit::event_loop::ActiveEventLoop;
use winit::window::CustomCursor;
use zeno::{Cap, Join, Mask, Stroke, Transform};

use crate::icon::Icon;

/// Side of the picture and of the hand in it, in points. The rest is for the
/// outline and the shadow.
const PICTURE: f32 = 34.0;
const HAND: f32 = 25.0;
const EDGE: f32 = 1.3;

pub(crate) struct Hands {
    pub scale: f64,
    pub arrow: CustomCursor,
    pub point: CustomCursor,
    pub open: CustomCursor,
    pub closed: CustomCursor,
}

impl Hands {
    /// `None` if the system does not take them.
    pub fn new(el: &ActiveEventLoop, scale: f64) -> Option<Self> {
        let make = |icon, spot| {
            let (rgba, n, at) = paint(icon, scale as f32, spot);
            match CustomCursor::from_rgba(rgba, n, n, at.0, at.1) {
                Ok(source) => Some(el.create_custom_cursor(source)),
                Err(e) => {
                    log::warn!("mouse pointer: {e}");
                    None
                }
            }
        };
        Some(Self {
            scale,
            arrow: make(Icon::HandArrow, (4.6, 2.6))?,
            // The tip of the finger, and the middle of the others.
            point: make(Icon::HandPoint, (3.9, 0.9))?,
            open: make(Icon::HandOpen, (12.0, 13.0))?,
            closed: make(Icon::HandClosed, (12.0, 13.0))?,
        })
    }
}

/// The picture, its side in pixels, and the pixel that points. `spot` is on
/// the grid of the icons.
fn paint(icon: Icon, scale: f32, spot: (f32, f32)) -> (Vec<u8>, u16, (u16, u16)) {
    let n = (PICTURE * scale).round().max(8.0);
    let (k, off) = (HAND * scale / 24.0, (PICTURE - HAND) * 0.5 * scale);
    let side = n as usize;
    let place = Transform::scale(k, k).then_translate(off, off);
    let path = icon.fill().unwrap_or_default();
    let (mut hand, mut edge) = (vec![0u8; side * side], vec![0u8; side * side]);
    Mask::new(path).size(n as u32, n as u32).transform(Some(place)).render_into(&mut hand, None);
    // In units of the path, on both sides of the line.
    let line = 2.0 * EDGE * scale / k;
    Mask::new(path)
        .size(n as u32, n as u32)
        .transform(Some(place))
        .style(Stroke::new(line).cap(Cap::Round).join(Join::Round))
        .render_into(&mut edge, None);
    for (e, h) in edge.iter_mut().zip(&hand) {
        *e = (*e).max(*h);
    }
    let blurred = blur(&edge, side, (1.6 * scale).round() as usize);
    let down = (1.2 * scale).round() as usize;
    let mut out = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        for x in 0..side {
            let i = y * side + x;
            let shadow = if y >= down { blurred[i - down * side] * 0.38 } else { 0.0 };
            let (h, e) = (hand[i] as f32 / 255.0, edge[i] as f32 / 255.0);
            let a = e + shadow * (1.0 - e);
            // White inside of a dark line, over a black shadow.
            let light = if a > 0.0 { (h + 0.11 * (e - h)) / a } else { 0.0 };
            let c = (light * 255.0).round() as u8;
            out.extend([c, c, c, (a * 255.0).round() as u8]);
        }
    }
    let at = |v: f32| (off + v * k).round().clamp(0.0, n - 1.0) as u16;
    (out, n as u16, (at(spot.0), at(spot.1)))
}

/// Mean of a square, twice, from 0 to 1.
fn blur(a: &[u8], side: usize, by: usize) -> Vec<f32> {
    let mut now: Vec<f32> = a.iter().map(|v| *v as f32 / 255.0).collect();
    for step in [1, side, 1, side] {
        let was = now.clone();
        for (i, v) in now.iter_mut().enumerate() {
            let along = if step == 1 { i % side } else { i / side };
            let (from, to) = (along.saturating_sub(by), (along + by).min(side - 1));
            let sum: f32 = (from..=to).map(|j| was[i + j * step - along * step]).sum();
            *v = sum / (2 * by + 1) as f32;
        }
    }
    now
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_in_their_picture() {
        for scale in [1.0, 1.25, 1.5, 2.0, 3.0] {
            for icon in [Icon::HandArrow, Icon::HandPoint, Icon::HandOpen, Icon::HandClosed] {
                let (rgba, n, _) = paint(icon, scale, (12.0, 13.0));
                let n = n as usize;
                let alpha = |x: usize, y: usize| rgba[(y * n + x) * 4 + 3];
                assert!(alpha(n * 2 / 5, n * 2 / 5) > 250, "{icon:?}");
                for i in 0..n {
                    // The shadow may end there, the hand not.
                    assert!(alpha(i, 0).max(alpha(0, i)).max(alpha(i, n - 1)).max(alpha(n - 1, i)) < 60, "{icon:?} {scale}");
                }
            }
            // It clicks where the tip is.
            for (icon, spot) in [(Icon::HandPoint, (3.9, 0.9)), (Icon::HandArrow, (4.6, 2.6))] {
                let (rgba, n, at) = paint(icon, scale, spot);
                assert!(rgba[(at.1 as usize * n as usize + at.0 as usize) * 4 + 3] > 200, "{icon:?} {scale}");
            }
        }
    }
}
