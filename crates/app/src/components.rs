//! Building blocks of the pages, made from rust-glass widgets and painting.

use flairx_core::lang::Lang;
use rust_glass::accessibility::Role;
use rust_glass::context::{Cursor, HostCommand, Order};
use rust_glass::input::Key;
use rust_glass::paint::Tilt;
use rust_glass::prelude::*;
use rust_glass::widgets::popup::tooltip;
use rust_glass::widgets::press::PressEffect;

use crate::arrive;
use crate::design::{self, BAR, CORNER, GAP, GOOD, TABS};
use crate::prompts;
use crate::places;

pub type Picture = Option<(ImageId, Vec2)>;

/// Height of a [`Row`].
pub const ROW: f32 = 34.0;

/// Where the title of the page of a mod leads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Close,
    /// To the next mod of the list, or the one before.
    Go(bool),
}

/// The name of the mod on a page, and the way to those beside it, also with
/// Page Up and Page Down: `beside` tells whether there is one before and one
/// after it, and is `None` for a mod that is in no list.
pub fn mod_title(ui: &mut Ui, lang: &Lang, title: &str, beside: Option<(bool, bool)>) -> Option<Way> {
    let w = ui.available_width();
    let mut way = None;
    ui.horizontal(|ui| {
        let style = TextStyle::new(18.0).weight(Weight::Bold);
        let title = fit(ui, title, &style, w - if beside.is_some() { 118.0 } else { 50.0 });
        let color = ui.surface.text_color();
        ui.styled_text(&title, style, color);
        ui.horizontal_right(|ui| {
            ui.spacing = 6.0;
            let mut key = |ui: &mut Ui, icon: Icon, label: &str, on: bool, then: Way| {
                let clicked = |ui: &mut Ui| ui.add(Button::icon_only(icon).small()).on_hover_text(ui, lang.get(label)).clicked;
                if ui.add_enabled(on, clicked) {
                    way = Some(then);
                }
            };
            if let Some((before, after)) = beside {
                key(ui, Icon::ChevronLeft, "mod.mod_before", before, Way::Go(false));
                key(ui, Icon::ChevronRight, "mod.mod_next", after, Way::Go(true));
            }
            key(ui, Icon::Close, "common.close", true, Way::Close);
        });
    });
    if let Some((before, after)) = beside
        && ui.ctx.ime_area.is_none()
    {
        if ui.ctx.input.take_key(Key::PageDown) && after {
            way = Some(Way::Go(true));
        }
        if ui.ctx.input.take_key(Key::PageUp) && before {
            way = Some(Way::Go(false));
        }
    }
    way
}

/// Text on one line, cut with an ellipsis if it is wider than `width`.
pub fn fit(ui: &mut Ui, text: &str, style: &TextStyle, width: f32) -> String {
    if ui.layout_text(text, style).size.x <= width {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let cut: String = chars[..mid].iter().collect::<String>().trim_end().to_owned() + "…";
        if ui.layout_text(&cut, style).size.x <= width { lo = mid } else { hi = mid - 1 }
    }
    chars[..lo].iter().collect::<String>().trim_end().to_owned() + "…"
}

pub fn text_at(ui: &mut Ui, at: Vec2, text: &str, style: TextStyle, color: Color) -> Vec2 {
    let l = ui.layout_text(text, &style);
    let size = l.size;
    ui.painter().text(at, &l, color);
    size
}

/// One line at the cursor that never wraps.
pub fn line(ui: &mut Ui, text: &str, style: TextStyle, color: Color) {
    let w = ui.available_width();
    let text = fit(ui, text, &style, w);
    ui.styled_text(&text, style, color);
}

/// Page title with a number beside it, centered in `r`.
pub fn headline(ui: &mut Ui, r: Rect, title: &str, count: Option<usize>) {
    let style = TextStyle::new(ui.ctx.theme.title_size).weight(Weight::Bold);
    let room = r.width() - if count.is_some() { 48.0 } else { 0.0 };
    let text = fit(ui, title, &style, room);
    let (c, dim) = (ui.surface.text_color(), ui.surface.secondary_color());
    let l = ui.layout_text(&text, &style);
    let at = vec2(r.min.x, r.center().y - l.size.y * 0.5);
    ui.painter().text(at, &l, c);
    if let Some(n) = count {
        let s = TextStyle::new(13.0).weight(Weight::Medium);
        let n = ui.layout_text(&n.to_string(), &s);
        ui.painter().text(vec2(at.x + l.size.x + 9.0, at.y + (l.size.y - n.size.y) * 0.72), &n, dim);
    }
    let id = ui.next_id();
    if let Some(n) = ui.access(id, Role::Label, r) {
        n.label(title);
    }
}

/// Lets `r` move the window, like a title bar.
pub fn drag_window(ctx: &mut Context, layer: usize, id: Id, r: Rect) {
    let hit = ctx.interact(id, r, Rect::EVERYTHING, layer, Sense::Drag);
    let Some(p) = hit.pointer else { return };
    if hit.double_clicked {
        ctx.host_commands.push(HostCommand::ToggleMaximize);
    } else if hit.secondary_clicked {
        ctx.host_commands.push(HostCommand::WindowMenu(p));
    } else if hit.held && (p - ctx.input.press_origin).length() > 3.0 {
        ctx.host_commands.push(HostCommand::Drag);
    }
}

/// Width of [`window_buttons`].
pub const WINDOW_BUTTONS: f32 = 3.0 * 44.0;

/// Minimize, maximize and close. `close` is what closing is called here.
/// A window without a taskbar button gives only the last two.
pub fn window_buttons(ui: &mut Ui, r: Rect, labels: &[&str]) {
    let w = r.width() / labels.len() as f32;
    let maximized = ui.ctx.window.maximized;
    for (place, &label) in labels.iter().enumerate() {
        let i = place + 3 - labels.len();
        let cell = rect(r.min.x + w * place as f32, r.min.y, w, r.height());
        // The last one reaches into the corner of the screen.
        let hit = if i == 2 { Rect { min: vec2(cell.min.x, 0.0), max: vec2(ui.ctx.screen.max.x, cell.max.y) } } else { cell };
        let b = ui.interact(ui.make_id(("window", i)), hit, Sense::Click);
        let hover = ui.ctx.animate_bool(b.id.with("hover"), b.hovered, Tuning::SNAP);
        let press = PressEffect::update(ui.ctx, &b, 0.6);
        let (text, fill) = (ui.surface.text_color(), ui.surface.fill_color());
        let face = cell.shrink2(vec2(3.0, 8.0));
        let face = face.scale_from_center(press.scale, press.scale);
        let color = if i == 2 { text.lerp(Color::WHITE, hover) } else { text };
        let mut p = ui.painter();
        p.fill(face, Corner::Circular(CORNER - 1.0), if i == 2 { design::BAD.fade(hover) } else { fill.fade(hover * 1.2) });
        let c = face.center();
        let d = 4.75;
        match i {
            0 => p.line(c - vec2(d, 0.0), c + vec2(d, 0.0), 1.2, color),
            1 if maximized => {
                p.stroke(Rect::from_center_size(c + vec2(-1.2, 1.2), Vec2::splat(7.6)), 1.5, 1.2, color);
                p.line(c + vec2(-2.4, -4.8), c + vec2(4.8, -4.8), 1.2, color);
                p.line(c + vec2(4.8, -4.8), c + vec2(4.8, 2.4), 1.2, color);
            }
            1 => p.stroke(Rect::from_center_size(c, Vec2::splat(d * 2.0)), 1.5, 1.2, color),
            _ => {
                p.line(c - Vec2::splat(d), c + Vec2::splat(d), 1.2, color);
                p.line(c + vec2(d, -d), c + vec2(-d, d), 1.2, color);
            }
        }
        if b.clicked {
            match i {
                0 => ui.ctx.host_commands.push(HostCommand::Minimize),
                1 => ui.ctx.host_commands.push(HostCommand::ToggleMaximize),
                // As from the system, so closing can still go to the tray.
                _ => ui.ctx.host_commands.push(HostCommand::RequestClose),
            }
        }
        if let Some(n) = ui.access(b.id, Role::Button, cell) {
            n.label(label);
        }
        b.on_hover_text(ui, label);
    }
}

