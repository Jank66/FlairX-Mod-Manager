//! The column on the left: the game, places to go, categories.

use std::path::Path;
use std::sync::Arc;

use flairx_core::library::{Category, View};
use flairx_core::settings::CategoryList;
use flairx_core::{Game, NoticeKind, fsx, gamebanana};
use rust_glass::accessibility::Role;
use rust_glass::context::Cursor;
use rust_glass::prelude::*;
use rust_glass::widgets::scroll::{scroll_offset, set_scroll_offset};

use crate::browse::{Browser, size};
use crate::components::{self as c, Lead, ROW, Row};
use crate::bar::BELOW;
use crate::design::{self, BAR, CORNER, GAP, RAIL};
use crate::dialogs::Dialog;
use crate::drop::{Dragged, Target};
use crate::shell::{Page, Shell};

/// The places above the categories. The last of them, from [`PROBLEMS`] on,
/// fold away.
pub const PLACES: [(View, Icon, &str); 9] = [
    (View::All, Icon::Grid, "common.all_mods"),
    (View::Categories, Icon::Layers, "categories.all"),
    (View::Active, Icon::Power, "library.active_mods"),
    (View::Favorites, Icon::Star, "common.favorites"),
    (View::Outdated, Icon::Download, "library.outdated_mods"),
    (View::Broken, Icon::Warning, "library.broken_mods"),
    (View::Gone, Icon::Globe, "library.gone_mods"),
    (View::NoPreview, Icon::Photo, "library.no_previews"),
    (View::Duplicates, Icon::Copy, "library.duplicates"),
];

/// Where the views begin that are there to clean up.
pub const PROBLEMS: usize = 5;

const LIST: &str = "rail";
/// Height of the line about the disk at the bottom.
const ROOM: f32 = 38.0;
/// Tags in sight at once; the others scroll.
const TAGS: usize = 5;

/// The question which character of GameBanana has the picture for a category.
pub struct CharacterChoice {
    category: Category,
    filter: String,
    /// `None` while they are on their way.
    list: Option<Vec<gamebanana::Category>>,
}

impl Shell {
    pub fn rail_width(&self) -> f32 {
        self.settings.rail_width.clamp(RAIL.0, RAIL.2) as f32
    }

    /// The gap beside the rail, which makes it wider and narrower. A double
    /// click gives it the usual width again.
    pub fn rail_edge(&mut self, ctx: &mut Context) {
        let (x, id) = (self.rail_width(), Id::new("rail edge"));
        let layer = ctx.layer(id, Order::Bar);
        // Below the bar, as the window is moved by what is beside that.
        let r = Rect { min: vec2(x, BELOW), max: vec2(x + GAP, ctx.screen.max.y - GAP) };
        let mut ui = Ui::new(ctx, layer, id, r);
        let hit = ui.interact(id, r, Sense::Drag);
        if hit.hovered || hit.held {
            ui.ctx.cursor = Cursor::ResizeHorizontal;
        }
        let mut width = self.settings.rail_width;
        if hit.double_clicked {
            width = RAIL.1;
        } else if hit.held && let Some(p) = hit.pointer {
            if hit.pressed {
                ui.ctx.set(id, p.x - x);
            }
            // Not before it moves, so that a click changes nothing.
            if (p.x - ui.ctx.input.press_origin.x).abs() > 2.0 {
                let grip = ui.ctx.try_get::<f32>(id).unwrap_or(0.0);
                width = ((p.x - grip).round() as i32).clamp(RAIL.0, RAIL.2);
            }
        }
        if width != self.settings.rail_width {
            let mut s = (*self.settings).clone();
            s.rail_width = width;
            self.take_settings(ui.ctx, s);
        }
        let near = ui.ctx.animate_bool(id.with("near"), hit.hovered || hit.held, Tuning::SMOOTH);
        let held = ui.ctx.animate_bool(id.with("held"), hit.held, Tuning::SMOOTH);
        if near > 0.01 {
            // A grip in the middle that grows out of the gap.
            let size = vec2(4.0 + held, (26.0 + 30.0 * held) * near + 14.0);
            let grip = Rect::from_center_size(vec2(self.rail_width() + GAP * 0.5, r.center().y), size);
            let color = ui.surface.secondary_color().lerp(ui.ctx.theme.accent, held);
            ui.painter().fill(grip, Corner::Capsule, color.fade(near));
        }
    }

