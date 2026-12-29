//! Several mods at once: which ones are selected, and what can be done with
//! them.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use flairx_core::NoticeKind;
use flairx_core::error::Result;
use flairx_core::fsx::contains_ci;
use flairx_core::library::{self, Mod, Switched};
use rust_glass::input::{Key, Modifiers};
use rust_glass::prelude::*;

use crate::components::{self as c, Lead, ROW, Row};
use crate::dialogs::Dialog;
use crate::shell::{Shell, gb_id};
use crate::system::Pick;

/// Selected mods by a key: in the library [`Mod::key`], which stays when one
/// is switched, and the number of those on GameBanana.
#[derive(Default)]
pub struct Selection {
    keys: HashSet<String>,
    /// Where a range with Shift starts.
    from: Option<String>,
}

impl Selection {
    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub fn has(&self, m: &Mod) -> bool {
        !self.keys.is_empty() && self.has_key(&m.key())
    }

    pub fn has_key(&self, key: &str) -> bool {
        self.keys.contains(key)
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Forgets mods that are gone.
    pub fn keep(&mut self, mods: &[Mod]) {
        if !self.keys.is_empty() {
            let there: HashSet<String> = mods.iter().map(Mod::key).collect();
            self.keys.retain(|k| there.contains(k));
        }
    }

    pub fn all(&mut self, keys: impl Iterator<Item = String>) {
        self.keys.extend(keys);
    }

    /// Ctrl takes one more or one less, Shift all up to this one. `list` has
    /// the mods in the order they are shown.
    pub fn click(&mut self, key: String, held: Modifiers, list: impl Iterator<Item = String>) {
        if !held.shift || self.from.is_none() {
            if !self.keys.remove(&key) {
                self.keys.insert(key.clone());
            }
            self.from = Some(key);
            return;
        }
        let keys: Vec<String> = list.collect();
        let at = |k: Option<&String>| keys.iter().position(|x| Some(x) == k);
        let (Some(a), Some(b)) = (at(self.from.as_ref()), at(Some(&key))) else {
            self.keys.insert(key);
            return;
        };
        if !held.command {
            self.keys.clear();
        }
        self.keys.extend(keys[a.min(b)..=a.max(b)].iter().cloned());
    }
}

/// What a click on the bar or in the menu does with the selected mods.
#[derive(Clone, Copy, PartialEq)]
enum What {
    On,
    Off,
    Move,
    Update,
    Tag,
    Pack,
    Delete,
}

const MORE: [(What, Icon, &str); 5] = [
    (What::Move, Icon::Folder, "common.move"),
    (What::Update, Icon::Download, "library.update_mods"),
    (What::Tag, Icon::Tag, "common.tags"),
    (What::Pack, Icon::Archive, "packs.export"),
    (What::Delete, Icon::Trash, "common.delete"),
];

impl Shell {
    /// Takes a click on a mod if it selects. Any other click ends the
    /// selection and does what it always does.
    pub fn select(&mut self, ctx: &Context, m: &Mod, on_switch: bool) -> bool {
        let held = ctx.input.modifiers;
        // Shift on the switch of a single mod leaves the others on.
        if held.command || held.shift && (!on_switch || !self.selection.is_empty()) {
            let (list, library) = (self.listed(), self.library.clone());
            self.selection.click(m.key(), held, list.iter().map(|i| library.mods[*i].key()));
            return true;
        }
        self.selection.clear();
        false
    }

    pub fn select_all(&mut self) {
        let (list, library) = (self.listed(), self.library.clone());
        self.selection.all(list.iter().map(|i| library.mods[*i].key()));
    }

    fn selected(&self) -> Vec<&Mod> {
        self.library.mods.iter().filter(|m| self.selection.has(m)).collect()
    }

    /// The mod, or all that are selected if it is one of them.
    pub fn along_with(&self, m: &Mod) -> Vec<PathBuf> {
        if self.selection.has(m) {
            self.selected().iter().map(|m| m.path.clone()).collect()
        } else {
            vec![m.path.clone()]
        }
    }

