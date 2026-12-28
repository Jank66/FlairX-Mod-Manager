//! The log of the program: how much is in it, and the last of it.

use flairx_core::lang::Lang;
use log::Level;
use flairx_core::logging::Line;
use flairx_core::settings::Settings;
use flairx_core::{Engine, NoticeKind};
use rust_glass::prelude::*;
use rust_glass::widgets::popup::tooltip;

use super::segments;
use crate::components::{self as c, block, setting, switch};
use crate::design;
use crate::shell::Shell;

/// Entries that are shown; the file has them all.
const SHOWN: usize = 3000;
const LINE: f32 = 19.0;
/// What is above and below the lines on the page.
const REST: f32 = 580.0;

/// What the list shows of the log.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Part {
    #[default]
    All,
    Problems,
    StatusKeeper,
}

const PARTS: [(Part, &str); 3] =
    [(Part::All, "log.all"), (Part::Problems, "log.problems"), (Part::StatusKeeper, "common.status_keeper")];

fn fits(l: &Line, part: Part, needle: &str) -> bool {
    let shown = match part {
        Part::All => true,
        Part::Problems => l.level <= Level::Warn,
        Part::StatusKeeper => l.area == "status",
    };
    shown && (needle.is_empty() || l.text.to_lowercase().contains(needle) || l.area.contains(needle))
}

impl Shell {
    pub(super) fn log_tab(&mut self, ui: &mut Ui, s: &mut Settings, l: &Lang) {
        block(ui, l.get("log.title"), |ui| {
            segments(ui, l, "log.level", ["Errors", "Normal", "Detailed"], "log.level_", &mut s.log_level);
            switch(ui, l.get("log.anonymize_logs"), l.get("log.anonymize_logs_about"), &mut s.anonymize_logs_enabled);
            setting(ui, "Application.log", l.get("log.file_about"), |ui| {
                ui.spacing = 8.0;
                if ui.icon_button(Icon::Trash).on_hover_text(ui, l.get("log.clear")).clicked {
                    self.engine.report(self.engine.clear_log());
                    self.settings_page.log_stamp += 1;
                }
                if ui.add(Button::new(l.get("common.open")).icon(Icon::External)).clicked() {
                    self.open_path(&self.engine.paths().settings("Application.log"));
                }
            });
            setting(ui, l.get("log.report"), l.get("log.report_about"), |ui| {
                if ui.add(Button::new(l.get("log.report_make")).icon(Icon::Share)).clicked() {
                    self.spawn(|e: &Engine| {
                        if let Some(file) = e.report(e.write_report()) {
                            e.notify(NoticeKind::Success, e.lang().format("log.report_done", &[&"FlairX-report.txt"]));
                            e.report(flairx_core::platform::open(&file.with_file_name("").to_string_lossy()));
                        }
                    });
                }
            });
        });
        block(ui, l.get("log.last"), |ui| self.log_lines(ui, l));
    }

    fn log_lines(&mut self, ui: &mut Ui, l: &Lang) {
        let page = &mut self.settings_page;
        ui.space(6.0);
        let w = ui.available_width();
        ui.horizontal(|ui| {
            ui.spacing = 8.0;
            let names = PARTS.map(|(_, key)| l.get(key));
            let mut at = PARTS.iter().position(|(p, _)| *p == page.log_part).unwrap_or(0);
            ui.add(Segmented::new(&mut at, &names).width(w * 0.6 - 8.0));
            page.log_part = PARTS[at].0;
            ui.add(TextEdit::new(&mut page.log_search).hint(l.get("common.search")).search().width(w * 0.4));
        });
        ui.space(8.0);
        // Read again every two seconds, and at once after a change here.
        let stamp = ((ui.ctx.time as u64 / 2) << 20) + page.log_stamp;
        ui.ctx.request_repaint_after(std::time::Duration::from_secs(2));
        let needle = page.log_search.trim().to_lowercase();
        let part = page.log_part;
        let all = page.log.get(&self.engine, stamp, Engine::log_entries).map_or(&[][..], Vec::as_slice);
        let shown: Vec<&Line> = all.iter().rev().filter(|e| fits(e, part, &needle)).take(SHOWN).collect();
        if shown.is_empty() {
            ui.secondary(l.get("log.empty"));
            return;
        }
        // A window of its own, as high as the page leaves room for, so the
        // rest stays where it is.
        let h = (ui.ctx.screen.height() - REST).max(LINE * 12.0);
        let r = Rect::from_min_size(ui.next_pos(), vec2(ui.available_width(), h));
        let fill = if ui.ctx.theme.dark { Color::black(0.22) } else { Color::white(0.35) };
        ui.painter().fill(r, design::CORNER, fill);
        ScrollArea::new().id("log lines").height(h).fade(6.0, 6.0).show_rows(ui, LINE, shown.len(), |ui, rows| {
            for i in rows {
                log_line(ui, i, shown[i]);
            }
        });
    }
}

/// Time, a mark for what went wrong, and the text. A click copies all of it.
fn log_line(ui: &mut Ui, i: usize, l: &Line) {
    let w = ui.available_width();
    let r = ui.allocate_response(vec2(w, LINE), Sense::Click);
    if !r.rect.intersects(&ui.clip) {
        return;
    }
    let (text, dim) = (ui.surface.text_color(), ui.surface.secondary_color());
    if r.hovered {
        let fill = ui.surface.fill_color();
        ui.painter().fill(r.rect, 4.0, fill);
    }
    let style = TextStyle::new(11.0).mono();
    let color = match l.level {
        Level::Error => design::BAD,
        Level::Warn => design::WARN,
        Level::Info => text,
        _ => dim,
    };
    let dot = Rect::from_center_size(vec2(r.rect.min.x + 5.0, r.rect.center().y), Vec2::splat(6.0));
    ui.painter().fill(dot, Corner::Circular(3.0), color);
    let time = l.time.get(11..19).unwrap_or_default();
    c::text_at(ui, r.rect.min + vec2(14.0, 3.0), time, style, dim);
    let first = l.text.lines().next().unwrap_or_default();
    let shown = c::fit(ui, first, &style, w - 76.0);
    c::text_at(ui, r.rect.min + vec2(74.0, 3.0), &shown, style, if l.level <= Level::Warn { color } else { text });
    if shown != l.text && r.hovered {
        let more: String = l.text.chars().take(600).collect();
        tooltip(ui.ctx, Id::new(("log", i)), r.rect, &more);
    }
    if r.clicked {
        ui.ctx.copy_text(format!("{} {} [{}] {}", l.time, l.level, l.area, l.text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_of_the_log() {
        let line = |level, area: &str| Line { time: String::new(), level, area: area.into(), text: "Coat done".into() };
        let sync = line(Level::Info, "status");
        assert!(fits(&sync, Part::All, "coat") && fits(&sync, Part::StatusKeeper, "") && !fits(&sync, Part::Problems, ""));
        assert!(fits(&line(Level::Error, "net"), Part::Problems, "net") && !fits(&sync, Part::All, "hat"));
    }
}
