//! The GameBanana browser. Requests run on threads; answers of an older
//! request are dropped.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use flairx_core::gamebanana::{self as gb, Author, Browse, Category, Comment, Entry, Order as GbOrder, Replies, Page as GbPage};
use flairx_core::{Engine, Error, Game, NoticeKind, Result, fsx, modjson};
use rust_glass::input::Key;
use rust_glass::prelude::*;
use rust_glass::widgets::scroll::{scroll_offset, set_scroll_offset};

use crate::bar::BELOW;
use crate::components::{self as c, Lead, Options, ROW, Row, TileView, Way};
use crate::design;
use crate::browse_detail::remote;
use crate::library_page::{tiles_area, Grid, page_scroll};
use crate::select::Selection;
use crate::shell::{Shell, gb_id};
use crate::stage::{self, Look};

/// Smallest and largest width of a tile.
const SIZES: (i32, i32) = (180, 460);

/// The list of characters in the rail.
const CHARACTERS: &str = "characters";
const SCROLL: &str = "gb-results";

pub enum Answer {
    Page(u64, Result<GbPage>),
    Details(u64, Result<Box<Entry>>),
    /// For a search in a game.
    Authors(Game, String, Vec<Author>),
    Characters(Result<Vec<Category>>),
    /// The characters, and the category that was asked for by its name.
    Sought(u64, String, Result<(Vec<Category>, Option<Category>)>),
    /// How many new mods those the user follows have, and until when.
    News(Game, usize),
    Comments(u64, Result<(Vec<Comment>, bool)>),
    /// To a comment of a mod.
    Replies(u64, u64, Result<Vec<Comment>>),
}

/// A list of mods, as it is left and come back to.
#[derive(Default)]
struct Place {
    query: Browse,
    text: String,
    /// New mods of the authors the user follows.
    followed: bool,
    /// The author or category that is shown, if it is not one of the rail.
    title: Option<String>,
    /// Found by a search, above the mods.
    authors: Vec<Author>,
    entries: Vec<Arc<Entry>>,
    more: bool,
    /// In a time range that is not complete: everything since then is here.
    reached: Option<i64>,
    scroll: Vec2,
}

/// Why there is no list.
struct Trouble {
    text: String,
    /// A browser may get through where a program does not.
    in_browser: bool,
}

pub struct Browser {
    place: Place,
    /// Where the lists of authors and categories were opened from.
    back: Vec<Place>,
    /// The list was replaced and has to be scrolled to where it was.
    returned: bool,
    /// Mods of a time range that were found so far.
    found: Arc<AtomicUsize>,
    loading: bool,
    error: Option<Trouble>,
    started: bool,
    /// The category to open first, by its name.
    sought: Option<String>,
    /// The newest request for a list; answers of older ones are dropped.
    request: u64,
    characters: Vec<Category>,
    /// New mods of followed authors since the last look.
    news: usize,
    /// When that was; newer mods have a mark.
    seen: i64,
    filter: String,
    /// Mods of the list by their number.
    pub selection: Selection,
    pub details: Option<Arc<Entry>>,
    /// The mod the open page is for.
    wanted: u64,
    /// The last mod of the list, whose page goes on to the next one once more
    /// of the list is here.
    onward: Option<u64>,
    /// The folder of the copy it was opened for, or of any.
    pub installed: Option<PathBuf>,
    detail_loading: bool,
    pub look: Look,
    pub viewer: bool,
    /// The tile the open page grew out of.
    origin: Rect,
    pub comments: Option<(Vec<Comment>, bool)>,
    pub comments_open: bool,
    pub comments_loading: bool,
    pub comment_page: u32,
    tx: Sender<Answer>,
    rx: Receiver<Answer>,
}

impl Default for Browser {
    fn default() -> Self {
        let (tx, rx) = channel();
        Self {
            place: Place::default(),
            back: Vec::new(),
            returned: false,
            found: Arc::default(),
            loading: false,
            error: None,
            started: false,
            request: 0,
            sought: None,
            characters: Vec::new(),
            news: 0,
            seen: i64::MAX,
            filter: String::new(),
            selection: Selection::default(),
            details: None,
            wanted: 0,
            onward: None,
            installed: None,
            detail_loading: false,
            look: Look::default(),
            viewer: false,
            origin: Rect::NOTHING,
            comments: None,
            comments_open: false,
            comments_loading: false,
            comment_page: 1,
            tx,
            rx,
        }
    }
}

const ORDERS: [&str; 7] = [
    "browse.sort_latest_updated",
    "browse.sort_newest",
    "browse.sort_oldest",
    "browse.sort_most_liked",
    "browse.sort_most_viewed",
    "browse.sort_most_downloaded",
    "browse.sort_most_commented",
];
const RANGES: [(Option<u32>, &str); 4] = [
    (None, "browse.any_time"),
    (Some(30), "browse.last_30_days"),
    (Some(90), "browse.last_90_days"),
    (Some(180), "browse.last_180_days"),
];

