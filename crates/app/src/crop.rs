//! The question what the tiles of a mod show: which picture, and which part
//! of it. The pictures themselves can be cut here, too.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use flairx_core::engine::{CropAnswer, CropRequest};
use flairx_core::images::{self, Crop, Cut, Plan, TILES};
use flairx_core::lang::Lang;
use rust_glass::context::Cursor;
use rust_glass::input::Key;
use rust_glass::prelude::*;

use crate::components as c;
use crate::design::CORNER;
use crate::shell::Shell;

/// What is being cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Tile(usize),
    Preview(usize),
}

/// The question being answered. Frames are in pixels of their picture.
pub struct CropEdit {
    id: u64,
    target: Target,
    tiles: [Option<(PathBuf, Rect)>; 2],
    /// Previews that are cut, or left out with `None`.
    previews: HashMap<PathBuf, Option<Rect>>,
    /// The frame when a corner or the frame was picked up.
    held: Option<Rect>,
    go_on: bool,
    /// Put away for now. The queue brings it back.
    pub aside: bool,
}

impl Default for CropEdit {
    fn default() -> Self {
        Self {
            id: 0,
            target: Target::Tile(0),
            tiles: [None, None],
            previews: HashMap::new(),
            held: None,
            go_on: false,
            aside: false,
        }
    }
}

fn to_rect(c: Crop) -> Rect {
    rect(c.x as f32, c.y as f32, c.w as f32, c.h as f32)
}

fn to_crop(r: Rect) -> Crop {
    let px = |v: f32| v.max(0.0).round() as u32;
    Crop { x: px(r.min.x), y: px(r.min.y), w: px(r.width()).max(1), h: px(r.height()).max(1) }
}

impl CropEdit {
    fn new(r: &CropRequest) -> Self {
        let tiles = r.plan.tiles.clone().map(|t| t.map(|cut| (cut.source, to_rect(cut.crop))));
        let target = if tiles[0].is_some() { Target::Tile(0) } else { Target::Tile(1) };
        let target = if tiles.iter().all(Option::is_none) { Target::Preview(0) } else { target };
        Self { id: r.id, tiles, target, ..Default::default() }
    }

    fn plan(&self) -> Plan {
        let cut = |(source, frame): (PathBuf, Rect)| Cut { source, crop: to_crop(frame) };
        Plan {
            tiles: self.tiles.clone().map(|t| t.map(cut)),
            previews: self.previews.iter().map(|(p, frame)| (p.clone(), frame.map(to_crop))).collect(),
        }
    }

    /// The picture that is worked on, its frame and the shape it has to keep.
    fn current(&self, sources: &[PathBuf], full: impl Fn(&Path) -> Vec2) -> Option<(PathBuf, Rect, Option<f32>)> {
        match self.target {
            Target::Tile(i) => self.tiles[i].clone().map(|(p, frame)| (p, frame, Some(ratio(i)))),
            Target::Preview(i) => {
                let p = sources.get(i)?.clone();
                let whole = Rect { min: Vec2::ZERO, max: full(&p) };
                let frame = self.previews.get(&p).copied().flatten().unwrap_or(whole);
                Some((p, frame, None))
            }
        }
    }

    fn set_frame(&mut self, source: &Path, frame: Rect, full: Vec2) {
        match self.target {
            Target::Tile(i) => {
                if let Some(t) = &mut self.tiles[i] {
                    t.1 = frame;
                }
            }
            Target::Preview(_) if (frame.size() - full).length() < 0.5 => drop(self.previews.remove(source)),
            Target::Preview(_) => drop(self.previews.insert(source.into(), Some(frame))),
        }
    }
}

fn ratio(tile: usize) -> f32 {
    TILES[tile].0 as f32 / TILES[tile].1 as f32
}

/// The smallest side of a frame in pixels.
const LEAST: f32 = 24.0;

