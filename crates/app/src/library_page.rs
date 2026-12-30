//! Tiles and table of the library.

use std::path::{Path, PathBuf};

use flairx_core::fsx::contains_ci;
use flairx_core::library::{Category, Mod, Sort, View};
use flairx_core::modjson::web_address;
use flairx_core::settings::CategoryList;
use rust_glass::accessibility::Role;
use rust_glass::prelude::*;
use rust_glass::widgets::popup::tooltip;

use crate::arrive;
use crate::bar::BELOW;
use crate::browse::{Browser, size};
use crate::components::{self as c, Options, Picture, TileView};
use crate::design::{self, CORNER, GAP};
use crate::dialogs::Dialog;
use crate::drop::{Target, pick_up};
use crate::rail::PLACES;
use crate::shell::{Page, Shell, gb_id};
use crate::system::Pick;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Tall,
    Wide,
    Table,
}

/// Smallest and largest width of a tile.
const SIZES: (i32, i32) = (120, 320);

const SORTS: [(Sort, &str, &str); 12] = [
    (Sort::NameAz, "library.sort_by_name", "library.sort_az"),
    (Sort::NameZa, "library.sort_by_name", "library.sort_za"),
    (Sort::CategoryAz, "library.sort_by_category", "library.sort_az"),
    (Sort::CategoryZa, "library.sort_by_category", "library.sort_za"),
    (Sort::CheckedNewest, "library.sort_by_last_checked", "library.sort_newest"),
    (Sort::CheckedOldest, "library.sort_by_last_checked", "library.sort_oldest"),
    (Sort::UpdatedNewest, "library.sort_by_last_updated", "library.sort_newest"),
    (Sort::UpdatedOldest, "library.sort_by_last_updated", "library.sort_oldest"),
    (Sort::Largest, "library.sort_size", ""),
    (Sort::LongestUnused, "library.sort_unused", ""),
    (Sort::ActiveFirst, "library.sort_active", ""),
    (Sort::InactiveFirst, "library.sort_inactive", ""),
];

/// Ways to add something to the library.
#[derive(Clone, Copy)]
enum Add {
    Mod,
    Import,
    Category,
    Folder,
}

/// The id of the plus, to know whether it is split.
pub const ADD_BUTTON: &str = "the plus";

/// The plus offers the first three; the menu between the tiles has all.
const ADD: [(Add, Icon, &str, Color); 4] = [
    (Add::Mod, Icon::Archive, "library.add_mod", design::GET),
    (Add::Import, Icon::Import, "import.title", design::OPEN),
    (Add::Category, Icon::Layers, "categories.new", design::NEW),
    (Add::Folder, Icon::Folder, "library.open_mods_folder", design::GO),
];

impl Shell {
    fn view_title(&self) -> String {
        if self.is_searching() {
            return self.lang.get("library.search_results").into();
        }
        if let View::Category(name) = &self.view {
            return name.clone();
        }
        if let View::Tag(tag) = &self.view {
            return format!("#{tag}");
        }
        let key = PLACES.iter().find(|(v, ..)| *v == self.view).map_or("common.all_mods", |p| p.2);
        self.lang.get(key).into()
    }

    pub fn library_page(&mut self, ctx: &mut Context, area: Rect) {
        let main = tiles_area(area);
        let categories = self.view == View::Categories && self.search.trim().is_empty();
        let count = if categories { self.rail_categories.len() } else { self.shown.len() };

        region(ctx, "library", main, |ui| {
            self.page_menu(ui, main);
            if !self.engine.has_library() {
                let middle = Rect::from_center_size(main.center(), Vec2::splat(34.0));
                ui.in_rect("reading", middle, |ui| ui.add(Spinner::new().size(34.0)));
            } else if count == 0 {
                arrive::piece(ui, main, |ui| self.nothing(ui));
            } else if categories && self.layout == Layout::Table {
                self.category_rows(ui);
            } else if categories {
                self.category_tiles(ui);
            } else if self.layout == Layout::Table {
                self.table(ui);
            } else {
                let shown = self.shown.clone();
                self.tiles(ui, "tiles", &shown);
            }
        });
        self.detail_page(ctx, area);
        self.bar(ctx, |s, ui, r| s.library_bar(ui, r, count));
    }

