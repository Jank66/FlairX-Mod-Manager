//! What the pointer leaves behind: the finished picture bends along its way
//! and comes to rest again. See [`Theme::trail`](crate::Theme::trail).

use crate::geometry::{Vec2, vec2};
use crate::paint::Warp;

/// How the picture bends behind the pointer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Trail {
    /// Not at all.
    #[default]
    None,
    /// As when a stylus is drawn over a soft LCD: a dent with rings of color,
    /// which fills up again. A held button presses it in.
    Lcd,
    /// The air above embers: it shimmers and rises.
    Heat,
    /// A gust of wind: a thin white line that flutters and drifts on, and the
    /// air around it bends the picture a little.
    Wind,
}

/// Points along the way.
const POINTS: usize = 32;
/// As many as `warp.wgsl` takes: wind has more between them, to be round.
pub(crate) const SLOTS: usize = 96;
const BETWEEN: usize = 3;
/// Seconds between two of them. The way in between is straight.
const EVERY: f32 = 0.024;
/// Points per second at which the trail has its full strength.
const FAST: f32 = 700.0;

impl Trail {
    /// Seconds a point lasts, its radius, and how fast it rises.
    fn shape(self) -> (f32, f32, f32) {
        match self {
            Trail::None => (0.1, 0.0, 0.0),
            Trail::Lcd => (0.65, 30.0, 0.0),
            Trail::Heat => (0.75, 40.0, 55.0),
            Trail::Wind => (0.90, 26.0, 0.0),
        }
    }
}

#[derive(Clone, Copy)]
struct Point {
    pos: Vec2,
    /// Points per second it drifts on, in wind.
    drift: Vec2,
    strength: f32,
    age: f32,
    /// The pointer came here from the point before.
    joined: bool,
}

#[derive(Default)]
pub(crate) struct Way {
    points: Vec<Point>,
    /// Where the pointer was in the last frame.
    last: Option<Vec2>,
    /// Strength at the pointer, which follows its speed.
    strength: f32,
    since: f32,
}

impl Way {
    /// One frame on. True while there is something to see.
    pub fn step(&mut self, kind: Trail, pointer: Option<Vec2>, down: bool, dt: f32) -> bool {
        if kind == Trail::None {
            *self = Self::default();
            return false;
        }
        let (life, _, rise) = kind.shape();
        for p in &mut self.points {
            p.age += dt / life;
            p.pos.y -= rise * dt;
            p.pos += p.drift * dt;
            p.drift = p.drift * (-dt * 2.5).exp();
        }
        self.points.retain(|p| p.age < 1.0);
        let (Some(at), Some(last)) = (pointer, self.last) else {
            // It left the window, or came just now.
            if let Some(at) = pointer {
                self.points.push(Point { pos: at, drift: Vec2::ZERO, strength: 0.0, age: 0.0, joined: false });
            }
            (self.last, self.strength, self.since) = (pointer, 0.0, 0.0);
            return !self.points.is_empty();
        };
        self.last = pointer;
        let speed = (at - last).length() / dt.max(1e-3);
        let target = if down && kind == Trail::Lcd { 1.0 } else { (speed / FAST).min(1.0) };
        self.strength += (target - self.strength) * (1.0 - (-dt * 16.0).exp());
        self.since += dt;
        let far = self.points.last().is_none_or(|p| (p.pos - at).length() > 3.0);
        // Those that last longer are further apart: there is room for so many.
        let every = EVERY.max(life / (POINTS - 1) as f32);
        if self.since >= every && far && self.strength > 0.02 {
            let joined = !self.points.is_empty();
            let fast = (speed * 0.09).min(130.0);
            let drift = if kind == Trail::Wind { (at - last) * (fast / (at - last).length().max(0.01)) } else { Vec2::ZERO };
            self.push(Point { pos: at, drift, strength: self.strength, age: 0.0, joined });
            self.since = 0.0;
        }
        self.strength > 0.02 || self.points.iter().any(|p| p.strength > 0.0)
    }

    fn push(&mut self, p: Point) {
        self.points.push(p);
        // One is left for the pointer itself.
        let over = self.points.len().saturating_sub(POINTS - 1);
        self.points.drain(..over);
    }

