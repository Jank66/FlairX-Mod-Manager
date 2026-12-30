//! Who made this and with what: drops of glass on their way around the icon.
//! They can be turned by hand, and the icon does not like to be poked.

use std::f32::consts::TAU;

use flairx_core::{Game, platform};
use rust_glass::accessibility::Role;
use rust_glass::context::Cursor;
use rust_glass::paint::{Feather, Tilt};
use rust_glass::prelude::*;

use crate::components::smooth;
use crate::design::{self, game_color};
use crate::game_effects;
use crate::game_picker::GEL;
use crate::shell::Shell;

const HOME: &str = "https://gitlab.com/Jank8/flairx-mod-manager";
const HEIGHT: f32 = 206.0;
const ICON: f32 = 112.0;
const DROP: f32 = 50.0;
/// Half of the way around the icon, as it is seen from a little above.
const WAY: Vec2 = Vec2 { x: 158.0, y: 44.0 };
/// How fast it turns by itself, in radians per second.
const CALM: f32 = 0.38;
/// Seconds the light of one game is on the stage, and the part of that in
/// which it turns into the next.
const EACH: f32 = 8.0;
const CHANGE: f32 = 0.16;
/// Seconds of the wave when the icon is poked.
const WAVE: f64 = 0.9;
/// What the icon says when it is poked, one after the other.
const SAYS: usize = 7;