pub fn group_label(ui: &mut Ui, text: &str) {
    ui.space(6.0);
    let c = ui.surface.secondary_color();
    line(ui, text, TextStyle::new(12.0).weight(Weight::Semibold), c);
}

pub fn draw_picture(ui: &mut Ui, r: Rect, picture: Picture, shift: Vec2, zoom: f32) {
    let empty = ui.surface.fill_color();
    let mut p = ui.painter();
    match picture {
        Some((id, size)) => {
            p.image(r, Corner::Circular(CORNER), id, design::cover(size, r.size(), shift, zoom), Color::WHITE);
        }
        None => p.fill(r, Corner::Circular(CORNER), empty),
    }
}

/// The large form of the small picture at `anchor`, beside it while `on`.
pub fn peek(ctx: &mut Context, id: Id, anchor: Rect, on: bool, load: impl FnOnce(&Context) -> Picture) {
    let on = on && ctx.dragged_id().is_none() && !ctx.popup_is_open();
    let t = ctx.animate_bool(id, on, if on { Tuning::new(0.36, 0.8) } else { Tuning::new(0.2, 1.0) });
    if t < 0.01 {
        return;
    }
    let Some((image, size)) = load(ctx) else { return };
    let full = size * (300.0 / size.x.max(size.y));
    let r = Rect::from_min_size(vec2(anchor.max.x + 14.0, anchor.center().y - full.y * 0.5), full);
    let r = r.clamp_inside(ctx.screen.shrink(GAP + 6.0));
    // It grows out of the small one.
    let r = Rect::from_center_size(anchor.center() + (r.center() - anchor.center()) * t, full * t);
    let layer = ctx.layer(id, Order::Tooltip);
    let mut glass = Glass::new(r.expand(6.0), Corner::Circular(CORNER * 1.5), ctx.theme.thick).presence(t.min(1.0));
    ctx.prepare_glass(id.with("frame"), &mut glass, false);
    let mut p = ctx.painter(layer, Rect::EVERYTHING);
    p.glass(&glass);
    p.image(r, Corner::Circular(CORNER), image, rect(0.0, 0.0, 1.0, 1.0), Color::WHITE.fade(t.min(1.0)));
}

pub enum Lead {
    Icon(Icon),
    Picture(Picture),
}

/// A row of a list of places to go.
pub struct Row<'a> {
    lead: Lead,
    label: &'a str,
    count: Option<usize>,
    active: usize,
    note: &'a str,
    selected: bool,
    star: Option<bool>,
    star_icon: Icon,
    list: Option<&'static str>,
    lit: bool,
    drop_label: &'a str,
}

impl<'a> Row<'a> {
    pub fn new(lead: Lead, label: &'a str) -> Self {
        Self {
            lead,
            label,
            count: None,
            active: 0,
            note: "",
            selected: false,
            star: None,
            star_icon: Icon::Star,
            list: None,
            lit: false,
            drop_label: "",
        }
    }
    pub fn count(mut self, n: usize) -> Self {
        self.count = Some(n);
        self
    }
    /// How many of these are on: a light before the count, with a number in it
    /// if there is more than one.
    pub fn active(mut self, n: usize) -> Self {
        self.active = n;
        self
    }
    /// Small text at the end.
    pub fn note(mut self, text: &'a str) -> Self {
        self.note = text;
        self
    }
    /// One row of `list` is selected at a time; the selection glides between
    /// them.
    pub fn selected(mut self, list: &'static str, on: bool) -> Self {
        (self.list, self.selected) = (Some(list), on);
        self
    }
    /// The mark of an author the user follows, which can be clicked.
    pub fn bell(mut self, on: bool) -> Self {
        self.star_icon = Icon::Bell;
        self.star(on)
    }

    /// Shows a favorite mark that can be clicked.
    pub fn star(mut self, on: bool) -> Self {
        self.star = Some(on);
        self
    }
    /// While `on` something dragged would go here: the row goes out of focus
    /// and says so with `label`.
    pub fn takes(mut self, label: &'a str, on: bool) -> Self {
        (self.drop_label, self.lit) = (label, on);
        self
    }

    /// Returns the row, and whether the mark was clicked instead.
    pub fn show(self, ui: &mut Ui) -> (Response, bool) {
        let w = ui.available_width();
        let mut r = ui.allocate_response(vec2(w, ROW), Sense::Click);
        ui.ctx.focusable(r.id);
        if r.hovered {
            ui.ctx.cursor = Cursor::Pointer;
        }
        let on = ui.ctx.animate_bool(r.id.with("on"), self.selected, Tuning::SNAP);
        let hover = ui.ctx.animate_bool(r.id.with("hover"), r.hovered && !self.selected, Tuning::SNAP);
        let lit = ui.ctx.animate_bool(r.id.with("lit"), self.lit, Tuning::SNAP);
        let (fill, text, dim) = (ui.surface.fill_color(), ui.surface.text_color(), ui.surface.secondary_color());
        let accent = ui.ctx.theme.accent.lerp(Color::WHITE, 0.25 * ui.surface.darkness());
        let body = r.rect;
        ui.painter().fill(body, CORNER, fill.fade(hover));
        if let (true, Some(list)) = (self.selected, self.list) {
            glider(ui, list, r.id, body);
        }
        let icon = Rect::from_center_size(vec2(body.min.x + 22.0, body.center().y), Vec2::splat(22.0));
        match self.lead {
            Lead::Icon(i) => ui.painter().icon(icon.center(), 17.0, i, dim.lerp(accent.lerp(text, 0.3), on)),
            Lead::Picture(Some((id, size))) => {
                let part = design::cover(size, icon.size(), vec2(0.0, -0.6), 1.0);
                ui.painter().image(icon, 5.0, id, part, Color::WHITE);
            }
            Lead::Picture(None) => {
                let empty = ui.surface.strong_fill_color();
                ui.painter().fill(icon, 5.0, empty);
            }
        }
        let mut right = body.max.x - 10.0;
        if let Some(n) = self.count {
            let s = TextStyle::new(11.5).weight(Weight::Medium);
            let l = ui.layout_text(&n.to_string(), &s);
            right -= l.size.x;
            ui.painter().text(vec2(right, body.center().y - l.size.y * 0.5), &l, dim);
            // The lights are in one column whatever the numbers are.
            right = right.min(body.max.x - 24.0) - 6.0;
            let on = ui.ctx.animate_bool(r.id.with("active"), self.active > 0, Tuning::SNAP).clamp(0.0, 1.0);
            if on > 0.01 {
                right = active_light(ui, vec2(right, body.center().y), self.active, accent, on) - 6.0;
            }
        }
        if !self.note.is_empty() {
            let s = TextStyle::new(11.5);
            let note = fit(ui, self.note, &s, body.width() * 0.4);
            let l = ui.layout_text(&note, &s);
            right -= l.size.x;
            ui.painter().text(vec2(right, body.center().y - l.size.y * 0.5), &l, dim);
            right -= 8.0;
        }
        let mut starred = false;
        let near = is_near(ui, body);
        if let Some(is) = self.star
            && (is || near)
        {
            let hit = Rect::from_center_size(vec2(right - 9.0, body.center().y), Vec2::splat(20.0));
            let s = ui.interact(r.id.with("star"), hit, Sense::Click);
            starred = s.clicked;
            let color = if is { design::WARN } else if s.hovered { text } else { dim };
            ui.painter().icon(hit.center(), 13.0, self.star_icon, color);
            right -= 22.0;
        }
        let left = body.min.x + 42.0;
        let weight = if self.selected { Weight::Semibold } else { Weight::Regular };
        let style = TextStyle::new(13.5).weight(weight);
        let label = fit(ui, self.label, &style, right - left);
        if r.hovered && label != self.label {
            tooltip(ui.ctx, r.id, body, self.label);
        }
        let l = ui.layout_text(&label, &style);
        ui.painter().text(vec2(left, body.center().y - l.size.y * 0.5), &l, text);
        if lit > 0.004 {
            let grown = body.expand(2.0 * lit);
            let style = TextStyle::new(13.5).weight(Weight::Semibold);
            let label = fit(ui, self.drop_label, &style, body.width() - 16.0);
            let l = ui.layout_text(&label, &style);
            let mut p = ui.painter();
            p.blur(grown, Corner::Circular(CORNER), 10.0 * lit);
            p.fill(grown, CORNER, accent.alpha(0.34 * lit));
            p.stroke(grown, CORNER, 1.5, accent.fade(lit));
            p.text_centered(body, &l, text.fade(lit), 1.0);
        }
        ui.focus_ring(r.id, body, CORNER);
        if let Some(n) = ui.access(r.id, Role::Tab, body) {
            n.label(self.label).selected(self.selected);
        }
        r.clicked &= !starred;
        (r, starred)
    }
}