impl Browser {
    pub fn run(&self, waker: Option<rust_glass::Waker>, f: impl FnOnce() -> Answer + Send + 'static) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(f());
            if let Some(w) = waker {
                w.wake();
            }
        });
    }

    fn load(&mut self, engine: &Engine, waker: Option<rust_glass::Waker>, next: bool) {
        let Some(game) = engine.game() else { return };
        self.started = true;
        self.request += 1;
        self.loading = true;
        self.error = None;
        if !next {
            (self.place.query.page, self.place.reached) = (1, None);
            self.place.entries.clear();
            self.place.authors.clear();
            self.selection.clear();
            // Another list starts at its top, however fast it comes.
            (self.place.scroll, self.returned) = (Vec2::ZERO, true);
        }
        if self.place.followed {
            self.place.query.followed = engine.settings().followed_authors.iter().map(|a| a.id).collect();
            if self.place.query.followed.is_empty() {
                (self.loading, self.place.more) = (false, false);
                return;
            }
        }
        self.found.store(self.place.entries.len(), Ordering::Relaxed);
        let (query, request) = (self.place.query.clone(), self.request);
        if !next && !query.search.is_empty() {
            let text = query.search.clone();
            self.run(waker.clone(), move || {
                let authors = gb::authors(game, &text);
                Answer::Authors(game, text, authors)
            });
        }
        let (found, before, w) = (self.found.clone(), self.place.entries.len(), waker.clone());
        self.run(waker, move || {
            let tell = |n: usize| {
                found.store(before + n, Ordering::Relaxed);
                if let Some(w) = &w {
                    w.wake();
                }
            };
            Answer::Page(request, gb::browse(game, &query, &tell))
        });
    }

    /// Shows another list. The one there is now can be gone back to.
    fn go(&mut self, engine: &Engine, waker: Option<rust_glass::Waker>, query: Browse, title: String) {
        self.close();
        self.selection.clear();
        let new = Place { query, title: Some(title), ..Default::default() };
        self.back.push(std::mem::replace(&mut self.place, new));
        self.load(engine, waker, false);
    }

    fn go_back(&mut self, engine: &Engine, waker: Option<rust_glass::Waker>) {
        let Some(place) = self.back.pop() else { return };
        self.close();
        self.selection.clear();
        self.place = place;
        // Answers for the list that is left come to nothing.
        self.request += 1;
        (self.loading, self.error, self.returned) = (false, None, true);
        if self.place.entries.is_empty() {
            self.load(engine, waker, false);
        }
    }

    /// Starts over with the category of this name once the page is shown, or
    /// with a search for it if GameBanana has none.
    pub fn look_for(name: &str) -> Self {
        Self { sought: Some(name.into()), ..Default::default() }
    }

    fn seek(&mut self, game: Game, waker: Option<rust_glass::Waker>, name: String) {
        self.started = true;
        self.loading = true;
        self.request += 1;
        let request = self.request;
        self.run(waker, move || {
            let found = gb::find_category(game, &name);
            Answer::Sought(request, name, found)
        });
    }

    /// Opens the page of one mod out of its tile in `from`. `folder` is the
    /// installed copy it is about, if there are several.
    pub fn open(&mut self, engine: &Engine, id: u64, from: Rect, folder: Option<&Path>) {
        self.close();
        self.origin = from;
        self.wanted = id;
        self.detail_loading = true;
        let library = engine.library();
        let copies = || library.mods.iter().filter(|m| gb_id(&m.url) == Some(id));
        let copy = copies().find(|m| Some(&*m.path) == folder).or_else(|| copies().next());
        self.installed = copy.map(|m| m.path.clone());
        let e = engine.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Answer::Details(id, gb::details(id).map(Box::new)));
            e.wake();
        });
    }

    /// True if the large view was open.
    pub fn close_viewer(&mut self) -> bool {
        std::mem::take(&mut self.viewer)
    }

    /// Closes the page of a mod.
    pub fn close(&mut self) {
        self.details = None;
        self.wanted = 0;
        self.onward = None;
        self.detail_loading = false;
        self.comments = None;
        (self.comments_open, self.comments_loading) = (false, false);
        self.comment_page = 1;
        self.look = Look::default();
        self.viewer = false;
    }

    /// The mod whose page is open, also while that still loads.
    fn current(&self) -> Option<u64> {
        self.details.as_ref().map(|e| e.id).or(self.detail_loading.then_some(self.wanted))
    }

    /// What there is to show of the open mod: all of it, or what the list has
    /// until that is here.
    pub fn at_hand(&self) -> Option<Arc<Entry>> {
        let id = self.current()?;
        self.details.clone().or_else(|| self.place.entries.iter().find(|e| e.id == id).cloned())
    }

    /// New mods of followed authors that were not looked at.
    pub fn news(&self) -> usize {
        self.news
    }

    pub fn is_open(&self) -> bool {
        self.details.is_some() || self.detail_loading
    }

    #[cfg(test)]
    pub fn has_all(&self) -> bool {
        !self.loading && !self.place.more
    }

    /// Shows these instead of asking GameBanana.
    pub fn preload(&mut self, entries: Vec<Entry>, details: Option<Entry>) {
        self.started = true;
        self.place.entries = entries.into_iter().map(Arc::new).collect();
        self.details = details.map(Arc::new);
    }

    /// The same for the characters in the rail.
    pub fn preload_characters<const N: usize>(&mut self, names: [&str; N]) {
        let list = names.into_iter().zip(1..);
        self.characters = list.map(|(name, id)| Category { id, name: name.into(), ..Default::default() }).collect();
    }
}

pub fn short(n: u64) -> String {
    match n {
        0..1000 => n.to_string(),
        1000..1_000_000 => format!("{:.1}k", n as f64 / 1e3),
        _ => format!("{:.1}M", n as f64 / 1e6),
    }
}

pub fn size(bytes: u64) -> String {
    let b = bytes as f64;
    match bytes {
        0..0x10_0000 => format!("{:.0} KB", b / 1024.0),
        0x10_0000..0x4000_0000 => format!("{:.1} MB", b / 1_048_576.0),
        _ => format!("{:.1} GB", b / 1_073_741_824.0),
    }
}

impl Browser {
    /// The authors of the mods found, if their names have what was asked for.
    fn add_makers(&mut self) {
        let text = self.place.query.search.to_lowercase();
        let makers = self.place.entries.iter().filter_map(|e| e.submitter.as_ref());
        let makers = makers.filter(|s| s.name.to_lowercase().contains(&text));
        let new = makers.map(|s| Author { id: s.id, name: s.name.clone(), avatar: s.avatar.clone(), mods: 0 });
        let new = new.collect();
        self.add_authors(new);
    }

