//! What moves in the drop of each game. All of it is drawn from `turn`, which
//! stands still until the pointer is on the drop.

use std::cell::RefCell;
use std::f32::consts::TAU;

use flairx_core::Game;
use rust_glass::Painter;
use rust_glass::prelude::*;

/// Lights in a drop: where they are, and how strong.
pub type Lamps = Vec<(Vec2, f32)>;

/// The drop an effect is drawn in.
struct Field {
    r: Rect,
    turn: f32,
    /// How much light is in it, from 0 to 1.
    lively: f32,
    pointer: Option<Vec2>,
    show: f32,
    /// No name is on it, so all of it is as strong and has its middle free.
    even: bool,
    /// Where light is in it, and how strong.
    lamps: RefCell<Lamps>,
}

/// Spreads numbers evenly from 0 to 1.
fn spread(i: usize, by: f32) -> f32 {
    ((i as f32 + 1.0) * by).fract()
}

impl Field {
    /// A place in it, both ways from 0 to 1.
    fn at(&self, x: f32, y: f32) -> Vec2 {
        self.r.min + vec2(self.r.width() * x, self.r.height() * y)
    }

    /// How close the pointer is to `at`, from 0 to 1.
    fn near(&self, at: Vec2) -> f32 {
        self.pointer.map_or(0.0, |p| (-(p - at).length().powi(2) / 700.0).exp() * self.lively)
    }

    /// White as strong as `a`, weaker at the left where the name is.
    fn ink(&self, at: Vec2, a: f32) -> Color {
        let x = if self.even { 0.8 } else { ((at.x - self.r.min.x) / self.r.width()).clamp(0.0, 1.0) };
        Color::white((a * (0.35 + 0.65 * x) * (0.62 + 0.38 * self.lively) * self.show).clamp(0.0, 1.0))
    }

    /// Notes a light at `at`, for the edge.
    fn lamp(&self, at: Vec2, strong: f32) {
        if strong > 0.02 {
            self.lamps.borrow_mut().push((at, strong));
        }
    }

    /// How many of something fill it, with `n` in a drop of the menu.
    fn count(&self, n: usize) -> usize {
        let k = (self.r.width() * self.r.height() / (192.0 * 58.0)).clamp(0.4, 2.0);
        (n as f32 * k).round() as usize
    }
}

/// A piece of a longer line. Its round ends only touch the next piece, as
/// two layers of ink would show as a dot.
fn piece(p: &mut Painter, a: Vec2, b: Vec2, width: f32, color: Color) {
    let way = b - a;
    let cut = way * (width * 0.45 / way.length().max(0.01)).min(0.45);
    p.line(a + cut, b - cut, width, color);
}

/// Draws the effect of `game` in `r`, as strong as `show`. Returns the lights
/// in it, for [`edge`].
pub fn draw(p: &mut Painter, game: Game, r: Rect, turn: f32, lively: f32, pointer: Option<Vec2>, show: f32) -> Lamps {
    run(p, game, Field { r, turn, lively, pointer, show, even: false, lamps: RefCell::default() })
}

/// The same for a place without a name on it.
pub fn draw_even(p: &mut Painter, game: Game, r: Rect, turn: f32, pointer: Option<Vec2>, show: f32) -> Lamps {
    run(p, game, Field { r, turn, lively: 0.7, pointer, show, even: true, lamps: RefCell::default() })
}

fn run(p: &mut Painter, game: Game, f: Field) -> Lamps {
    if let Some(at) = f.pointer {
        f.lamp(at, 0.8 * f.lively);
    }
    match game {
        Game::Genshin => wind(p, &f),
        Game::Honkai3 => crystals(p, &f),
        Game::StarRail => stars(p, &f),
        Game::Wuthering => waves(p, &f),
        Game::Zzz => hollow(p, &f),
        Game::Endfield => survey(p, &f),
    }
    f.lamps.into_inner()
}

/// Where the head of a gust is.
fn gust(turn: f32, own: f32) -> f32 {
    (turn * (0.16 + 0.05 * own) + 0.75 + 0.31 * own).fract() * 1.7 - 0.1
}