    /// Takes the place of the bar while something is selected.
    pub fn selection_bar(&mut self, ui: &mut Ui, r: Rect) {
        let lang = self.lang.clone();
        let (on, off) = (lang.get("common.activate"), lang.get("common.deactivate"));
        let wide = |ui: &mut Ui, t: &str| ui.ctx.measure(t, 13.5, Weight::Medium).x + 58.0;
        let (a, b) = (wide(ui, on), wide(ui, off));
        let keys = a + b + 42.0 * (MORE.len() + 1) as f32 + 4.0 * 8.0;
        let left = Rect { min: r.min, max: vec2(r.max.x - keys - 12.0, r.max.y) };
        c::headline(ui, left, lang.get("common.selected"), Some(self.selection.len()));
        let right = Rect { min: vec2(r.max.x - keys, r.min.y + 6.0), max: r.max - vec2(0.0, 6.0) };
        let mut what = None;
        ui.row_in_rect("selected", right, |ui| {
            ui.spacing = 8.0;
            if ui.add(Button::new(on).icon(Icon::Power).width(a).prominent()).clicked() {
                what = Some(What::On);
            }
            if ui.add(Button::new(off).icon(Icon::Power).width(b)).clicked() {
                what = Some(What::Off);
            }
            let items = MORE.map(|(_, icon, key)| (icon, lang.get(key)));
            if let Some(i) = ButtonGroup::new(&items).show(ui) {
                what = Some(MORE[i].0);
            }
            if ui.icon_button(Icon::Close).on_hover_text(ui, lang.get("common.select_none")).clicked {
                self.selection.clear();
            }
        });
        if let Some(what) = what {
            self.with_selected(what);
        }
    }

    pub fn selection_menu(&mut self, ctx: &mut Context, at: &Response) {
        let lang = self.lang.clone();
        c::menu(ctx, at, 260.0, |ui, menu| {
            c::group_label(ui, &format!("{}: {}", lang.get("common.selected"), self.selection.len()));
            for (what, key) in [(What::On, "common.activate"), (What::Off, "common.deactivate")] {
                if menu.item(ui, Icon::Power, lang.get(key)) {
                    self.with_selected(what);
                }
            }
            menu.split(ui);
            for (what, icon, key) in &MORE[..4] {
                if menu.item(ui, *icon, lang.get(key)) {
                    self.with_selected(*what);
                }
            }
            menu.split(ui);
            if menu.delete(ui, lang.get("common.delete")) {
                self.with_selected(What::Delete);
            }
        });
    }

    fn with_selected(&mut self, what: What) {
        let lang = self.lang.clone();
        let mods = self.selected();
        let paths: Vec<PathBuf> = mods.iter().map(|m| m.path.clone()).collect();
        match what {
            What::On | What::Off => self.switch_mods(paths, what == What::On, false),
            What::Move => {
                let same = mods.iter().all(|m| m.category == mods[0].category);
                let from = if same { mods[0].category.clone() } else { String::new() };
                let name = lang.format("common.mods", &[&mods.len()]);
                self.ask(Dialog::Move { paths, name, from, filter: String::new() });
            }
            What::Update => {
                let list = mods.iter().filter_map(|m| Some((gb_id(&m.url)?, (*m).clone()))).collect::<Vec<_>>();
                if list.is_empty() {
                    self.engine.notify(NoticeKind::Info, lang.get("library.no_pages"));
                } else {
                    self.update_mods(list);
                }
            }
            What::Tag => self.ask(Dialog::Tags { paths, value: String::new() }),
            What::Pack => self.system.pick(Pick::SavePack(paths)),
            What::Delete => {
                let text = lang.format("library.ask_delete", &[&mods.len()]);
                self.confirm(lang.get("library.delete_title"), text, lang.get("common.delete"), move |s| {
                    s.work(move |e| e.delete_mods(&paths), |s, r| s.say(r, "library.deleted_mods"));
                });
            }
        }
    }

    /// Says how many mods it was, after a warning about those that failed.
    fn say(&mut self, result: Result<Switched>, done: &str) {
        let Some(r) = self.engine.report(result) else { return };
        if !r.failed.is_empty() {
            let text = self.lang.format("errors.switch_failed", &[&flairx_core::lang::few(&r.failed)]);
            self.engine.notify(NoticeKind::Warning, text);
        }
        self.engine.notify(NoticeKind::Success, self.lang.format(done, &[&r.count]));
    }

    fn switch_mods(&mut self, paths: Vec<PathBuf>, on: bool, force: bool) {
        let all = paths.clone();
        self.work(
            move |e| e.switch_mods(&all, on, force),
            move |s, result| match result {
                Err(flairx_core::Error::Conflict { category, active }) => s.ask(Dialog::Conflict {
                    category,
                    active,
                    never_again: false,
                    again: Some(Box::new(move |s| s.switch_mods(paths, on, true))),
                }),
                result => s.say(result, if on { "library.switched_on" } else { "library.switched_off" }),
            },
        );
    }

    /// Moves one mod or several into a category.
    pub fn move_to(&mut self, paths: &[PathBuf], category: &str) {
        if let [one] = paths {
            self.move_mod(one, category);
            return;
        }
        let (paths, category) = (paths.to_vec(), category.to_owned());
        self.work(move |e| e.move_mods(&paths, &category), |s, r| s.say(r, "library.moved_mods"));
    }