    /// The one who is called just as asked for comes first, then who made most.
    fn add_authors(&mut self, new: Vec<Author>) {
        let list = &mut self.place.authors;
        for a in new {
            match list.iter_mut().find(|b| b.id == a.id) {
                Some(b) => b.mods = b.mods.max(a.mods),
                None => list.push(a),
            }
        }
        let text = &self.place.query.search;
        list.sort_by_key(|a| (!fsx::eq_ci(&a.name, text), std::cmp::Reverse(a.mods)));
    }

    fn take_page(&mut self, p: GbPage) {
        let place = &mut self.place;
        let have: HashSet<u64> = place.entries.iter().map(|e| e.id).collect();
        place.entries.extend(p.entries.into_iter().filter(|e| !have.contains(&e.id)).map(Arc::new));
        if place.query.days.is_some() {
            place.query.order.sort(&mut place.entries);
        }
        (place.more, place.query.page, place.reached) = (p.more, p.next, p.reached);
        if !self.place.query.search.is_empty() {
            self.add_makers();
        }
        self.loading = false;
        self.error = p.broken.map(|text| Trouble { text, in_browser: false });
    }
}

impl Shell {
    fn answers(&mut self, waker: Option<&rust_glass::Waker>) {
        while let Ok(a) = self.browser.rx.try_recv() {
            let b = &mut self.browser;
            match a {
                Answer::Page(n, _) if n != b.request => {}
                Answer::Page(_, Ok(p)) => b.take_page(p),
                Answer::Page(_, Err(e)) => self.browse_failed(&e),
                Answer::Authors(game, text, list) => {
                    if self.engine.game() == Some(game) && b.place.query.search == text {
                        b.add_authors(list);
                    }
                }
                Answer::Details(id, ..) if id != b.wanted => {}
                Answer::Details(_, Ok(e)) => {
                    b.detail_loading = false;
                    b.details = Some(Arc::from(e));
                    if let Some(dir) = b.installed.clone() {
                        self.spawn(move |e| e.mark_checked(&dir));
                    }
                }
                Answer::Details(id, Err(e)) => {
                    b.close();
                    self.page_failed(id, &e);
                }
                Answer::News(game, n) => {
                    if self.engine.game() == Some(game) && b.seen == i64::MAX {
                        b.news = n;
                    }
                }
                Answer::Sought(request, name, r) => {
                    let (list, found) = r.unwrap_or_else(|e| {
                        log::warn!("the category {name}: {e}");
                        Default::default()
                    });
                    // Unless something else was chosen meanwhile.
                    if request == b.request {
                        if let Some(c) = found {
                            // One of the rail is marked there.
                            let listed = list.iter().any(|l| l.id == c.id);
                            b.place.query.category = Some(c.id);
                            b.place.title = (!listed).then_some(c.name);
                        } else {
                            b.place.query.search = name.clone();
                            b.place.text = name;
                        }
                        b.load(&self.engine, waker.cloned(), false);
                    }
                    b.characters = list;
                }
                Answer::Characters(Ok(list)) => b.characters = list,
                Answer::Characters(Err(e)) => log::warn!("characters: {e}"),
                Answer::Comments(id, _) | Answer::Replies(id, ..) if id != b.wanted => {}
                Answer::Replies(_, id, r) => {
                    let list = b.comments.as_mut().map(|c| &mut c.0[..]).unwrap_or_default();
                    let Some(c) = Comment::find(list, id) else { continue };
                    c.replies = match r {
                        Ok(list) => Replies::Here(list),
                        Err(e) => {
                            self.engine.notify(NoticeKind::Error, self.engine.explain(&e));
                            Replies::Unknown
                        }
                    };
                }
                Answer::Comments(_, r) => {
                    b.comments_loading = false;
                    match r {
                        Ok((list, more)) => {
                            let c = b.comments.get_or_insert_default();
                            c.0.extend(list);
                            c.1 = more;
                            b.comment_page += 1;
                        }
                        Err(e) => {
                            // Closed, so opening it tries again.
                            b.comments_open = false;
                            self.engine.notify(NoticeKind::Error, self.engine.explain(&e));
                        }
                    }
                }
            }
        }
    }

    fn browse_failed(&mut self, e: &Error) {
        let trouble = Trouble { text: self.engine.explain(e), in_browser: matches!(e, Error::Refused(_)) };
        (self.browser.loading, self.browser.error) = (false, Some(trouble));
    }

    /// The page of a mod cannot be shown here.
    pub fn page_failed(&mut self, id: u64, e: &Error) {
        let text = self.engine.explain(e);
        if !matches!(e, Error::Refused(_)) {
            self.engine.notify(NoticeKind::Error, text);
            return;
        }
        let lang = self.lang.clone();
        self.confirm("GameBanana", text, lang.get("common.open_in_browser"), move |s| {
            s.engine.report(flairx_core::platform::open(&format!("https://gamebanana.com/mods/{id}")));
        });
    }

    pub fn show_author(&mut self, id: u64, name: String, waker: Option<rust_glass::Waker>) {
        self.browser.go(&self.engine, waker, Browse { author: Some(id), page: 1, ..Default::default() }, name);
    }

    // ---- Authors the user follows ----

    pub fn follows(&self, id: u64) -> bool {
        self.settings.followed_authors.iter().any(|a| a.id == id)
    }

    pub fn follow(&mut self, a: &Author, on: bool) {
        self.engine.follow_author(a.id, on.then(|| a.clone()));
    }