/// What a drop has on it: letters or an icon.
enum Face {
    Text(&'static str),
    Icon(Icon),
}

struct Item {
    face: Face,
    name: &'static str,
    /// The key of what it is for.
    about: &'static str,
    color: Color,
}

const fn item(face: Face, name: &'static str, about: &'static str, color: Color) -> Item {
    Item { face, name, about, color }
}

const ITEMS: [Item; 8] = [
    item(Face::Text("J"), "Jank8", "about.author", design::GO),
    item(Face::Icon(Icon::Drop), "rust-glass", "MIT / Apache-2.0", design::GET),
    item(Face::Text("D"), "Dyendless", "about.author", design::NEW),
    item(Face::Icon(Icon::Globe), "GitLab", "about.source", design::OPEN),
    item(Face::Text("X"), "XLXZ", "about.author", Color::hex(0x9A7BF0)),
    item(Face::Text("Aa"), "Noto Fonts", "SIL OFL", design::GOOD),
    item(Face::Icon(Icon::PadOn), "Kenney", "Input Prompts, CC0", Color::hex(0xE58A3C)),
    item(Face::Icon(Icon::Play), "XXMI", "about.xxmi", design::BAD),
];

#[derive(Clone, Copy)]
struct Turn {
    angle: f32,
    speed: f32,
    /// How far out the drops are: 0 is inside of the icon, 1 on their way.
    out: Spring,
    /// Turns of the icon around itself.
    flip: Spring,
    flips: u32,
    lean: [Spring; 2],
    /// How long the stage has been lit, and when the icon was poked.
    lit: f32,
    poked: f64,
}

impl Default for Turn {
    fn default() -> Self {
        let zero = Spring::new(0.0);
        Self { angle: -0.6, speed: 2.6, out: zero, flip: zero, flips: 0, lean: [zero; 2], lit: 0.0, poked: -10.0 }
    }
}

impl Shell {
    pub fn about(&mut self, ui: &mut Ui) -> Option<bool> {
        let lang = self.lang.clone();
        let key = Id::new("about turn");
        if self.dialog_new {
            ui.ctx.set(key, Turn::default());
        }
        let mut t: Turn = ui.ctx.try_get(key).unwrap_or_default();
        let w = ui.available_width();
        let stage = ui.allocate(vec2(w, HEIGHT));
        let middle = stage.center() - vec2(0.0, 2.0);

        // The hand on it turns it, and lets go of it with that speed.
        let hand = ui.interact(key.with("stage"), stage, Sense::Click);
        let dt = ui.ctx.dt.clamp(0.001, 0.05);
        let calm = ui.ctx.theme.reduce_motion;
        if !calm {
            t.lit += dt;
        }
        self.stage_light(ui, stage, &t);
        let over = self.turn_drops(ui, &mut t, middle);
        let icon = Rect::from_center_size(middle, Vec2::splat(ICON));
        if hand.held {
            let by = ui.ctx.input.delta.x / WAY.x;
            t.angle -= by;
            t.speed += (-by / dt - t.speed) * 0.35;
        } else {
            let aim = if calm || over.is_some() { 0.0 } else { CALM };
            t.speed += (aim - t.speed) * (1.0 - (-dt * if over.is_some() { 7.0 } else { 1.4 }).exp());
            t.angle += t.speed * dt;
        }
        let pointer = ui.ctx.input.pointer.filter(|p| stage.contains(*p));
        let poked = hand.clicked && over.is_none() && pointer.is_some_and(|p| icon.contains(p));
        if poked && !calm {
            t.flips += 1;
            // They fall into the icon, and it throws them out again.
            t.out.velocity = -9.0;
            t.poked = ui.ctx.time;
            // And the stage goes on to the next game.
            let change = ((t.lit / EACH).floor() + 1.0 - CHANGE) * EACH;
            t.lit = t.lit.max(change);
            t.speed += 9.0;
        } else if poked {
            t.flips += 1;
        }
        t.out.step(1.0, Tuning::new(0.75, 0.42), dt);
        t.flip.step(if calm { 0.0 } else { t.flips as f32 }, Tuning::new(0.85, 0.62), dt);
        let to = pointer.map_or(Vec2::ZERO, |p| vec2((p.x - middle.x) * 2.0 / w, (p.y - middle.y) * 2.0 / HEIGHT));
        for (s, to) in t.lean.iter_mut().zip([to.x, to.y]) {
            s.step(if calm { 0.0 } else { to.clamp(-1.0, 1.0) }, Tuning::new(0.35, 0.75), dt);
        }
        ui.ctx.set(key, t);
        if !calm {
            ui.ctx.request_repaint();
        }

        let (dim, accent) = (ui.surface.secondary_color(), ui.ctx.theme.accent);
        ui.horizontal_centered(|ui| ui.heading("FlairX Mod Manager"));
        // Says what is under the pointer, or what the icon thinks of it.
        let line = match over {
            Some(i) => {
                let about = ITEMS[i].about;
                let about = if about.starts_with("about.") { lang.get(about) } else { about };
                format!("{}  ·  {about}", ITEMS[i].name)
            }
            None if t.flips > 0 => lang.get(&format!("about.poke_{}", (t.flips as usize - 1) % SAYS + 1)).to_owned(),
            None => format!("{}  ·  {}", flairx_core::APP_VERSION, lang.get("about.license")),
        };
        let color = if over.is_some() || t.flips > 0 { accent.lerp(ui.surface.text_color(), 0.35) } else { dim };
        ui.horizontal_centered(|ui| ui.styled_text(&line, TextStyle::new(14.0).weight(Weight::Medium), color));
        self.thanks(ui);
        ui.horizontal(|ui| {
            ui.spacing = 10.0;
            if ui.add(Button::new("GitLab").icon(Icon::Globe).width(w * 0.5 - 5.0)).clicked() {
                self.engine.report(platform::open(HOME));
            }
            ui.add(Button::new(lang.get("common.ok")).width(w * 0.5 - 5.0).prominent()).clicked().then_some(false)
        })
    }

