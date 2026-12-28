//! The bar over the pages. It is the title bar too: it moves the window and
//! carries its buttons, and the page scrolls by beneath it.

use flairx_core::Engine;
use flairx_core::queue::{Job, JobState};
use rust_glass::prelude::*;

use crate::components::{self as c, WINDOW_BUTTONS};
use crate::design::{self, BAR, CORNER, GAP, PAD};
use crate::shell::Shell;

/// Where pages start below the bar.
pub const BELOW: f32 = GAP + BAR + GAP;

const KEY: f32 = 38.0;

impl Shell {
    /// Draws the bar with what `f` puts into the rectangle it gets.
    pub fn bar(&mut self, ctx: &mut Context, f: impl FnOnce(&mut Self, &mut Ui, Rect)) {
        let lang = self.lang.clone();
        let left = self.rail_width();
        let r = rect(left + GAP, GAP, ctx.screen.max.x - left - 2.0 * GAP, BAR);
        Panel::new("bar", r).corner(Corner::Circular(CORNER * 1.5)).padding(0.0).show(ctx, |ui| {
            let (layer, id) = (ui.layer, ui.make_id("title"));
            // Also the strip above the bar.
            c::drag_window(ui.ctx, layer, id, Rect { min: vec2(left, 0.0), max: vec2(ui.ctx.screen.max.x, r.max.y) });
            let buttons = Rect { min: vec2(r.max.x - WINDOW_BUTTONS - 4.0, r.min.y), max: vec2(r.max.x - 4.0, r.max.y) };
            c::window_buttons(ui, buttons, &[lang.get("common.minimize"), lang.get("common.maximize"), lang.get("common.close")]);
            let x = buttons.min.x - 5.0;
            let dark = ui.ctx.theme.dark;
            design::groove(&mut ui.painter(), vec2(x, r.min.y + 13.0), vec2(x, r.max.y - 13.0), dark);
            let queue = Rect::from_center_size(vec2(x - 8.0 - KEY * 0.5, r.center().y), Vec2::splat(KEY));
            // All of the height takes the click, as with the buttons beside it.
            let queue = queue.expand2(vec2(5.0, (BAR - KEY) * 0.5));
            ui.in_rect("queue", queue, |ui| self.queue_key(ui));
            let room = Rect { min: vec2(r.min.x + PAD, r.min.y), max: vec2(queue.min.x - 6.0, r.max.y) };
            f(self, ui, room);
        });
    }

    /// Only the buttons of the window, while there is no game to work on.
    pub fn window_bar(&mut self, ctx: &mut Context) {
        let lang = self.lang.clone();
        let (right, w) = (ctx.screen.max.x - GAP, WINDOW_BUTTONS + 8.0);
        let r = rect(right - w, GAP, w, BAR);
        Panel::new("window", r).corner(Corner::Circular(CORNER * 1.5)).padding(0.0).show(ctx, |ui| {
            let (layer, id) = (ui.layer, ui.make_id("title"));
            c::drag_window(ui.ctx, layer, id, Rect { min: Vec2::ZERO, max: vec2(ui.ctx.screen.max.x, r.max.y) });
            let names = [lang.get("common.minimize"), lang.get("common.maximize"), lang.get("common.close")];
            c::window_buttons(ui, Rect { min: r.min + vec2(4.0, 0.0), max: r.max - vec2(4.0, 0.0) }, &names);
        });
    }

    /// Opens the queue. While it works, a ring around it shows how far it is.
    fn queue_key(&mut self, ui: &mut Ui) {
        let jobs = self.engine.queue().jobs();
        let open = jobs.iter().filter(|j| matches!(j.state, JobState::Queued | JobState::Running)).count();
        let whole = ui.available();
        let id = ui.make_id("queue key");
        let r = Response { rect: Rect::from_center_size(whole.center(), Vec2::splat(KEY)), ..ui.interact(id, whole, Sense::Click) };
        ui.ctx.focusable(r.id);
        let hover = ui.ctx.animate_bool(r.id.with("hover"), r.hovered || self.queue_open, Tuning::SNAP);
        let fill = ui.surface.strong_fill_color();
        ui.painter().fill(r.rect.shrink(2.0), CORNER, fill.fade(hover));
        let color = ui.surface.text_color();
        if self.crop.aside && self.engine.crop_request().is_some() {
            // It waits for the user, who put the question aside.
            ui.painter().icon(r.rect.center(), 18.0, Icon::Photo, design::WARN);
        } else if open == 0 {
            ui.painter().icon(r.rect.center(), 18.0, Icon::List, color);
        } else {
            let ring = r.rect.shrink(4.0);
            let accent = ui.ctx.theme.accent.lerp(Color::WHITE, 0.3 * ui.surface.darkness());
            ui.in_rect("ring", ring, |ui| match progress(&jobs) {
                Some(p) => drop(ui.add(Gauge::new(p, "").size(ring.width()).thickness(3.0).tint(accent))),
                None => drop(ui.add(Spinner::new().size(ring.width()))),
            });
            let n = ui.layout_text(&open.to_string(), &TextStyle::new(11.5).weight(Weight::Bold));
            ui.painter().text_centered(r.rect, &n, color, 1.0);
            // The ring lies above the key, and would take its clicks.
            ui.interact(id, whole, Sense::Click);
        }
        ui.focus_ring(r.id, r.rect, CORNER);
        let label = self.lang.get("queue.title");
        if let Some(n) = ui.access(r.id, rust_glass::accessibility::Role::Button, r.rect) {
            n.label(label);
        }
        if r.on_hover_text(ui, label).clicked() {
            self.queue_open ^= true;
        }
    }

