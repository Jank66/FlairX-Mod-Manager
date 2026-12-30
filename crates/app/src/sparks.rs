//! The lights in the bubble: sparks that hang in a liquid. Still until
//! something stirs it; then they swarm to the pointer, brighter the faster
//! they are, and come to rest wherever they are.

use rust_glass::prelude::*;

const SPARKS: usize = 30;
/// How fast the liquid takes a spark along, per second.
const DRAG: f32 = 2.2;
/// Seconds after which sparks that nothing stirs are still.
const CALM: f32 = 5.0;
/// They keep this far from each other, in points.
const ROOM: f32 = 9.5;
/// And this far from the glass.
const MARGIN: f32 = 4.5;
const FASTEST: f32 = 260.0;

#[derive(Clone, Copy)]
pub struct Spark {
    /// From the middle of the bubble at rest, in points.
    pub at: Vec2,
    pub speed: Vec2,
    /// How bright it is, from 0 to 1.
    pub light: f32,
    /// A number of its own from 0 to 1.
    pub own: f32,
}

#[derive(Clone, Default)]
pub struct Sparks {
    pub all: Vec<Spark>,
    /// Seconds since something stirred them.
    calm: f32,
    time: f32,
}

/// What moves them in one frame.
#[derive(Default)]
pub struct Stir {
    /// The pointer and its way since the last frame.
    pub pointer: Option<(Vec2, Vec2)>,
    /// How far the bubble itself moved.
    pub shake: Vec2,
    /// How much they circle, from 0 to 1.
    pub current: f32,
    pub burst: bool,
}

/// Spreads numbers evenly from 0 to 1.
fn spread(i: usize, by: f32) -> f32 {
    ((i as f32 + 1.0) * by).fract()
}

impl Sparks {
    /// Sparks at rest in a ball of this radius.
    pub fn still(radius: f32) -> Self {
        let all = (0..SPARKS)
            .map(|i| {
                let (a, far) = (spread(i, 0.618_034) * std::f32::consts::TAU, spread(i, 0.754_878).sqrt());
                let at = vec2(a.cos(), a.sin()) * (far * (radius - MARGIN));
                Spark { at, speed: Vec2::ZERO, light: 0.0, own: spread(i, 0.569_84) }
            })
            .collect();
        Self { all, calm: 2.0 * CALM, time: 0.0 }
    }

    /// Moves them within the circles of `walls`, the first of which is the
    /// bubble. True while they still move.
    pub fn step(&mut self, walls: &[(Vec2, f32)], stir: &Stir, dt: f32) -> bool {
        let Some(&(middle, _)) = walls.first() else { return false };
        let moved = stir.pointer.is_some_and(|(_, by)| by.length() > 0.2);
        if moved || stir.burst || stir.current > 0.01 || stir.shake.length() > 0.05 {
            self.calm = 0.0;
        } else if self.calm > CALM {
            return false;
        }
        self.calm += dt;
        self.time += dt;
        let awake = 1.0 - (self.calm / CALM).clamp(0.0, 1.0).powi(2);
        let keep = (-DRAG * dt).exp();
        for i in 0..self.all.len() {
            let mut s = self.all[i];
            let d = s.at - middle;
            // Each wanders on a way of its own, and circles in the current.
            let (t, own) = (self.time, s.own * 40.0);
            let mut flow = vec2((t * 1.7 + own).sin() + (t * 0.9 + own * 1.7).cos(), (t * 1.3 + own * 2.3).cos()) * 7.0;
            flow += vec2(-d.y, d.x) * (stir.current * (1.1 + 1.5 * s.own));
            s.speed = flow * awake + (s.speed - flow * awake) * keep;
            if let Some((at, by)) = stir.pointer {
                // They fly to the pointer, and those near it are swept along.
                let to = at - s.at;
                let far = to.length().max(1.0);
                s.speed += to * ((90.0 + 130.0 * s.own) * awake * dt / far * (far / 9.0).min(1.0));
                s.speed += by * ((0.15 + 0.85 * (-far * far / 240.0).exp()) * 2.2);
            }
            s.speed -= stir.shake * (3.0 + 5.0 * s.own);
            if stir.burst {
                let out = d * (1.0 / d.length().max(1.0));
                s.speed += (out + vec2((own * 3.0).sin(), (own * 5.0).cos()) * 0.7) * (150.0 + 110.0 * s.own);
                s.light = 1.0;
            }
            for (j, other) in self.all.iter().enumerate() {
                let d = s.at - other.at;
                let far = d.length();
                if i != j && far < ROOM && far > 0.001 {
                    s.speed += d * ((ROOM - far) * 26.0 * awake * dt / far);
                }
            }
            let fast = s.speed.length();
            if fast > FASTEST {
                s.speed = s.speed * (FASTEST / fast);
            }
            s.at += s.speed * dt * awake;

            // Inside of the wall it is least outside of.
            let out = |w: &(Vec2, f32)| (s.at - w.0).length() + MARGIN - w.1;
            if let Some(wall) = walls.iter().min_by(|a, b| out(a).total_cmp(&out(b))) {
                let by = out(wall);
                if by > 0.0 {
                    let d = s.at - wall.0;
                    let n = d * (1.0 / d.length().max(0.001));
                    s.at -= n * by;
                    let into = s.speed.x * n.x + s.speed.y * n.y;
                    if into > 0.0 {
                        // Bounces a little.
                        s.speed -= n * (into * 1.5);
                    }
                }
            }
            // Lights up at once and fades slowly.
            let light = (s.speed.length() * awake / 85.0).min(1.0).max(0.35 * stir.current);
            s.light = if light > s.light { light } else { light + (s.light - light) * (-1.8 * dt).exp() };
            self.all[i] = s;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sparks_stay_inside_and_come_to_rest() {
        const DT: f32 = 1.0 / 60.0;
        let walls = [(Vec2::ZERO, 31.0)];
        let mut s = Sparks::still(31.0);
        assert!(!s.step(&walls, &Stir::default(), DT), "still");
        let right = vec2(24.0, 0.0);
        for i in 0..90 {
            let pointer = Some((right, if i == 0 { vec2(3.0, 0.0) } else { Vec2::ZERO }));
            s.step(&walls, &Stir { pointer, current: 0.2, ..Default::default() }, DT);
        }
        let middle = s.all.iter().fold(Vec2::ZERO, |sum, s| sum + s.at) * (1.0 / SPARKS as f32);
        assert!(middle.x > 8.0, "they come to the pointer: {middle:?}");
        s.step(&walls, &Stir { burst: true, ..Default::default() }, DT);
        let mut frames = 0;
        while s.step(&walls, &Stir::default(), DT) {
            frames += 1;
            assert!(frames < 400 && s.all.iter().all(|s| s.at.length() < 31.0));
        }
        assert!(s.all.iter().all(|s| s.light < 0.1), "and go dim");
    }
}