    /// The key for that, wherever an author is.
    pub fn follow_key(&mut self, ui: &mut Ui, a: &Author) {
        let on = self.follows(a.id);
        let about = self.lang.get(if on { "browse.unfollow" } else { "browse.follow" }).to_owned();
        if ui.add(Button::icon_only(Icon::Bell).selected(on)).on_hover_text(ui, &about).clicked {
            self.follow(a, !on);
        }
    }

    fn look_for_news(&self, game: Game, waker: Option<rust_glass::Waker>) {
        let followed: Vec<u64> = self.settings.followed_authors.iter().map(|a| a.id).collect();
        let Some(seen) = self.settings.followed_seen.get(game.tag()).copied().filter(|_| !followed.is_empty()) else {
            return;
        };
        self.browser.run(waker, move || {
            let page = gb::browse(game, &Browse { followed, page: 1, ..Default::default() }, &|_| {});
            let page = page.inspect_err(|e| log::warn!("followed authors: {e}")).unwrap_or_default();
            Answer::News(game, page.entries.iter().filter(|e| e.changed() > seen).count())
        });
    }

    /// Their mods, the newest first.
    fn show_followed(&mut self, waker: Option<rust_glass::Waker>) {
        let Some(tag) = self.settings.game().map(Game::tag) else { return };
        let now = chrono::Utc::now().timestamp();
        let b = &mut self.browser;
        b.close();
        b.back.clear();
        b.news = 0;
        // What is new stays marked until the next start or game.
        if b.seen == i64::MAX {
            b.seen = self.settings.followed_seen.get(tag).copied().unwrap_or(now);
        }
        b.place = Place { followed: true, ..Default::default() };
        b.load(&self.engine, waker, false);
        self.engine.edit(|s| {
            s.followed_seen.insert(tag.into(), now);
        });
    }

    pub fn show_category(&mut self, id: u64, name: String, waker: Option<rust_glass::Waker>) {
        self.browser.go(&self.engine, waker, Browse { category: Some(id), page: 1, ..Default::default() }, name);
    }

    fn search_gamebanana(&mut self, waker: Option<rust_glass::Waker>) {
        let text = self.browser.place.text.trim().to_owned();
        let id = gb::parse_url(&text).map(|(_, id)| id).or_else(|| text.parse().ok().filter(|n| *n > 1000));
        if let Some(id) = id {
            self.browser.open(&self.engine, id, Rect::NOTHING, None);
        } else {
            let place = &mut self.browser.place;
            if place.query.author.take().is_some() || std::mem::take(&mut place.followed) {
                place.query.followed.clear();
                place.title = None;
            }
            place.query.search = text;
            self.browser.load(&self.engine, waker, false);
        }
    }

    pub fn browse_page(&mut self, ctx: &mut Context, area: Rect) {
        let waker = ctx.waker();
        self.answers(waker.as_ref());
        if !self.browser.started {
            let sought = self.browser.sought.take();
            if let Some(game) = self.engine.game() {
                self.look_for_news(game, waker.clone());
                if let Some(name) = sought {
                    self.browser.seek(game, waker, name);
                } else {
                    self.browser.load(&self.engine, waker.clone(), false);
                    self.browser.run(waker, move || Answer::Characters(gb::characters(game)));
                }
            }
        }
        if self.browser.onward.is_some() && !self.browser.loading {
            let from = self.browser.onward.take();
            if from == self.browser.current() && self.browser.error.is_none() {
                self.browse_step(true, ctx.waker());
            }
        }
        let main = tiles_area(area);
        region(ctx, "gb", main, |ui| {
            // Between the tiles a click ends the selection.
            let page = ui.interact(Id::new("gb page"), main, Sense::Click);
            if c::empty_click(ui.ctx, &page) {
                self.browser.selection.clear();
            }
            self.results(ui);
        });
        let (origin, open) = (self.browser.origin, self.browser.is_open());
        let way = stage::page(ctx, "gb-detail", area, origin, open, |ui, pictures, side| {
            let way = ui.in_rect("side", side, |ui| self.browse_detail(ui));
            self.entry_pictures(ui, pictures);
            way
        });
        match way.flatten() {
            Some(Way::Close) => self.browser.close(),
            Some(Way::Go(next)) => self.browse_step(next, ctx.waker()),
            None => {}
        }
        if let Some(e) = self.browser.details.clone() {
            let (images, pics, b) = (e.images(), &mut self.pics, &mut self.browser);
            stage::viewer(ctx, &mut b.viewer, images.len(), &mut b.look, &mut |ctx, n, max| remote(pics, ctx, &images[n], max));
        }
        self.bar(ctx, |s, ui, r| s.browse_bar(ui, r));
    }

    /// The mods that are shown.
    fn found(&self) -> Vec<Arc<Entry>> {
        self.browser.place.entries.iter().filter(|e| !self.is_blocked(e)).cloned().collect()
    }

    /// Whether the list has a mod before and after the open one. `None` if
    /// that is not in it, as when it was opened from the library.
    pub fn beside(&self) -> Option<(bool, bool)> {
        let (list, b) = (self.found(), &self.browser);
        let at = list.iter().position(|e| Some(e.id) == b.current())?;
        // The list is a circle once all of it is here.
        let round = list.len() > 1 && !b.place.more;
        let last = at + 1 == list.len();
        Some((at > 0 || round, !last || round || b.place.more && b.onward.is_none()))
    }

    /// Opens the page of the mod after or before the open one. Near the end
    /// more of the list is loaded, and at the end it is waited for.
    fn browse_step(&mut self, next: bool, waker: Option<rust_glass::Waker>) {
        /// So many mods before the end.
        const NEAR: usize = 4;
        let list = self.found();
        let Some(at) = list.iter().position(|e| Some(e.id) == self.browser.current()) else { return };
        let (n, b) = (list.len(), &mut self.browser);
        if next && at + 1 == n && b.place.more {
            b.onward = Some(list[at].id);
            if !b.loading {
                b.load(&self.engine, waker, true);
            }
            return;
        }
        let to = if next { (at + 1) % n } else { (at + n - 1) % n };
        // It closes to wherever its tile is, if that can be seen.
        b.open(&self.engine, list[to].id, Rect::NOTHING, None);
        // A time range moves what is there, so that waits for the end.
        if next && to + NEAR >= n && b.place.more && !b.loading && b.error.is_none() && b.place.reached.is_none() {
            b.load(&self.engine, waker, true);
        }
    }

