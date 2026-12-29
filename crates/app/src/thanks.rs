//! Thanks to those who use FlairX and to the projects in it: one drop that
//! parts into many, takes them back, and comes again with the next ones.

use rust_glass::accessibility::Role;
use rust_glass::context::Cursor;
use rust_glass::geometry::smoothstep;
use rust_glass::prelude::*;

use crate::design;
use crate::shell::Shell;

const HEIGHT: f32 = 152.0;
const PILL: f32 = 34.0;
const GAP: f32 = 10.0;
const MOST: usize = 9;
/// Seconds as one drop, and until they are one again.
const ONE: f32 = 0.7;
const MANY: f32 = 7.0;

/// What the drop in the middle says, and those that part from it. Names of
/// projects are the same in every language.
const GROUPS: [(&str, &[&str]); 2] = [
    (
        "about.thanks_users",
        &["about.thanks_using", "about.thanks_bugs", "about.thanks_mods", "about.thanks_ideas", "about.thanks_patience"],
    ),
    ("about.thanks_projects", &["XXMI", "GameBanana", "rust-glass", "Noto Fonts", "7-Zip", "Rust", "wgpu", "gilrs", "Kenney"]),
];
const COLORS: [Color; 5] = [design::GO, design::GET, design::NEW, design::OPEN, design::GOOD];

#[derive(Clone, Copy)]
struct Flow {
    group: usize,
    /// Seconds since this group came.
    age: f32,
    /// How far each is from the middle: 0 is in it, 1 at its place.
    out: [Spring; MOST],
}

impl Shell {
    pub fn thanks(&mut self, ui: &mut Ui) {
        let lang = self.lang.clone();
        let key = Id::new("thanks");
        let start = Flow { group: 0, age: 0.0, out: [Spring::new(0.0); MOST] };
        if self.dialog_new {
            ui.ctx.set(key, start);
        }
        let mut f: Flow = ui.ctx.try_get(key).unwrap_or(start);
        let stage = ui.allocate(vec2(ui.available_width(), HEIGHT));
        let hit = ui.interact(key.with("stage"), stage, Sense::Click);
        let calm = ui.ctx.theme.reduce_motion;
        let dt = ui.ctx.dt.clamp(0.001, 0.05);

        // They stay while somebody reads them, and a click sends them on.
        let stays = calm || hit.hovered && (ONE + 1.0..MANY).contains(&f.age);
        if !stays {
            f.age += dt;
        }
        if hit.hovered {
            ui.ctx.cursor = Cursor::Pointer;
        }
        if hit.clicked {
            f.age = f.age.max(MANY);
        }
        let many = GROUPS[f.group].1.len();
        let apart = calm || (ONE..MANY).contains(&f.age);
        for (i, s) in f.out.iter_mut().enumerate().take(many) {
            // One after the other on the way out, all at once on the way back.
            let goes = apart && (calm || f.age > ONE + 0.09 * i as f32);
            s.step(goes as u8 as f32, if goes { Tuning::new(0.62, 0.62) } else { Tuning::new(0.34, 1.0) }, dt);
        }
        if f.age >= MANY && (calm || f.out[..many].iter().all(|s| s.value < 0.03)) {
            f = Flow { group: (f.group + 1) % GROUPS.len(), ..start };
        }
        ui.ctx.set(key, f);
        if !calm {
            ui.ctx.request_repaint();
        }

        let (title, names) = GROUPS[f.group];
        let say = |k: &'static str| if k.starts_with("about.") { lang.get(k).to_owned() } else { k.to_owned() };
        let texts: Vec<_> = std::iter::once(title).chain(names.iter().copied()).map(say).collect();
        let style = |i: usize| match i {
            0 => TextStyle::new(14.0).weight(Weight::Bold),
            _ => TextStyle::new(13.0).weight(Weight::Medium),
        };
        let laid: Vec<_> = texts.iter().enumerate().map(|(i, t)| ui.layout_text(t, &style(i))).collect();
        let wide = |i: usize| laid[i].size.x + 28.0;

        // The first ones are above the one in the middle, the others below it.
        let middle = stage.center();
        let mut places = vec![Rect::NOTHING; laid.len()];
        for (row, y) in [(1..1 + names.len() / 2, -1.0), (1 + names.len() / 2..laid.len(), 1.0)] {
            let whole = row.clone().map(wide).sum::<f32>() + GAP * (row.len() as f32 - 1.0);
            let mut x = middle.x - whole * 0.5;
            for i in row {
                places[i] = rect(x, middle.y + y * (PILL + GAP + 4.0) - PILL * 0.5, wide(i), PILL);
                x += wide(i) + GAP;
            }
        }
        let time = ui.ctx.time as f32;
        let width = ui.ctx.animate(key.with("width"), wide(0), Tuning::new(0.4, 0.7));
        let mut pills = vec![(Rect::from_center_size(middle, vec2(width, PILL + 4.0)), 1.0)];
        let mut pull = 0.0_f32;
        for (i, place) in places.iter().enumerate().skip(1) {
            let s = f.out[i - 1].value;
            // They float a little, each in its own time.
            let float = if calm { 0.0 } else { (time * 1.3 + i as f32 * 1.9).sin() * 2.2 };
            let at = middle.lerp(place.center() + vec2(0.0, float), s);
            let size = vec2(PILL * 0.8, PILL * 0.8).lerp(place.size(), s.clamp(0.0, 1.1));
            pills.push((Rect::from_center_size(at, size), s));
            pull = pull.max(smoothstep(0.02, 0.2, s) * (1.0 - smoothstep(0.75, 0.98, s)));
        }

        let accent = ui.ctx.theme.accent;
        let shapes: Vec<_> = pills
            .iter()
            .enumerate()
            .map(|(i, (r, _))| {
                let color = if i == 0 { accent } else { COLORS[(i - 1) % COLORS.len()].alpha(0.45) };
                GlassShape::new(*r, Corner::Circular(r.height() * 0.5)).tint(Some(color.alpha(0.55)))
            })
            .collect();
        let mut glass = Glass::group(shapes, design::STRIP).fuse(4.0 + 22.0 * pull);
        ui.ctx.prepare_glass(key, &mut glass, false);
        ui.painter().glass(&glass);
        for (i, (r, s)) in pills.iter().enumerate() {
            let seen = if i == 0 && !calm { smoothstep(0.0, 0.35, f.age) } else { smoothstep(0.55, 0.95, *s) };
            ui.painter().text_centered(*r, &laid[i], Color::WHITE.fade(seen), s.clamp(0.6, 1.0));
            if let Some(n) = ui.access(key.with(i), Role::Label, *r) {
                n.label(&*texts[i]);
            }
        }
    }
}