/// Gusts that curl, and seeds they carry.
fn wind(p: &mut Painter, f: &Field) {
    for i in 0..3 {
        let own = i as f32;
        let way = |x: f32| {
            let y = 0.26 + 0.25 * own + 0.13 * (x * 5.0 + own * 2.1 - f.turn * 0.9).sin();
            f.at(x, y)
        };
        // Each gust is a part of its way, thin at both ends.
        let head = gust(f.turn, own);
        f.lamp(way(head - 0.12), 1.0);
        f.lamp(way(head - 0.28), 0.6);
        const PARTS: usize = 22;
        for s in 0..PARTS {
            let t = s as f32 / PARTS as f32;
            let (a, b) = (way(head - 0.55 * t), way(head - 0.55 * (t + 1.0 / PARTS as f32)));
            let strong = (t * std::f32::consts::PI).sin();
            piece(p, a, b, 0.8 + 1.6 * strong, f.ink(a, 0.9 * strong));
        }
    }
    for i in 0..f.count(13) {
        let (own, high) = (spread(i, 0.618_034), spread(i, 0.754_878));
        let x = (own + f.turn * (0.10 + 0.10 * high)).fract() * 1.2 - 0.1;
        let y = high + 0.10 * (f.turn * 1.4 + own * 20.0).sin();
        let at = f.at(x, y);
        // A seed is a short stroke that tumbles.
        let a = f.turn * (1.2 + own) + own * TAU;
        let half = vec2(a.cos(), a.sin() * 0.7) * (1.8 + 2.4 * high);
        f.lamp(at, 0.25);
        p.line(at - half, at + half, 2.3, f.ink(at, 0.85 + f.near(at)));
    }
}

/// Crystals that turn and flash.
fn crystals(p: &mut Painter, f: &Field) {
    for i in 0..f.count(11) {
        let (own, high) = (spread(i, 0.618_034), spread(i, 0.754_878));
        let rise = (high - f.turn * (0.05 + 0.06 * own)).rem_euclid(1.0) * 1.3 - 0.15;
        let at = f.at(0.04 + 0.94 * own, rise);
        let size = (4.0 + 8.0 * spread(i, 0.569_84)) * (1.0 + 0.35 * f.near(at));
        // It gets narrow as it turns, and flashes when it faces the light.
        let a = f.turn * (0.8 + own) + own * TAU;
        let wide = size * 0.62 * (0.25 + 0.75 * a.cos().abs());
        let flash = a.cos().abs().powi(6);
        let color = f.ink(at, 0.55 + 0.45 * flash + 0.4 * f.near(at));
        let (n, e, s, w) = (at - vec2(0.0, size), at + vec2(wide, 0.0), at + vec2(0.0, size), at - vec2(wide, 0.0));
        for (from, to) in [(n, e), (e, s), (s, w), (w, n)] {
            p.line(from, to, 1.3, color);
        }
        p.line(n, s, 0.7, color.fade(0.6));
        p.line(w, e, 0.7, color.fade(0.4));
        f.lamp(at, 0.2 + 0.8 * flash);
        if flash > 0.5 {
            let glow = Rect::from_center_size(at, Vec2::splat(size));
            p.shadow(glow, Corner::Circular(size * 0.5), size, color.fade(0.8 * flash));
        }
    }
}

