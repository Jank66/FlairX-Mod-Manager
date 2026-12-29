//! Several mods of GameBanana in one go: updates of those that are selected,
//! and the mods a preset of somebody else needs.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use flairx_core::engine::Import;
use flairx_core::gamebanana::{self, Entry, File};
use flairx_core::lang::Lang;
use flairx_core::library::Mod;
use flairx_core::presets::Shared;
use flairx_core::queue::parallel;
use flairx_core::{NoticeKind, fsx, modjson};
use rust_glass::accessibility::Role;
use rust_glass::prelude::*;

use crate::browse::size;
use crate::components as c;
use crate::design::{CORNER, WARN};
use crate::dialogs::Dialog;
use crate::install_dialog::{FILE, InstallForm, file_row, option};
use crate::shell::{Shell, gb_id};

pub struct Batch {
    title: String,
    about: String,
    items: Vec<Item>,
    loading: bool,
    /// Removes the old files of the mods first.
    clean: bool,
    /// Tells the answer for this list from one for a list before.
    serial: u64,
    /// The preset the mods are for.
    preset: Option<Shared>,
}

struct Item {
    id: u64,
    name: String,
    /// Empty until the page of a new mod says it.
    category: String,
    /// The copy to update.
    folder: Option<PathBuf>,
    /// Files whoever made the preset has.
    theirs: Vec<String>,
    /// The day it was updated here.
    updated: Option<String>,
    on: bool,
    /// The page, or why there is none.
    entry: Option<Result<Box<Entry>, String>>,
    files: Vec<bool>,
}

impl Item {
    /// One file needs no choice. Of several the user takes what belongs
    /// together: names tell too little, and some are only a small fix.
    fn take(&mut self, entry: Result<Entry, String>, lang: &Lang) {
        let entry = entry.and_then(|mut e| {
            let files = e.files.as_mut().filter(|f| !f.is_empty()).ok_or_else(String::new)?;
            self.files = vec![files.len() == 1; files.len()];
            for f in files.iter_mut().filter(|f| self.theirs.contains(&f.name)) {
                let about = f.description.take().unwrap_or_default();
                let mark = lang.get("presets.in_preset");
                f.description = Some(if about.is_empty() { mark.into() } else { format!("{mark}  ·  {about}") });
            }
            Ok(Box::new(e))
        });
        self.on = entry.as_ref().is_ok_and(|e| !self.is_current(e));
        self.entry = Some(entry);
    }

    /// The copy that is here is as new as the page.
    fn is_current(&self, e: &Entry) -> bool {
        self.updated.as_ref().is_some_and(|have| modjson::unix_date(e.changed()).is_some_and(|new| new <= *have))
    }

    /// The files to choose from, if there is a choice.
    fn choices(&self) -> &[File] {
        match &self.entry {
            Some(Ok(e)) if self.on && self.files.len() > 1 => e.files.as_deref().unwrap_or_default(),
            _ => &[],
        }
    }

    fn height(&self) -> f32 {
        LINE + self.choices().len() as f32 * (FILE + 4.0)
    }

    fn is_ready(&self) -> bool {
        self.on && matches!(self.entry, Some(Ok(_))) && self.files.contains(&true)
    }

    fn bytes(&self) -> u64 {
        let Some(Ok(e)) = &self.entry else { return 0 };
        e.files.iter().flatten().zip(&self.files).filter(|(_, on)| **on).map(|(f, _)| f.size).sum()
    }
}

const LINE: f32 = 46.0;

impl Shell {
    /// Asks which files to take for each of these mods.
    pub fn update_mods(&mut self, list: Vec<(u64, Mod)>) {
        let items = list.into_iter().map(|(id, m)| Item {
            id,
            theirs: Vec::new(),
            updated: m.updated.map(|d| d.format("%Y-%m-%d").to_string()),
            name: m.name,
            category: m.category,
            folder: Some(m.path),
            on: true,
            entry: None,
            files: Vec::new(),
        });
        self.ask_batch(self.lang.get("library.update_mods").to_owned(), String::new(), items.collect(), None);
    }

    /// The same for mods of GameBanana. Those that are here are updated.
    pub fn install_mods(&mut self, list: &[Arc<Entry>]) {
        let library = self.library.clone();
        let items = list.iter().map(|e| {
            let copy = library.mods.iter().find(|m| gb_id(&m.url) == Some(e.id));
            Item {
                id: e.id,
                name: copy.map_or(&e.name, |m| &m.name).clone(),
                category: copy.map(|m| m.category.clone()).unwrap_or_default(),
                folder: copy.map(|m| m.path.clone()),
                theirs: Vec::new(),
                updated: copy.and_then(|m| m.updated).map(|d| d.format("%Y-%m-%d").to_string()),
                on: true,
                entry: None,
                files: Vec::new(),
            }
        });
        let title = self.lang.get("common.download_and_install").to_owned();
        self.ask_batch(title, String::new(), items.collect(), None);
    }