    fn library_bar(&mut self, ui: &mut Ui, r: Rect, count: usize) {
        if !self.selection.is_empty() {
            self.selection_bar(ui, r);
            return;
        }
        let lang = self.lang.clone();
        let title = self.view_title();
        let options = Options::new(ui, lang.get("common.options"), Icon::Sliders, r.width());
        // The options first; title and search share what is left.
        let room = (r.width() - options.width - 8.0).max(160.0);
        let search = (room * 0.5 - 20.0).clamp(96.0, 340.0);
        let left = Rect { min: r.min, max: vec2(r.min.x + room - search - 14.0, r.max.y) };
        if left.width() > 80.0 {
            c::headline(ui, left, &title, Some(count));
        }
        let right = Rect { min: vec2(r.min.x + room - search, r.min.y + 6.0), max: r.max - vec2(0.0, 6.0) };
        ui.row_in_rect("controls", right, |ui| {
            ui.spacing = 8.0;
            let field = TextEdit::new(&mut self.search).hint(lang.get("common.search")).search().width(search);
            let edited = ui.add(field);
            self.find = Some(edited.id);
            self.apply_search();
            self.options(ui, options);
        });
    }

    fn set_layout(&mut self, layout: Layout) {
        self.layout = layout;
        // A table sorts in its own way.
        self.requery();
        let mode = match layout {
            Layout::Table => "Table",
            _ if self.view == View::Categories => "Categories",
            _ => "Mods",
        };
        self.engine.edit(|s| {
            s.use_wide_tile_format = layout == Layout::Wide;
            s.view_mode = mode.into();
        });
    }

    /// How the library is shown, and what can be done with all of it.
    fn options(&mut self, ui: &mut Ui, button: Options) {
        let lang = self.lang.clone();
        let s = self.settings.clone();
        let sorts = SORTS.map(|(sort, by, how)| {
            let by = lang.get(by);
            (sort, if how.is_empty() { by.to_owned() } else { format!("{by}: {}", lang.get(how)) })
        });
        let now = sorts.iter().find(|(sort, _)| *sort == self.sort).map_or("", |(_, l)| l);
        let (shuffle, off) = (lang.get("library.shuffle_active_mods"), lang.get("library.deactivate_all_mods"));
        let keys = |k: &str| if s.hotkeys_enabled { k.to_owned() } else { String::new() };
        // How mods are sorted changes nothing among the categories.
        let mods = self.view != View::Categories || self.is_searching();
        // Some languages need long names for these.
        let mut wide = |l: &str| ui.ctx.measure(l, 13.5, Weight::Medium).x;
        let widest = sorts.iter().map(|(_, l)| wide(l)).fold(0.0, f32::max);
        // These have their keys behind them.
        let widest = [lang.get("common.reload"), shuffle, off].map(|l| wide(l) + 50.0).into_iter().fold(widest, f32::max);
        button.show(ui, (widest + 92.0).clamp(300.0, 480.0), |ui, m| {
            let mut layout = self.layout as usize;
            layout_switch(ui, &mut layout);
            let layout = [Layout::Tall, Layout::Wide, Layout::Table][layout];
            if layout != self.layout {
                self.set_layout(layout);
            }
            if layout != Layout::Table
                && let Some(size) = c::tile_size(ui, lang.get("common.tile_size"), s.tile_size, SIZES)
            {
                self.set_tile_size(ui.ctx, size);
            }
            if mods {
                m.split(ui);
                m.sub(ui, Icon::List, now, |ui, m| {
                    for (sort, label) in &sorts {
                        if m.choice(ui, label, self.sort == *sort) {
                            self.sort = *sort;
                            self.requery();
                        }
                    }
                });
                if m.switch(ui, lang.get("library.active_mods_to_top"), s.active_mods_to_top_enabled) {
                    self.engine.edit(|s| s.active_mods_to_top_enabled ^= true);
                }
                if m.switch(ui, lang.get("library.hide_broken"), s.hide_broken_mods) {
                    self.engine.edit(|s| s.hide_broken_mods ^= true);
                }
            }
            m.split(ui);
            if m.item_with_keys(ui, Icon::Refresh, lang.get("common.reload"), &keys(&s.reload_manager_hotkey)) {
                self.reload();
            }
            if m.item_with_keys(ui, Icon::Shuffle, shuffle, &keys(&s.shuffle_active_mods_hotkey)) {
                let text = lang.get("library.ask_shuffle").to_owned();
                self.confirm(shuffle, text, lang.get("common.continue"), |s| s.shuffle());
            }
            if m.item_with_keys(ui, Icon::Power, off, &keys(&s.deactivate_all_mods_hotkey)) {
                let text = lang.get("library.ask_all_off").to_owned();
                self.confirm(off, text, lang.get("common.continue"), |s| s.deactivate_all());
            }
        });
    }

    /// Shows the new size at once and saves it when nothing is held.
    fn set_tile_size(&mut self, ctx: &Context, size: i32) {
        let mut s = (*self.settings).clone();
        s.tile_size = size.clamp(SIZES.0, SIZES.1);
        self.take_settings(ctx, s);
    }