/// Clear glass on the selected row. When another row is selected a drop
/// runs there, over the labels in between, and pulls its tail after it.
fn glider(ui: &mut Ui, list: &'static str, row: Id, r: Rect) {
    let key = Id::new(("glider", list));
    let at = ui.ctx.morph(key, row, r);
    // Follows `at` in its own time. It is held relative to the row, so it
    // does not trail while the list scrolls.
    let away = at.center().y - r.center().y;
    let (was, y, mut tail) =
        ui.ctx.try_get::<(Id, f32, Spring)>(key.with("tail")).unwrap_or((row, r.center().y, Spring::new(away)));
    if was != row {
        tail.value += y - r.center().y;
    }
    if ui.ctx.theme.reduce_motion {
        tail = Spring::new(away);
    } else if tail.step(away, Tuning::new(0.22, 1.0), ui.ctx.dt) {
        ui.ctx.request_repaint();
    }
    ui.ctx.set(key.with("tail"), (row, r.center().y, tail));
    let tail = tail.value;
    let gap = (tail - away).abs();
    let moving = ui.ctx.is_morphing(key) || gap > 0.5;
    let mut shapes = vec![GlassShape::new(at, Corner::Circular(CORNER))];
    if gap > 1.0 {
        // The further it is behind, the thinner it gets.
        let thin = (gap / 160.0).clamp(0.0, 1.0);
        let size = vec2(at.width() * (1.0 - 0.45 * thin), at.height() * (1.0 - 0.45 * thin));
        let center = vec2(at.center().x, r.center().y + tail);
        shapes.push(GlassShape::new(Rect::from_center_size(center, size), Corner::Circular(size.y * 0.5)));
    }
    let mut glass = Glass::group(shapes, design::GLIDER).fuse(if gap > 1.0 { 34.0 } else { 0.0 });
    ui.ctx.prepare_glass(key, &mut glass, false);
    glass.brightness = 0.05 * ui.surface.darkness();
    let accent = ui.ctx.theme.accent;
    let clip = if moving { Rect::EVERYTHING } else { ui.clip };
    let mut p = ui.ctx.painter(ui.layer, clip);
    p.glass(&glass);
    let mark = Rect::from_center_size(vec2(at.min.x + 5.0, at.center().y), vec2(3.0, 14.0));
    p.fill(mark, Corner::Circular(1.5), accent.lerp(Color::WHITE, 0.25));
}

/// What a drop shows and is called, and its color if it has one.
pub type Drop<'a> = (Icon, &'a str, Option<Color>);

#[derive(Default)]
pub struct TileView<'a> {
    pub picture: Picture,
    pub title: &'a str,
    pub note: &'a str,
    pub active: bool,
    /// Whether it is a favorite, and what a click on the star does. `None`
    /// where there are no favorites.
    pub favorite: Option<(bool, &'a str)>,
    /// Small marks at the top: icon and color.
    pub marks: Vec<(Icon, Color)>,
    pub selected: bool,
    /// Only a frame around it: the one the keys and the controller are on.
    pub framed: bool,
    /// Text of the footer while the pointer is on it; `None`: not a switch.
    pub switch: Option<&'a str>,
    pub hide_picture: bool,
    /// Small numbers at the end of the note.
    pub stats: &'a [(Icon, String)],
    /// What the drops do that part from the strip under the pointer.
    pub drops: &'a [Drop<'a>],
}

#[derive(Clone, Copy, Default)]
pub struct TileClicks {
    pub open: bool,
    pub switch: bool,
    pub star: bool,
    /// The drop that was clicked.
    pub drop: Option<usize>,
}

/// The light of a row with something that is on, which ends at `end`: a dot, or
/// a pill with how many there are if it is more than one. Returns its left end.
fn active_light(ui: &mut Ui, end: Vec2, n: usize, color: Color, on: f32) -> f32 {
    const DOT: f32 = 7.0;
    const PILL: f32 = 16.0;
    let label = (n > 1).then(|| ui.layout_text(&n.to_string(), &TextStyle::new(10.5).weight(Weight::Bold)));
    let size = label.as_ref().map_or(Vec2::splat(DOT), |l| vec2((l.size.x + 9.0).max(PILL), PILL));
    // Both have their middle in the same place.
    let middle = vec2(end.x - (PILL.max(size.x)) * 0.5, end.y);
    let r = Rect::from_center_size(middle, size * (0.5 + 0.5 * on));
    let ink = if ui.ctx.theme.dark { Color::hex(0x10151A) } else { Color::WHITE };
    let mut p = ui.painter();
    p.shadow(r, Corner::Circular(size.y * 0.5), 5.0, color.fade(0.55 * on));
    p.fill(r, Corner::Circular(size.y * 0.5), color.fade(on));
    if let Some(l) = label {
        p.text_centered(r, &l, ink.fade(on), 1.0);
    }
    middle.x - PILL.max(size.x) * 0.5
}

/// The pointer is on `r` or something in it, and nothing lies above.
fn is_near(ui: &Ui, r: Rect) -> bool {
    ui.ctx.input.pointer.is_some_and(|p| r.contains(p) && ui.clip.contains(p)) && ui.ctx.pointer_on(ui.layer)
}

/// Which part of a tall picture a tile shows.
const TILE_SHIFT: Vec2 = Vec2 { x: 0.0, y: -0.35 };

/// How much larger a tile gets under the pointer.
pub const ZOOM: f32 = 0.15;
/// The same where a frame shows which tile it is.
pub const ZOOM_FRAMED: f32 = 0.03;

/// The tiles by number: under the pointer, and before that one. Then the
/// place of the first.
#[derive(Clone, Copy, Default)]
pub struct Hot(pub Option<usize>, Option<usize>, Option<Rect>);

/// Before the first tile. Finds the one under the pointer, which gets larger
/// by `zoom`, and puts it last, over its neighbours.
///
/// The shadows come before all tiles. One that falls on the strip of the tile
/// before would make the strips wait for one another, and each needs a pass
/// of its own then.
pub fn before_tiles(ui: &mut Ui, places: &mut [(usize, Rect)], zoom: f32) {
    let key = Id::new("hot tile");
    let mut hot: Hot = ui.ctx.try_get(key).unwrap_or_default();
    // It keeps the pointer as long as it is seen there.
    let held = places.iter().find(|(i, r)| Some(*i) == hot.0 && is_near(ui, enlarged(ui, *r, zoom)));
    let now = held.or_else(|| places.iter().find(|(_, r)| is_near(ui, *r))).copied();
    if now.map(|n| n.0) != hot.0 {
        hot = Hot(now.map(|n| n.0), hot.0.or(hot.1), None);
    }
    hot.2 = now.map(|n| n.1);
    ui.ctx.set(key, hot);
    places.sort_by_key(|(i, _)| if Some(*i) == hot.0 { 2 } else { (Some(*i) == hot.1) as u8 });
    for (_, r) in places {
        let seen = arrive::seen(ui.ctx, *r);
        ui.painter().shadow(r.translate(vec2(0.0, 4.0)), CORNER, 10.0, Color::black(0.20 * seen * seen));
    }
}

/// `r` when all around `middle` is `by` times as large.
fn zoomed(r: Rect, middle: Vec2, by: f32) -> Rect {
    Rect::from_center_size(middle + (r.center() - middle) * by, r.size() * by)
}

