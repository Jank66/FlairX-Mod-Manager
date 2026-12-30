//! The page of one mod of GameBanana.

use flairx_core::gamebanana::{self as gb, Comment, Entry, Replies};
use flairx_core::lang::Lang;
use rust_glass::prelude::*;
use rust_glass::widgets::scroll::set_scroll_offset;

use crate::browse::{Answer, author_of, cover_key, stats};
use crate::components::{self as c, Way};
use crate::design;
use crate::pictures::Pictures;
use crate::shell::Shell;
use crate::stage;

/// The text about a mod.
const TEXT: &str = "gb-text";

impl Shell {
    /// The column beside the pictures. Returns where its title leads.
    pub fn browse_detail(&mut self, ui: &mut Ui) -> Option<Way> {
        let lang = self.lang.clone();
        // Also while it loads the page can be closed, or left for another.
        let known = self.browser.at_hand();
        let way = c::mod_title(ui, &lang, known.as_ref().map_or("", |e| &e.name), self.beside());
        let Some(e) = self.browser.details.clone() else {
            // The next text starts at its top.
            set_scroll_offset(ui, TEXT, Vec2::ZERO);
            if known.is_some() {
                ui.space(24.0);
                ui.horizontal_centered(|ui| ui.spinner());
            }
            return way;
        };
        let by = format!("{}   {}", e.author(), e.version.as_deref().unwrap_or_default());
        let dim = ui.surface.secondary_color();
        c::line(ui, &by, TextStyle::new(12.5), dim);
        self.entry_actions(ui, &e);
        ScrollArea::new().id(TEXT).fade(6.0, 16.0).bar_inset(-10.0).show(ui, |ui| {
            let day = |t: i64| flairx_core::modjson::unix_date(t).unwrap_or_else(|| "–".into());
            let (added, changed) = (lang.get("browse.added"), lang.get("browse.date_updated"));
            ui.horizontal(|ui| {
                ui.spacing = 5.0;
                for (icon, n) in stats(&e) {
                    let r = ui.allocate(vec2(14.0, 16.0));
                    ui.painter().icon(r.center(), 13.0, icon, dim);
                    ui.caption(&format!("{n}   "));
                }
            });
            ui.caption(&format!("{added} {}    {} {}", day(e.added), changed.trim_end_matches(':'), day(e.changed())));
            self.entry_links(ui, &e);
            ui.space(6.0);
            let text = gb::html_to_text(e.text.as_deref().unwrap_or_default());
            let text = if text.is_empty() { lang.get("browse.no_about") } else { &text };
            let color = ui.surface.text_color();
            ui.styled_text(text, TextStyle::new(13.0), color);
            ui.space(6.0);
            self.entry_comments(ui, &e);
            ui.space(16.0);
        });
        way
    }

    pub fn entry_pictures(&mut self, ui: &mut Ui, r: Rect) {
        let Some(e) = self.browser.at_hand() else {
            let middle = Rect::from_center_size(r.center(), Vec2::splat(34.0));
            ui.in_rect("loading", middle, |ui| ui.add(Spinner::new().size(34.0)));
            return;
        };
        let images = e.images();
        let hide = self.settings.blur_nsfw_thumbnails && e.is_nsfw();
        if hide || images.is_empty() {
            let fill = ui.surface.fill_color();
            ui.painter().fill(r, Corner::Circular(design::CORNER), fill);
            let dim = ui.surface.tertiary_color();
            ui.painter().icon(r.center(), 44.0, if hide { Icon::EyeOff } else { Icon::Photo }, dim);
            return;
        }
        let (view, row) = stage::split(r);
        let (pics, b) = (&mut self.pics, &mut self.browser);
        let mut load = |ctx: &Context, n: usize, max: u32| remote(pics, ctx, &images[n], max);
        stage::stage(ui, view, cover_key(e.id), images.len(), &mut b.look, &mut load);
        let strip = Rect { min: row.min, max: vec2(row.max.x - stage::keys_width(1), row.max.y) };
        stage::film(ui, strip, images.len(), &mut b.look, &mut load);
        if stage::row_keys(ui, row, &[(Icon::External, self.lang.get("common.full_screen"))]).is_some() {
            b.viewer = true;
        }
    }

    fn entry_actions(&mut self, ui: &mut Ui, e: &Entry) {
        let lang = self.lang.clone();
        let w = ui.available_width();
        let key = match self.browser.installed {
            Some(_) => "browse.download_and_update",
            None => "common.download_and_install",
        };
        let has_files = e.files.as_ref().is_some_and(|f| !f.is_empty());
        ui.horizontal(|ui| {
            ui.spacing = 8.0;
            ui.add_enabled(has_files, |ui| {
                let b = Button::new(lang.get(key)).icon(Icon::Download).prominent().width(w - 2.0 * 42.0 - 8.0);
                if ui.add(b).clicked() {
                    self.install_dialog(false);
                }
            });
            let items = [
                (Icon::Photo, lang.get("browse.download_previews")),
                (Icon::External, lang.get("common.open_in_browser")),
            ];
            match ButtonGroup::new(&items).show(ui) {
                Some(0) => self.install_dialog(true),
                Some(_) => drop(self.engine.report(flairx_core::platform::open(&e.address()))),
                None => {}
            }
        });
        if !has_files {
            ui.secondary(lang.get("browse.no_files_available"));
        }
    }