    fn nothing(&mut self, ui: &mut Ui) {
        ui.space(BELOW);
        ui.space(ui.available_height() * 0.18);
        let category = if let View::Category(name) = &self.view { Some(name.clone()) } else { None };
        // Nothing to be seen here is one thing, nothing to be had another.
        let bare = !self.is_searching()
            && match &category {
                Some(name) => !self.library.mods.iter().any(|m| m.category == *name),
                None => self.library.mods.is_empty(),
            };
        let key = if bare { "library.no_mods" } else { "common.no_results" };
        c::empty(ui, if bare { Icon::Layers } else { Icon::Search }, self.lang.get(key));
        if !bare {
            return;
        }
        // The button is dark in both themes.
        let logo = self.logo(ui.ctx, "gamebanana", true);
        let b = Button::new(self.lang.get("library.browse_gamebanana")).icon(Icon::Globe).image(logo).prominent();
        if ui.horizontal_centered(|ui| ui.add(b).clicked()) {
            if let Some(name) = category {
                self.browser = Browser::look_for(&name);
            }
            self.page = Page::Browse;
        }
    }

    fn grid(&self, width: f32) -> Grid {
        let want = self.settings.tile_size.clamp(SIZES.0, SIZES.1) as f32;
        if self.layout == Layout::Wide {
            Grid::new(width, want * 1.54, 9.0 / 16.0)
        } else {
            Grid::new(width, want, 722.0 / 600.0)
        }
    }

    /// Tiles of the mods in `shown`. The wheel with Ctrl changes their size.
    pub fn tiles(&mut self, ui: &mut Ui, id: &'static str, shown: &[usize]) {
        let wheel = ui.ctx.input.scroll.y;
        if ui.ctx.input.modifiers.command && wheel != 0.0 && ui.ctx.pointer_on(ui.layer) {
            ui.ctx.input.scroll.y = 0.0;
            self.set_tile_size(ui.ctx, self.settings.tile_size + if wheel > 0.0 { 16 } else { -16 });
        }
        let library = self.library.clone();
        let wide = self.layout == Layout::Wide;
        let all = !matches!(self.view, View::Category(_));
        let grid = self.grid(ui.available_width());
        // Tiles glide to their new places when the order or the columns change.
        let order = Id::new((grid.columns, self.layout as usize, self.sort as usize));
        page_scroll(id).show(ui, |ui| {
            let mut places = grid.visible(ui, shown.len());
            for (i, r) in &mut places {
                *r = ui.ctx.morph(Id::new(("place", library.mods[shown[*i]].key())), order, *r);
            }
            c::before_tiles(ui, &mut places, c::ZOOM);
            for (i, r) in places {
                self.mod_tile(ui, r, &library.mods[shown[i]], wide, all);
            }
        });
    }

    fn mod_tile(&mut self, ui: &mut Ui, r: Rect, m: &Mod, wide: bool, show_category: bool) {
        let picture = m.image(wide).and_then(|p| self.pics.file(ui.ctx, p, 480));
        let mut marks = Vec::new();
        if m.outdated {
            marks.push((Icon::Download, design::WARN));
        }
        if m.gone {
            marks.push((Icon::Globe, Color::hex(0x6B7280)));
        }
        if m.broken {
            marks.push((Icon::Warning, design::BAD));
        }
        if m.nsfw {
            marks.push((Icon::EyeOff, Color::black(0.5)));
        }
        let lang = self.lang.clone();
        let drops = [
            (Icon::Folder, lang.get("common.open_folder"), Some(design::OPEN)),
            (Icon::Download, lang.get("library.quick_update"), Some(design::GET)),
        ];
        // What the order is about.
        let since = (self.sort == Sort::LongestUnused).then(|| m.touched()).flatten();
        let since = since.map(|d| d.format("%Y-%m-%d").to_string());
        let view = TileView {
            picture,
            title: &m.name,
            note: since.as_deref().unwrap_or(if show_category { &m.category } else { &m.author }),
            active: m.active,
            favorite: Some((m.favorite, c::star_label(&lang, m.favorite))),
            selected: self.selection.has(m),
            marks,
            switch: Some(lang.get(if m.active { "common.deactivate" } else { "common.activate" })),
            drops: &drops[..if m.outdated && gb_id(&m.url).is_some() { 2 } else { 1 }],
            ..Default::default()
        };
        // The folder name changes with the state, the key does not.
        let id = Id::new(("mod", m.key()));
        let (hit, clicks) = c::tile(ui, id, r, &view);
        self.drops.add(r.intersect(ui.clip), Target::Mod(m.path.clone()));
        if self.detail.as_ref().is_some_and(|d| d.path == m.path) {
            // Where the open page goes back to.
            self.origin = r;
        }
        if clicks.star {
            self.engine.toggle_favorite_mod(m);
        } else if (clicks.switch || clicks.open) && self.select(ui.ctx, m, clicks.switch) {
        } else if clicks.switch {
            self.toggle(&m.path, ui.ctx.input.modifiers.shift);
        } else if clicks.open {
            self.open_from(ui.ctx, m, r);
        }
        match clicks.drop {
            Some(0) => self.open_path(&m.path),
            Some(_) => gb_id(&m.url).into_iter().for_each(|id| self.install(id, &m.name, Some(&m.path))),
            None => {}
        }
        self.pick_up(ui.ctx, &hit, m);
        self.mod_menu(ui.ctx, &hit, m, picture);
    }

