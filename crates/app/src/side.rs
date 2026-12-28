//! The hotkeys of the selected mod, beside the overlay: a pane that slides
//! out from behind it, so nothing in the overlay has to make room. On
//! Windows it is a window of its own, which gets its blur and its corners
//! from the system. Elsewhere the overlay has clear room for it at its side.

use std::path::PathBuf;
use std::sync::Arc;

use flairx_core::hotkeys::Hotkey;
use rust_glass::accessibility::Role;
use rust_glass::geometry::smoothstep;
use rust_glass::prelude::*;
use rust_glass::widgets::scroll::{scroll_by, set_scroll_offset};

use crate::components as c;
use crate::design::PAD;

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

/// What is in the pane.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub path: PathBuf,
    pub name: String,
    pub keys: Vec<Hotkey>,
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
    pub fn show(&mut self, ui: &mut Ui, r: Rect) {
        let Some(shown) = self.shown.clone() else { return };
        let inner = Rect { min: r.min + Vec2::splat(PAD), max: r.max - vec2(PAD, 4.0) };
        ui.in_rect("hotkeys", inner, |ui| {
            let text = ui.surface.text_color();
            c::line(ui, &shown.name, TextStyle::new(15.0).weight(Weight::Semibold), text);
            let list = Rect { min: vec2(inner.min.x, inner.min.y + HEAD), max: inner.max };
            ui.in_rect("list", list, |ui| self.list(ui, &shown.keys, list));
        });
    }

    fn list(&mut self, ui: &mut Ui, keys: &[Hotkey], r: Rect) {
        let by = std::mem::take(&mut self.by);
        let age = (ui.ctx.time - self.since) as f32;
        if age < 0.05 {
            set_scroll_offset(ui, "keys", Vec2::ZERO);
        } else if by != 0.0 {
            scroll_by(ui, "keys", vec2(0.0, by));
        }
        let key = keys.iter().map(|h| c::keycap_width(ui, &h.key)).fold(0.0, f32::max).min(r.width() * 0.62);
        let (calm, seen) = (ui.ctx.theme.reduce_motion, ui.opacity);
        ScrollArea::new().id("keys").height(r.height()).fade(4.0, 10.0).show(ui, |ui| {
            ui.spacing = 0.0;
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
                let at = line.min + vec2(-46.0 * (1.0 - come), (LINE - 24.0) * 0.5);
                draw_hotkey(ui, at, h, key, r.width() - key - BESIDE);
                ui.opacity = seen;
                if let Some(n) = ui.access(Id::new(("hotkey", i)), Role::ListItem, line) {
                    n.label(format!("{} {}", h.key, h.description));
                }
            }
        });
    }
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
        out: f32,
        height: f32,
        visible: bool,
    }

    impl Link {
        /// Puts the pane where it is now, right behind the overlay. Also while
        /// the overlay is dragged, so it stays with it.
        pub fn follow(&mut self) {
            let (Some(side), Some(overlay)) = (self.side, self.overlay) else { return };
            let Some((left, k)) = self.room.zip(overlay.scale()) else { return self.conceal() };
            let Some(o) = overlay.rect() else { return };
            let px = |v: f32| (v * k).round() as i32;
            let (w, h) = (px(WIDTH), px(self.height).max(1));
            // Out of the way behind it at first.
            let slid = px((WIDTH + APART) * self.out);
            let x = if left { o.0 - slid } else { o.2 - w + slid };
            side.put_behind(overlay, (x, o.1 + px(LOWER), w, h));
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
            if l.shown.is_some() && l.room.is_some() && !l.visible {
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
            let shown = l.shown.clone().filter(|_| l.room.is_some());
            (l.out, l.height) = self.pane.step(ctx, shown.as_ref(), most.max(80.0));
            if l.out < 0.004 && shown.is_none() {
                l.conceal();
            } else {
                l.follow();
            }
            drop(l);
            let all = Rect { min: Vec2::ZERO, max: vec2(WIDTH, ctx.screen.max.y) };
            region(ctx, "side", all, |ui| self.pane.show(ui, all));
        }
    }
}