/// The place of a tile that is `zoom` larger when it is `grown` (0 to 1). It
/// grows only to where there is room, and comes out from under a bar: down
/// from the one at the top, up from the one at the bottom.
fn aside(ui: &Ui, r: Rect, zoom: f32, grown: f32) -> Rect {
    /// So much of its height at most, so one that is all but gone does not
    /// lie on the whole row beside it.
    const OUT: f32 = 0.6;
    let more = r.size() * (zoom * grown).max(0.0) * 0.5;
    let out = r.height() * OUT * grown.clamp(0.0, 1.0);
    let page = room(ui);
    let x = (page.min.x - r.min.x + more.x).clamp(0.0, more.x) - (r.max.x + more.x - page.max.x).clamp(0.0, more.x);
    let part = |under: f32| {
        // What it grows by is made room for at once, the rest as it grows.
        let hidden = under.max(0.0);
        (under + more.y).clamp(0.0, more.y) + (hidden * grown.clamp(0.0, 1.0)).min(out)
    };
    r.translate(vec2(x, part(page.min.y - r.min.y) - part(r.max.y - page.max.y)))
}

/// What the bars, the column at the left and the scroll bar leave of the page
/// the tiles are on.
fn room(ui: &Ui) -> Rect {
    let (left, screen) = (ui.next_pos().x, ui.ctx.screen);
    Rect {
        // A tile that leans comes a little closer.
        min: vec2(left, screen.min.y + GAP + BAR + 5.0),
        max: vec2(left + ui.available_width(), screen.max.y - TABS - GAP),
    }
}

/// Where a tile is seen when it is all of `zoom` larger.
fn enlarged(ui: &Ui, r: Rect, zoom: f32) -> Rect {
    let place = aside(ui, r, zoom, 1.0);
    zoomed(place, place.center(), 1.0 + zoom)
}

/// A picture with its name on a strip of glass. The picture opens the mod,
/// the strip switches it. Its shadow comes from [`before_tiles`].
pub fn tile(ui: &mut Ui, id: Id, r: Rect, t: &TileView) -> (Response, TileClicks) {
    arrive::piece(ui, r, |ui| draw_tile(ui, id, r, t))
}

/// It is the one under the pointer, see [`before_tiles`].
fn is_hot(ui: &mut Ui, r: Rect) -> bool {
    ui.ctx.try_get(Id::new("hot tile")).is_some_and(|h: Hot| h.2 == Some(r))
}