/// A sky that twinkles, stars that shoot, and a track that bends through it.
fn stars(p: &mut Painter, f: &Field) {
    for i in 0..f.count(26) {
        let (own, high) = (spread(i, 0.618_034), spread(i, 0.754_878));
        // Near ones go by faster.
        let x = (own - f.turn * (0.012 + 0.05 * high * high)).rem_euclid(1.0);
        let at = f.at(x, spread(i, 0.569_84));
        let twinkle = 0.5 + 0.5 * (f.turn * (1.5 + 2.0 * own) + own * 30.0).sin();
        let size = 0.6 + 0.9 * high;
        let color = f.ink(at, 0.35 + 0.5 * twinkle + f.near(at));
        p.fill(Rect::from_center_size(at, Vec2::splat(2.0 * size)), Corner::Circular(size), color);
        f.lamp(at, 0.35 * twinkle * high);
        if high > 0.82 {
            let arm = 2.0 + 3.5 * twinkle;
            p.line(at - vec2(arm, 0.0), at + vec2(arm, 0.0), 0.8, color.fade(0.8));
            p.line(at - vec2(0.0, arm), at + vec2(0.0, arm), 0.8, color.fade(0.8));
        }
    }
    for (i, start) in [0.62, 0.13].into_iter().enumerate() {
        let t = (f.turn * 0.21 + start).fract();
        let from = f.at(0.25 + 0.42 * i as f32, -0.15);
        let way = vec2(f.r.height() * 2.2, f.r.height() * 1.4);
        let head = from + way * t;
        let strong = (t * std::f32::consts::PI).sin();
        f.lamp(head, 1.0 * strong);
        f.lamp(head - way * 0.12, 0.6 * strong);
        const PARTS: usize = 10;
        for s in 0..PARTS {
            let (a, b) = (s as f32 / PARTS as f32, (s + 1) as f32 / PARTS as f32);
            let tail = way * 0.32;
            piece(p, head - tail * a, head - tail * b, 1.7 * (1.0 - a), f.ink(head, 0.95 * strong * (1.0 - a)));
        }
    }
}

/// The waves of a sound, higher near the pointer.
fn waves(p: &mut Painter, f: &Field) {
    let step = 3.0;
    let n = (f.r.width() / step) as usize;
    for i in 0..3 {
        let own = i as f32;
        let point = |s: usize| {
            let x = s as f32 * step;
            let at = vec2(f.r.min.x + x, f.r.center().y);
            // A beat runs along it.
            let beat = (x * 0.028 - f.turn * 1.5 + own * 0.8).sin().powi(2);
            let loud = f.r.height() * (0.07 + 0.25 * beat + 0.18 * f.near(at));
            at + vec2(0.0, loud * (x * (0.17 + 0.045 * own) - f.turn * (3.0 + own) + own * 1.9).sin())
        };
        for s in 0..n {
            let (a, b) = (point(s), point(s + 1));
            if i == 0 && s % 5 == 0 {
                let high = (a.y - f.r.center().y).abs() / (f.r.height() * 0.4);
                f.lamp(a, 0.9 * (high * high).min(1.0));
            }
            piece(p, a, b, 1.6 - 0.35 * own, f.ink(a, 0.62 - 0.17 * own));
        }
    }
}