/// Pulls `grip`, a corner or side as -1, 0 and 1 on each axis, by `by`. The
/// other side stays where it is. With a shape to keep, a side takes the two
/// beside it along, evenly.
fn pull(r: Rect, grip: Vec2, by: Vec2, ratio: Option<f32>, full: Vec2) -> Rect {
    let mut out = r;
    let Some(ratio) = ratio else {
        if grip.x < 0.0 { out.min.x = (r.min.x + by.x).clamp(0.0, (r.max.x - LEAST).max(0.0)) }
        if grip.x > 0.0 { out.max.x = (r.max.x + by.x).clamp((r.min.x + LEAST).min(full.x), full.x) }
        if grip.y < 0.0 { out.min.y = (r.min.y + by.y).clamp(0.0, (r.max.y - LEAST).max(0.0)) }
        if grip.y > 0.0 { out.max.y = (r.max.y + by.y).clamp((r.min.y + LEAST).min(full.y), full.y) }
        return out;
    };
    if grip.x == 0.0 || grip.y == 0.0 {
        let c = r.center();
        let beside = vec2(c.x.min(full.x - c.x), c.y.min(full.y - c.y)) * 2.0;
        let room = vec2(
            if grip.x < 0.0 { r.max.x } else if grip.x > 0.0 { full.x - r.min.x } else { beside.x },
            if grip.y < 0.0 { r.max.y } else if grip.y > 0.0 { full.y - r.min.y } else { beside.y },
        );
        let most = room.x.min(room.y * ratio);
        let w = (r.width() + grip.x * by.x + grip.y * by.y * ratio).clamp(LEAST.min(most), most);
        let size = vec2(w, w / ratio);
        let still = grip_at(r, grip * -1.0);
        return Rect::from_center_size(still + vec2(grip.x * size.x, grip.y * size.y) * 0.5, size);
    }
    let room = vec2(
        if grip.x < 0.0 { r.max.x } else { full.x - r.min.x },
        if grip.y < 0.0 { r.max.y } else { full.y - r.min.y },
    );
    let most = room.x.min(room.y * ratio);
    let w = r.width() + (grip.x * by.x + grip.y * by.y * ratio) * 0.5;
    let w = w.clamp(LEAST.min(most), most);
    let size = vec2(w, w / ratio);
    if grip.x < 0.0 { out.min.x = r.max.x - size.x } else { out.max.x = r.min.x + size.x }
    if grip.y < 0.0 { out.min.y = r.max.y - size.y } else { out.max.y = r.min.y + size.y }
    out
}

/// Makes a frame larger or smaller around its middle.
fn zoom(r: Rect, by: f32, full: Vec2) -> Rect {
    let most = (full.x / r.width()).min(full.y / r.height());
    let by = by.clamp((LEAST / r.width().min(r.height())).min(most), most);
    slide(Rect::from_center_size(r.center(), r.size() * by), Vec2::ZERO, full)
}

/// Moves a frame, but not over the edge of its picture.
fn slide(r: Rect, by: Vec2, full: Vec2) -> Rect {
    let at = |min: f32, by: f32, size: f32, full: f32| (min + by).clamp(0.0, (full - size).max(0.0));
    let min = vec2(at(r.min.x, by.x, r.width(), full.x), at(r.min.y, by.y, r.height(), full.y));
    Rect::from_min_size(min, r.size())
}

/// Width of the column with the results.
const SIDE: f32 = 250.0;

impl Shell {
    /// The question is on the screen.
    pub fn crop_open(&self) -> bool {
        !self.crop.aside && self.engine.crop_request().is_some()
    }

    /// Shows the question a job has, if there is one.
    pub fn crop_dialog(&mut self, ctx: &mut Context) {
        let request = self.engine.crop_request();
        if let Some(r) = &request
            && self.crop.id != r.id
        {
            self.crop = CropEdit::new(r);
        }
        // Another question comes first.
        let mut open = request.is_some() && !self.crop.aside && self.dialog.is_none();
        let width = (ctx.screen.width() - 80.0).min(1080.0);
        let shown = open;
        let mut answer = None;
        modal(ctx, Id::new("crop"), &mut open, width, |ui| {
            if let Some(r) = request.as_ref().filter(|_| shown) {
                answer = self.crop_content(ui, r);
            }
        });
        if shown && !open {
            self.crop.aside = true;
        }
        if let (Some(r), Some(a)) = (request, answer) {
            self.engine.answer_crop(r.id, a);
        }
    }

    fn full_size(&mut self, source: &Path) -> Vec2 {
        self.pics.size(source).map_or(vec2(1.0, 1.0), |(w, h)| vec2(w as f32, h as f32))
    }