    pub fn select_all_found(&mut self) {
        if !self.browser.is_open() {
            let keys: Vec<String> = self.found().iter().map(|e| e.id.to_string()).collect();
            self.browser.selection.all(keys.into_iter());
        }
    }

    /// Takes a click on a mod if it selects, as in the library.
    fn select_found(&mut self, ctx: &Context, e: &Entry) -> bool {
        let held = ctx.input.modifiers;
        if held.command || held.shift {
            let keys: Vec<String> = self.found().iter().map(|e| e.id.to_string()).collect();
            self.browser.selection.click(e.id.to_string(), held, keys.into_iter());
            return true;
        }
        self.browser.selection.clear();
        false
    }

    fn install_selected(&mut self) {
        let mut list = self.found();
        list.retain(|e| self.browser.selection.has_key(&e.id.to_string()));
        self.install_mods(&list);
    }

    /// Takes the place of the bar while something is selected.
    fn found_bar(&mut self, ui: &mut Ui, r: Rect) {
        let lang = self.lang.clone();
        let get = lang.get("common.download_and_install");
        let wide = ui.ctx.measure(get, 13.5, Weight::Medium).x + 58.0;
        let keys = wide + 50.0;
        let left = Rect { min: r.min, max: vec2(r.max.x - keys - 12.0, r.max.y) };
        c::headline(ui, left, lang.get("common.selected"), Some(self.browser.selection.len()));
        let right = Rect { min: vec2(r.max.x - keys, r.min.y + 6.0), max: r.max - vec2(0.0, 6.0) };
        ui.row_in_rect("found", right, |ui| {
            ui.spacing = 8.0;
            if ui.add(Button::new(get).icon(Icon::Download).width(wide).prominent()).clicked() {
                self.install_selected();
            }
            if ui.icon_button(Icon::Close).on_hover_text(ui, lang.get("common.select_none")).clicked {
                self.browser.selection.clear();
            }
        });
    }

    fn browse_bar(&mut self, ui: &mut Ui, r: Rect) {
        if !self.browser.selection.is_empty() && !self.browser.is_open() {
            self.found_bar(ui, r);
            return;
        }
        let lang = self.lang.clone();
        let waker = ui.ctx.waker();
        let filtered = self.is_filtered();
        let icon = if filtered { Icon::Filter } else { Icon::Sliders };
        let options = Options::new(ui, lang.get("common.options"), icon, r.width());
        let search = (r.width() * 0.40).clamp(200.0, 420.0);
        let keys = search + 8.0 + options.width;
        let mut left = Rect { min: r.min, max: vec2(r.max.x - keys - 14.0, r.max.y) };
        if !self.browser.back.is_empty() {
            let key = Rect { min: left.min + vec2(0.0, 7.0), max: vec2(left.min.x + 40.0, left.max.y) };
            if ui.in_rect("back", key, |ui| ui.icon_button(Icon::ChevronLeft)).clicked() {
                self.browser.go_back(&self.engine, waker.clone());
            }
            left.min.x += 50.0;
        }
        // The page of an author has the key to follow him.
        let author = self.browser.place.query.author;
        let author = author.and_then(|id| self.browser.place.entries.iter().filter_map(|e| author_of(e)).find(|a| a.id == id));
        if let Some(a) = &author {
            let key = Rect { min: vec2(left.max.x - 40.0, left.min.y + 7.0), max: left.max };
            ui.in_rect("follow", key, |ui| self.follow_key(ui, a));
            left.max.x -= 50.0;
        }
        let title = self.browse_title();
        c::headline(ui, left, &title, None);
        let right = Rect { min: vec2(r.max.x - keys, r.min.y + 6.0), max: r.max - vec2(0.0, 6.0) };
        ui.row_in_rect("search", right, |ui| {
            ui.spacing = 8.0;
            let hint = lang.get("browse.search");
            let edit = ui.add(TextEdit::new(&mut self.browser.place.text).hint(hint).search().width(search));
            self.find = Some(edit.id);
            if edit.focused && ui.ctx.input.key(Key::Enter) {
                self.search_gamebanana(waker.clone());
            }
            self.filters(ui, options);
        });
    }

    /// The category of all characters.
    fn skins(&self) -> Option<u64> {
        self.settings.game().map(|g| u64::from(g.gamebanana().1))
    }

    fn browse_title(&self) -> String {
        let place = &self.browser.place;
        let character = self.browser.characters.iter().find(|c| Some(c.id) == place.query.category);
        if let Some(name) = place.title.as_ref().or(character.map(|c| &c.name)) {
            return name.clone();
        }
        if place.followed {
            return self.lang.get("browse.followed").to_owned();
        }
        let key = if place.query.category.is_some() { "browse.filter_character_skins" } else { "common.all_mods" };
        self.lang.get(key).to_owned()
    }

    /// Whether only some of the mods are shown, or in another order.
    fn is_filtered(&self) -> bool {
        let query = &self.browser.place.query;
        self.settings.hide_installed_mods || query.can_sort() && (query.order != GbOrder::ALL[0] || query.days.is_some())
    }