    pub fn rail(&mut self, ctx: &mut Context) {
        let screen = ctx.screen;
        let r = Rect { min: Vec2::splat(GAP), max: vec2(self.rail_width(), screen.max.y - GAP) };
        let pane = Panel::new("rail", r).corner(Corner::Circular(CORNER * 1.6)).material(design::SIDE).padding(8.0);
        pane.show(ctx, |ui| {
            self.name_plate(ui);
            ui.spacing = 2.0;
            ui.space(4.0);
            let free = ui.available();
            // What the part of the program that is open has to choose from.
            let room = if self.page == Page::Library && self.used > 0 { ROOM } else { 0.0 };
            let list = Rect { min: free.min, max: vec2(free.max.x, free.max.y - room) };
            ui.in_rect(("list", self.page), list, |ui| {
                ui.spacing = 2.0;
                match self.page {
                    Page::Library => {
                        self.places(ui);
                        self.tag_list(ui);
                        ui.space(6.0);
                        let y = ui.next_pos().y;
                        let dark = ui.ctx.theme.dark;
                        design::groove(&mut ui.painter(), vec2(r.min.x + 18.0, y), vec2(r.max.x - 18.0, y), dark);
                        ui.space(6.0);
                        self.category_list(ui);
                    }
                    Page::Browse => self.characters(ui),
                    Page::Presets => self.preset_list(ui),
                    Page::Settings => self.settings_nav(ui),
                }
            });
            if room > 0.0 {
                let r = Rect { min: vec2(free.min.x + 10.0, list.max.y + 4.0), max: vec2(free.max.x - 10.0, free.max.y - 4.0) };
                self.room_on_disk(ui, r);
            }
        });
    }

    /// The name of the program, where windows have their title, and the game.
    fn name_plate(&mut self, ui: &mut Ui) {
        let w = ui.available_width();
        let r = ui.allocate(vec2(w, BAR - 8.0));
        let (layer, id) = (ui.layer, ui.make_id("name"));
        c::drag_window(ui.ctx, layer, id, Rect { min: Vec2::ZERO, max: vec2(self.rail_width(), r.max.y) });
        let lang = self.lang.clone();
        let name = ui.layout_text("FlairX", &TextStyle::new(17.0).weight(Weight::Bold));
        let x = r.min.x + 44.0 + name.size.x + 12.0;
        // The logo leads to the first page.
        let logo = Rect { min: vec2(r.min.x + 4.0, r.min.y), max: vec2(x - 6.0, r.max.y) };
        let hit = ui.interact(ui.make_id("home"), logo, Sense::Click);
        ui.ctx.focusable(hit.id);
        if hit.hovered {
            ui.ctx.cursor = Cursor::Pointer;
        }
        if hit.clicked {
            self.home = true;
            ui.ctx.request_repaint();
        }
        let lit = ui.ctx.animate_bool(hit.id.with("lit"), hit.hovered, Tuning::BOUNCY);
        let icon = Rect::from_center_size(vec2(r.min.x + 22.0, r.center().y), Vec2::splat(26.0 + 4.0 * lit));
        let accent = ui.ctx.theme.accent;
        ui.painter().shadow(icon.shrink(3.0), 6.0, 12.0, accent.fade(0.8 * lit.clamp(0.0, 1.0)));
        let path = self.engine.paths().assets().join("icon.png");
        if let Some((image, size)) = self.pics.file(ui.ctx, &path, 64) {
            let part = design::cover(size, icon.size(), Vec2::ZERO, 1.0);
            ui.painter().image(icon, 5.0, image, part, Color::WHITE);
        }
        let text = ui.surface.text_color();
        ui.painter().text(vec2(r.min.x + 44.0, r.center().y - name.size.y * 0.5), &name, text);
        ui.focus_ring(hit.id, logo, CORNER);
        hit.on_hover_text(ui, lang.get("game.welcome"));
        self.game_picker(ui, Rect { min: vec2(x, r.min.y), max: vec2(r.max.x - 2.0, r.max.y) });
    }

    pub fn pick_game(&mut self, game: Option<Game>) {
        self.close_detail();
        self.browser = Browser::default();
        self.show(View::All);
        // Reads another library, which can take a moment.
        self.spawn(move |e| e.set_game(game));
    }