    /// Opens the page of a mod. Its picture flies there from `r`.
    fn open_from(&mut self, ctx: &mut Context, m: &Mod, r: Rect) {
        ctx.morph(crate::detail::cover_key(m), Id::new("grid"), r);
        self.open_mod(&m.path, r);
    }

    /// The page itself, between the tiles: a click ends the selection, and it
    /// has a menu.
    fn page_menu(&mut self, ui: &mut Ui, r: Rect) {
        let hit = ui.interact(Id::new("page menu"), r, Sense::Click);
        if c::empty_click(ui.ctx, &hit) {
            self.selection.clear();
        }
        let lang = self.lang.clone();
        c::menu(ui.ctx, &hit, 260.0, |ui, m| {
            self.add_items(ui, m);
            m.split(ui);
            if m.item(ui, Icon::Refresh, lang.get("common.reload")) {
                self.reload();
            }
        });
    }

    /// The plus at `r`, beside the tab bar. It splits into ways to add
    /// something, which rise from it.
    pub fn add_button(&mut self, ctx: &mut Context, r: Rect) {
        let lang = self.lang.clone();
        let new = [ADD[0], ADD[1], ADD[2]];
        let labels = new.map(|(_, _, key, _)| lang.get(key));
        let items = new.map(|(_, icon, _, color)| (icon, color));
        let size = r.width();
        let r = Rect { min: vec2(r.min.x, r.max.y - size * (1.0 + 1.23 * new.len() as f32)), max: r.max };
        let layer = ctx.layer(Id::new("add"), Order::Dock);
        let mut ui = Ui::new(ctx, layer, Id::new("add"), r);
        ui.clip = Rect::EVERYTHING;
        let plus = SplitButton::new(Icon::Plus, &items).labels(&labels).size(size).upward().id(Id::new(ADD_BUTTON));
        if let Some(i) = plus.show(&mut ui) {
            self.add(new[i].0);
        }
    }

    /// New categories and mods, and the folder they are in.
    fn add_items(&mut self, ui: &mut Ui, m: &mut c::Menu) {
        for (what, icon, key, _) in ADD {
            let label = self.lang.get(key).to_owned();
            if m.item(ui, icon, &label) {
                self.add(what);
            }
        }
    }

    fn add(&mut self, what: Add) {
        let lang = self.lang.clone();
        match what {
            Add::Mod => self.system.pick(Pick::Mods),
            Add::Import => self.ask(Dialog::Import),
            Add::Category => self.prompt(lang.get("categories.new"), "", |s, name| {
                s.engine.report(s.engine.create_category(&name));
            }),
            Add::Folder => {
                if let Some(dir) = self.engine.mods_dir() {
                    self.open_path(&if let View::Category(n) = &self.view { dir.join(n) } else { dir });
                }
            }
        }
    }

    fn pick_up(&self, ctx: &mut Context, hit: &Response, m: &Mod) {
        pick_up(ctx, hit, m, || {
            let paths = self.along_with(m);
            let name = if paths.len() > 1 { self.lang.format("common.mods", &[&paths.len()]) } else { m.name.clone() };
            (paths, name)
        });
    }

