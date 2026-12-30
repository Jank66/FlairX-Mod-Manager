//! The hotkeys of the selected mod, beside the overlay: a pane that slides
//! out from behind it, so nothing in the overlay has to make room. On
//! Windows it is a window of its own, which gets its blur and its corners
//! from the system. Elsewhere the overlay has clear room for it at its side.

use std::path::PathBuf;
use std::sync::Arc;

use flairx_core::hotkeys::Hotkey;
use rust_glass::accessibility::Role;
use rust_glass::context::Cursor;
use rust_glass::geometry::smoothstep;
use rust_glass::prelude::*;
use rust_glass::widgets::scroll::{scroll_by, scroll_offset, set_scroll_offset};

use crate::components as c;
use crate::design::{GOOD, PAD, WARN};
use crate::prompts;

/// Size of the pane, its distance from the overlay, and how much lower than
/// that it starts.
pub const WIDTH: f32 = 288.0;
pub const APART: f32 = 10.0;
pub const LOWER: f32 = 22.0;
const HEAD: f32 = 32.0;
const LINE: f32 = 34.0;
/// Space between a key and what it does.
const BESIDE: f32 = 10.0;
/// It waits this long before it goes back, so it does not come and go on the
/// way over the mods.
const PATIENCE: f64 = 0.8;
/// Seconds a hotkey is lit after it was pressed, and it says why that did
/// nothing.
const LIT: f64 = 0.55;
const NOTE: f64 = 4.0;

/// What is in the pane.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub path: PathBuf,
    pub name: String,
    pub keys: Vec<Hotkey>,
}

/// The pane as something to press hotkeys with.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hot {
    /// The overlay is out of the way, and the pane at the edge of the screen.
    pub on: bool,
    /// The hotkey that is chosen.
    pub at: usize,
    /// The button of the controller that presses it, if one is there.
    pub button: String,
    /// The hotkey that was pressed last, and a number that is new each time.
    pub pressed: (usize, u32),
    /// Why that did nothing.
    pub note: String,
}

/// What a click in the pane is for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    Press(usize),
    /// To the edge of the screen, or back to the overlay.
    Toggle,
}

#[derive(Default)]
pub struct Pane {
    shown: Option<Arc<Shown>>,
    /// Since when there is nothing to show.
    idle: Option<f64>,
    /// When it got what it shows.
    since: f64,
    /// How far the controller moves the hotkeys in the next frame.
    pub by: f32,
    out: Spring,
    height: Spring,
    /// The number of the last press, and when it came.
    last: u32,
    lit: f64,
    /// The hotkey that was brought into sight.
    reached: usize,
}

