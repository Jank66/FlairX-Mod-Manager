//! Things that are dragged: a mod onto a category, and files from outside
//! onto anything.

use std::path::{Path, PathBuf};

use flairx_core::engine::Found;
use flairx_core::lang::few;
use flairx_core::library::{Mod, View};
use flairx_core::{Game, NoticeKind, archive, fsx, images, presets};
use rust_glass::prelude::*;

use crate::components as c;
use crate::design::CORNER;
use crate::dialogs::Dialog;
use crate::shell::Shell;

/// A mod that is being carried.
#[derive(Clone)]
pub struct Dragged {
    /// One, or all that are selected.
    pub paths: Vec<PathBuf>,
    pub name: String,
    pub category: String,
    pub picture: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Mod(PathBuf),
    Category(String),
}

/// What was drawn where, so a file lands on the thing under the pointer.
#[derive(Default)]
pub struct Drops {
    places: Vec<(Rect, Target)>,
    /// Files that were let go over the window since the last frame, and where.
    pub dropped: Vec<PathBuf>,
    pub at: Option<Vec2>,
    /// The carried mod is over a category that takes it.
    pub takes: bool,
}

impl Drops {
    pub fn begin(&mut self) {
        self.places.clear();
        self.takes = false;
    }

    pub fn add(&mut self, r: Rect, target: Target) {
        if r.is_positive() {
            self.places.push((r, target));
        }
    }

    fn under(&self, p: Vec2) -> Option<&Target> {
        self.places.iter().rev().find(|(r, _)| r.contains(p)).map(|(_, t)| t)
    }
}

/// Movement in points before a press turns into a drag.
const SLOP: f32 = 6.0;

/// Picks up the mod of a tile or row once the pointer pulls on it.
pub fn pick_up(ctx: &mut Context, hit: &Response, m: &Mod, load: impl FnOnce() -> (Vec<PathBuf>, String)) {
    let Some(p) = hit.pointer.filter(|_| hit.held && ctx.dragged_id().is_none()) else { return };
    if (p - ctx.input.press_origin).length() > SLOP {
        let (paths, name) = load();
        let load = Dragged {
            // Several may be from several.
            category: if paths.len() > 1 { String::new() } else { m.category.clone() },
            paths,
            name,
            picture: m.tile.clone(),
        };
        ctx.start_drag(hit.id, Box::new(load), Vec2::splat(HOLD), CARD);
    }
}

/// Where the pointer holds the card, from its corner.
const HOLD: f32 = 26.0;
const CARD: Vec2 = Vec2 { x: 230.0, y: 52.0 };
/// Over a category it is only its picture, below the pointer, so that the
/// category can be read.
const SMALL: f32 = 46.0;
const BELOW_POINTER: Vec2 = Vec2 { x: 32.0, y: 42.0 };

impl Shell {
    /// The carried mod, on a small pane that swings behind the pointer.
    pub fn carried(&mut self, ctx: &mut Context) {
        let id = Id::new("carried");
        let Some(d) = ctx.dragged::<Dragged>() else { return };
        let Some(at) = ctx.drag_rect() else { return };
        let place = ctx.animate_vec2(id.with(&d.paths), at.center(), Tuning::new(0.14, 0.86));
        let lift = ctx.animate_bool(id.with((&d.paths, "lift")), true, Tuning::SNAP);
        let v = place.velocity();
        let flow = if ctx.theme.reduce_motion { Vec2::ZERO } else { vec2((v.x / 900.0).clamp(-1.0, 1.0), (v.y / 900.0).clamp(-1.0, 1.0)) };
        let size = CARD + vec2(flow.x.abs() * 14.0 - flow.y.abs() * 6.0, flow.y.abs() * 7.0 - flow.x.abs() * 4.0);
        let over = ctx.animate_bool(id.with((&d.paths, "over")), self.drops.takes, Tuning::SNAP).clamp(0.0, 1.0);
        // From where the pointer holds the card.
        let away = BELOW_POINTER - (CARD * 0.5 - Vec2::splat(HOLD));
        let r = Rect::from_center_size(place.value() + away * over, size.lerp(Vec2::splat(SMALL), over));
        let layer = ctx.layer(id, Order::Tooltip);
        let mut m = ctx.theme.thick;
        m.shadow *= 1.5;
        let mut glass = Glass::new(r, Corner::Circular(CORNER * 1.5), m).presence(lift);
        let back = ctx.prepare_glass(id, &mut glass, false);
        ctx.painter(layer, Rect::EVERYTHING).glass(&glass);
        let picture = d.picture.as_ref().and_then(|p| self.pics.file(ctx, p, 480));
        let mut ui = Ui::new(ctx, layer, id, r);
        ui.surface = back.surface();
        ui.opacity = lift;
        ui.clip = r;
        let side = r.height() - 12.0;
        c::draw_picture(&mut ui, rect(r.min.x + 6.0, r.min.y + 6.0, side, side), picture, vec2(0.0, -0.5), 1.0);
        let style = TextStyle::new(13.0).weight(Weight::Semibold);
        let name = c::fit(&mut ui, &d.name, &style, size.x - side - 28.0);
        let l = ui.layout_text(&name, &style);
        let color = ui.surface.text_color().fade((1.0 - 2.0 * over).max(0.0));
        ui.painter().text(vec2(r.min.x + side + 16.0, r.center().y - l.size.y * 0.5), &l, color);
        ui.ctx.cursor = rust_glass::context::Cursor::Grab;
    }