    /// The stage: the light of one game after the other, from the one that is
    /// chosen on.
    fn stage_light(&self, ui: &mut Ui, r: Rect, t: &Turn) {
        let first = Game::ALL.iter().position(|g| Some(*g) == self.settings.game()).unwrap_or(0);
        let step = (t.lit / EACH) as usize;
        let game = |n: usize| Game::ALL[(first + n) % Game::ALL.len()];
        let k = smooth(1.0 - CHANGE, 1.0, (t.lit / EACH).fract());
        let color = game_color(game(step)).lerp(game_color(game(step + 1)), k);
        let round = 18.0;
        let corner = Corner::Circular(round);
        let mut glass = Glass::new(r, corner, GEL);
        ui.ctx.prepare_glass(Id::new("about stage"), &mut glass, true);
        let pointer = ui.ctx.input.pointer.filter(|p| r.contains(*p));
        let since = ui.ctx.time - t.poked;
        let mut p = ui.painter();
        p.gradient(r, corner, color.lerp(Color::BLACK, 0.12), color.lerp(Color::BLACK, 0.62), vec2(0.6, 0.8));
        let mask = p.add_mask(r, corner, false, Feather::default());
        let mut lamps = Vec::new();
        p.with_mask(mask, |p| {
            let half = r.size() * 0.5;
            for (i, glow) in [color.lerp(Color::WHITE, 0.4), design::NEW, design::GO].into_iter().enumerate() {
                let a = t.lit * 0.5 + i as f32 * TAU / 3.0;
                let at = r.center() + vec2(half.x * 0.7 * a.cos(), half.y * 0.6 * (a * 1.3).sin());
                let blob = Rect::from_center_size(at, Vec2::splat(half.y));
                p.shadow(blob, Corner::Circular(half.y * 0.5), half.y, glow.fade(0.26));
            }
            for (n, show) in [(step, 1.0 - k), (step + 1, k)] {
                if show > 0.01 {
                    lamps.extend(game_effects::draw_even(p, game(n), r, t.lit, pointer, show).into_iter().map(|(at, s)| (at, s * show)));
                }
            }
            // A wave goes out from the icon when it is poked.
            if (0.0..WAVE).contains(&since) {
                let k = (since / WAVE) as f32;
                let far = ICON * 0.5 + half.x * (1.0 - (1.0 - k).powi(3));
                for (back, strong) in [(0.0, 0.9), (16.0, 0.45), (30.0, 0.2)] {
                    let ring = Color::white(strong * (1.0 - k).powi(2));
                    p.arc(r.center(), (far - back).max(1.0), 3.0 * (1.0 - k) + 0.6, 0.0, TAU, ring, ring);
                }
                for side in [-1.0, 1.0] {
                    lamps.push((r.center() + vec2(far.min(half.x) * side, 0.0), 1.5 * (1.0 - k)));
                }
            }
        });
        p.glass(&glass);
        game_effects::edge(&mut p, color, r, round, &lamps, 1.0);
    }

    /// Paints the icon and the drops, those behind it first. Returns the one
    /// under the pointer.
    fn turn_drops(&mut self, ui: &mut Ui, t: &mut Turn, middle: Vec2) -> Option<usize> {
        let mut over = None;
        let mut drops: Vec<(usize, Rect, f32)> = (0..ITEMS.len())
            .map(|i| {
                let a = t.angle + TAU * i as f32 / ITEMS.len() as f32;
                let near = a.sin();
                let at = middle + vec2(a.cos() * WAY.x, near * WAY.y) * t.out.value.max(0.0);
                let size = DROP * (0.80 + 0.20 * near) * (0.35 + 0.65 * t.out.value.clamp(0.0, 1.2));
                (i, Rect::from_center_size(at, Vec2::splat(size)), near)
            })
            .collect();
        drops.sort_by(|a, b| a.2.total_cmp(&b.2));
        // Those in front are asked last, so they are above.
        for (i, r, near) in &mut drops {
            let id = Id::new(("about drop", *i));
            let hit = ui.interact(id, *r, Sense::Click);
            let grown = ui.ctx.animate_bool(id.with("over"), hit.hovered, Tuning::BOUNCY);
            if hit.hovered && *near > -0.35 {
                over = Some(*i);
                ui.ctx.cursor = Cursor::Pointer;
            }
            if hit.clicked && ITEMS[*i].name == "GitLab" {
                self.engine.report(platform::open(HOME));
            }
            if let Some(n) = ui.access(id, Role::Image, *r) {
                n.label(ITEMS[*i].name);
            }
            *r = r.expand(7.0 * grown);
        }
        let split = drops.iter().position(|d| d.2 >= 0.0).unwrap_or(drops.len());
        self.drops_of_glass(ui, "about behind", &drops[..split], t.out.value);
        self.icon_card(ui, t, middle);
        self.drops_of_glass(ui, "about before", &drops[split..], t.out.value);
        over
    }