    fn crop_content(&mut self, ui: &mut Ui, r: &Arc<CropRequest>) -> Option<CropAnswer> {
        let lang = self.lang.clone();
        self.crop_title(ui, &lang, r);
        let height = (ui.ctx.screen.height() - 300.0).clamp(260.0, 520.0);
        let area = ui.allocate(vec2(ui.available_width(), height));
        let side = Rect { min: vec2(area.max.x - SIDE, area.min.y), max: area.max };
        let film = if matches!(self.crop.target, Target::Tile(_)) && r.sources.len() > 1 { 74.0 } else { 0.0 };
        let stage = Rect { min: area.min, max: vec2(side.min.x - 20.0, area.max.y - film) };
        ui.in_rect("results", side, |ui| self.crop_results(ui, &lang, r));
        self.crop_stage(ui, stage, r);
        if film > 0.0 {
            let row = rect(stage.min.x, stage.max.y + 12.0, stage.width(), 62.0);
            ui.in_rect("sources", row, |ui| self.crop_sources(ui, r));
        }
        self.crop_buttons(ui, &lang, r)
    }

    fn crop_title(&mut self, ui: &mut Ui, lang: &Lang, r: &CropRequest) {
        let row = ui.allocate(vec2(ui.available_width(), 28.0));
        let style = TextStyle::new(17.0).weight(Weight::Semibold);
        let (name, color) = (c::fit(ui, &r.name, &style, row.width() - 340.0), ui.surface.text_color());
        let end = ui.layout_text(&name, &style).size.x;
        c::text_at(ui, row.min + vec2(0.0, 2.0), &name, style, color);
        if let (n, of @ 2..) = r.nth {
            let dim = ui.surface.secondary_color();
            c::text_at(ui, row.min + vec2(end + 12.0, 6.0), &format!("{n} / {of}"), TextStyle::new(13.0), dim);
        }
        ui.in_rect("keys", row, |ui| {
            ui.horizontal_right(|ui| {
                ui.spacing = 8.0;
                if ui.add(Button::new(lang.get("crop.later")).small()).clicked() {
                    self.crop.aside = true;
                }
                if ui.add(Button::new(lang.get("crop.reset")).icon(Icon::Backward).small()).clicked() {
                    self.reset_frame(r);
                }
            });
        });
        let free = matches!(self.crop.target, Target::Preview(_));
        ui.secondary(lang.get(if free { "crop.hint_free" } else { "crop.hint" }));
    }

    /// Back to the part that was proposed, or the whole picture.
    fn reset_frame(&mut self, r: &CropRequest) {
        match self.crop.target {
            Target::Tile(i) => {
                let Some((source, _)) = self.crop.tiles[i].clone() else { return };
                self.use_source(i, &source);
            }
            Target::Preview(i) => drop(r.sources.get(i).and_then(|p| self.crop.previews.remove(p))),
        }
    }

    /// Cuts a tile from another picture.
    fn use_source(&mut self, tile: usize, source: &Path) {
        let full = self.full_size(source);
        let center = || images::center_crop((full.x as u32, full.y as u32), TILES[tile]);
        let frame = self.engine.suggested_crop(source, tile).unwrap_or_else(center);
        self.crop.tiles[tile] = Some((source.into(), to_rect(frame)));
    }