    fn places(&mut self, ui: &mut Ui) {
        self.place_rows(ui, &PLACES[..PROBLEMS]);
        let there = |s: &Self, v: &View| s.count(v) > 0 || s.view == *v;
        if !PLACES[PROBLEMS..].iter().any(|(v, ..)| there(self, v)) {
            return;
        }
        // One that is shown, as after a start, is in sight at first.
        let inside = PLACES[PROBLEMS..].iter().any(|(v, ..)| *v == self.view);
        let key = Id::new("among problems");
        self.problems_open |= inside && !ui.ctx.get::<bool>(key);
        ui.ctx.set(key, inside);
        ui.space(6.0);
        let title = format!("{} ({})", self.lang.get("log.problems"), self.problems);
        c::fold(ui, "problems", &title, &mut self.problems_open);
        if self.problems_open {
            self.place_rows(ui, &PLACES[PROBLEMS..]);
        }
    }

    fn place_rows(&mut self, ui: &mut Ui, places: &[(View, Icon, &str)]) {
        for (view, icon, key) in places.iter().cloned() {
            let count = self.count(&view);
            // The others appear when they have something to show.
            let always = matches!(view, View::All | View::Categories | View::Active);
            if !always && count == 0 && self.view != view {
                continue;
            }
            let on = self.page == Page::Library && self.view == view;
            if Row::new(Lead::Icon(icon), self.lang.get(key)).count(count).selected(LIST, on).show(ui).0.clicked {
                self.show(view);
            }
        }
    }

    /// What the user calls mods. Shown once there are any.
    fn tag_list(&mut self, ui: &mut Ui) {
        if self.tags.is_empty() {
            return;
        }
        let lang = self.lang.clone();
        let title = format!("{} ({})", lang.get("common.tags"), self.tags.len());
        ui.space(6.0);
        c::fold(ui, "tags", &title, &mut self.tags_open);
        if !self.tags_open {
            return;
        }
        let tags = self.tags.clone();
        let height = tags.len().min(TAGS) as f32 * (ROW + ui.spacing);
        ScrollArea::new().id("tag-list").height(height).fade(4.0, 8.0).show_rows(ui, ROW, tags.len(), |ui, rows| {
            for (tag, count) in &tags[rows] {
                let on = self.view == View::Tag(tag.clone());
                let row = Row::new(Lead::Icon(Icon::Tag), tag).count(*count).selected(LIST, on).show(ui).0;
                if row.clicked {
                    self.show(View::Tag(tag.clone()));
                }
                c::menu(ui.ctx, &row, 220.0, |ui, m| {
                    if m.delete(ui, lang.get("library.drop_tag")) {
                        self.drop_tag(tag);
                    }
                });
            }
        });
    }

    /// How much of the disk the mods take, and what is left of it.
    fn room_on_disk(&mut self, ui: &mut Ui, r: Rect) {
        let every_half_minute = ui.ctx.time as u64 / 30 + self.used;
        let disk = self.disk.get(&self.engine, every_half_minute, |e| e.disk()).copied().flatten();
        let (text, dim) = (ui.surface.text_color(), ui.surface.secondary_color());
        let style = TextStyle::new(11.5);
        let mods = self.lang.format("library.disk_mods", &[&size(self.used)]);
        c::text_at(ui, r.min, &mods, style.weight(Weight::Medium), text);
        let Some((free, all)) = disk.filter(|(_, all)| *all > 0) else { return };
        let left = self.lang.format("library.disk_free", &[&size(free)]);
        let l = ui.layout_text(&left, &style);
        ui.painter().text(vec2(r.max.x - l.size.x, r.min.y), &l, dim);
        let bar = Rect { min: vec2(r.min.x, r.max.y - 6.0), max: r.max };
        let part = |bytes: u64| bar.width() * (bytes as f64 / all as f64).clamp(0.0, 1.0) as f32;
        let (others, own) = (part(all - free.min(all)), part(self.used).max(4.0));
        let (accent, back, fill) = (ui.ctx.theme.accent, ui.surface.fill_color(), ui.surface.strong_fill_color());
        let mut p = ui.painter();
        let mut draw = |w: f32, color: Color| {
            p.fill(Rect { min: bar.min, max: vec2(bar.min.x + w, bar.max.y) }, Corner::Circular(3.0), color);
        };
        draw(bar.width(), back);
        draw(others.max(own), fill);
        draw(own, accent);
        if let Some(n) = ui.access(Id::new("disk"), Role::Label, r) {
            n.label(format!("{mods}, {left}"));
        }
    }