    /// Size of the tiles, order and age, in a menu like that of the library.
    fn filters(&mut self, ui: &mut Ui, button: Options) {
        let lang = self.lang.clone();
        let query = self.browser.place.query.clone();
        let mut new = query.clone();
        let sorts = query.can_sort();
        // GameBanana sorts skins only. From the list of all mods an order
        // leads there, and says so.
        let offers = !self.browser.place.followed && (sorts || query == Browse { page: query.page, ..Default::default() });
        let mut again = false;
        button.show(ui, 300.0, |ui, m| {
            if let Some(size) = c::tile_size(ui, lang.get("common.tile_size"), self.settings.browse_tile_size, SIZES) {
                self.set_found_size(ui.ctx, size);
            }
            m.split(ui);
            if offers {
                if !sorts {
                    c::group_label(ui, lang.get("browse.filter_character_skins"));
                }
                let at = GbOrder::ALL.iter().position(|o| *o == query.order).filter(|_| sorts);
                let now = at.map_or("browse.sort", |i| ORDERS[i]);
                m.sub(ui, Icon::List, lang.get(now), |ui, m| {
                    for (order, key) in GbOrder::ALL.into_iter().zip(ORDERS) {
                        if m.choice(ui, lang.get(key), sorts && query.order == order) {
                            new.order = order;
                            new.category = new.category.or(self.skins());
                        }
                    }
                });
                let now = RANGES.iter().find(|(days, _)| *days == query.days).map_or("browse.any_time", |r| r.1);
                m.sub(ui, Icon::Clock, lang.get(now), |ui, m| {
                    for (days, key) in RANGES {
                        if (sorts || days.is_some()) && m.choice(ui, lang.get(key), sorts && query.days == days) {
                            new.days = days;
                            new.category = new.category.or(self.skins());
                        }
                    }
                });
                m.split(ui);
            }
            if m.switch(ui, lang.get("browse.hide_installed"), self.settings.hide_installed_mods) {
                self.engine.edit(|s| s.hide_installed_mods ^= true);
            }
            again = m.item(ui, Icon::Refresh, lang.get("browse.refresh"));
        });
        if again {
            self.browser.load(&self.engine, ui.ctx.waker(), false);
            return;
        }
        if new == query {
            return;
        }
        let same_mods = new.days.is_some() && new == Browse { order: new.order, ..query };
        let place = &mut self.browser.place;
        place.query = new;
        if same_mods && !self.browser.loading {
            place.query.order.sort(&mut place.entries);
            return;
        }
        self.browser.load(&self.engine, ui.ctx.waker(), false);
    }

    /// Shows the new size at once and saves it when nothing is held.
    fn set_found_size(&mut self, ctx: &Context, size: i32) {
        let mut s = (*self.settings).clone();
        s.browse_tile_size = size.clamp(SIZES.0, SIZES.1);
        self.take_settings(ctx, s);
    }

    /// Characters in the rail, each with the picture and the number of mods it
    /// has in the library. The list is long, so it has a search of its own.
    pub fn characters(&mut self, ui: &mut Ui) {
        let lang = self.lang.clone();
        ui.search_field(&mut self.browser.filter, lang.get("common.search"));
        ui.space(6.0);
        let b = &self.browser;
        let query = &b.place.query;
        let followed = b.place.followed;
        let listed = query.author.is_none() && !followed;
        let current = query.category.filter(|_| listed);
        let needle = b.filter.trim().to_lowercase();
        let shown: Vec<Category> =
            b.characters.iter().filter(|c| c.name.to_lowercase().contains(&needle)).cloned().collect();
        let mut picked = None;
        let scopes = [(Icon::Grid, "common.all_mods", None), (Icon::User, "browse.filter_character_skins", self.skins())];
        for (icon, key, category) in scopes {
            let row = Row::new(Lead::Icon(icon), lang.get(key)).selected(CHARACTERS, listed && current == category);
            if row.show(ui).0.clicked {
                picked = Some(category);
            }
        }
        let mut row = Row::new(Lead::Icon(Icon::Bell), lang.get("browse.followed")).selected(CHARACTERS, followed);
        if b.news() > 0 {
            row = row.count(b.news());
        }
        let mut news = row.show(ui).0.clicked;
        ui.space(6.0);
        let mine = self.library.clone();
        let height = ui.available_height().max(60.0);
        let scroll = ScrollArea::new().id(CHARACTERS).height(height).fade(8.0, 14.0);
        scroll.show_rows(ui, ROW, shown.len(), |ui, rows| {
            for c in &shown[rows] {
                let here = mine.categories.iter().find(|m| fsx::eq_ci(&m.name, &c.name));
                let picture = match (here.and_then(|m| m.icon.as_ref()), &c.icon) {
                    (Some(file), _) => self.pics.file(ui.ctx, file, 64),
                    (None, Some(url)) => self.pics.url(ui.ctx, url, 64),
                    _ => None,
                };
                let lead = if picture.is_some() { Lead::Picture(picture) } else { Lead::Icon(Icon::User) };
                let mut row = Row::new(lead, &c.name).selected(CHARACTERS, current == Some(c.id));
                if let Some(n) = here.map(|m| m.count).filter(|n| *n > 0) {
                    row = row.count(n);
                }
                if row.show(ui).0.clicked {
                    picked = Some(Some(c.id));
                }
            }
        });
        if std::mem::take(&mut news) {
            self.show_followed(ui.ctx.waker());
        }
        if let Some(category) = picked {
            let waker = ui.ctx.waker();
            let b = &mut self.browser;
            b.close();
            if current != category || !listed {
                b.back.clear();
                b.place.followed = false;
                b.place.query.followed.clear();
                (b.place.query.category, b.place.query.author, b.place.title) = (category, None, None);
                b.load(&self.engine, waker, false);
            }
        }
    }

    /// Hidden by the settings. A mod that is installed from its open page
    /// stays until that is left, so the way to those beside it does, too.
    fn is_blocked(&self, e: &Entry) -> bool {
        let here = self.settings.hide_installed_mods && self.installed.contains(&e.id);
        self.settings.blocks(e) || here && self.browser.current() != Some(e.id)
    }