fn draw_tile(ui: &mut Ui, id: Id, r: Rect, t: &TileView) -> (Response, TileClicks) {
    let near = is_hot(ui, r);
    // It jumps at the pointer and swings a little, and goes back calmly.
    let spring = if near { Tuning::new(0.42, 0.48) } else { Tuning::new(0.36, 0.72) };
    let grown = ui.ctx.animate_bool(id.with("zoom"), near, spring);
    let most = if t.framed { ZOOM_FRAMED } else { ZOOM };
    let zoom = 1.0 + grown * most;
    // All of the tile is laid out in `place` and seen `zoom` times as large.
    let place = aside(ui, r, most, grown);
    let r = zoomed(place, place.center(), zoom);
    let body = Response { rect: place, ..ui.interact(id, r, Sense::Click) };
    let mut clicks = TileClicks { open: body.clicked, ..Default::default() };
    if body.hovered {
        ui.ctx.cursor = Cursor::Pointer;
    }
    ui.ctx.focusable(id);
    let hover = ui.ctx.animate_bool(id.with("hover"), near, Tuning::SMOOTH);
    let on = ui.ctx.animate_bool(id.with("on"), t.active, Tuning::SMOOTH);
    let accent = ui.ctx.theme.accent;

    if hover > 0.004 {
        ui.painter().shadow(r.translate(vec2(0.0, 9.0)), CORNER, 18.0, Color::black(0.30 * hover));
    }
    // In a frame it stays straight.
    let tilt = lean(ui, id, r, near && !t.selected && !t.framed, hover);
    // What lies on it is clicked where it is seen: at a corner under the
    // pointer that is well away from where it would be without the lean.
    let seen = |r: Rect| tilt.seen(place, zoom, r);
    let corner = CORNER * zoom;
    let lively = hover > 0.004 || (zoom - 1.0).abs() > 0.001;
    // The menu of the tile shows the picture meanwhile.
    if !ContextMenu::shown(ui.ctx, &body) {
        match t.picture.filter(|_| !t.hide_picture && lively) {
            Some((image, size)) => {
                // What is far moves against the pointer.
                let mut part = design::cover(size, r.size(), TILE_SHIFT, 1.0 + 0.08 * hover);
                part = part.translate(vec2(-tilt.at.x * part.width(), -tilt.at.y * part.height()) * 0.022 * hover);
                ui.painter().image_tilted(r, corner, image, part, Color::WHITE, tilt);
            }
            None => {
                draw_picture(ui, r, if t.hide_picture { None } else { t.picture }, TILE_SHIFT, 1.0);
                if lively {
                    let half = r.size() * 0.5;
                    let from = r.center() + vec2(tilt.at.x * half.x, tilt.at.y * half.y);
                    ui.painter().edge_light(r, corner, (from, half.x.min(half.y)), 6.0, Color::white(hover));
                }
            }
        }
    }
    // Everything over the picture is on the same card, so it keeps its place
    // on it however the card leans and grows.
    let flat = ui.mask;
    // One light falls on the card and on all that is on it.
    let half = place.size() * 0.5;
    let lamp = (place.center() + vec2(tilt.at.x * half.x, tilt.at.y * half.y), half.x.min(half.y));
    if lively {
        ui.mask = ui.painter().add_card(place, tilt, zoom);
    }
    if t.picture.is_none() || t.hide_picture {
        let c = ui.surface.tertiary_color();
        let icon = if t.hide_picture { Icon::EyeOff } else { Icon::Photo };
        ui.painter().icon(place.center() - vec2(0.0, 16.0), 30.0, icon, c);
    }

    // The strip rises until the whole name is on it.
    let low = if t.note.is_empty() { 36.0 } else { 48.0 };
    let w = place.width() - 30.0;
    let style = TextStyle::new(13.0).weight(Weight::Semibold);
    let grow = ui.ctx.animate_bool(id.with("grow"), near, Tuning::new(0.36, 0.78));
    // A drop, the marks and the strip have to have room above each other.
    let most = ((place.height() - low - 90.0) / LINE).floor().clamp(1.0, 3.0) as usize + 1;
    let name = (near || grow > 0.004).then(|| whole(ui, t.title, &style, w, most));
    let more = name.as_ref().map_or(0.0, |(l, _)| (l.size.y - LINE).max(0.0));
    let more = if more < LINE * 0.5 { 0.0 } else { more };
    let h = low + more * grow;
    let strip = Rect { min: vec2(place.min.x + 5.0, place.max.y - h - 5.0), max: place.max - Vec2::splat(5.0) };
    let foot = Response { rect: strip, ..ui.interact(id.with("strip"), seen(strip), Sense::Click) };
    let mut over = 0.0;
    if t.switch.is_some() {
        clicks.switch = foot.clicked;
        over = ui.ctx.animate_bool(id.with("over"), foot.hovered, Tuning::SNAP);
        if foot.hovered {
            ui.ctx.cursor = Cursor::Pointer;
        }
    } else {
        clicks.open |= foot.clicked;
    }
    // A mod that is on has its strip in the accent color.
    let press = PressEffect::update(ui.ctx, &foot, 0.5);
    let tint = (on > 0.004).then(|| accent.alpha(if ui.ctx.theme.dark { 0.6 } else { 0.85 } * on));
    let mut glass = Glass::new(strip, Corner::Circular(STRIP_CORNER), design::STRIP);
    glass.shapes[0].tint = tint;
    press.apply(&mut glass);
    let faces = drops(ui, id, strip, &seen, (hover, near), t.drops, &mut glass);
    ui.ctx.prepare_glass(id.with("glass"), &mut glass, false);
    let text = if ui.ctx.theme.dark || on > 0.5 { Color::WHITE } else { Color::hex(0x15181A) };
    let light = if ui.ctx.theme.dark || on > 0.5 { Color::white(0.10) } else { Color::black(0.06) };
    {
        let mut p = ui.painter();
        p.glass(&glass);
        p.fill(strip, Corner::Circular(STRIP_CORNER), light.fade(over));
        if lively {
            p.edge_light(strip, Corner::Circular(STRIP_CORNER), lamp, 4.0, Color::white(hover));
        }
    }
    if near && ui.ctx.dragged_id().is_none() && name.as_ref().is_some_and(|(_, cut)| *cut) {
        tooltip(ui.ctx, id, r, t.title);
    }
    // What a click does takes the place of the note, so the name stays.
    let act = t.switch.filter(|_| over > 0.5);
    let (first, note) = if t.note.is_empty() { (act.unwrap_or(t.title), "") } else { (t.title, act.unwrap_or(t.note)) };
    let title = fit(ui, first, &style, w);
    let l = ui.layout_text(&title, &style);
    let top = strip.min.y + if note.is_empty() { 18.0 - l.size.y * 0.5 } else { 6.0 };
    let long = if more > 0.0 && first == t.title { grow.clamp(0.0, 1.0) } else { 0.0 };
    ui.painter().text(vec2(strip.min.x + 10.0, top), &l, text.fade(1.0 - smooth(0.0, 0.5, long)));
    if let Some((l, _)) = name.filter(|_| long > 0.0) {
        ui.painter().text(vec2(strip.min.x + 10.0, top), &l, text.fade(smooth(0.1, 0.7, long)));
    }
    let y = strip.max.y - low + 6.0;
    if !note.is_empty() {
        let small = TextStyle::new(11.5);
        let dim = text.fade(0.72);
        let mut right = strip.max.x - 10.0;
        for (icon, n) in t.stats.iter().rev() {
            let l = ui.layout_text(n, &small);
            right -= l.size.x;
            ui.painter().text(vec2(right, y + 18.0), &l, dim);
            right -= 9.0;
            ui.painter().icon(vec2(right, y + 18.0 + l.size.y * 0.5), 11.0, *icon, dim);
            right -= 12.0;
        }
        let note = fit(ui, note, &small, right - strip.min.x - 10.0);
        text_at(ui, vec2(strip.min.x + 10.0, y + 18.0), &note, small, dim);
    }

    for (i, face, there) in faces {
        let (icon, label, color) = t.drops[i];
        let white = if ui.ctx.theme.dark || color.is_some() { Color::WHITE } else { Color::hex(0x15181A) };
        // Not before it has come off the strip.
        let round = face.rect.width().min(face.rect.height()) * 0.5;
        let lit = Color::white(hover * smooth(0.7, 1.0, there));
        ui.painter().edge_light(face.rect, Corner::Circular(round), lamp, 4.0, lit);
        ui.painter().icon(face.rect.center(), 16.0 * (0.6 + 0.4 * there) * (round / 17.0).max(1.0), icon, white.fade(there));
        if face.clicked && there > 0.5 {
            clicks.drop = Some(i);
        }
        if let Some(n) = ui.access(face.id, Role::Button, seen(face.rect)) {
            n.label(label);
        }
        Response { rect: seen(face.rect), ..face }.on_hover_text(ui, label);
    }

    let mut x = place.min.x + 8.0;
    for (icon, color) in &t.marks {
        let b = rect(x, place.min.y + 8.0, 24.0, 24.0);
        let mut p = ui.painter();
        p.fill(b, 5.0, *color);
        if lively {
            p.edge_light(b, 5.0, lamp, 3.0, Color::white(hover));
        }
        p.icon(b.center(), 14.0, *icon, Color::WHITE);
        x += 28.0;
    }
    if let Some((favorite, label)) = t.favorite.filter(|f| f.0 || near) {
        let b = rect(place.max.x - 8.0 - STAR, place.min.y + 8.0, STAR, STAR);
        // The whole corner belongs to it, so a click beside it does not open
        // the mod. A drop that is close below keeps its own.
        let low = (b.max.y + 11.0).min(strip.min.y - 44.0).max(b.max.y);
        let mut hit = seen(Rect { min: vec2(b.min.x - 11.0, place.min.y), max: vec2(place.max.x, low) });
        // Also where the corner has leaned away from.
        (hit.min.y, hit.max.x) = (hit.min.y.min(r.min.y), hit.max.x.max(r.max.x));
        let s = Response { rect: seen(b), ..ui.interact(id.with("star"), hit, Sense::Click) };
        clicks.star = s.clicked;
        if s.hovered {
            ui.ctx.cursor = Cursor::Pointer;
        }
        let lit = ui.ctx.animate_bool(s.id.with("lit"), s.hovered, Tuning::SNAP).clamp(0.0, 1.0);
        // It jumps at the pointer as the tile does, and gives way when pressed.
        let spring = if s.hovered { Tuning::new(0.32, 0.55) } else { Tuning::new(0.28, 0.9) };
        let grown = ui.ctx.animate_bool(s.id.with("grown"), s.hovered && !s.held, spring);
        // Into the tile: its own corner stays where it is.
        let size = STAR * (1.0 + STAR_ZOOM * grown);
        let b = rect(b.max.x - size, b.min.y, size, size);
        let color = if favorite { Color::hex(0xF2C14E) } else { Color::white(0.75 + 0.25 * lit) };
        let mut p = ui.painter();
        p.fill(b, 5.0, Color::black(0.42 + 0.26 * lit));
        if lively {
            p.edge_light(b, 5.0, lamp, 3.0, Color::white(hover));
        }
        p.icon(b.center(), b.width() * 0.6, Icon::Star, color);
        if let Some(n) = ui.access(s.id, Role::Button, s.rect) {
            n.label(label);
        }
        s.on_hover_text(ui, label);
    }
    ui.mask = flat;
    if t.selected || t.framed {
        let mut p = ui.painter();
        if t.selected {
            p.fill(r, corner, accent.alpha(0.24));
        }
        p.stroke(r.expand(3.0), corner + 3.0, 2.5, accent.lerp(Color::WHITE, 0.35));
    }
    ui.focus_ring(id, r, corner);
    if let Some(n) = ui.access(id, Role::Button, r) {
        n.label(t.title);
    }
    if clicks.star || clicks.drop.is_some() || ui.ctx.dragged_id().is_some() {
        (clicks.open, clicks.switch) = (false, false);
    }
    // The menu and dragging work on all of it.
    let secondary_clicked = near && ui.ctx.input.secondary_clicked;
    (Response { held: body.held || foot.held, secondary_clicked, ..body }, clicks)
}

/// What a click on the star of a favorite, or of what is none, does.
pub fn star_label(lang: &Lang, on: bool) -> &str {
    lang.get(if on { "mod.unfavorite_hotkey" } else { "mod.favorite_hotkey" })
}

const STRIP_CORNER: f32 = 8.0;

/// Size of the star on a tile.
const STAR: f32 = 24.0;

/// How much larger the star gets with the pointer in its corner, and the
/// drops of a tile under it.
const STAR_ZOOM: f32 = 0.25;

/// Height of a line of the name on a tile.
const LINE: f32 = 17.0;

/// A name on as many lines as it needs, up to `most`, and whether that cut it.
fn whole(ui: &mut Ui, text: &str, style: &TextStyle, width: f32, most: usize) -> (std::rc::Rc<rust_glass::text::TextLayout>, bool) {
    let style = style.wrap(width);
    let one = ui.layout_text("X", &style).size.y;
    let fits = |l: &rust_glass::text::TextLayout| l.size.y < one * (most as f32 + 0.5);
    let l = ui.layout_text(text, &style);
    if fits(&l) {
        return (l, false);
    }
    let chars: Vec<char> = text.chars().collect();
    let cut = |n: usize| chars[..n].iter().collect::<String>().trim_end().to_owned() + "…";
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if fits(&ui.layout_text(&cut(mid), &style)) { lo = mid } else { hi = mid - 1 }
    }
    (ui.layout_text(&cut(lo), &style), true)
}