    /// The picture with the frame over it.
    fn crop_stage(&mut self, ui: &mut Ui, area: Rect, r: &CropRequest) {
        let sizes: HashMap<PathBuf, Vec2> = match self.crop.target {
            Target::Preview(i) => r.sources.get(i).map(|p| (p.clone(), self.full_size(p))).into_iter().collect(),
            Target::Tile(_) => HashMap::new(),
        };
        let size = |p: &Path| sizes.get(p).copied().unwrap_or(vec2(1.0, 1.0));
        let Some((source, frame, ratio)) = self.crop.current(&r.sources, size) else { return };
        let full = self.full_size(&source);
        // Room for the handles at the edge.
        let inside = area.shrink(8.0);
        let k = (inside.width() / full.x).min(inside.height() / full.y);
        let pic = Rect::from_center_size(inside.center(), full * k);
        let picture = self.pics.file(ui.ctx, &source, 1400);
        let new = self.crop_drag(ui, pic, frame, ratio, full, k);
        if new != frame {
            self.crop.set_frame(&source, new, full);
        }
        let on = Rect { min: pic.min + new.min * k, max: pic.min + new.max * k };
        let gone = self.crop.previews.get(&source) == Some(&None) && matches!(self.crop.target, Target::Preview(_));
        let accent = ui.ctx.theme.accent.lerp(Color::WHITE, 0.3);
        let mut p = ui.painter();
        if let Some((id, _)) = picture {
            p.image(pic, 0.0, id, rect(0.0, 0.0, 1.0, 1.0), Color::gray(if gone { 0.2 } else { 0.36 }));
            if !gone {
                p.image(on, 0.0, id, part_of(new, full), Color::WHITE);
            }
        }
        if gone {
            p.icon(pic.center(), 40.0, Icon::Trash, Color::WHITE);
            return;
        }
        for i in 1..3 {
            let t = i as f32 / 3.0;
            let (x, y) = (on.min.x + on.width() * t, on.min.y + on.height() * t);
            p.line(vec2(x, on.min.y), vec2(x, on.max.y), 1.0, Color::white(0.28));
            p.line(vec2(on.min.x, y), vec2(on.max.x, y), 1.0, Color::white(0.28));
        }
        p.stroke(on, 0.0, 2.0, Color::WHITE);
        for grip in grips(ratio.is_none()) {
            let r = Rect::from_center_size(grip_at(on, grip), Vec2::splat(13.0));
            p.fill(r, Corner::Circular(6.5), Color::WHITE);
            p.fill(r.shrink(2.5), Corner::Circular(4.0), accent);
        }
    }

    /// Dragging and the wheel. Returns the new frame.
    fn crop_drag(&mut self, ui: &mut Ui, pic: Rect, frame: Rect, ratio: Option<f32>, full: Vec2, k: f32) -> Rect {
        let on = Rect { min: pic.min + frame.min * k, max: pic.min + frame.max * k };
        let id = ui.make_id("crop-frame");
        let body = ui.interact(id, pic, Sense::Drag);
        let mut new = frame;
        let mut held = body.held;
        let from = self.crop.held.unwrap_or(frame);
        let moved = |hit: &Response, ctx: &Context| hit.pointer.map_or(Vec2::ZERO, |p| (p - ctx.input.press_origin) * (1.0 / k));
        if body.held {
            new = slide(from, moved(&body, ui.ctx), full);
        } else if body.hovered {
            ui.ctx.cursor = Cursor::Grab;
        }
        for (i, grip) in grips(ratio.is_none()).into_iter().enumerate() {
            let hit = ui.interact(id.with(i), Rect::from_center_size(grip_at(on, grip), Vec2::splat(26.0)), Sense::Drag);
            if hit.held {
                // Shift keeps the shape the frame had when it was picked up.
                let keep = ui.ctx.input.modifiers.shift.then(|| from.width() / from.height().max(1.0));
                new = pull(from, grip, moved(&hit, ui.ctx), ratio.or(keep), full);
                held = true;
            }
            if hit.hovered || hit.held {
                ui.ctx.cursor = Cursor::Pointer;
            }
        }
        self.crop.held = held.then_some(from);
        let wheel = ui.scroll_wheel(id.with("wheel"), pic, false, true).y;
        if wheel != 0.0 && !held {
            new = zoom(frame, (-wheel * 0.0015).exp(), full);
        }
        new
    }

    /// Pictures a tile can be cut from.
    fn crop_sources(&mut self, ui: &mut Ui, r: &CropRequest) {
        let Target::Tile(tile) = self.crop.target else { return };
        let now = self.crop.tiles[tile].as_ref().and_then(|(p, _)| r.sources.iter().position(|s| s == p));
        let mut at = now.unwrap_or(usize::MAX);
        let pics = &mut self.pics;
        c::film_strip(ui, "crop-film", r.sources.len(), &mut at, |ctx, n| pics.file(ctx, &r.sources[n], 320));
        if Some(at) != now
            && let Some(source) = r.sources.get(at)
        {
            self.use_source(tile, source);
        }
    }