    /// The search narrows the categories down, too, if it fits any.
    fn found_categories(&self) -> Arc<[Category]> {
        let needle = self.search.trim().to_lowercase();
        if needle.is_empty() {
            return self.rail_categories.clone();
        }
        let fits = |c: &&Category| c.name.to_lowercase().contains(&needle);
        let found: Arc<[Category]> = self.rail_categories.iter().filter(fits).cloned().collect();
        if found.is_empty() { self.rail_categories.clone() } else { found }
    }

    fn category_list(&mut self, ui: &mut Ui) {
        let list = self.found_categories();
        let height = ui.available_height().max(60.0);
        let area = Rect::from_min_size(ui.next_pos(), vec2(ui.available_width(), height));
        let dragged = ui.ctx.dragged::<Dragged>();
        let lang = self.lang.clone();
        if dragged.is_some() {
            scroll_at_edges(ui, "categories", area, list.len() as f32 * (ROW + ui.spacing));
        }
        ScrollArea::new().id("categories").height(height).fade(8.0, 14.0).show_rows(ui, ROW, list.len(), |ui, rows| {
            for cat in &list[rows] {
                let icon = cat.icon.as_ref().and_then(|p| self.pics.file(ui.ctx, p, 64));
                let on = self.page == Page::Library && matches!(&self.view, View::Category(n) if *n == cat.name);
                let place = Rect::from_min_size(ui.next_pos(), vec2(ui.available_width(), ROW)).intersect(ui.clip);
                let takes = dragged.as_ref().is_some_and(|d| d.category != cat.name) && ui.ctx.drag_over::<Dragged>(place);
                let (row, star) = Row::new(Lead::Picture(icon), &cat.name)
                    .count(cat.count)
                    .active(cat.active)
                    .selected(LIST, on)
                    .star(cat.favorite)
                    .takes(lang.get("categories.move_here"), takes)
                    .show(ui);
                self.drops.add(place, Target::Category(cat.name.clone()));
                self.drops.takes |= takes;
                if takes && let Some(d) = ui.ctx.take_drop::<Dragged>(place) {
                    self.move_to(&d.paths, &cat.name);
                }
                if star {
                    self.engine.toggle_favorite_category(&cat.name);
                } else if row.clicked {
                    self.show(View::Category(cat.name.clone()));
                }
                self.category_menu(ui.ctx, &row, cat);
            }
        });
    }

    /// Moves a mod to another category.
    pub fn move_mod(&mut self, path: &Path, category: &str) {
        let (path, category) = (path.to_path_buf(), category.to_owned());
        let (from, to) = (path.clone(), category.clone());
        self.work(
            move |e| e.move_mod(&from, &to),
            move |s, result| {
                let done = format!("{} → {category}", s.mod_name(&path));
                if s.or_retry(result, move |s| s.move_mod(&path, &category)).is_some() {
                    s.engine.notify(NoticeKind::Success, done);
                }
            },
        );
    }

    fn rename_category(&mut self, cat: Category, name: String) {
        let (old, new) = (cat.clone(), name.clone());
        // Looked up now: once it is renamed the view has lost it.
        let shown = self.view == View::Category(cat.name.clone());
        self.work(
            move |e| e.rename_category(&old, &new),
            move |s, result| {
                let new = name.trim().to_owned();
                if s.or_retry(result, move |s| s.rename_category(cat, name)).is_some() && shown {
                    s.show(View::Category(new));
                }
            },
        );
    }

    /// Asks which character has the picture for a category.
    fn pick_character(&mut self, cat: &Category) {
        let Some(game) = self.settings.game() else { return };
        self.ask(Dialog::Character(Box::new(CharacterChoice {
            category: cat.clone(),
            filter: String::new(),
            list: None,
        })));
        let name = cat.name.clone();
        self.work(
            move |_| gamebanana::characters(game),
            move |s, result| {
                let Some(Dialog::Character(choice)) = &mut s.dialog else { return };
                match result {
                    Ok(mut list) => {
                        // Most likely it is the one of the same name.
                        list.sort_by_key(|c| (!fsx::eq_ci(&c.name, &name), c.name.to_lowercase()));
                        choice.list = Some(list);
                    }
                    Err(e) => {
                        log::warn!("characters: {e}");
                        s.dialog_open = false;
                        s.engine.notify(NoticeKind::Error, s.lang.get("categories.fetch_failed"));
                    }
                }
            },
        );
    }