    /// For the renderer, in pixels.
    pub fn warp(&self, kind: Trail, ppp: f32, time: f64) -> Option<Warp> {
        let mut out = Warp { kind: kind as u32 as f32, radius: kind.shape().1 * ppp, ppp, ..bytemuck::Zeroable::zeroed() };
        // Often enough for the noise, and exact.
        out.time = (time % 256.0) as f32;
        let head = self.last.filter(|_| self.strength > 0.02).map(|pos| Point {
            pos,
            drift: Vec2::ZERO,
            strength: self.strength,
            age: 0.0,
            joined: !self.points.is_empty(),
        });
        let all = self.points.iter().copied().chain(head).take(POINTS);
        let mut n = 0;
        let mut add = |pos: Vec2, strength: f32, link: f32| {
            out.points[n] = [pos.x * ppp, pos.y * ppp, strength, link];
            n += 1;
        };
        if kind == Trail::Wind {
            wind(&all.collect::<Vec<_>>(), kind.shape().0, out.time, add);
        } else {
            for (i, p) in all.enumerate() {
                add(p.pos, p.now(), if p.joined && i > 0 { 1.0 } else { 0.0 });
            }
        }
        out.count = n as f32;
        out.points[..n].iter().any(|p| p[2] > 0.004).then_some(out)
    }
}

impl Point {
    /// Its strength at its age.
    fn now(&self) -> f32 {
        let left = 1.0 - self.age;
        self.strength * left * left * (3.0 - 2.0 * left)
    }

    /// How much of the line of the wind is seen here: it starts behind the
    /// pointer and gets thinner to its end.
    fn line(&self) -> f32 {
        let start = (self.age / 0.10).min(1.0);
        self.strength * start * start * (3.0 - 2.0 * start) * (1.0 - self.age).powf(1.2)
    }
}

/// The way as a round line that flutters more the older it is.
fn wind(all: &[Point], life: f32, time: f32, mut add: impl FnMut(Vec2, f32, f32)) {
    let at = |i: usize| all[i.min(all.len() - 1)].pos;
    let line: Vec<Vec2> = (0..all.len())
        .map(|i| {
            let along = at(i + 1) - at(i.saturating_sub(1));
            let side = vec2(-along.y, along.x) * (1.0 / along.length().max(0.01));
            let born = time - all[i].age * life;
            let flutter = (born * 10.0 + time * 3.0).sin() + 0.4 * (born * 21.0 + time * 5.0 + 1.3).sin();
            at(i) + side * (flutter * 9.0 * all[i].age.powf(0.8))
        })
        .collect();
    let link = |joined: bool, seen: f32| if joined { 1.0 + seen } else { -seen };
    for (i, p) in all.iter().enumerate() {
        if i > 0 && p.joined {
            // A curve through all of them.
            let (a, b) = (line[i - 1], line[i]);
            let before = if i > 1 { line[i - 2] } else { a };
            let after = line[(i + 1).min(line.len() - 1)];
            let q = &all[i - 1];
            for k in 1..BETWEEN {
                let t = k as f32 / BETWEEN as f32;
                let (t2, t3) = (t * t, t * t * t);
                let pos = (a * 2.0 + (b - before) * t + (before * 2.0 - a * 5.0 + b * 4.0 - after) * t2
                    + (a * 3.0 - before - b * 3.0 + after) * t3) * 0.5;
                add(pos, q.now() + (p.now() - q.now()) * t, link(true, q.line() + (p.line() - q.line()) * t));
            }
        }
        add(line[i], p.now(), link(p.joined && i > 0, p.line()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trail_ends() {
        let dt = 1.0 / 144.0;
        for kind in [Trail::Lcd, Trail::Heat, Trail::Wind] {
            let mut w = Way::default();
            for i in 0..400 {
                w.step(kind, Some(vec2(i as f32 * 8.0, 50.0)), false, dt);
                assert!(w.points.len() < POINTS);
            }
            let warp = w.warp(kind, 2.0, 1000.0).unwrap();
            let last = warp.points[warp.count as usize - 1];
            assert!(last[0] == 399.0 * 16.0 && last[2] > 0.9 && warp.points[0][3] <= 0.0);
            // It lies still, and nothing is drawn any more.
            let frames = (0..400).take_while(|_| w.step(kind, Some(vec2(3192.0, 50.0)), false, dt)).count();
            assert!((60..200).contains(&frames), "{frames}");
            assert!(w.warp(kind, 2.0, 0.0).is_none());
        }
        let mut w = Way::default();
        for _ in 0..60 {
            w.step(Trail::Lcd, Some(vec2(9.0, 9.0)), true, dt);
        }
        assert!(w.warp(Trail::Lcd, 1.0, 0.0).unwrap().points[1][2] > 0.9, "a held button presses");
        assert!(!w.step(Trail::None, Some(vec2(9.0, 9.0)), true, dt));
    }
}