    /// The menu of a mod, with its `picture` above it where there is one.
    pub fn mod_menu(&mut self, ctx: &mut Context, at: &Response, m: &Mod, picture: Picture) {
        if self.selection.len() > 1 && self.selection.has(m) {
            self.selection_menu(ctx, at);
            return;
        }
        let lang = self.lang.clone();
        let (gb, page) = (gb_id(&m.url), web_address(&m.url).is_some());
        let mut top = vec![
            (Icon::Power, lang.get(if m.active { "common.deactivate" } else { "common.activate" })),
            (Icon::Folder, lang.get("library.menu_folder")),
        ];
        if page {
            top.push((Icon::Globe, lang.get("library.open_page")));
        }
        if gb.is_some() {
            top.push((Icon::Download, lang.get("library.menu_update")));
        }
        c::picture_menu(ctx, at, picture, 300.0, |ui, menu| {
            menu.title(ui, &m.name);
            match menu.palette(ui, &top).map(|i| top[i].0) {
                Some(Icon::Power) => self.toggle(&m.path, false),
                Some(Icon::Folder) => self.open_path(&m.path),
                Some(Icon::Globe) => self.open_address(&m.url, &m.path),
                Some(_) => gb.into_iter().for_each(|id| self.install(id, &m.name, Some(&m.path))),
                None => {}
            }
            menu.split(ui);
            if menu.more(ui, Icon::Pencil, lang.get("common.rename")) {
                let path = m.path.clone();
                self.prompt(lang.get("library.rename"), &m.name, move |s, name| s.rename_mod(&path, name));
            }
            if menu.more(ui, Icon::Layers, lang.get("common.move")) {
                self.ask_move(m);
            }
            menu.sub(ui, Icon::Tag, lang.get("common.tags"), |ui, menu| {
                for (tag, _) in self.tags.iter().take(MENU_TAGS) {
                    let on = contains_ci(&m.tags, tag);
                    if menu.switch(ui, tag, on) {
                        self.tag(std::slice::from_ref(&m.path), tag, !on);
                    }
                }
                if menu.more(ui, Icon::Plus, lang.get("library.new_tag")) {
                    self.ask_tags(&m.path);
                }
            });
            menu.sub(ui, Icon::Photo, lang.get("common.pictures"), |ui, menu| {
                if gb.is_some() && menu.item(ui, Icon::Download, lang.get("browse.download_previews")) {
                    self.fetch_pictures(&m.path);
                }
                if menu.item(ui, Icon::Crop, lang.get("categories.regenerate_thumbnails")) {
                    self.engine.remake_tiles(&m.path, false);
                }
            });
            if menu.item(ui, Icon::Archive, lang.get("packs.export")) {
                self.system.pick(Pick::SavePack(vec![m.path.clone()]));
            }
            if menu.item(ui, Icon::Copy, lang.get("common.copy_name")) {
                ui.ctx.copy_text(m.name.clone());
            }
            menu.split(ui);
            if menu.delete(ui, lang.get("common.delete")) {
                self.delete_mod(m);
            }
        });
    }

    fn rename_mod(&mut self, path: &Path, name: String) {
        let (at, new) = (path.to_path_buf(), name.clone());
        let path = path.to_path_buf();
        self.work(
            move |e| e.rename_mod(&at, &new),
            move |s, result| drop(s.or_retry(result, move |s| s.rename_mod(&path, name))),
        );
    }

    pub fn delete_mod(&mut self, m: &Mod) {
        let lang = self.lang.clone();
        let path = m.path.clone();
        let text = lang.format("library.delete_ask", &[&m.name]);
        self.confirm(lang.get("library.delete_title"), text, lang.get("common.delete"), move |s| {
            s.spawn(move |e| e.report(e.delete_mod(&path)));
        });
    }

    fn category_tiles(&mut self, ui: &mut Ui) {
        let wide = self.layout == Layout::Wide;
        let list = self.rail_categories.clone();
        let lang = self.lang.clone();
        let settings = self.settings.clone();
        let pinned = settings.game().map_or(&[][..], |g| settings.list(CategoryList::Pinned, g));
        let grid = self.grid(ui.available_width());
        let drops = [(Icon::Folder, lang.get("common.open_folder"), Some(design::OPEN))];
        page_scroll("category-tiles").show(ui, |ui| {
            let mut places = grid.visible(ui, list.len());
            for (i, r) in &mut places {
                let order = Id::new((grid.columns, wide, *i));
                *r = ui.ctx.morph(Id::new(("category place", &list[*i].name)), order, *r);
            }
            c::before_tiles(ui, &mut places, c::ZOOM);
            for (i, r) in places {
                let cat = &list[i];
                let image = if wide { cat.tile_wide.as_ref().or(cat.tile.as_ref()) } else { cat.tile.as_ref() };
                let picture = image.or(cat.icon.as_ref()).and_then(|p| self.pics.file(ui.ctx, p, 480));
                let mut note = lang.format("categories.note", &[&cat.count, &cat.active]);
                let bytes = self.size_of(cat);
                if bytes > 0 {
                    note += &format!("  ·  {}", size(bytes));
                }
                let pin = flairx_core::fsx::contains_ci(pinned, &cat.name);
                let view = TileView {
                    picture,
                    title: &cat.name,
                    note: &note,
                    favorite: Some((cat.favorite, c::star_label(&lang, cat.favorite))),
                    marks: if pin { vec![(Icon::Pin, Color::black(0.5))] } else { vec![] },
                    drops: &drops,
                    ..Default::default()
                };
                let (hit, clicks) = c::tile(ui, Id::new(("category", &cat.name)), r, &view);
                self.drops.add(r.intersect(ui.clip), Target::Category(cat.name.clone()));
                if clicks.star {
                    self.engine.toggle_favorite_category(&cat.name);
                } else if clicks.open {
                    self.show(View::Category(cat.name.clone()));
                }
                if clicks.drop.is_some() {
                    self.open_path(&cat.path);
                }
                self.category_menu(ui.ctx, &hit, cat);
            }
        });
    }