    /// The tiles as they will be, and the previews.
    fn crop_results(&mut self, ui: &mut Ui, lang: &Lang, r: &CropRequest) {
        c::group_label(ui, lang.get("common.tiles"));
        let row = ui.allocate(vec2(SIDE, 118.0));
        let places = [rect(row.min.x, row.min.y, 98.0, 118.0), rect(row.min.x + 108.0, row.min.y + 19.0, 142.0, 80.0)];
        for (i, place) in places.into_iter().enumerate() {
            let Some((source, frame)) = self.crop.tiles[i].clone() else { continue };
            let full = self.full_size(&source);
            let hit = ui.interact(ui.make_id(("tile", i)), place, Sense::Click);
            let label = lang.get(["crop.tall", "crop.wide"][i]);
            let picture = self.pics.file(ui.ctx, &source, 1400);
            let empty = ui.surface.fill_color();
            let mut p = ui.painter();
            match picture {
                Some((id, _)) => p.image(place, Corner::Circular(CORNER), id, part_of(frame, full), Color::WHITE),
                None => p.fill(place, CORNER, empty),
            }
            self.crop_choice(ui, &hit, Target::Tile(i), label);
        }
        if r.previews {
            ui.space(6.0);
            self.crop_previews(ui, lang, r);
        }
    }

    fn crop_previews(&mut self, ui: &mut Ui, lang: &Lang, r: &CropRequest) {
        c::group_label(ui, &format!("{} ({})", lang.get("common.pictures"), r.sources.len()));
        const CELL: Vec2 = Vec2 { x: 77.0, y: 52.0 };
        let remove = matches!(self.crop.target, Target::Preview(_));
        let height = (ui.available_height() - if remove { 46.0 } else { 0.0 }).max(CELL.y);
        ScrollArea::new().id("crop-previews").height(height).fade(4.0, 10.0).show(ui, |ui| {
            for (row, list) in r.sources.chunks(3).enumerate() {
                let line = ui.allocate(vec2(SIDE, CELL.y));
                for (n, source) in list.iter().enumerate() {
                    let place = Rect::from_min_size(line.min + vec2((CELL.x + 8.0) * n as f32, 0.0), CELL);
                    self.crop_preview(ui, place, row * 3 + n, source);
                }
            }
        });
        if let Target::Preview(i) = self.crop.target
            && let Some(source) = r.sources.get(i)
        {
            let gone = self.crop.previews.get(source) == Some(&None);
            let (label, icon) = if gone { ("crop.keep", Icon::Backward) } else { ("crop.remove", Icon::Trash) };
            if ui.add(Button::new(lang.get(label)).icon(icon).small().width(SIDE)).clicked() {
                if gone {
                    self.crop.previews.remove(source);
                } else {
                    self.crop.previews.insert(source.clone(), None);
                }
            }
        }
    }

    fn crop_preview(&mut self, ui: &mut Ui, place: Rect, i: usize, source: &Path) {
        let hit = ui.interact(ui.make_id(("preview", i)), place, Sense::Click);
        let picture = self.pics.file(ui.ctx, source, 320);
        c::draw_picture(ui, place, picture, vec2(0.0, -0.4), 1.0);
        let mark = match self.crop.previews.get(source) {
            Some(None) => Some(Icon::Trash),
            Some(Some(_)) => Some(Icon::Check),
            None => None,
        };
        if let Some(icon) = mark {
            let mut p = ui.painter();
            p.fill(place, CORNER, Color::black(0.55));
            p.icon(place.center(), 18.0, icon, Color::WHITE);
        }
        let label = flairx_core::fsx::name_of(source);
        self.crop_choice(ui, &hit, Target::Preview(i), &label);
    }

    /// Marks what is worked on. A click changes to `target`.
    fn crop_choice(&mut self, ui: &mut Ui, hit: &Response, target: Target, label: &str) {
        ui.ctx.focusable(hit.id);
        let on = self.crop.target == target;
        if hit.hovered {
            ui.ctx.cursor = Cursor::Pointer;
        }
        if on || hit.hovered {
            let accent = ui.ctx.theme.accent.lerp(Color::WHITE, 0.3);
            let color = if on { accent } else { Color::white(0.4) };
            ui.painter().stroke(hit.rect, CORNER, 2.0, color);
        }
        ui.focus_ring(hit.id, hit.rect, CORNER);
        if let Some(n) = ui.access(hit.id, rust_glass::accessibility::Role::Button, hit.rect) {
            n.label(label).selected(on);
        }
        if hit.clicked {
            (self.crop.target, self.crop.held) = (target, None);
        }
        hit.on_hover_text(ui, label);
    }