    fn results(&mut self, ui: &mut Ui) {
        let list = self.found();
        let hidden = self.browser.place.entries.len() - list.len();
        let blocked = &self.settings.game_banana_blacklisted_authors;
        let authors: Vec<Author> =
            self.browser.place.authors.iter().filter(|a| !fsx::contains_ci(blocked, &a.name)).cloned().collect();
        let authors = if self.browser.place.followed { self.settings.followed_authors.clone() } else { authors };
        let waiting = self.browser.loading || self.browser.place.more;
        if list.is_empty() && authors.is_empty() && hidden == 0 && (self.browser.error.is_some() || !waiting) {
            self.no_results(ui);
            return;
        }
        let wheel = ui.ctx.input.scroll.y;
        if ui.ctx.input.modifiers.command && wheel != 0.0 && ui.ctx.pointer_on(ui.layer) {
            ui.ctx.input.scroll.y = 0.0;
            self.set_found_size(ui.ctx, self.settings.browse_tile_size + if wheel > 0.0 { 20 } else { -20 });
        }
        let want = self.settings.browse_tile_size.clamp(SIZES.0, SIZES.1) as f32;
        let grid = Grid::new(ui.available_width(), want, 0.74);
        let mut next = false;
        if std::mem::take(&mut self.browser.returned) {
            set_scroll_offset(ui, SCROLL, self.browser.place.scroll);
        }
        page_scroll(SCROLL).show(ui, |ui| {
            if !authors.is_empty() {
                self.found_authors(ui, &authors);
                if !list.is_empty() {
                    ui.space(14.0);
                    c::group_label(ui, self.lang.get("browse.mods"));
                    ui.space(6.0);
                }
            }
            let mut places = grid.visible(ui, list.len());
            c::before_tiles(ui, &mut places, c::ZOOM);
            for (i, r) in places {
                self.result(ui, r, &list[i]);
            }
            if hidden > 0 {
                let dim = ui.surface.secondary_color();
                let text = self.lang.format("browse.hidden", &[&hidden]);
                ui.horizontal_centered(|ui| ui.styled_text(&text, TextStyle::new(12.5), dim));
            }
            next = self.results_end(ui);
        });
        self.browser.place.scroll = scroll_offset(ui, SCROLL);
        if next {
            let waker = ui.ctx.waker();
            self.browser.load(&self.engine, waker, true);
        }
    }

    /// The authors a search found, with the way to all their mods.
    fn found_authors(&mut self, ui: &mut Ui, authors: &[Author]) {
        const HEIGHT: f32 = ROW + 12.0;
        c::group_label(ui, self.lang.get("browse.authors"));
        let top = ui.next_pos();
        let grid = Grid::new(ui.available_width(), 250.0, 0.0);
        let (mut clicked, mut starred) = (None, None);
        for (i, a) in authors.iter().enumerate() {
            let line = (i / grid.columns()) as f32 * (HEIGHT + 8.0);
            let at = grid.place(i % grid.columns()).translate(top + vec2(0.0, line));
            let card = Rect::from_min_size(at.min, vec2(at.width(), HEIGHT));
            let fill = ui.surface.fill_color();
            ui.painter().fill(card, design::CORNER, fill);
            let picture = a.avatar.as_ref().and_then(|url| self.pics.url(ui.ctx, url, 64));
            ui.in_rect(("author", a.id), card.shrink(6.0), |ui| {
                let row = Row::new(Lead::Picture(picture), &a.name);
                let row = if a.mods > 0 { row.count(a.mods) } else { row };
                let on = self.follows(a.id);
                let (hit, star) = row.bell(on).show(ui);
                if star {
                    starred = Some((a, !on));
                } else if hit.clicked {
                    clicked = Some(a);
                }
                let key = if on { "browse.unfollow" } else { "browse.follow" };
                c::menu(ui.ctx, &hit, 240.0, |ui, m| {
                    if m.item(ui, Icon::Bell, self.lang.get(key)) {
                        starred = Some((a, !on));
                    }
                });
            });
        }
        ui.allocate(vec2(0.0, authors.len().div_ceil(grid.columns()) as f32 * (HEIGHT + 8.0)));
        if let Some((a, on)) = starred {
            self.follow(a, on);
        }
        if let Some(a) = clicked {
            self.show_author(a.id, a.name.clone(), ui.ctx.waker());
        }
    }

    /// What is below the last mod. True to load on.
    fn results_end(&mut self, ui: &mut Ui) -> bool {
        let lang = self.lang.clone();
        let b = &self.browser;
        let dim = ui.surface.secondary_color();
        if b.loading {
            ui.horizontal_centered(|ui| ui.spinner());
            if b.place.query.days.is_some() {
                let text = lang.format("browse.found", &[&b.found.load(Ordering::Relaxed)]);
                ui.horizontal_centered(|ui| ui.styled_text(&text, TextStyle::new(12.5), dim));
            }
            return false;
        }
        if !b.place.more {
            return false;
        }
        if let Some(day) = b.place.reached.and_then(modjson::unix_date) {
            let text = lang.format("browse.reached", &[&day]);
            ui.horizontal_centered(|ui| ui.styled_text(&text, TextStyle::new(12.5), dim));
        }
        if let Some(e) = &b.error {
            ui.horizontal_centered(|ui| ui.styled_text(&e.text, TextStyle::new(12.5), dim));
        }
        let r = ui.horizontal_centered(|ui| ui.add(Button::new(lang.get("browse.load_more"))));
        // Coming near the end loads on, but not again and again when that
        // failed, and not in a time range, where it moves what is there.
        r.clicked || b.error.is_none() && b.place.reached.is_none() && r.rect.min.y < ui.clip.max.y + 300.0
    }