    /// The queue floats, so it can be put aside while it works.
    pub fn queue_window(&mut self, ctx: &mut Context) {
        let lang = self.lang.clone();
        let engine = self.engine.clone();
        let at = vec2(ctx.screen.max.x - 400.0 - 2.0 * GAP, BELOW + GAP);
        Window::new(lang.get("queue.title")).pos(at).width(400.0).open(&mut self.queue_open).show(ctx, |ui| {
            if queue_list(ui, &engine) {
                self.crop.aside = false;
            }
        });
    }
}

fn is_open(j: &Job) -> bool {
    matches!(j.state, JobState::Queued | JobState::Running)
}

/// What the dots of a job offer.
#[derive(Clone, Copy)]
enum Act {
    Stop,
    First,
    Start,
    Retry,
    Remove,
}

/// Diameter of the dots of a job, and of the drops they part into.
const DOT: f32 = 32.0;

/// How far the running jobs are; `None` while nobody knows.
fn progress(jobs: &[Job]) -> Option<f32> {
    let known: Vec<f32> = jobs.iter().filter(|j| j.state == JobState::Running).filter_map(|j| j.progress).collect();
    (!known.is_empty()).then(|| known.iter().sum::<f32>() / known.len() as f32)
}

/// Running first, then waiting ones, which can be dragged into another
/// order, then finished ones. True to show the question a job waits with.
fn queue_list(ui: &mut Ui, engine: &Engine) -> bool {
    let lang = engine.lang();
    let queue = engine.queue();
    let mut jobs = queue.jobs();
    if jobs.is_empty() {
        ui.secondary(lang.get("queue.empty"));
        return false;
    }
    let mut waiting: Vec<u64> = jobs.iter().filter(|j| j.state == JobState::Queued).map(|j| j.id).collect();
    jobs.sort_by_key(|j| match j.state {
        JobState::Running => 0,
        JobState::Failed(_) => 1,
        _ => 2,
    });
    let asking = engine.crop_request().map(|r| r.job);
    let (mut answers, mut top) = (false, None);
    let first = waiting.first().copied();
    let height = (jobs.len() as f32 * 66.0).min((ui.ctx.screen.height() - 260.0).clamp(140.0, 460.0));
    ScrollArea::new().id("jobs").height(height).fade(4.0, 8.0).show(ui, |ui| {
        ui.spacing = 6.0;
        let of = |state: fn(&JobState) -> bool| jobs.iter().filter(move |j| state(&j.state));
        for j in of(|s| *s == JobState::Running) {
            answers |= job_row(ui, engine, j, asking == Some(j.id), false) == Some(Wish::Answer);
        }
        if ui.reorder("waiting", &mut waiting, |ui, id| {
            if let Some(j) = jobs.iter().find(|j| j.id == *id) {
                let wish = job_row(ui, engine, j, false, first != Some(j.id));
                top = top.or((wish == Some(Wish::First)).then_some(j.id));
            }
        }) {
            queue.arrange(&waiting);
        }
        if let Some(id) = top {
            waiting.retain(|w| *w != id);
            waiting.insert(0, id);
            queue.arrange(&waiting);
        }
        for j in of(|s| !matches!(s, JobState::Running | JobState::Queued)) {
            job_row(ui, engine, j, false, false);
        }
    });
    if jobs.iter().any(|j| !matches!(j.state, JobState::Running | JobState::Queued)) {
        let w = ui.available_width();
        if ui.add(Button::new(lang.get("queue.clear")).small().width(w)).clicked() {
            queue.clear_finished();
        }
    }
    answers
}

/// What was clicked in the row of a job and is not done there.
#[derive(PartialEq)]
enum Wish {
    /// To give the answer the job waits for.
    Answer,
    /// To let the job be the next.
    First,
}