    fn drops_of_glass(&self, ui: &mut Ui, id: &str, drops: &[(usize, Rect, f32)], out: f32) {
        let Some((first, rest)) = drops.split_first() else { return };
        let shape = |(i, r, near): &(usize, Rect, f32)| {
            let color = ITEMS[*i].color.alpha(0.50 + 0.14 * near);
            GlassShape::new(*r, Corner::Circular(r.width() * 0.5)).tint(Some(color))
        };
        let mut glass = Glass::new(first.1, Corner::Circular(first.1.width() * 0.5), design::STRIP);
        glass.shapes[0] = shape(first);
        rest.iter().for_each(|d| glass.shapes.push(shape(d)));
        // Close to each other they are one, as water is.
        glass.fuse = 18.0 + 26.0 * (1.0 - out).clamp(0.0, 1.0);
        ui.ctx.prepare_glass(Id::new(id), &mut glass, false);
        ui.painter().glass(&glass);
        // A light runs around each, and they light each other as they meet.
        let time = if ui.ctx.theme.reduce_motion { 0.0 } else { (ui.ctx.time % 1000.0) as f32 };
        let pointer = ui.ctx.input.pointer;
        for (i, r, near) in drops {
            let a = time * 1.4 + *i as f32 * 2.4;
            let mut lamps = vec![(r.center() + vec2(a.cos(), a.sin()) * (r.width() * 0.5), 0.9)];
            lamps.extend(drops.iter().filter(|d| d.0 != *i).map(|d| (d.1.center(), 1.4)));
            lamps.extend(pointer.map(|at| (at, 1.0)));
            let show = (0.75 + 0.25 * near) * out.clamp(0.0, 1.0);
            game_effects::edge(&mut ui.painter(), ITEMS[*i].color, *r, r.width() * 0.5, &lamps, show);
            let color = Color::WHITE.fade(0.80 + 0.20 * near);
            match ITEMS[*i].face {
                Face::Icon(icon) => ui.painter().icon(r.center(), r.width() * 0.44, icon, color),
                Face::Text(text) => {
                    let l = ui.layout_text(text, &TextStyle::new(19.0).weight(Weight::Bold));
                    ui.painter().text_centered(*r, &l, color, r.width() / DROP);
                }
            }
        }
    }

    /// The icon of the program on a card that leans to the pointer and turns
    /// over when it is poked.
    fn icon_card(&mut self, ui: &mut Ui, t: &Turn, middle: Vec2) {
        let accent = ui.ctx.theme.accent;
        // One turn of the card is half a turn of the angle: it has two sides.
        let wide = (t.flip.value * TAU * 0.5).cos().abs().max(0.03);
        let r = Rect::from_center_size(middle, vec2(ICON * wide, ICON));
        ui.painter().shadow(r.translate(vec2(0.0, 10.0)), 26.0, 26.0, accent.alpha(0.45));
        let file = self.engine.paths().assets().join("icon.png");
        let Some((image, _)) = self.pics.file(ui.ctx, &file, 256) else { return };
        let lean = vec2(t.lean[0].value, t.lean[1].value);
        let whole = Rect { min: Vec2::ZERO, max: Vec2::splat(1.0) };
        ui.painter().image_tilted(r, 0.0, image, whole, Color::WHITE, Tilt { at: lean, lean: 0.09, light: 0.0 });
    }
}