    /// To other mods of the author and for the character.
    fn entry_links(&mut self, ui: &mut Ui, e: &Entry) {
        let waker = ui.ctx.waker();
        ui.horizontal(|ui| {
            let all = Button::new(self.lang.get("browse.view_all_author_mods")).icon(Icon::User).small();
            if let Some(s) = &e.submitter
                && ui.add(all).clicked()
            {
                self.show_author(s.id, s.name.clone(), waker.clone());
            }
            if let Some(a) = author_of(e) {
                self.follow_key(ui, &a);
            }
            if let Some(s) = e.submitter.as_ref().filter(|s| s.url.starts_with("https://"))
                && ui.icon_button(Icon::External).on_hover_text(ui, self.lang.get("browse.view_profile")).clicked
            {
                self.engine.report(flairx_core::platform::open(&s.url));
            }
            if let Some(cat) = &e.category
                && ui.add(Button::new(&cat.name).icon(Icon::Layers).small()).clicked()
            {
                self.show_category(cat.id, cat.name.clone(), waker);
            }
        });
    }

    fn entry_comments(&mut self, ui: &mut Ui, e: &Entry) {
        let lang = self.lang.clone();
        let title = format!("{} ({})", lang.get("browse.show_comments"), e.posts);
        let mut wanted = None;
        let mut more = c::fold(ui, "comments", &title, &mut self.browser.comments_open) && self.browser.comments.is_none();
        if !self.browser.comments_open {
            return;
        }
        if let Some((list, rest)) = &self.browser.comments {
            if list.is_empty() {
                ui.secondary(lang.get("browse.no_comments"));
            }
            for m in list {
                wanted = comment(ui, &lang, m, 0.0).or(wanted);
            }
            let b = Button::new(lang.get("browse.load_more")).small();
            more |= *rest && !self.browser.comments_loading && ui.add(b).clicked();
        }
        if let Some(id) = wanted
            && let Some((list, _)) = &mut self.browser.comments
            && let Some(m) = Comment::find(list, id)
        {
            m.replies = Replies::Loading;
            let of = e.id;
            self.browser.run(ui.ctx.waker(), move || Answer::Replies(of, id, gb::replies(id)));
        }
        if self.browser.comments_loading {
            ui.horizontal_centered(|ui| ui.spinner());
        } else if more {
            self.browser.comments_loading = true;
            let (id, page) = (e.id, self.browser.comment_page);
            let waker = ui.ctx.waker();
            self.browser.run(waker, move || Answer::Comments(id, gb::comments(id, page)));
        }
    }
}

/// A picture of GameBanana in the size that is enough for `max`.
pub fn remote(pics: &mut Pictures, ctx: &Context, i: &gb::Image, max: u32) -> c::Picture {
    match max {
        0..=220 => pics.url(ctx, &i.thumb(), 530),
        221..=530 => pics.url(ctx, &i.tile(), 530),
        _ => pics.url(ctx, &i.full(), max),
    }
}

/// Returns the comment whose replies the user wants to see.
fn comment(ui: &mut Ui, lang: &Lang, m: &Comment, indent: f32) -> Option<u64> {
    let mut wanted = None;
    ui.padded(vec2(indent, 4.0), |ui| {
        ui.spacing = 3.0;
        let day = flairx_core::modjson::unix_date(m.added).unwrap_or_default();
        let (text, dim) = (ui.surface.text_color(), ui.surface.secondary_color());
        ui.horizontal(|ui| {
            ui.styled_text(&m.poster.name, TextStyle::new(12.5).weight(Weight::Semibold), text);
            ui.styled_text(&day, TextStyle::new(11.5), dim);
        });
        ui.styled_text(&gb::html_to_text(&m.text), TextStyle::new(12.5), text);
        match &m.replies {
            Replies::Here(list) => {
                for r in list {
                    wanted = comment(ui, lang, r, 16.0).or(wanted);
                }
            }
            Replies::Loading => drop(ui.add(Spinner::new().size(16.0))),
            Replies::Unknown if m.reply_count > 0 => {
                let label = lang.format("browse.replies", &[&m.reply_count]);
                if ui.add(Button::new(&label).id(Id::new(("replies", m.id))).small()).clicked() {
                    wanted = Some(m.id);
                }
            }
            Replies::Unknown => {}
        }
    });
    wanted
}