/// `asks`: the job waits for an answer. `rises`: there are others before it.
fn job_row(ui: &mut Ui, engine: &Engine, j: &Job, asks: bool, rises: bool) -> Option<Wish> {
    let (lang, queue) = (engine.lang(), engine.queue());
    let w = ui.available_width();
    let r = ui.allocate(vec2(w, 60.0));
    let (fill, text, dim) = (ui.surface.fill_color(), ui.surface.text_color(), ui.surface.secondary_color());
    ui.painter().fill(r, CORNER, fill);
    let (state, color) = match &j.state {
        JobState::Queued => (lang.get("queue.queued"), dim),
        JobState::Running if j.stopping => (lang.get("queue.stops"), dim),
        JobState::Running if asks => (lang.get("queue.asks"), design::WARN.lerp(text, 0.25)),
        JobState::Running => (j.detail.as_str(), dim),
        JobState::Done if !j.failed.is_empty() => (j.detail.as_str(), design::WARN.lerp(text, 0.25)),
        JobState::Done => (lang.get("queue.finished"), design::GOOD.lerp(text, 0.25)),
        JobState::Cancelled => (lang.get("queue.cancelled"), dim),
        JobState::Failed(e) => (e.as_str(), design::BAD.lerp(text, 0.35)),
    };
    // What can be done with a job comes out of three dots. The first is next
    // to them.
    let stops = is_open(j) && j.can_cancel && !j.stopping;
    let ended = matches!(j.state, JobState::Failed(_) | JobState::Cancelled);
    let choices = [
        (stops, Act::Stop, Icon::Close, design::BAD, "common.stop"),
        (rises, Act::First, Icon::ArrowUp, ui.ctx.theme.accent, "queue.top"),
        (j.can_join, Act::Start, Icon::Play, design::GOOD, "queue.start"),
        (ended, Act::Retry, Icon::Refresh, design::GOOD, "common.retry"),
        (ended, Act::Remove, Icon::Trash, design::BAD, "queue.remove"),
    ];
    let choices: Vec<_> = choices.into_iter().filter(|c| c.0).collect();
    let split = ui.make_id(("dots", j.id));
    let parted = !choices.is_empty() && SplitButton::is_open(ui.ctx, split);
    let parted = ui.ctx.animate_bool(split.with("room"), parted, Tuning::SMOOTH).clamp(0.0, 1.0);
    // The drops lie where the text would be.
    let long = DOT * (1.0 + 1.23 * choices.len() as f32);
    let room = w - (36.0 + (2.0 * DOT + 4.0).max(DOT + (long - DOT) * parted));
    let (bold, small) = (TextStyle::new(13.0).weight(Weight::Semibold), TextStyle::new(11.5));
    let title = c::fit(ui, &j.title, &bold, room);
    c::text_at(ui, r.min + vec2(12.0, 9.0), &title, bold, text);
    let state = c::fit(ui, state, &small, room);
    c::text_at(ui, r.min + vec2(12.0, 28.0), &state, small, color);
    let reason = if let JobState::Failed(e) = &j.state { e.clone() } else { failures(&j.failed) };
    if !reason.is_empty() {
        let id = ui.make_id(("reason", j.id));
        ui.interact(id, r, Sense::Hover).on_hover_text(ui, &reason);
    }
    let mut wish = None;
    // Not under the scroll bar, which would take the clicks.
    let right = r.max.x - 16.0;
    if !choices.is_empty() {
        let at = rect(right - long, r.min.y + 27.0 - DOT * 0.5, long, DOT);
        // The drops need its place.
        if asks && parted < 0.05 {
            let photo = rect(at.max.x - 2.0 * DOT - 6.0, at.min.y, DOT, DOT);
            if ui.in_rect(("answer", j.id), photo, |ui| ui.add(Button::icon_only(Icon::Photo).small()).clicked()) {
                wish = Some(Wish::Answer);
            }
        }
        let items: Vec<_> = choices.iter().map(|c| (c.2, c.3)).collect();
        let labels: Vec<_> = choices.iter().map(|c| lang.get(c.4)).collect();
        let picked = ui.in_rect(("job", j.id), at, |ui| {
            let button = SplitButton::new(Icon::Ellipsis, &items).labels(&labels).id(split).leftward();
            button.size(DOT).material(design::DROP).show(ui)
        });
        match picked.map(|i| choices[i].1) {
            Some(Act::Stop) => queue.cancel(j.id),
            Some(Act::Start) => queue.start_now(j.id),
            Some(Act::First) => wish = Some(Wish::First),
            Some(Act::Retry) => queue.retry(j.id),
            Some(Act::Remove) => queue.remove(j.id),
            None => {}
        }
    }
    if j.state == JobState::Running {
        let bar = rect(r.min.x + 12.0, r.max.y - 10.0, w - 24.0, 4.0);
        let accent = ui.ctx.theme.accent.lerp(Color::WHITE, 0.2);
        let value = j.progress.unwrap_or_else(|| {
            ui.ctx.request_repaint();
            (ui.ctx.time as f32 * 0.6).fract()
        });
        ui.in_rect(("progress", j.id), bar, |ui| ui.add(ProgressBar::new(value).height(4.0).tint(accent)));
    }
    wish
}

/// The first items that failed, one to a line.
fn failures(list: &[String]) -> String {
    const MOST: usize = 12;
    let mut lines: Vec<&str> = list.iter().take(MOST).map(String::as_str).collect();
    if list.len() > MOST {
        lines.push("…");
    }
    lines.join("\n")
}