/// A Hollow, which swallows the city: things circle it, and boxes tumble in.
fn hollow(p: &mut Painter, f: &Field) {
    let h = f.r.height();
    let rest = if f.even { f.at(0.5, 0.5) } else { f.at(1.0, 0.5) - vec2(h * 0.98, 0.0) };
    // It leans to the pointer.
    let to = f.pointer.map_or(Vec2::ZERO, |at| at - rest);
    let c = rest + to * (0.16 * f.lively * (-to.length() / (h * 1.5)).exp());
    let radius = h * (0.31 + 0.02 * (f.turn * 1.1).sin() + 0.03 * f.lively);
    let circle = |r: f32| Rect::from_center_size(c, Vec2::splat(2.0 * r));
    p.shadow(circle(radius * 0.9), Corner::Circular(radius * 0.9), radius * 0.9, Color::black(0.55 * f.show));

    // What circles it falls faster the closer it comes.
    for i in 0..f.count(15) {
        let (own, high) = (spread(i, 0.618_034), spread(i, 0.754_878));
        let t = (f.turn * (0.06 + 0.05 * own) + high).fract();
        let at = |t: f32| {
            let t = t.max(0.0);
            let a = own * TAU + f.turn * 0.25 + 3.4 * t * t;
            c + vec2(a.cos(), a.sin()) * (radius * (1.12 + 2.3 * (1.0 - t).powf(1.3)))
        };
        let strong = (t * std::f32::consts::PI).sin();
        const PARTS: usize = 14;
        let long = 0.20 / PARTS as f32;
        for s in 0..PARTS {
            let k = s as f32;
            let (a, b) = (at(t - k * long), at(t - (k + 1.0) * long));
            let thin = 1.0 - k / PARTS as f32;
            piece(p, a, b, 0.5 + 1.2 * thin * (0.5 + high), f.ink(a, 0.85 * strong * thin));
        }
        f.lamp(at(t), 0.75 * strong);
    }

    // Its rim, and a fainter one around that.
    const PARTS: usize = 56;
    for (size, wide, strong) in [(1.0, 1.7, 0.95), (1.17, 0.9, 0.38)] {
        for s in 0..PARTS {
            let at = |s: usize| {
                let a = s as f32 / PARTS as f32 * TAU;
                (a, c + vec2(a.cos(), a.sin()) * (radius * size))
            };
            let ((a, from), (_, to)) = (at(s), at(s + 1));
            let flow = 0.62 + 0.38 * (a - f.turn * 0.9).sin();
            piece(p, from, to, wide, f.ink(from, strong * flow + 0.5 * f.near(from)));
        }
    }

    for i in 0..f.count(7) {
        let own = spread(i, 0.618_034);
        let t = (f.turn * (0.042 + 0.03 * own) + spread(i, 0.754_878)).fract();
        let far = radius * (0.1 + 4.4 * (1.0 - t).powf(1.15));
        let spin = if i % 2 == 0 { 2.0 } else { -2.0 };
        let a = std::f32::consts::PI + (own - 0.5) * 1.7 + spin * t * t;
        let at = c + vec2(a.cos(), a.sin() * 0.8) * far;
        let size = h * (0.075 + 0.055 * spread(i, 0.569_84)) * (1.0 - 0.75 * t.powi(3));
        let seen = (t * 6.0).min(1.0) * ((1.0 - t) * 5.0).min(1.0);
        let way = f.turn * (0.5 + 0.6 * own) + own * 20.0;
        cube(p, f, at, size * (1.0 + 0.3 * f.near(at)), way, seen);
        f.lamp(at, 0.45 * seen);
    }
}

/// The edges of a box that tumbles.
fn cube(p: &mut Painter, f: &Field, at: Vec2, size: f32, way: f32, show: f32) {
    let ((s1, c1), (s2, c2)) = (way.sin_cos(), (way * 0.7 + 0.5).sin_cos());
    let corner = |i: usize| {
        let of = |bit: usize| if i >> bit & 1 == 1 { 1.0 } else { -1.0 };
        let (x, y, z): (f32, f32, f32) = (of(0), of(1), of(2));
        let (x, z) = (x * c1 + z * s1, z * c1 - x * s1);
        let (y, z) = (y * c2 + z * s2, z * c2 - y * s2);
        (at + vec2(x, y) * (size * (1.0 + 0.14 * z)), z)
    };
    for i in 0..8 {
        for bit in 0..3 {
            let j = i | 1 << bit;
            if j != i {
                let ((a, za), (b, zb)) = (corner(i), corner(j));
                // The far edges are fainter.
                let near = 0.62 + 0.16 * (za + zb);
                p.line(a, b, 1.15, f.ink(at, near.clamp(0.25, 1.0) * show));
            }
        }
    }
}

/// Where the beam of the scanner is.
fn scan(turn: f32) -> f32 {
    (turn * 0.24 + 0.72).fract() * 1.3 - 0.15
}