/// How a tile leans under the pointer. It follows softly and falls back
/// afterwards.
fn lean(ui: &mut Ui, id: Id, r: Rect, near: bool, hover: f32) -> Tilt {
    let id = id.with("lean");
    let known: Option<[Spring; 2]> = ui.ctx.try_get(id);
    if !near && known.is_none() || ui.ctx.theme.reduce_motion {
        return Tilt { light: hover, ..Default::default() };
    }
    let pointer = ui.ctx.input.pointer.filter(|_| near && ui.ctx.dragged_id().is_none());
    let to = pointer.map_or(Vec2::ZERO, |p| {
        let d = p - r.center();
        vec2((d.x / r.width() * 2.0).clamp(-1.0, 1.0), (d.y / r.height() * 2.0).clamp(-1.0, 1.0))
    });
    let mut at = known.unwrap_or([Spring::new(0.0); 2]);
    let dt = ui.ctx.dt;
    let moving = at[0].step(to.x, Tuning::new(0.30, 0.80), dt) | at[1].step(to.y, Tuning::new(0.30, 0.80), dt);
    if moving {
        ui.ctx.request_repaint();
    }
    // At rest nothing is kept or read any more.
    if near || moving {
        ui.ctx.set(id, at);
    }
    let at = vec2(at[0].value, at[1].value);
    Tilt { at, lean: 0.045, light: hover }
}

/// Round keys that rise out of the strip of a tile like drops. Adds them to
/// its glass, so they pull at it until they have come off. `seen` is where
/// something of the tile is on the screen.
fn drops(
    ui: &mut Ui,
    id: Id,
    strip: Rect,
    seen: &impl Fn(Rect) -> Rect,
    (hover, near): (f32, bool),
    items: &[Drop],
    glass: &mut Glass,
) -> Vec<(usize, Response, f32)> {
    const D: f32 = 34.0;
    let busy = ui.ctx.any_active() && !near || ui.ctx.dragged_id().is_some();
    let up = near && !busy;
    let mut faces = Vec::with_capacity(items.len());
    let (mut lead, mut last) = (0.0_f32, 1.0_f32);
    // One that grows moves the next ones along.
    let mut aside = 0.0;
    for (i, item) in items.iter().enumerate() {
        // Each one comes off a little later than the one before.
        let tuning = if up { Tuning::new(0.42 + 0.10 * i as f32, 0.64) } else { Tuning::new(0.26, 1.0) };
        let t = ui.ctx.animate_bool(id.with(("rise", i)), up, tuning);
        if !up && hover < 0.004 && t < 0.004 {
            continue;
        }
        let k = t.clamp(0.0, 1.0);
        (lead, last) = (lead.max(k), last.min(k));
        let x = strip.max.x - D * 0.5 - 1.0 - (D + 7.0) * i as f32 - aside;
        let y = strip.min.y + D * 0.5 - (D + 8.0) * t;
        let size = D * (0.35 + 0.65 * k);
        let r = Rect::from_center_size(vec2(x, y), Vec2::splat(size));
        let hit = Response { rect: r, ..ui.interact(id.with(("drop", i)), seen(r), Sense::Click) };
        let press = PressEffect::update(ui.ctx, &hit, 1.0);
        if hit.hovered {
            ui.ctx.cursor = Cursor::Pointer;
        }
        // As the star does, it jumps at the pointer, into the tile.
        let spring = if hit.hovered { Tuning::new(0.32, 0.55) } else { Tuning::new(0.28, 0.9) };
        let grown = ui.ctx.animate_bool(hit.id.with("grown"), hit.hovered && !hit.held, spring) * k;
        let more = size * STAR_ZOOM * grown;
        aside += more.max(0.0);
        let rect = press.rect.expand(more * 0.5).translate(vec2(-0.5, -0.5) * more);
        if k > 0.02 {
            let side = rect.width().min(rect.height());
            let tint = match item.2 {
                Some(c) => c.lerp(Color::WHITE, 0.15 * press.hover).alpha(0.72 * k),
                None => Color::white(0.16 * press.hover),
            };
            glass.shapes.push(GlassShape::new(rect, Corner::Circular(side * 0.5)).tint(Some(tint)));
        }
        faces.push((i, Response { rect, ..hit }, smooth(0.35, 0.9, k)));
    }
    let parted = smooth(0.6, 0.98, last);
    glass.fuse = 20.0 * smooth(0.0, 0.2, lead) * (1.0 - parted);
    faces
}