    pub fn take_dropped(&mut self) {
        let files = std::mem::take(&mut self.drops.dropped);
        self.take_files(files, self.drops.at);
    }

    /// Files and folders from outside, let go over the window at `p`.
    pub fn take_files(&mut self, files: Vec<PathBuf>, p: Option<Vec2>) {
        let under = p.and_then(|p| self.drops.under(p)).cloned();
        let (theirs, files): (Vec<_>, Vec<_>) = files.into_iter().partition(|f| fsx::ext_lower(f) == presets::SHARED);
        for file in theirs {
            self.import_preset(&file);
        }
        let (pictures, others): (Vec<_>, Vec<_>) = files.into_iter().partition(|f| images::is_image(f));
        let (mods, unknown): (Vec<_>, Vec<_>) =
            others.into_iter().partition(|f| f.is_dir() || archive::is_archive(&fsx::name_of(f)));
        let mods = mods.into_iter().map(|f| (self.category_for(&f, under.as_ref()), f)).collect::<Vec<_>>();
        if !mods.is_empty() {
            self.install_files(mods);
        }
        // All pictures of a drop belong together: the first one makes the tile.
        if !unknown.is_empty() || !pictures.is_empty() && !self.take_pictures(pictures, under) {
            self.engine.notify(NoticeKind::Info, self.lang.get("library.drop_hint"));
        }
    }

    /// Mods go into the category beside them; a pack knows better. It is a
    /// question if it is for another game than the chosen one, or has mods
    /// that are here already.
    fn install_files(&self, files: Vec<(String, PathBuf)>) {
        let of = self.engine.game();
        self.work(
            move |e| files.into_iter().map(|(to, f)| (e.find_pack(&f), to, f)).collect::<Vec<_>>(),
            move |s, files| {
                let mut ask = Vec::new();
                for (found, category, file) in files {
                    match s.engine.report(found) {
                        None => {}
                        Some(None) => s.engine.install_local(&file, &category),
                        Some(Some(p)) if Some(p.game) == of && p.have.is_empty() => {
                            s.engine.import_pack(&file, p.game, false);
                        }
                        Some(Some(p)) => ask.push((file, p)),
                    }
                }
                if !ask.is_empty() {
                    s.ask_packs(ask, of);
                }
            },
        );
    }

    pub fn ask_packs(&mut self, packs: Vec<(PathBuf, Found)>, chosen: Option<Game>) {
        let lang = self.lang.clone();
        let mut lines = Vec::new();
        for (_, p) in packs.iter().filter(|(_, p)| Some(p.game) != chosen) {
            let what = lang.format("packs.other_game", &[&p.game.title(), &chosen.map_or("", Game::title)]);
            lines.push(format!("{what} {}", lang.format("packs.ask", &[&p.count, &p.game.title()])));
        }
        let have: Vec<&str> = packs.iter().flat_map(|(_, p)| &p.have).map(String::as_str).collect();
        let is_plain = have.is_empty();
        if !is_plain {
            lines.push(lang.format("packs.have", &[&few(&have)]));
        }
        let (title, text) = (lang.get("packs.title"), lines.join("\n"));
        let go = move |s: &mut Self, replace| {
            packs.iter().for_each(|(file, p)| s.engine.import_pack(file, p.game, replace));
        };
        if is_plain {
            self.confirm(title, text, lang.get("packs.import"), move |s| go(s, false));
        } else {
            self.ask(Dialog::There {
                title: title.into(),
                text,
                keep: "common.skip",
                replace: "common.overwrite",
                action: Some(Box::new(go)),
            });
        }
    }

    /// Where a mod goes: to what it was dropped on, the category in view, the
    /// one its name points to.
    fn category_for(&self, file: &Path, under: Option<&Target>) -> String {
        let under = match under {
            Some(Target::Category(name)) => Some(name.clone()),
            Some(Target::Mod(m)) => m.parent().map(fsx::name_of),
            None => None,
        };
        let in_view = || if let View::Category(name) = &self.view { Some(name.clone()) } else { None };
        let named = || self.engine.guess_category(&fsx::name_of(file));
        under.or_else(in_view).or_else(named).unwrap_or_else(|| "Other".into())
    }

    /// Pictures go to what they were dropped on, otherwise to the open mod or
    /// the category in view. False if there is no such thing.
    fn take_pictures(&mut self, files: Vec<PathBuf>, under: Option<Target>) -> bool {
        let open = || self.detail.as_ref().map(|d| Target::Mod(d.path.clone()));
        let in_view = || if let View::Category(name) = &self.view { Some(Target::Category(name.clone())) } else { None };
        match under.or_else(open).or_else(in_view) {
            Some(Target::Mod(dir)) => self.engine.add_previews(&dir, files, false),
            Some(Target::Category(name)) => {
                let Some(c) = self.library.categories.iter().find(|c| c.name == name) else { return false };
                self.engine.add_previews(&c.path, files, true);
            }
            None => return false,
        }
        true
    }
}