    /// The space the mods of `cat` take.
    fn size_of(&self, cat: &Category) -> u64 {
        self.library.mods.iter().filter(|m| m.category == cat.name).map(|m| m.size).sum()
    }

    /// The categories as a list.
    fn category_rows(&mut self, ui: &mut Ui) {
        let list = self.rail_categories.clone();
        let settings = self.settings.clone();
        let pinned = settings.game().map_or(&[][..], |g| settings.list(CategoryList::Pinned, g));
        ui.spacing = 4.0;
        page_scroll("category-rows").show_rows(ui, 46.0, list.len(), |ui, rows| {
            for cat in &list[rows] {
                let r = Rect::from_min_size(ui.next_pos(), vec2(ui.available_width(), 46.0));
                let pin = flairx_core::fsx::contains_ci(pinned, &cat.name);
                arrive::piece(ui, r, |ui| self.category_row(ui, cat, pin));
            }
        });
    }

    fn category_row(&mut self, ui: &mut Ui, cat: &Category, pin: bool) {
        let w = ui.available_width();
        let r = ui.allocate(vec2(w, 46.0));
        let id = Id::new(("category row", &cat.name));
        let hit = ui.interact(id, r, Sense::Click);
        if let Some(n) = ui.access(id, Role::Button, r) {
            n.label(&*cat.name);
        }
        row_back(ui, id, r, hit.hovered, false);
        let image = cat.tile.as_ref().or(cat.icon.as_ref());
        self.row_picture(ui, id, r, &hit, image);
        let (text, dim) = (ui.surface.text_color(), ui.surface.secondary_color());
        // What is at the right has places of its own, so that it stands in columns.
        let (space, count) = (rect(r.max.x - 100.0, r.min.y, 84.0, 46.0), rect(r.max.x - 250.0, r.min.y, 140.0, 46.0));
        let bytes = self.size_of(cat);
        let space_text = if bytes > 0 { size(bytes) } else { "–".into() };
        let count_text = self.lang.format("categories.note", &[&cat.count, &cat.active]);
        let style = TextStyle::new(13.0);
        for (cell, value) in [(count, &count_text), (space, &space_text)] {
            c::text_at(ui, cell.min + vec2(0.0, 14.0), value, style, dim);
        }
        let bold = style.weight(Weight::Semibold);
        let name = c::fit(ui, &cat.name, &bold, count.min.x - r.min.x - 56.0 - 60.0);
        c::text_at(ui, r.min + vec2(56.0, 14.0), &name, bold, text);
        let mut x = r.min.x + 56.0 + ui.ctx.measure(&name, 13.0, Weight::Semibold).x + 16.0;
        for (icon, on, color) in [(Icon::Star, cat.favorite, Color::hex(0xF2C14E)), (Icon::Pin, pin, dim)] {
            if on {
                ui.painter().icon(vec2(x, r.center().y), 13.0, icon, color);
                x += 20.0;
            }
        }
        self.drops.add(r.intersect(ui.clip), Target::Category(cat.name.clone()));
        if hit.clicked {
            self.show(View::Category(cat.name.clone()));
        }
        self.category_menu(ui.ctx, &hit, cat);
    }

    /// The small picture at the start of a row, large beside the pointer.
    fn row_picture(&mut self, ui: &mut Ui, id: Id, r: Rect, hit: &Response, image: Option<&PathBuf>) {
        let small = rect(r.min.x + 9.0, r.min.y + 5.0, 36.0, 36.0);
        let picture = image.and_then(|p| self.pics.file(ui.ctx, p, 96));
        c::draw_picture(ui, small, picture, vec2(0.0, -0.5), 1.0);
        let look = hit.hovered && hit.pointer.is_some_and(|p| small.contains(p));
        c::peek(ui.ctx, id.with("peek"), small, look, |ctx| self.pics.file(ctx, image?, 480));
    }

    fn table(&mut self, ui: &mut Ui) {
        let w = ui.available_width();
        let x = Columns::new(w);
        let library = self.library.clone();
        let shown = self.shown.clone();
        let head = rect(ui.next_pos().x, BELOW, w, 32.0);
        let inset = head.max.y + 6.0;
        let scroll = ScrollArea::new().id("table").insets(inset, design::UNDER).fade(0.0, 20.0);
        let scroll = scroll.bar_inset(design::BESIDE_PAGE);
        ui.spacing = 4.0;
        scroll.show_rows(ui, 46.0, shown.len(), |ui, rows| {
            for &i in &shown[rows] {
                let r = Rect::from_min_size(ui.next_pos(), vec2(ui.available_width(), 46.0));
                arrive::piece(ui, r, |ui| self.table_row(ui, &library.mods[i], &x));
            }
        });
        self.table_head(ui, head, &x);
    }