    fn no_results(&mut self, ui: &mut Ui) {
        let lang = self.lang.clone();
        ui.space(BELOW + ui.available_height() * 0.18);
        if self.browser.place.followed && self.settings.followed_authors.is_empty() {
            c::empty(ui, Icon::Bell, lang.get("browse.followed_none"));
            return;
        }
        let Some(e) = &self.browser.error else {
            let any = self.browser.place.query.search.is_empty();
            let key = if any { "browse.no_mods_found" } else { "browse.no_mods_match_search" };
            c::empty(ui, Icon::Search, lang.get(key));
            return;
        };
        c::empty(ui, Icon::Warning, &format!("{}\n{}", lang.get("errors.connection"), e.text));
        let in_browser = e.in_browser;
        let (mut again, mut leave) = (false, false);
        ui.horizontal_centered(|ui| {
            ui.spacing = 8.0;
            again = ui.add(Button::new(lang.get("common.retry")).prominent()).clicked();
            leave = in_browser && ui.add(Button::new(lang.get("common.open_in_browser"))).clicked();
        });
        if leave {
            self.engine.report(flairx_core::platform::open("https://gamebanana.com/"));
        } else if again {
            let (waker, next) = (ui.ctx.waker(), self.browser.place.query.page > 1);
            self.browser.load(&self.engine, waker, next);
        }
    }

    fn result(&mut self, ui: &mut Ui, r: Rect, e: &Arc<Entry>) {
        let lang = self.lang.clone();
        let hide = self.settings.blur_nsfw_thumbnails && e.is_nsfw();
        let picture = e.images().first().filter(|_| !hide).and_then(|i| self.pics.url(ui.ctx, &i.tile(), 530));
        let mut marks = vec![];
        if self.installed.contains(&e.id) {
            marks.push((Icon::Check, design::GOOD));
        }
        if self.browser.place.followed && e.changed() > self.browser.seen {
            marks.push((Icon::Bell, design::NEW));
        }
        if e.is_nsfw() {
            marks.push((Icon::EyeOff, Color::black(0.5)));
        }
        let stats = stats(e);
        let installed = self.installed.contains(&e.id);
        let get = if installed { "browse.download_and_update" } else { "common.download_and_install" };
        // The one thing to do from here; the rest is in the menu.
        let drops = [(Icon::Download, lang.get(get), Some(design::GET))];
        let view = TileView {
            picture,
            title: &e.name,
            note: e.author(),
            marks,
            hide_picture: hide,
            selected: self.browser.selection.has_key(&e.id.to_string()),
            stats: &stats,
            drops: &drops,
            ..Default::default()
        };
        let (hit, clicks) = c::tile(ui, Id::new(("gb", e.id)), r, &view);
        if self.browser.current() == Some(e.id) {
            // Where the open page goes back to.
            self.browser.origin = r;
        }
        if clicks.drop.is_some() {
            self.install(e.id, &e.name, None);
        } else if clicks.open && !self.select_found(ui.ctx, e) {
            ui.ctx.morph(cover_key(e.id), Id::new("grid"), r);
            self.browser.open(&self.engine, e.id, r, None);
        }
        let selection = &self.browser.selection;
        if selection.len() > 1 && selection.has_key(&e.id.to_string()) {
            let title = format!("{}: {}", lang.get("common.selected"), selection.len());
            c::menu(ui.ctx, &hit, 260.0, |ui, m| {
                c::group_label(ui, &title);
                if m.item(ui, Icon::Download, lang.get("common.download_and_install")) {
                    self.install_selected();
                }
                if m.item(ui, Icon::Close, lang.get("common.select_none")) {
                    self.browser.selection.clear();
                }
            });
            return;
        }
        c::menu(ui.ctx, &hit, 260.0, |ui, m| {
            if m.item(ui, Icon::Download, lang.get(get)) {
                self.install(e.id, &e.name, None);
            }
            if m.item(ui, Icon::External, lang.get("common.open_in_browser")) {
                self.engine.report(flairx_core::platform::open(&e.address()));
            }
            if m.item(ui, Icon::Copy, lang.get("common.copy_name")) {
                ui.ctx.copy_text(e.name.clone());
            }
            m.split(ui);
            if let Some(a) = author_of(e) {
                let on = self.follows(a.id);
                if m.item(ui, Icon::Bell, lang.get(if on { "browse.unfollow" } else { "browse.follow" })) {
                    self.follow(&a, !on);
                }
            }
            if m.item(ui, Icon::EyeOff, lang.get("browse.block_author")) {
                let a = e.author().to_owned();
                self.engine.edit(|s| {
                    s.followed_authors.retain(|b| !fsx::eq_ci(&b.name, &a));
                    s.game_banana_blacklisted_authors.push(a);
                });
            }
            if m.item(ui, Icon::EyeOff, lang.get("browse.block_name")) {
                let name = e.name.trim().to_owned();
                self.engine.edit(|s| s.game_banana_blacklisted_tags.push(name));
            }
        });
    }
}

pub fn author_of(e: &Entry) -> Option<Author> {
    let s = e.submitter.as_ref().filter(|s| s.id > 0)?;
    Some(Author { id: s.id, name: s.name.clone(), avatar: s.avatar.clone(), mods: 0 })
}

/// The picture of a mod, which flies from its tile onto the stage.
pub fn cover_key(id: u64) -> Id {
    Id::new(("gb cover", id))
}

/// Likes, and downloads where the list has them, or else views.
pub fn stats(e: &Entry) -> [(Icon, String); 2] {
    let second = if e.downloads > 0 { (Icon::Download, e.downloads) } else { (Icon::Eye, e.views) };
    [(Icon::Heart, e.likes), second].map(|(i, n)| (i, short(n)))
}