    /// The dialog for that. A click on a character downloads its picture.
    pub fn choose_character(&mut self, ui: &mut Ui, choice: &mut CharacterChoice) -> Option<bool> {
        const HEIGHT: f32 = 300.0;
        let lang = self.lang.clone();
        ui.subheading(lang.get("categories.download_thumbnail"));
        ui.secondary(&choice.category.name);
        let w = ui.available_width();
        ui.add(TextEdit::new(&mut choice.filter).hint(lang.get("common.search")).search().width(w).grab(self.dialog_new));
        let mut picked = None;
        if let Some(list) = &choice.list {
            let needle = choice.filter.trim().to_lowercase();
            let shown: Vec<_> = list.iter().filter(|c| c.name.to_lowercase().contains(&needle)).collect();
            let scroll = ScrollArea::new().id("choose").height(HEIGHT).fade(4.0, 10.0).row_gap(0.0);
            scroll.show_rows(ui, ROW, shown.len(), |ui, rows| {
                for &c in &shown[rows] {
                    let icon = c.icon.as_ref().and_then(|url| self.pics.url(ui.ctx, url, 64));
                    if Row::new(Lead::Picture(icon), &c.name).show(ui).0.clicked {
                        picked = Some(c);
                    }
                }
            });
        } else {
            let r = ui.allocate(vec2(w, HEIGHT));
            let middle = Rect::from_center_size(r.center(), Vec2::splat(34.0));
            ui.in_rect("wait", middle, |ui| ui.add(Spinner::new().size(34.0)));
        }
        if let Some(character) = picked {
            self.engine.fetch_category_icon(&choice.category.path, character);
            return Some(false);
        }
        ui.add(Button::new(lang.get("common.cancel")).width(w)).clicked().then_some(false)
    }

    pub fn category_menu(&mut self, ctx: &mut Context, row: &Response, cat: &Category) {
        let lang = self.lang.clone();
        let pinned = self
            .settings
            .game()
            .is_some_and(|g| fsx::contains_ci(self.settings.list(CategoryList::Pinned, g), &cat.name));
        c::menu(ctx, row, 250.0, |ui, m| {
            if m.item(ui, Icon::Folder, lang.get("common.open_folder")) {
                self.open_path(&cat.path);
            }
            let pin = if pinned { "categories.unpin" } else { "categories.pin" };
            if m.item(ui, Icon::Pin, lang.get(pin)) {
                self.engine.set_listed(CategoryList::Pinned, &cat.name, !pinned);
            }
            if m.item(ui, Icon::EyeOff, lang.get("categories.hide")) {
                self.engine.set_listed(CategoryList::Hidden, &cat.name, true);
            }
            if m.item(ui, Icon::Copy, lang.get("common.copy_name")) {
                ui.ctx.copy_text(cat.name.clone());
            }
            if m.item(ui, Icon::Download, lang.get("categories.download_thumbnail")) {
                self.pick_character(cat);
            }
            if m.item(ui, Icon::Crop, lang.get("categories.regenerate_thumbnails")) {
                self.engine.remake_tiles(&cat.path, true);
            }
            if m.item(ui, Icon::Pencil, lang.get("common.rename")) {
                let cat = cat.clone();
                self.prompt(lang.get("categories.rename"), &cat.name.clone(), |s, name| {
                    s.rename_category(cat, name);
                });
            }
            m.split(ui);
            if m.delete(ui, lang.get("common.delete")) {
                let cat = cat.clone();
                let text = lang.format("categories.delete_ask", &[&cat.name, &cat.count]);
                self.confirm(lang.get("categories.delete_title"), text, lang.get("common.delete"), move |s| {
                    s.spawn(move |e| e.report(e.delete_category(&cat)));
                });
            }
        });
    }
}

/// Scrolls a list while something is held near its top or bottom.
fn scroll_at_edges(ui: &mut Ui, id: &'static str, area: Rect, content: f32) {
    const REACH: f32 = 40.0;
    let Some(p) = ui.ctx.input.pointer.filter(|p| area.expand(REACH).contains(*p)) else { return };
    let up = (area.min.y + REACH - p.y).max(0.0);
    let down = (p.y - (area.max.y - REACH)).max(0.0);
    if up + down > 0.0 {
        let y = scroll_offset(ui, id).y + (down - up) * 12.0 * ui.ctx.dt;
        set_scroll_offset(ui, id, vec2(0.0, y.clamp(0.0, (content - area.height()).max(0.0))));
        ui.ctx.request_repaint();
    }
}