    /// The names of the columns, on glass over the rows. They sort.
    fn table_head(&mut self, ui: &mut Ui, r: Rect, x: &Columns) {
        let lang = self.lang.clone();
        ui.glass(Id::new("table head"), r, Corner::Circular(CORNER), ui.ctx.theme.thick, false);
        let columns = [
            ("library.col_name", x.name, Some((Sort::NameAz, Sort::NameZa))),
            ("common.category", x.category, Some((Sort::CategoryAz, Sort::CategoryZa))),
            ("library.col_author", x.author, None),
            ("library.col_checked", x.checked, Some((Sort::CheckedNewest, Sort::CheckedOldest))),
            ("library.col_updated", x.updated, Some((Sort::UpdatedNewest, Sort::UpdatedOldest))),
            ("library.on", x.on, Some((Sort::ActiveFirst, Sort::InactiveFirst))),
        ];
        for (key, (from, width), sorts) in columns {
            let cell = rect(r.min.x + from, r.min.y, width, r.height());
            let style = TextStyle::new(12.0).weight(Weight::Semibold);
            let text = ui.layout_text(lang.get(key), &style);
            let at = vec2(cell.min.x, cell.center().y - text.size.y * 0.5);
            let (strong, dim) = (ui.surface.text_color(), ui.surface.secondary_color());
            let Some((up, down)) = sorts else {
                ui.painter().text(at, &text, dim);
                continue;
            };
            let hit = ui.interact(ui.make_id(key), cell, Sense::Click);
            let on = self.sort == up || self.sort == down;
            let color = if on || hit.hovered { strong } else { dim };
            ui.painter().text(at, &text, color);
            if on {
                let icon = if self.sort == up { Icon::ChevronDown } else { Icon::ChevronUp };
                ui.painter().icon(vec2(at.x + text.size.x + 9.0, cell.center().y), 11.0, icon, color);
            }
            if hit.clicked {
                self.sort = if self.sort == up { down } else { up };
                self.requery();
            }
        }
    }

    fn table_row(&mut self, ui: &mut Ui, m: &Mod, x: &Columns) {
        let w = ui.available_width();
        let r = ui.allocate(vec2(w, 46.0));
        let id = Id::new(("row", m.key()));
        let hit = ui.interact(id, r, Sense::Click);
        if let Some(n) = ui.access(id, Role::Button, r) {
            n.label(&*m.name);
        }
        row_back(ui, id, r, hit.hovered, m.active);
        let accent = ui.ctx.theme.accent;
        if self.selection.has(m) {
            ui.painter().stroke(r.shrink(1.0), CORNER, 2.0, accent.lerp(Color::WHITE, 0.35));
        }
        self.row_picture(ui, id, r, &hit, m.tile.as_ref());
        let (text, dim) = (ui.surface.text_color(), ui.surface.secondary_color());
        let day = |d: Option<chrono::NaiveDateTime>| d.map_or("–".into(), |d| d.format("%Y-%m-%d").to_string());
        let (checked, updated) = (day(m.checked), day(m.updated));
        let cells = [
            (x.name, &*m.name, Weight::Semibold, text),
            (x.category, &m.category, Weight::Regular, dim),
            (x.author, &m.author, Weight::Regular, dim),
            (x.checked, &checked, Weight::Regular, dim),
            (x.updated, &updated, Weight::Regular, dim),
        ];
        for ((from, width), value, weight, color) in cells {
            let style = TextStyle::new(13.0).weight(weight);
            let cell = rect(r.min.x + from, r.min.y, width, r.height());
            let shown = c::fit(ui, value, &style, width - 10.0);
            if shown != value && hit.hovered && hit.pointer.is_some_and(|p| cell.contains(p)) {
                tooltip(ui.ctx, id.with(from as i32), cell, value);
            }
            c::text_at(ui, cell.min + vec2(0.0, 14.0), &shown, style, color);
        }
        let mut active = m.active;
        ui.in_rect(("switch", m.key()), rect(r.min.x + x.on.0, r.min.y + 10.0, 54.0, 30.0), |ui| {
            ui.add(Toggle::new(&mut active).tint(accent).scale(0.8));
        });
        if active != m.active {
            self.toggle(&m.path, ui.ctx.input.modifiers.shift);
        } else if hit.clicked && ui.ctx.dragged_id().is_none() && !self.select(ui.ctx, m, false) {
            self.open_from(ui.ctx, m, r);
        }
        self.drops.add(r.intersect(ui.clip), Target::Mod(m.path.clone()));
        self.pick_up(ui.ctx, &hit, m);
        self.mod_menu(ui.ctx, &hit, m, None);
    }
}

