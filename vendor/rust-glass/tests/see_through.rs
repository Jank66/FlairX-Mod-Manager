//! Light from behind the window has to come out of the glass the same way
//! as the same light painted inside the window.

use rust_glass::headless::Headless;
use rust_glass::prelude::*;

struct Panes {
    /// Paints the gray here instead of leaving it to the desktop.
    painted: bool,
}

const GRAY: f32 = 0.5;

impl App for Panes {
    fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
        let all = ctx.screen.expand(64.0);
        ctx.theme.dark = true;
        if self.painted {
            ctx.background().fill(all, 0.0, Color::gray(GRAY));
        }
        let m = Material { blur: 0.0, dark_range: (0.05, 0.45), shadow: 0.0, ..Material::THICK };
        let sheet = Glass::new(all, 0.0, m).darkness(1.0);
        ctx.background().glass(&sheet);
        let pane = Glass::new(rect(40.0, 40.0, 120.0, 80.0), 10.0, m).darkness(1.0);
        ctx.background().glass(&pane);
    }
}

#[test]
fn the_desktop_shows_like_a_painted_backdrop() {
    // A machine without a graphics driver cannot run this.
    let (Ok(mut open), Ok(mut closed)) = (Headless::see_through(200, 160, 1.0), Headless::new(200, 160, 1.0)) else {
        return;
    };
    open.step(&mut Panes { painted: false }, 0.016, &[]);
    closed.step(&mut Panes { painted: true }, 0.016, &[]);
    let (open, closed) = (open.pixels(), closed.pixels());
    // The middle of the sheet, and the middle of the pane on it.
    for (x, y) in [(20, 140), (100, 80)] {
        let i = (y * 200 + x) * 4;
        let seen = f32::from(open[i]) + GRAY * (255.0 - f32::from(open[i + 3]));
        let painted = f32::from(closed[i]);
        assert!((seen - painted).abs() <= 3.0, "at {x}, {y}: {seen} behind the window, {painted} inside");
    }
}