    fn crop_buttons(&mut self, ui: &mut Ui, lang: &Lang, r: &CropRequest) -> Option<CropAnswer> {
        let enter = ui.enabled && ui.ctx.input.key(Key::Enter);
        let mut answer = None;
        ui.space(6.0);
        let row = ui.allocate(vec2(ui.available_width(), 34.0));
        let left = Rect { min: row.min, max: vec2(row.min.x + 280.0, row.max.y) };
        ui.row_in_rect("leave", left, |ui| {
            ui.spacing = 10.0;
            if ui.add(Button::new(lang.get("common.stop")).width(130.0)).on_hover_text(ui, lang.get("crop.stop_about")).clicked() {
                answer = Some(CropAnswer::Stop);
            }
            let skip = Button::new(lang.get("common.skip")).width(130.0);
            if ui.add(skip).on_hover_text(ui, lang.get("crop.skip_about")).clicked() {
                answer = Some(CropAnswer::Skip);
            }
        });
        ui.in_rect("done", Rect { min: vec2(left.max.x, row.min.y), max: row.max }, |ui| {
            ui.horizontal_right(|ui| {
                ui.spacing = 16.0;
                if ui.add(Button::new(lang.get("common.done")).width(SIDE).prominent()).clicked() || enter {
                    let plan = self.crop.plan();
                    let go_on = r.more && self.crop.go_on;
                    answer = Some(if go_on { CropAnswer::UseAndGoOn(plan) } else { CropAnswer::Use(plan) });
                }
                if r.more {
                    ui.checkbox(&mut self.crop.go_on, lang.get("crop.go_on"));
                }
            });
        });
        answer
    }
}

/// `frame` in parts of the picture.
fn part_of(frame: Rect, full: Vec2) -> Rect {
    let at = |p: Vec2| vec2(p.x / full.x, p.y / full.y);
    Rect { min: at(frame.min), max: at(frame.max) }
}

/// The corners, and with `sides` the middle of each side.
fn grips(sides: bool) -> Vec<Vec2> {
    let all = [(-1, -1), (1, -1), (-1, 1), (1, 1), (0, -1), (0, 1), (-1, 0), (1, 0)];
    all[..if sides { 8 } else { 4 }].iter().map(|(x, y)| vec2(*x as f32, *y as f32)).collect()
}

fn grip_at(r: Rect, grip: Vec2) -> Vec2 {
    r.center() + vec2(grip.x * r.width() * 0.5, grip.y * r.height() * 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_keep_their_shape_and_stay_inside() {
        let full = vec2(1000.0, 500.0);
        let r = rect(100.0, 100.0, 200.0, 100.0);
        for grip in grips(false) {
            for by in [vec2(9000.0, 40.0), vec2(-9000.0, -9000.0), vec2(30.0, -20.0)] {
                let n = pull(r, grip, by, Some(2.0), full);
                assert!((n.width() / n.height() - 2.0).abs() < 0.01, "{n:?}");
                assert!(n.min.x >= -0.01 && n.min.y >= -0.01 && n.max.x <= 1000.01 && n.max.y <= 500.01, "{n:?}");
            }
        }
        // The side that is not held stays.
        let n = pull(r, vec2(-1.0, 0.0), vec2(-50.0, 90.0), None, full);
        assert_eq!((n.min, n.max), (vec2(50.0, 100.0), r.max));
        // With a shape to keep it is the middle of that side.
        let n = pull(r, vec2(-1.0, 0.0), vec2(-50.0, 90.0), Some(2.0), full);
        assert_eq!((n.max.x, n.center().y, n.size()), (300.0, 150.0, vec2(250.0, 125.0)));
        for grip in grips(true) {
            let n = pull(r, grip, vec2(700.0, -700.0), Some(2.0), full);
            assert!((n.width() / n.height() - 2.0).abs() < 0.01, "{n:?}");
            assert!(n.min.x >= -0.01 && n.min.y >= -0.01 && n.max.x <= 1000.01 && n.max.y <= 500.01, "{n:?}");
        }
        assert_eq!(zoom(r, 99.0, full).size(), full);
        assert_eq!(slide(r, vec2(-900.0, 900.0), full).min, vec2(0.0, 400.0));
    }
}
