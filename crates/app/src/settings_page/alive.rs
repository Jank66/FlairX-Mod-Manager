//! Whether the places that updates come from answer.

use std::hash::{DefaultHasher, Hash, Hasher};

use flairx_core::error::{Error, Result};
use flairx_core::lang::Lang;
use flairx_core::settings::Settings;
use flairx_core::update::{self, Place};
use rust_glass::accessibility::Role;
use rust_glass::prelude::*;

use crate::later::Later;
use flairx_core::Engine;

/// Seconds. GitHub answers 60 questions an hour to those without an account.
const AGAIN: f64 = 600.0;
/// Seconds without a change before what is typed is asked for.
const TYPED: f64 = 0.8;

/// What is known of one of them.
#[derive(Default)]
pub struct Alive {
    typed: Option<String>,
    since: f64,
    clicks: u64,
    /// With the number of the question.
    said: Later<(u64, Result<Option<String>>)>,
}

impl Alive {
    /// Asks `place`, unless that was done lately, and shows what came of it.
    /// A click asks again.
    pub fn show(&mut self, ui: &mut Ui, engine: &Engine, l: &Lang, s: &Settings, place: Place) {
        let r = ui.allocate_response(Vec2::splat(22.0), Sense::Click);
        // Nobody is asked for what nobody sees.
        if !r.rect.intersects(&ui.clip) || cfg!(test) {
            return;
        }
        self.clicks += u64::from(r.clicked);
        let (address, fits) = update::asked(s, place);
        let now = ui.ctx.time;
        if self.typed.as_ref() != Some(&address) {
            // The first one is there already, nobody types it.
            self.since = if self.typed.is_some() { now } else { now - TYPED };
            self.typed = Some(address.clone());
        }
        let mut question = DefaultHasher::new();
        (&address, self.clicks).hash(&mut question);
        let question = question.finish();
        let said = if now - self.since < TYPED {
            None
        } else {
            let stamp = question.wrapping_add((now / AGAIN) as u64);
            self.said.get(engine, stamp, move |_| (question, update::try_out(&address, place)))
        };
        let Some((_, said)) = said.filter(|(q, _)| *q == question) else {
            let at = Rect::from_center_size(r.rect.center(), Vec2::splat(16.0));
            ui.in_rect("wait", at, |ui| ui.add(Spinner::new().size(16.0)));
            return;
        };
        let page = place == Place::Page;
        let (icon, color, text) = match said {
            _ if !fits => (Icon::Warning, Color::ORANGE, l.get("update.no_link").to_owned()),
            Ok(Some(_)) if page => (Icon::Check, Color::GREEN, l.get("update.page_answers").to_owned()),
            Ok(Some(version)) => (Icon::Check, Color::GREEN, l.format("update.answers", &[version])),
            Ok(None) if page => (Icon::Warning, Color::ORANGE, l.get("update.page_empty").to_owned()),
            Ok(None) => (Icon::Warning, Color::ORANGE, l.get("update.empty").to_owned()),
            // It is there, only not for programs right now.
            Err(e @ Error::Refused(_)) => (Icon::Warning, Color::ORANGE, l.explain(e)),
            Err(Error::Gone(_)) => (Icon::Close, Color::RED, l.get("update.gone").to_owned()),
            Err(e) => (Icon::Close, Color::RED, l.format("update.silent", &[e])),
        };
        ui.painter().icon(r.rect.center(), if r.hovered { 20.0 } else { 18.0 }, icon, color);
        if let Some(n) = ui.access(r.id, Role::Button, r.rect) {
            n.label.clone_from(&text);
        }
        r.on_hover_text(ui, &text);
    }
}