impl Pane {
    /// Takes what there is to show, and returns how far out the pane is, from
    /// 0 to 1 and a little over on the way, and how high.
    pub fn step(&mut self, ctx: &mut Context, now: Option<&Arc<Shown>>, most: f32) -> (f32, f32) {
        if let Some(now) = now {
            self.idle = None;
            if self.shown.as_ref().is_none_or(|s| s.path != now.path) {
                self.since = ctx.time;
                self.by = 0.0;
            }
            self.shown = Some(now.clone());
        }
        let wait = now.is_none() && ctx.time - *self.idle.get_or_insert(ctx.time) < PATIENCE;
        let wanted = self.shown.is_some() && (now.is_some() || wait);
        if wait && wanted {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let lines = self.shown.as_ref().map_or(0, |s| s.keys.len());
        let high = (2.0 * PAD + HEAD + lines as f32 * LINE - 6.0).min(most);
        if self.out.value < 0.02 {
            // Nobody sees yet how high it is.
            (self.height, self.since) = (Spring::new(high), ctx.time);
        }
        if ctx.theme.reduce_motion {
            (self.out, self.height) = (Spring::new(f32::from(u8::from(wanted))), Spring::new(high));
        }
        let aim = if wanted { Tuning::new(0.46, 0.74) } else { Tuning::new(0.30, 1.0) };
        let moves = self.out.step(f32::from(u8::from(wanted)), aim, ctx.dt);
        if moves | self.height.step_within(high, Tuning::new(0.32, 0.9), ctx.dt, 0.4) {
            ctx.request_repaint();
        } else if !wanted {
            self.shown = None;
        }
        (self.out.value.max(0.0), self.height.value)
    }

    /// The name of the mod, and its hotkeys one below the other.
    pub fn show(&mut self, ui: &mut Ui, r: Rect, hot: &Hot) -> Option<Ask> {
        let shown = self.shown.clone()?;
        if self.last != hot.pressed.1 {
            (self.last, self.lit) = (hot.pressed.1, ui.ctx.time);
        }
        let mut ask = None;
        let warns = !hot.note.is_empty() && ui.ctx.time - self.lit < NOTE;
        if warns {
            ui.ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        let inner = Rect { min: r.min + Vec2::splat(PAD), max: r.max - vec2(PAD, 4.0) };
        ui.in_rect("hotkeys", inner, |ui| {
            let text = ui.surface.text_color();
            let name = rect(inner.min.x, inner.min.y, inner.width() - 32.0, HEAD);
            // A long note pushes the hotkeys down.
            let mut head = HEAD;
            if warns {
                let l = ui.layout_text(&hot.note, &TextStyle::new(11.5).weight(Weight::Medium).wrap(name.width()));
                ui.painter().text(name.min - vec2(0.0, 6.0), &l, WARN.lerp(text, 0.3));
                head = head.max(l.size.y + 2.0);
            } else {
                ui.in_rect("name", name, |ui| c::line(ui, &shown.name, TextStyle::new(15.0).weight(Weight::Semibold), text));
            }
            if out_key(ui, rect(inner.max.x - 26.0, inner.min.y - 4.0, 26.0, 26.0), hot.on) {
                ask = Some(Ask::Toggle);
            }
            let list = Rect { min: vec2(inner.min.x, inner.min.y + head), max: inner.max };
            let pressed = ui.in_rect("list", list, |ui| self.list(ui, &shown.keys, list, hot));
            ask = ask.or(pressed.map(Ask::Press));
        });
        ask
    }

    /// Returns the hotkey that was clicked.
    fn list(&mut self, ui: &mut Ui, keys: &[Hotkey], r: Rect, hot: &Hot) -> Option<usize> {
        let by = std::mem::take(&mut self.by);
        let age = (ui.ctx.time - self.since) as f32;
        if age < 0.05 {
            set_scroll_offset(ui, "keys", Vec2::ZERO);
        } else if by != 0.0 {
            scroll_by(ui, "keys", vec2(0.0, by));
        }
        if hot.on && self.reached != hot.at {
            self.reached = hot.at;
            // With the next one in sight, too.
            let top = hot.at as f32 * LINE;
            let least = (top + 2.0 * LINE - r.height()).max(0.0).min(top);
            let now = scroll_offset(ui, "keys").y;
            scroll_by(ui, "keys", vec2(0.0, now.clamp(least, top) - now));
        }
        let since = ui.ctx.time - self.lit;
        let lit = if self.last > 0 && since < LIT { 1.0 - (since / LIT) as f32 } else { 0.0 };
        if lit > 0.0 {
            ui.ctx.request_repaint();
        }
        // Room for the frame of the chosen one.
        let aside = 7.0 * ui.ctx.animate_bool(Id::new("hotkeys aside"), hot.on, Tuning::SMOOTH);
        let accent = ui.ctx.theme.accent;
        let mut clicked = None;
        let key = keys.iter().map(|h| c::keycap_width(ui, &h.key)).fold(0.0, f32::max).min(r.width() * 0.62);
        let (calm, seen) = (ui.ctx.theme.reduce_motion, ui.opacity);
        ScrollArea::new().id("keys").height(r.height()).fade(4.0, 10.0).show(ui, |ui| {
            ui.spacing = 0.0;
            if hot.on && hot.at < keys.len() {
                let first = ui.next_pos();
                let place = rect(first.x + 1.0, first.y + hot.at as f32 * LINE + 1.0, r.width() - 2.0, LINE - 2.0);
                // It glides from one to the next.
                let place = ui.ctx.morph(Id::new("chosen hotkey"), Id::new(("chosen hotkey", hot.at)), place);
                let round = Corner::Circular(9.0);
                let mut p = ui.painter();
                p.fill(place, round, accent.alpha(0.28));
                p.stroke(place, round, 1.2, accent.lerp(Color::WHITE, 0.35).alpha(0.75));
            }
            for (i, h) in keys.iter().enumerate() {
                let line = ui.allocate(vec2(r.width(), LINE));
                // They fly in one after the other, a little too far at first.
                let t = if calm { 1.0 } else { ((age - 0.04 * i.min(16) as f32) / 0.40).clamp(0.0, 1.0) };
                if t < 1.0 {
                    ui.ctx.request_repaint();
                }
                let left = t - 1.0;
                let come = 1.0 + left * left * (2.9 * left + 1.9);
                ui.opacity = seen * smoothstep(0.0, 0.5, t);
                let round = Corner::Circular(9.0);
                let inside = line.shrink2(vec2(1.0, 1.0));
                if h.can_be_pressed() {
                    let hit = ui.interact(Id::new(("press hotkey", i)), line, Sense::Click);
                    let over = ui.ctx.animate_bool(hit.id.with("over"), hit.hovered, Tuning::SNAP);
                    if hit.hovered {
                        ui.ctx.cursor = Cursor::Pointer;
                    }
                    if hit.clicked {
                        clicked = Some(i);
                    }
                    if over > 0.01 {
                        let fill = ui.surface.fill_color();
                        ui.painter().fill(inside, round, fill.fade(over));
                    }
                }
                if lit > 0.0 && hot.pressed.0 == i {
                    let color = if hot.note.is_empty() { GOOD } else { WARN };
                    let mut p = ui.painter();
                    p.fill(inside, round, color.fade(0.60 * lit));
                    p.stroke(inside, round, 1.5, color.lerp(Color::WHITE, 0.4).fade(lit));
                }
                let chosen = hot.on && hot.at == i && !hot.button.is_empty();
                let less = aside + if chosen { 30.0 } else { 0.0 };
                let at = line.min + vec2(aside - 46.0 * (1.0 - come), (LINE - 24.0) * 0.5);
                draw_hotkey(ui, at, h, key, r.width() - key - BESIDE - less);
                if chosen {
                    let place = Rect::from_center_size(vec2(line.max.x - 18.0, line.center().y), Vec2::splat(24.0));
                    prompts::draw_one(ui, place, &hot.button, 0.0);
                }
                ui.opacity = seen;
                if let Some(n) = ui.access(Id::new(("hotkey", i)), Role::ListItem, line) {
                    n.label(format!("{} {}", h.key, h.description));
                }
            }
        });
        clicked
    }
}

/// The key that sends the pane to the edge of the screen, or back.
fn out_key(ui: &mut Ui, r: Rect, on: bool) -> bool {
    let id = ui.make_id("out");
    let hit = ui.interact(id, r, Sense::Click);
    let over = ui.ctx.animate_bool(id.with("over"), hit.hovered || on, Tuning::SNAP);
    if hit.hovered {
        ui.ctx.cursor = Cursor::Pointer;
    }
    let (fill, text) = (ui.surface.strong_fill_color(), ui.surface.text_color());
    let mut p = ui.painter();
    p.fill(r, Corner::Circular(8.0), fill.fade(over));
    p.icon(r.center(), 15.0, Icon::Window, text.fade(0.65 + 0.35 * over));
    hit.clicked
}

/// A hotkey in a line 24 points high. The key has the width `key`, and what
/// it does up to `room`.
fn draw_hotkey(ui: &mut Ui, at: Vec2, h: &Hotkey, key: f32, room: f32) {
    let own = c::keycap_width(ui, &h.key);
    ui.in_rect(("key", at.y as i32), rect(at.x, at.y, own, 24.0), |ui| c::keycap(ui, &h.key));
    let style = TextStyle::new(ui.ctx.theme.body_size);
    let text = c::fit(ui, &h.description, &style, room);
    let l = ui.layout_text(&text, &style);
    let color = ui.surface.secondary_color();
    ui.painter().text(vec2(at.x + key + BESIDE, at.y + 12.0 - l.size.y * 0.5), &l, color);
}

#[cfg(windows)]
pub use window::{Link, SideWindow, options};

#[cfg(windows)]
mod window {
    use std::sync::Mutex;

    use flairx_core::Engine;
    use rust_glass::winit::window::{Window, WindowLevel};

    use super::*;
    use crate::design;
    use crate::window::{Backdrop, Handle, Material};

    /// What the overlay and the window of the pane tell each other. Both are
    /// on one thread.
    #[derive(Default)]
    pub struct Link {
        /// The overlay is open, and there is room beside it: on its left?
        pub room: Option<bool>,
        pub shown: Option<Arc<Shown>>,
        pub by: f32,
        pub overlay: Option<Handle>,
        pub side: Option<Handle>,
        /// The overlay is out of the way: at the left edge of the screen?
        pub edge: Option<bool>,
        pub hot: Hot,
        /// Clicks in the pane, for the overlay.
        pub asks: Vec<Ask>,
        out: f32,
        height: f32,
        visible: bool,
        /// How far it is on the way to that edge, 0 beside the overlay.
        fly: Option<Spring>,
        at_left: bool,
    }

    impl Link {
        fn way(&self) -> f32 {
            self.fly.map_or(0.0, |f| f.value)
        }

        /// It is at the edge of the screen, or on the way there or back.
        pub fn is_away(&self) -> bool {
            self.edge.is_some() || self.way() > 0.002
        }

        /// Forgets the edge at once, as the overlay closes.
        pub fn stay(&mut self) {
            (self.edge, self.fly) = (None, None);
        }

        /// Puts the pane where it is now, right behind the overlay. Also while
        /// the overlay is dragged, so it stays with it.
        pub fn follow(&mut self) {
            let (Some(side), Some(overlay)) = (self.side, self.overlay) else { return };
            let Some(k) = overlay.scale().filter(|_| self.room.is_some() || self.is_away()) else { return self.conceal() };
            let Some(o) = overlay.rect() else { return };
            let px = |v: f32| (v * k).round() as i32;
            let (w, h) = (px(WIDTH), px(self.height).max(1));
            // Out of the way behind it at first.
            let slid = px((WIDTH + APART) * self.out);
            let (mut x, mut y) = match self.room {
                Some(true) => (o.0 - slid, o.1 + px(LOWER)),
                Some(false) => (o.2 - w + slid, o.1 + px(LOWER)),
                // Where the overlay draws it itself.
                None => (o.2 - w - px(design::GAP), o.1 + px(design::GAP + design::BAR + design::GAP)),
            };
            if self.is_away()
                && let Some(s) = overlay.screen()
            {
                let to = (if self.at_left { s.0 + px(APART) } else { s.2 - w - px(APART) }, (s.1 + s.3 - h) / 2);
                let way = self.way();
                let part = |a: i32, b: i32| a + ((b - a) as f32 * way).round() as i32;
                // In an arc, not in a line.
                let up = px(46.0 * (way.clamp(0.0, 1.0) * std::f32::consts::PI).sin());
                (x, y) = (part(x, to.0), part(y, to.1) - up);
            }
            side.put_behind(overlay, (x, y, w, h));
            self.visible = true;
        }

        pub fn conceal(&mut self) {
            if std::mem::take(&mut self.visible)
                && let Some(h) = self.side
            {
                h.conceal();
            }
            self.out = 0.0;
        }
    }

    pub fn options() -> Options {
        Options {
            title: "FlairX Hotkeys".into(),
            size: (WIDTH, 240.0),
            min_size: Some((1.0, 1.0)),
            visible: false,
            decorations: false,
            title_bar_follows_theme: false,
            see_through: true,
            ..Default::default()
        }
    }

    pub struct SideWindow {
        engine: Engine,
        link: Arc<Mutex<Link>>,
        pane: Pane,
        backdrop: Backdrop,
    }

    impl SideWindow {
        pub fn new(engine: Engine, link: Arc<Mutex<Link>>) -> Self {
            Self { engine, link, pane: Pane::default(), backdrop: Backdrop::default() }
        }
    }

    impl App for SideWindow {
        fn setup(&mut self, ctx: &mut Context) {
            crate::fonts::load(ctx, self.engine.paths(), &self.engine.lang().code);
        }

        fn window_created(&mut self, w: &Window) {
            w.set_resizable(false);
            w.set_window_level(WindowLevel::AlwaysOnTop);
            self.backdrop.handle = Handle::of(w);
            if let Some(h) = self.backdrop.handle {
                h.never_active();
            }
            self.link.lock().expect("not poisoned").side = self.backdrop.handle;
        }

        /// The system closes it with Alt+F4, which is not for the pane.
        fn close_requested(&mut self, _: &mut Context) -> bool {
            false
        }

        fn woken(&mut self, _: &mut Context) {
            let mut l = self.link.lock().expect("not poisoned");
            // Without being on the screen it gets no frames to come out in.
            if l.shown.is_some() && (l.room.is_some() || l.edge.is_some()) && !l.visible {
                (l.out, l.height) = (0.0, 100.0);
                l.follow();
            }
        }

        fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
            let s = self.engine.settings();
            let dark = design::is_dark(&s.overlay_theme, ctx.window.system_dark);
            design::apply(ctx, &s, dark);
            let behind = self.backdrop.get(Material::of(&s), dark, ctx.window.system_dark);
            design::sheet(ctx, if ctx.window.see_through { behind } else { design::Behind::Nothing }, s.glass_clarity);
            let mut l = self.link.lock().expect("not poisoned");
            self.pane.by += std::mem::take(&mut l.by);
            let high = l.overlay.and_then(Handle::rect).map_or(0, |o| o.3 - o.1) as f32;
            let most = high / ctx.pixels_per_point - 2.0 * LOWER;
            if let Some(left) = l.edge {
                l.at_left = left;
            }
            let goal = f32::from(u8::from(l.edge.is_some()));
            let mut fly = l.fly.unwrap_or(Spring::new(0.0));
            if ctx.theme.reduce_motion {
                fly = Spring::new(goal);
            } else if fly.step(goal, Tuning::new(0.58, 0.82), ctx.dt) {
                ctx.request_repaint();
            }
            l.fly = Some(fly);
            let shown = l.shown.clone().filter(|_| l.room.is_some() || l.is_away());
            (l.out, l.height) = self.pane.step(ctx, shown.as_ref(), most.max(80.0));
            if l.out < 0.004 && shown.is_none() {
                l.conceal();
            } else {
                l.follow();
            }
            let hot = l.hot.clone();
            drop(l);
            let all = Rect { min: Vec2::ZERO, max: vec2(WIDTH, ctx.screen.max.y) };
            let ask = region(ctx, "side", all, |ui| self.pane.show(ui, all, &hot));
            if let Some(ask) = ask {
                self.link.lock().expect("not poisoned").asks.push(ask);
                ctx.waker().iter().for_each(rust_glass::Waker::wake);
            }
        }
    }
}