    // ---- Tags ----

    /// Every tag there is; a click gives it to the mods or takes it away.
    pub fn tags_dialog(&mut self, ui: &mut Ui, paths: &[PathBuf], value: &mut String) -> Option<bool> {
        const HEIGHT: f32 = 260.0;
        let lang = self.lang.clone();
        ui.subheading(lang.get("common.tags"));
        // They are switched meanwhile, which gives them another folder.
        let now: Vec<PathBuf> = paths.iter().map(|p| self.engine.now_at(p)).collect();
        let library = self.library.clone();
        let mods: Vec<&Mod> = library.mods.iter().filter(|m| now.contains(&m.path)).collect();
        let name = if let [one] = &mods[..] { one.name.clone() } else { lang.format("common.mods", &[&mods.len()]) };
        ui.secondary(&name);
        let w = ui.available_width();
        let mut add = false;
        ui.horizontal(|ui| {
            ui.spacing = 8.0;
            let hint = lang.get("library.new_tag");
            let e = ui.add(TextEdit::new(value).hint(hint).width(w - 46.0).grab(self.dialog_new));
            add = ui.icon_button(Icon::Plus).clicked() || e.focused && ui.ctx.input.key(Key::Enter);
        });
        if add && !value.trim().is_empty() {
            self.tag(paths, value, true);
            value.clear();
        }
        let needle = value.trim().trim_start_matches('#').to_lowercase();
        let mut tags = library::tags(library.mods.iter());
        tags.retain(|(t, _)| t.to_lowercase().contains(&needle));
        ScrollArea::new().id("tags").height(HEIGHT).fade(4.0, 10.0).row_gap(0.0).show_rows(ui, ROW, tags.len(), |ui, rows| {
            for (tag, count) in &tags[rows] {
                let on = mods.iter().all(|m| contains_ci(&m.tags, tag));
                let row = Row::new(Lead::Icon(if on { Icon::Check } else { Icon::Tag }), tag).count(*count);
                if row.show(ui).0.clicked {
                    self.tag(paths, tag, !on);
                }
            }
        });
        ui.add(Button::new(lang.get("common.close")).width(w)).clicked().then_some(false)
    }

    pub fn tag(&self, paths: &[PathBuf], tag: &str, on: bool) {
        let (paths, tag) = (paths.to_vec(), tag.to_owned());
        self.spawn(move |e| e.report(e.tag_mods(&paths, &tag, on)));
    }

    /// Takes a tag off all mods.
    pub fn drop_tag(&mut self, tag: &str) {
        let lang = self.lang.clone();
        let tagged = self.library.mods.iter().filter(|m| contains_ci(&m.tags, tag));
        let paths: Vec<PathBuf> = tagged.map(|m| m.path.clone()).collect();
        let text = lang.format("library.ask_drop_tag", &[&tag, &paths.len()]);
        let tag = tag.to_owned();
        self.confirm(lang.get("library.drop_tag"), text, lang.get("common.delete"), move |s| s.tag(&paths, &tag, false));
    }

    /// The question where a mod goes.
    pub fn ask_move(&mut self, m: &Mod) {
        let (name, from) = (m.name.clone(), m.category.clone());
        self.ask(Dialog::Move { paths: vec![m.path.clone()], name, from, filter: String::new() });
    }

    pub fn ask_tags(&mut self, path: &Path) {
        self.ask(Dialog::Tags { paths: vec![path.into()], value: String::new() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ctrl_and_shift() {
        let mods: Vec<Mod> = "abcde".chars().map(|c| Mod { name: c.into(), ..Default::default() }).collect();
        let mut s = Selection::default();
        let (ctrl, shift) = (Modifiers { command: true, ..Default::default() }, Modifiers { shift: true, ..Default::default() });
        let mut click = |i: usize, held: Modifiers| {
            s.click(mods[i].key(), held, mods.iter().map(Mod::key));
            mods.iter().filter(|m| s.has(m)).map(|m| m.name.as_str()).collect::<String>()
        };
        assert_eq!(click(1, ctrl), "b");
        assert_eq!(click(3, shift), "bcd");
        // From where it started, the other way round.
        assert_eq!(click(0, shift), "ab");
        assert_eq!(click(3, ctrl), "abd");
        assert_eq!(click(4, Modifiers { command: true, ..shift }), "abde");
        assert_eq!(click(0, ctrl), "bde");
        s.keep(&mods[..2]);
        assert_eq!(s.len(), 1);
    }
}