    /// Reads the preset of somebody else, and gets what is missing for it.
    pub fn import_preset(&mut self, file: &Path) {
        let file = file.to_path_buf();
        self.work(
            move |e| e.read_shared(&file),
            |s, result| {
                if let Some(i) = s.engine.report(result) {
                    s.show_import(i);
                }
            },
        );
    }

    fn show_import(&mut self, i: Import) {
        let lang = self.lang.clone();
        if !i.lost.is_empty() {
            self.engine.notify(NoticeKind::Warning, lang.format("presets.lost", &[&flairx_core::lang::few(&i.lost)]));
        }
        if i.missing.is_empty() {
            self.engine.take_shared(i.shared);
            return;
        }
        let items = i.missing.into_iter().map(|(id, m)| Item {
            id,
            name: m.name,
            category: m.category,
            folder: None,
            theirs: m.files,
            updated: None,
            on: true,
            entry: None,
            files: Vec::new(),
        });
        let title = lang.format("presets.import", &[&i.shared.name]);
        let about = lang.format("presets.missing", &[&i.have, &items.len()]);
        self.ask_batch(title, about, items.collect(), Some(i.shared));
    }

    fn ask_batch(&mut self, title: String, about: String, items: Vec<Item>, preset: Option<Shared>) {
        self.batches += 1;
        let (serial, ids) = (self.batches, items.iter().map(|i| i.id).collect::<Vec<_>>());
        self.ask(Dialog::Batch(Box::new(Batch { title, about, items, loading: true, clean: true, serial, preset })));
        self.work(
            move |e| parallel(&ids, 4, |id| gamebanana::details(*id).map_err(|err| e.explain(&err))),
            move |s, entries| {
                let lang = s.lang.clone();
                let Some(Dialog::Batch(b)) = &mut s.dialog else { return };
                if b.serial == serial {
                    b.loading = false;
                    for (i, e) in b.items.iter_mut().zip(entries) {
                        i.take(e, &lang);
                        if i.category.is_empty()
                            && let Some(Ok(e)) = &i.entry
                        {
                            i.category = s.engine.category_of(e);
                        }
                    }
                }
            },
        );
    }

    /// `Some(true)` to start, `Some(false)` to close.
    pub fn batch_dialog(&mut self, ui: &mut Ui, b: &mut Batch) -> Option<bool> {
        let lang = self.lang.clone();
        ui.subheading(&b.title);
        if !b.about.is_empty() {
            ui.secondary(&b.about);
        }
        let height = b.items.iter().map(|i| i.height() + 6.0).sum::<f32>().min(430.0);
        ScrollArea::new().id("batch").height(height).fade(2.0, 6.0).show(ui, |ui| {
            ui.spacing = 6.0;
            for i in &mut b.items {
                let r = ui.allocate(vec2(ui.available_width(), i.height()));
                if r.intersects(&ui.clip) {
                    ui.in_rect(("item", i.id, i.folder.clone()), r, |ui| item(ui, &lang, r, i, b.loading));
                }
            }
        });
        if b.items.iter().any(|i| i.on && i.folder.is_some()) {
            let clean = lang.get("browse.clean_install").to_owned();
            option(ui, &mut b.clean, &clean, lang.get("browse.clean_about"));
        }
        let ready = b.items.iter().filter(|i| i.is_ready()).count();
        let open = b.items.iter().filter(|i| i.on && matches!(i.entry, Some(Ok(_))) && !i.is_ready()).count();
        if open > 0 {
            ui.caption(&lang.format("library.batch_open", &[&open]));
        }
        let bytes: u64 = b.items.iter().filter(|i| i.is_ready()).map(Item::bytes).sum();
        let go = match (ready, &b.preset) {
            // The preset can do without its other mods.
            (0, Some(_)) => lang.get("presets.only").to_owned(),
            (0, None) => lang.get("common.download").to_owned(),
            _ => format!("{} ({ready})  ·  {}", lang.get("common.download"), size(bytes)),
        };
        let can_go = !b.loading && (ready > 0 || b.preset.is_some());
        ui.space(8.0);
        let w = (ui.available_width() - 10.0) * 0.5;
        ui.horizontal(|ui| {
            ui.spacing = 10.0;
            let no = ui.add(Button::new(lang.get("common.cancel")).width(w)).clicked();
            let go = Button::new(&go).icon(Icon::Download).width(w).prominent();
            let yes = ui.add_enabled(can_go, |ui| ui.add(go)).clicked();
            if yes { Some(true) } else { no.then_some(false) }
        })
    }