/// A survey of the ground: lines of height, a grid and a beam that scans it.
fn survey(p: &mut Painter, f: &Field) {
    let beam = scan(f.turn);
    // How far behind the beam a place is; what it has just passed glows.
    let lit = |x: f32| if x <= beam { (-(beam - x) * 7.0).exp() } else { 0.0 };
    let pitch = 11.5;
    let (nx, ny) = ((f.r.width() / pitch) as usize + 1, (f.r.height() / pitch) as usize + 1);
    for i in 0..nx * ny {
        let at = f.r.min + vec2((i % nx) as f32 + 0.5, (i / nx) as f32 + 0.5) * pitch;
        let x = (at.x - f.r.min.x) / f.r.width();
        let strong = 0.26 + 0.6 * lit(x) + 0.7 * f.near(at);
        let arm = 1.0 + 1.4 * (lit(x) + f.near(at)).min(1.0);
        p.line(at - vec2(arm, 0.0), at + vec2(arm, 0.0), 1.0, f.ink(at, strong));
        p.line(at - vec2(0.0, arm), at + vec2(0.0, arm), 1.0, f.ink(at, strong));
    }
    let hill = f.at(0.80, 0.55);
    for ring in 1..5 {
        const PARTS: usize = 40;
        let point = |s: usize| {
            let a = s as f32 / PARTS as f32 * TAU;
            let wild = 1.0 + 0.16 * (a * 3.0 + ring as f32 * 0.7).sin() + 0.09 * (a * 5.0).cos();
            hill + vec2(a.cos() * 1.5, a.sin()) * (f.r.height() * 0.15 * ring as f32 * wild)
        };
        for s in 0..PARTS {
            let (a, b) = (point(s), point(s + 1));
            let x = (a.x - f.r.min.x) / f.r.width();
            piece(p, a, b, 1.0, f.ink(a, 0.38 + 0.6 * lit(x)));
        }
    }
    let (top, end) = (f.at(beam, 0.0), f.at(beam, 1.0));
    for (back, strong) in [(0.0, 1.0), (0.08, 0.55), (0.17, 0.3)] {
        f.lamp(f.at(beam - back, 0.0), strong);
        f.lamp(f.at(beam - back, 1.0), strong);
    }
    p.line(top, end, 1.4, f.ink(top, 0.85));
}

/// A point `way` around a box with round corners, from 0 to 1.
fn around(r: Rect, round: f32, way: f32) -> Vec2 {
    let round = round.min(r.width() * 0.5).min(r.height() * 0.5);
    let (w, h) = (r.width() - 2.0 * round, r.height() - 2.0 * round);
    let turn = std::f32::consts::FRAC_PI_2 * round;
    let mut s = way.rem_euclid(1.0) * (2.0 * (w + h) + 4.0 * turn);
    let (l, t, e, b) = (r.min.x + round, r.min.y + round, r.max.x - round, r.max.y - round);
    // Each side with the corner behind it.
    let sides = [
        (w, vec2(l, r.min.y), vec2(1.0, 0.0), vec2(e, t), -0.25),
        (h, vec2(r.max.x, t), vec2(0.0, 1.0), vec2(e, b), 0.0),
        (w, vec2(e, r.max.y), vec2(-1.0, 0.0), vec2(l, b), 0.25),
        (h, vec2(r.min.x, b), vec2(0.0, -1.0), vec2(l, t), 0.5),
    ];
    for (long, from, along, corner, angle) in sides {
        if s <= long {
            return from + along * s;
        }
        s -= long;
        if s <= turn {
            let a = angle * TAU + s / round.max(0.01);
            return corner + vec2(a.cos(), a.sin()) * round;
        }
        s -= turn;
    }
    vec2(l, r.min.y)
}

/// The edge of a drop: a line of light as strong as `show`, which is brighter
/// where one of the `lamps` in the drop comes near.
pub fn edge(p: &mut Painter, color: Color, r: Rect, round: f32, lamps: &[(Vec2, f32)], show: f32) {
    if show < 0.01 {
        return;
    }
    let light = color.lerp(Color::WHITE, 0.62);
    let r = r.shrink(0.5);
    let reach = (r.height() * 0.40).max(11.0);
    let parts = ((r.width() + r.height()) * 2.0 / 4.0) as usize;
    let bright = |at: Vec2| {
        let sum: f32 = lamps.iter().map(|(lamp, strong)| strong * (-((*lamp - at).length() / reach).powi(2)).exp()).sum();
        1.0 - (-1.7 * sum).exp()
    };
    for i in 0..parts {
        let (from, to) = (around(r, round, i as f32 / parts as f32), around(r, round, (i + 1) as f32 / parts as f32));
        let e = bright(from);
        if e > 0.04 {
            piece(p, from, to, 5.0, light.fade(0.20 * e * show));
            piece(p, from, to, 2.6, light.fade(0.30 * e * show));
        }
        piece(p, from, to, 1.0, light.lerp(Color::WHITE, 0.6 * e).fade((0.20 + 0.80 * e) * show));
    }
}