/// What a row of a list is drawn on.
fn row_back(ui: &mut Ui, id: Id, r: Rect, hovered: bool, active: bool) {
    let hover = ui.ctx.animate_bool(id.with("h"), hovered, Tuning::SNAP);
    let on = ui.ctx.animate_bool(id.with("on"), active, Tuning::SMOOTH);
    let (fill, strong) = (ui.surface.fill_color(), ui.surface.strong_fill_color());
    let accent = ui.ctx.theme.accent;
    let mut p = ui.painter();
    p.fill(r, CORNER, fill.lerp(strong, hover));
    p.fill(r, CORNER, accent.alpha(0.24 * on));
    let mark = Rect::from_center_size(vec2(r.min.x + 1.5, r.center().y), vec2(3.0, 26.0 * on));
    p.fill(mark, Corner::Circular(1.5), accent.lerp(Color::WHITE, 0.2).fade(on));
}

/// Most tags the menu of a mod shows. The dialog has all of them.
const MENU_TAGS: usize = 10;

/// A list that fills the page and passes beneath the bar.
pub fn page_scroll(id: &'static str) -> ScrollArea<'static> {
    ScrollArea::new().id(id).insets(BELOW, design::UNDER).fade(0.0, 20.0).bar_inset(design::BESIDE_PAGE)
}

/// Where the tiles of a part are.
pub fn tiles_area(area: Rect) -> Rect {
    Rect { min: area.min + vec2(GAP, 0.0), max: area.max - vec2(GAP, 0.0) }
}

/// Equal tiles over the whole width.
pub struct Grid {
    columns: usize,
    size: Vec2,
}

impl Grid {
    const GAP: f32 = 14.0;

    /// Tiles near `want` wide whose height is `ratio` of their width.
    pub fn new(width: f32, want: f32, ratio: f32) -> Self {
        // Rather one more column than tiles that are much too large.
        let n = ((width + Self::GAP) / (want + Self::GAP) + 0.3).floor().max(1.0);
        let w = (width - Self::GAP * (n - 1.0)) / n;
        Self { columns: n as usize, size: vec2(w, (w * ratio).round()) }
    }

    pub fn columns(&self) -> usize {
        self.columns
    }

    /// Where a tile is, from the start of the list.
    pub fn place(&self, i: usize) -> Rect {
        let step = self.size + Vec2::splat(Self::GAP);
        Rect::from_min_size(vec2((i % self.columns) as f32 * step.x, (i / self.columns) as f32 * step.y), self.size)
    }

    /// Takes the space of `count` tiles and returns which ones can be seen,
    /// and where they are.
    pub fn visible(&self, ui: &mut Ui, count: usize) -> Vec<(usize, Rect)> {
        let step = self.size + Vec2::splat(Self::GAP);
        let top = ui.next_pos();
        let first = ((ui.clip.min.y - top.y) / step.y).floor().max(0.0) as usize;
        let last = first + (ui.clip.height() / step.y).ceil() as usize + 2;
        // From here on, whatever is above the tiles.
        if count > 0 {
            ui.allocate(vec2(0.0, count.div_ceil(self.columns) as f32 * step.y));
        }
        (first * self.columns..(last * self.columns).min(count))
            .map(|i| (i, self.place(i).translate(top)))
            .collect()
    }
}

/// Start and width of each column of the table.
struct Columns {
    name: (f32, f32),
    category: (f32, f32),
    author: (f32, f32),
    checked: (f32, f32),
    updated: (f32, f32),
    on: (f32, f32),
}

impl Columns {
    fn new(w: f32) -> Self {
        let (picture, date, switch) = (56.0, 96.0, 62.0);
        let rest = w - picture - 2.0 * date - switch;
        let (name, other) = (rest * 0.46, rest * 0.27);
        Self {
            name: (picture, name),
            category: (picture + name, other),
            author: (picture + name + other, other),
            checked: (picture + rest, date),
            updated: (picture + rest + date, date),
            on: (w - switch, switch),
        }
    }
}

/// Tall tiles, wide tiles or a table, as small pictures of each.
fn layout_switch(ui: &mut Ui, layout: &mut usize) {
    let w = ui.available_width();
    let r = ui.add(Segmented::new(layout, &[" ", "  ", "   "]).width(w)).rect;
    let (on, off) = (ui.surface.text_color(), ui.surface.secondary_color());
    let cell = r.width() / 3.0;
    for i in 0..3 {
        let at = vec2(r.min.x + cell * (i as f32 + 0.5), r.center().y);
        let c = if *layout == i { on } else { off };
        let mut p = ui.painter();
        match i {
            0 => p.stroke(Rect::from_center_size(at, vec2(10.0, 14.0)), 2.5, 1.5, c),
            1 => p.stroke(Rect::from_center_size(at, vec2(16.0, 10.0)), 2.5, 1.5, c),
            _ => {
                for y in [-4.5, 0.0, 4.5] {
                    p.fill(Rect::from_center_size(at + vec2(0.0, y), vec2(14.0, 1.6)), 0.8, c);
                }
            }
        }
    }
}