    /// Hands the mods to the queue, and then the preset they are for.
    pub fn start_batch(&mut self, b: &mut Batch) {
        let mut requests = Vec::new();
        for i in b.items.iter().filter(|i| i.is_ready()) {
            let Some(Ok(e)) = &i.entry else { continue };
            let category = self.engine.category_named(&i.category).unwrap_or_else(|| fsx::sanitize(&i.category, "Other"));
            let copies: Vec<PathBuf> = i.folder.iter().map(|f| self.engine.now_at(f)).collect();
            let form = InstallForm::new(e, category, copies, 0, false);
            let mut request = form.with_files(&i.files).request();
            request.clean = b.clean && i.folder.is_some();
            requests.push(request);
        }
        self.engine.install_all(requests, b.preset.take());
        self.queue_open = true;
        self.selection.clear();
        self.browser.selection.clear();
    }
}

/// A mod, and below it its files if there are several.
fn item(ui: &mut Ui, lang: &Lang, r: Rect, i: &mut Item, loading: bool) {
    let fill = ui.surface.fill_color();
    ui.painter().fill(r, CORNER, fill);
    let (text, dim) = (ui.surface.text_color(), ui.surface.secondary_color());
    let half = r.min.x + r.width() * 0.5;
    let bottom = r.min.y + LINE;
    let left = Rect { min: r.min + vec2(12.0, 11.0), max: vec2(half, bottom) };
    ui.in_rect("on", left, |ui| {
        let room = ui.available_width() - 34.0;
        let name = c::fit(ui, &i.name, &TextStyle::new(14.0), room);
        ui.add_enabled(matches!(i.entry, Some(Ok(_))), |ui| ui.checkbox(&mut i.on, &name));
    });
    let right = Rect { min: vec2(half + 8.0, r.min.y + 5.0), max: vec2(r.max.x - 12.0, bottom - 5.0) };
    let (state, color) = match &i.entry {
        None if loading => {
            let at = Rect::from_center_size(vec2(right.max.x - 10.0, right.center().y), Vec2::splat(20.0));
            ui.in_rect("wait", at, |ui| ui.add(Spinner::new().size(20.0)));
            return;
        }
        None => return,
        Some(Err(why)) if why.is_empty() => (lang.get("browse.no_files_available").to_owned(), dim),
        Some(Err(why)) => (why.clone(), dim),
        Some(Ok(e)) if !i.on => {
            (lang.get(if i.is_current(e) { "library.is_current" } else { "library.left_out" }).to_owned(), dim)
        }
        Some(Ok(e)) => match e.files.as_deref() {
            Some([one]) => (format!("{}  ·  {}", one.name, size(one.size)), text),
            _ if i.is_ready() => (size(i.bytes()), text),
            _ => (lang.get("common.choose_files").to_owned(), WARN),
        },
    };
    // Where a new one goes.
    let state = if i.on && i.folder.is_none() && !i.category.is_empty() { format!("{}  ·  {state}", i.category) } else { state };
    let small = TextStyle::new(12.5);
    let shown = c::fit(ui, &state, &small, right.width());
    let l = ui.layout_text(&shown, &small);
    ui.painter().text(vec2(right.max.x - l.size.x, right.min.y + 10.0), &l, color);
    if let Some(n) = ui.access(ui.make_id("state"), Role::Label, right) {
        n.label(state);
    }
    let files = i.choices().to_vec();
    let below = Rect { min: vec2(r.min.x + 8.0, bottom), max: r.max - vec2(8.0, 0.0) };
    ui.in_rect("files", below, |ui| {
        ui.spacing = 4.0;
        for (n, f) in files.iter().enumerate() {
            if file_row(ui, f, i.files[n]) {
                i.files[n] ^= true;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn of_several_files_none_is_chosen() {
        let mut i = Item {
            id: 1,
            name: "Coat".into(),
            category: "A".into(),
            folder: None,
            theirs: vec!["b.zip".into()],
            updated: None,
            on: true,
            entry: None,
            files: Vec::new(),
        };
        let entry = |files: &str| -> Entry {
            serde_json::from_str(&format!(r#"{{"_idRow":1,"_aFiles":[{files}]}}"#)).expect("valid")
        };
        let lang = Lang::load(Path::new("../../Language"), "en");
        i.take(Ok(entry(r#"{"_sFile":"a.zip"}"#)), &lang);
        assert!(i.is_ready() && i.choices().is_empty());
        i.take(Ok(entry(r#"{"_sFile":"a.zip"},{"_sFile":"b.zip","_sDescription":"fix"}"#)), &lang);
        assert!(!i.is_ready() && i.choices().len() == 2);
        assert_eq!(i.choices()[1].description.as_deref(), Some("In the preset  ·  fix"));
        // The mod and its fix, both.
        i.files = vec![true, true];
        assert!(i.is_ready());
        i.take(Ok(entry("")), &lang);
        assert!(!i.on && !i.is_ready());
    }
}