pub fn smooth(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Small pictures in a row to choose the large one from.
pub fn film_strip(
    ui: &mut Ui,
    id: &'static str,
    count: usize,
    at: &mut usize,
    mut picture: impl FnMut(&Context, usize) -> Picture,
) {
    if count < 2 {
        return;
    }
    let accent = ui.ctx.theme.accent.lerp(Color::WHITE, 0.3);
    ScrollArea::horizontal().id(id).height(62.0).fade_sides(8.0, 8.0).show(ui, |ui| {
        ui.spacing = 6.0;
        let mut chosen = None;
        for n in 0..count {
            let t = ui.allocate_response(vec2(92.0, 58.0), Sense::Click);
            let p = picture(ui.ctx, n);
            draw_picture(ui, t.rect, p, vec2(0.0, -0.4), 1.0);
            if n == *at {
                chosen = Some(t.rect);
            }
            if t.clicked {
                *at = n;
            }
        }
        if let Some(r) = chosen {
            // The frame glides to the picture that is chosen.
            let key = Id::new(("frame", id));
            let r = ui.ctx.morph(key, key.with(*at), r);
            ui.painter().stroke(r, CORNER, 2.0, accent);
        }
    });
}

/// A title that opens and closes what comes below it. True when it changed.
pub fn fold(ui: &mut Ui, id: &str, title: &str, open: &mut bool) -> bool {
    let w = ui.available_width();
    let r = ui.allocate(vec2(w, 32.0));
    let hit = ui.interact(ui.make_id(id), r, Sense::Click);
    ui.ctx.focusable(hit.id);
    if hit.hovered {
        ui.ctx.cursor = Cursor::Pointer;
    }
    let hover = ui.ctx.animate_bool(hit.id.with("hover"), hit.hovered, Tuning::SNAP);
    let t = ui.ctx.animate_bool(hit.id.with("turn"), *open, Tuning::SMOOTH);
    let (text, dim, fill) = (ui.surface.text_color(), ui.surface.secondary_color(), ui.surface.fill_color());
    let l = ui.layout_text(title, &TextStyle::new(13.5).weight(Weight::Semibold));
    let mut p = ui.painter();
    p.fill(r, CORNER, fill.lerp(fill.fade(1.8), hover));
    let (m, a) = (vec2(r.min.x + 15.0, r.center().y), t * std::f32::consts::FRAC_PI_2);
    let turn = |v: Vec2| m + vec2(v.x * a.cos() - v.y * a.sin(), v.x * a.sin() + v.y * a.cos());
    p.line(turn(vec2(-2.0, -4.2)), turn(vec2(2.4, 0.0)), 1.8, dim);
    p.line(turn(vec2(2.4, 0.0)), turn(vec2(-2.0, 4.2)), 1.8, dim);
    p.text(vec2(r.min.x + 28.0, r.center().y - l.size.y * 0.5), &l, text);
    ui.focus_ring(hit.id, r, CORNER);
    if let Some(n) = ui.access(hit.id, Role::Button, r) {
        n.label(title).expanded(*open);
    }
    if hit.clicked {
        *open ^= true;
    }
    hit.clicked
}

/// A titled block of settings.
pub fn block(ui: &mut Ui, title: &str, f: impl FnOnce(&mut Ui)) {
    ui.space(10.0);
    let r = Rect::from_min_size(ui.next_pos(), vec2(ui.available_width(), 120.0));
    arrive::piece(ui, r, |ui| draw_block(ui, title, f));
}

fn draw_block(ui: &mut Ui, title: &str, f: impl FnOnce(&mut Ui)) {
    group_label(ui, title);
    let id = ui.next_id();
    let w = ui.available_width();
    let h: f32 = ui.ctx.get(id);
    let before = std::mem::replace(&mut ui.spacing, 4.0);
    let gap = ui.spacing;
    let r = Rect::from_min_size(ui.next_pos() + vec2(0.0, gap), vec2(w, h));
    if h > 1.0 && r.intersects(&ui.clip) {
        ui.glass(id.with("glass"), r, Corner::Circular(CORNER * 1.4), design::BLOCK, false);
    }
    places::mark(ui, title, Rect { min: r.min + vec2(10.0, 6.0), max: r.max - vec2(10.0, 6.0) });
    let inner = Rect { min: r.min + vec2(14.0, 8.0), max: vec2(r.max.x - 14.0, r.min.y + 1.0e5) };
    let (_, used) = ui.in_rect_sized(id, inner, |ui| {
        ui.spacing = 0.0;
        f(ui);
    });
    let height = used.y + 16.0;
    if (height - h).abs() > 0.5 {
        ui.ctx.set(id, height);
        ui.ctx.request_relayout();
    }
    ui.allocate(vec2(w, height));
    ui.spacing = before;
}

/// A setting: what it is on the left, its control on the right.
pub fn setting(ui: &mut Ui, title: &str, about: &str, control: impl FnOnce(&mut Ui)) {
    let w = ui.available_width();
    let side = (w * 0.42).min(320.0);
    let left = w - side - 16.0;
    let t = ui.layout_text(title.trim_end_matches(':'), &TextStyle::new(13.5).weight(Weight::Medium).wrap(left));
    let a = (!about.is_empty()).then(|| ui.layout_text(about, &TextStyle::new(12.0).wrap(left)));
    let text_h = t.size.y + a.as_ref().map_or(0.0, |a| a.size.y + 2.0);
    let id = ui.next_id();
    let h: f32 = ui.ctx.get(id);
    // Controls that need a second line get the room for it.
    let r = ui.allocate(vec2(w, (text_h + 20.0).max(h + 16.0).max(50.0)));
    #[cfg(test)]
    places::SEEN.with(|s| s.borrow_mut().push(title.to_owned()));
    places::mark(ui, title, r);
    let (c, dim) = (ui.surface.text_color(), ui.surface.secondary_color());
    let y = r.center().y - text_h * 0.5;
    {
        let mut p = ui.painter();
        p.text(vec2(r.min.x, y), &t, c);
        if let Some(a) = &a {
            p.text(vec2(r.min.x, y + t.size.y + 2.0), a, dim);
        }
    }
    let from = ui.ctx.access_nodes().len();
    let area = rect(r.max.x - side, r.center().y - h * 0.5, side, 36.0);
    let (_, used) = ui.in_rect_sized(id, area, |ui| {
        ui.spacing = 8.0;
        ui.horizontal_right(control);
    });
    if (used.y - h).abs() > 0.5 {
        ui.ctx.set(id, used.y);
        ui.ctx.request_relayout();
    }
    ui.ctx.access_label_since(from, title);
}

/// A switch as a setting. True when it was changed.
pub fn switch(ui: &mut Ui, title: &str, about: &str, on: &mut bool) -> bool {
    let before = *on;
    setting(ui, title, about, |ui| {
        let accent = ui.ctx.theme.accent;
        ui.add(Toggle::new(on).tint(accent));
    });
    *on != before
}

/// The items of a menu. Choosing one closes it.
pub struct Menu {
    chosen: bool,
}

impl Menu {
    fn add(&mut self, ui: &mut Ui, item: MenuItem) -> bool {
        let hit = ui.add(item).clicked();
        self.chosen |= hit;
        hit
    }
    pub fn item(&mut self, ui: &mut Ui, icon: Icon, label: &str) -> bool {
        self.add(ui, MenuItem::new(label).icon(icon))
    }
    /// The same with the keys that do it, too.
    pub fn item_with_keys(&mut self, ui: &mut Ui, icon: Icon, label: &str, keys: &str) -> bool {
        self.add(ui, MenuItem::new(label).icon(icon).shortcut(keys))
    }
    /// What is used most, as a row of large icons at the top.
    pub fn palette(&mut self, ui: &mut Ui, items: &[(Icon, &str)]) -> Option<usize> {
        let hit = MenuPalette::new(items).show(ui);
        self.chosen |= hit.is_some();
        hit
    }
    /// An item that leads to a dialog with more choices.
    pub fn more(&mut self, ui: &mut Ui, icon: Icon, label: &str) -> bool {
        self.add(ui, MenuItem::new(label).icon(icon).chevron())
    }
    /// An item that lifts into a menu of its own.
    pub fn sub(&mut self, ui: &mut Ui, icon: Icon, label: &str, f: impl FnOnce(&mut Ui, &mut Menu)) {
        MenuItem::new(label).icon(icon).submenu(ui, |ui| f(ui, self));
    }
    pub fn delete(&mut self, ui: &mut Ui, label: &str) -> bool {
        self.add(ui, MenuItem::new(label).icon(Icon::Trash).destructive())
    }
    /// What the menu is about, in full and on a pane of its own.
    pub fn title(&mut self, ui: &mut Ui, text: &str) {
        let w = ui.available_width();
        let style = TextStyle::new(14.5).weight(Weight::Semibold).wrap(w - 16.0).align(TextAlign::Center);
        let l = ui.layout_text(text, &style);
        let r = ui.allocate(vec2(w, l.size.y + 10.0));
        let color = ui.surface.text_color();
        ui.painter().text_centered(r, &l, color, 1.0);
        self.split(ui);
    }
    /// What follows is on a pane of its own.
    pub fn split(&self, ui: &mut Ui) {
        popup_break(ui);
    }
    /// One of several choices.
    pub fn choice(&mut self, ui: &mut Ui, label: &str, on: bool) -> bool {
        self.add(ui, MenuItem::new(label).checked(on))
    }
    /// A switch. The menu stays open, so several can be changed at once.
    pub fn switch(&mut self, ui: &mut Ui, label: &str, on: bool) -> bool {
        ui.add(MenuItem::new(label).checked(on)).clicked()
    }
}

/// Whether `page`, which lies below all else on it, was clicked where it is
/// empty. A click that only closes a menu does not count, nor does one with
/// Ctrl or Shift: it was meant for a tile and missed.
pub fn empty_click(ctx: &mut Context, page: &Response) -> bool {
    const SLOP: f32 = 6.0;
    let closes = page.id.with("closes a menu");
    if page.pressed {
        let open = ctx.popup_is_open();
        ctx.set(closes, open);
    }
    let still = page.pointer.is_some_and(|p| (p - ctx.input.press_origin).length() < SLOP);
    let held = ctx.input.modifiers;
    page.clicked && still && !held.command && !held.shift && !ctx.get::<bool>(closes)
}

/// The menu of `target` under the right mouse button.
pub fn menu(ctx: &mut Context, target: &Response, width: f32, mut f: impl FnMut(&mut Ui, &mut Menu)) {
    let mut m = Menu { chosen: false };
    context_menu(ctx, target, width, |ui| f(ui, &mut m));
    if m.chosen {
        ctx.set_popup(target.id.with("ctx"), false);
    }
}

/// The same with the picture of `target` above it, which rises out of its
/// tile.
pub fn picture_menu(
    ctx: &mut Context,
    target: &Response,
    picture: Picture,
    width: f32,
    mut f: impl FnMut(&mut Ui, &mut Menu),
) {
    // A picture can come or go while the menu is open, which stays as it is.
    let plain = picture.is_none() && !ContextMenu::shown(ctx, target);
    if plain || ctx.popup_open(target.id.with("ctx")) {
        return menu(ctx, target, width, f);
    }
    let tile = target.rect.size();
    let mut m = Menu { chosen: false };
    ContextMenu::new(target)
        .width(width)
        .preview(tile * (width / tile.x.max(1.0)), |p, at| match picture {
            Some((id, size)) => {
                p.image(at, Corner::Circular(CORNER), id, design::cover(size, at.size(), TILE_SHIFT, 1.0), Color::WHITE);
            }
            None => p.fill(at, Corner::Circular(CORNER), Color::black(0.3)),
        })
        .show(ctx, |ui| f(ui, &mut m));
    if m.chosen {
        ContextMenu::close(ctx, target);
    }
}

/// A button with a menu.
pub fn menu_button(ui: &mut Ui, button: MenuButton, f: impl FnOnce(&mut Ui, &mut Menu)) -> Response {
    let mut m = Menu { chosen: false };
    let r = button.show(ui, |ui| f(ui, &mut m));
    if m.chosen {
        ui.ctx.set_popup(r.id, false);
    }
    r
}

/// The one button with all that a page offers beside its search. Its glass
/// pours into the menu and back. Where the bar is short it is an icon only.
pub struct Options {
    name: String,
    label: String,
    icon: Icon,
    pub width: f32,
}

impl Options {
    /// `room`: the width of the whole bar.
    pub fn new(ui: &mut Ui, label: &str, icon: Icon, room: f32) -> Self {
        let name = label.to_owned();
        let label = if room < 640.0 { String::new() } else { name.clone() };
        let width = match &*label {
            "" => ui.ctx.theme.control_height,
            l => ui.ctx.measure(l, ui.ctx.theme.body_size, Weight::Semibold).x + 56.0,
        };
        Self { name, label, icon, width }
    }

    pub fn show(self, ui: &mut Ui, menu: f32, f: impl FnOnce(&mut Ui, &mut Menu)) {
        let r = menu_button(ui, MenuButton::new(&self.label).icon(self.icon).menu_width(menu), f);
        if self.label.is_empty() {
            ui.ctx.access_label(r.id, &*self.name);
            if r.hovered && !ui.ctx.popup_open(r.id) {
                tooltip(ui.ctx, r.id, r.rect, &self.name);
            }
        }
    }
}

/// The size of the tiles, for a menu.
pub fn tile_size(ui: &mut Ui, label: &str, now: i32, (least, most): (i32, i32)) -> Option<i32> {
    ui.space(4.0);
    ui.caption(label);
    let (mut size, w) = (now.clamp(least, most) as f32, ui.available_width());
    ui.add(Slider::new(&mut size, least as f32..=most as f32).width(w)).changed().then_some(size as i32)
}

/// A bordered value such as a hotkey.
pub fn keycap(ui: &mut Ui, text: &str) {
    draw_key(ui, text, Sense::Hover);
}

/// The same to click on, which changes it.
pub fn key_button(ui: &mut Ui, text: &str) -> Response {
    let r = draw_key(ui, text, Sense::Click);
    ui.ctx.focusable(r.id);
    ui.focus_ring(r.id, r.rect, 5.0);
    if let Some(n) = ui.access(r.id, Role::Button, r.rect) {
        n.label(text);
    }
    r
}

pub fn keycap_width(ui: &mut Ui, text: &str) -> f32 {
    if let Some(names) = prompts::parse(text) {
        return prompts::width(ui, &names, KEYCAP);
    }
    (ui.layout_text(text, &TextStyle::new(12.0).weight(Weight::Semibold)).size.x + 14.0).max(26.0)
}

/// Height of a key.
const KEYCAP: f32 = 24.0;

/// Keys and buttons look like they do on the keyboard and the controller.
fn draw_prompts(ui: &mut Ui, names: &[String], sense: Sense) -> Response {
    // Where they can be clicked there is more room, and they show it.
    let click = sense == Sense::Click;
    let (h, pad) = if click { (30.0, 6.0) } else { (KEYCAP, 0.0) };
    let w = prompts::width(ui, names, h) + 2.0 * pad;
    let r = ui.allocate_response(vec2(w, h + pad), sense);
    let hover = ui.ctx.animate_bool(r.id.with("hover"), r.hovered && click, Tuning::SNAP);
    if hover > 0.5 {
        ui.ctx.cursor = Cursor::Pointer;
    }
    let fill = ui.surface.strong_fill_color().fade(hover);
    ui.painter().fill(r.rect, 8.0, fill);
    prompts::draw(ui, r.rect.shrink(pad * 0.5).translate(vec2(pad * 0.5, 0.0)), names, hover);
    r
}

fn draw_key(ui: &mut Ui, text: &str, sense: Sense) -> Response {
    if let Some(names) = prompts::parse(text) {
        return draw_prompts(ui, &names, sense);
    }
    let l = ui.layout_text(text, &TextStyle::new(12.0).weight(Weight::Semibold));
    let w = keycap_width(ui, text);
    let r = ui.allocate_response(vec2(w, 24.0), sense);
    let hover = ui.ctx.animate_bool(r.id.with("hover"), r.hovered && sense == Sense::Click, Tuning::SNAP);
    if hover > 0.5 {
        ui.ctx.cursor = Cursor::Pointer;
    }
    let (c, edge) = (ui.surface.text_color(), ui.surface.separator_color());
    let fill = ui.surface.fill_color().lerp(ui.surface.strong_fill_color(), hover);
    let mut p = ui.painter();
    p.fill(r.rect, 5.0, fill);
    p.stroke(r.rect, 5.0, 1.0, edge.lerp(c, hover * 0.5));
    p.text_centered(r.rect, &l, c, 1.0);
    r
}

pub fn chip(ui: &mut Ui, text: &str) -> bool {
    let l = ui.layout_text(text, &TextStyle::new(12.5).weight(Weight::Medium));
    let r = ui.allocate_response(vec2(l.size.x + 34.0, 28.0), Sense::Click);
    if r.hovered {
        ui.ctx.cursor = Cursor::Pointer;
    }
    let (c, fill) = (ui.surface.text_color(), ui.surface.strong_fill_color());
    let mut p = ui.painter();
    p.fill(r.rect, 5.0, fill);
    p.text(vec2(r.rect.min.x + 9.0, r.rect.center().y - l.size.y * 0.5), &l, c);
    p.icon(vec2(r.rect.max.x - 13.0, r.rect.center().y), 11.0, Icon::Close, c.fade(if r.hovered { 1.0 } else { 0.5 }));
    r.clicked
}

/// Lays items of different width out in lines.
pub fn chips(ui: &mut Ui, items: &[String]) -> Option<usize> {
    let mut hit = None;
    let w = ui.available_width();
    let mut i = 0;
    while i < items.len() {
        ui.horizontal(|ui| {
            ui.spacing = 6.0;
            let mut x = 0.0;
            while i < items.len() {
                let cw = ui.layout_text(&items[i], &TextStyle::new(12.5).weight(Weight::Medium)).size.x + 40.0;
                if x > 0.0 && x + cw > w {
                    break;
                }
                x += cw;
                if chip(ui, &items[i]) {
                    hit = Some(i);
                }
                i += 1;
            }
        });
        ui.space(6.0);
    }
    hit
}

pub fn empty(ui: &mut Ui, icon: Icon, text: &str) {
    let w = ui.available_width();
    let r = ui.allocate(vec2(w, 150.0));
    let c = ui.surface.secondary_color();
    ui.painter().icon(vec2(r.center().x, r.min.y + 60.0), 34.0, icon, c.fade(0.7));
    let l = ui.layout_text(text, &TextStyle::new(14.0).wrap(w.min(460.0)).align(TextAlign::Center));
    let at = Rect::from_center_size(vec2(r.center().x, r.min.y + 108.0), l.size);
    ui.painter().text_centered(at, &l, c, 1.0);
    if let Some(n) = ui.access(ui.make_id("empty"), Role::Label, r) {
        n.label(text);
    }
}

pub fn status(ui: &mut Ui, ok: bool, text: &str) {
    let w = ui.available_width();
    let r = ui.allocate(vec2(w, 22.0));
    let c = ui.surface.text_color();
    let dot = Rect::from_center_size(vec2(r.min.x + 5.0, r.center().y), Vec2::splat(8.0));
    ui.painter().fill(dot, Corner::Circular(4.0), if ok { GOOD } else { design::WARN });
    let style = TextStyle::new(13.0);
    let text = fit(ui, text, &style, w - 20.0);
    text_at(ui, vec2(r.min.x + 18.0, r.min.y + 2.0), &text, style, c);
}
