//! Questions over the window, one at a time.

use std::path::PathBuf;

use flairx_core::queue::PasswordQuestion;
use flairx_core::update::Change;
use rust_glass::input::Key;
use rust_glass::prelude::*;

use crate::batch::Batch;
use crate::components as c;
use crate::design;
use crate::install_dialog::InstallForm;
use crate::markdown::Document;
use crate::rail::CharacterChoice;
use crate::shell::Shell;

type Action = Option<Box<dyn FnOnce(&mut Shell)>>;
type TextAction = Option<Box<dyn FnOnce(&mut Shell, String)>>;

/// `true` puts the new pictures in place of the old ones.
type ReplaceAction = Option<Box<dyn FnOnce(&mut Shell, bool)>>;

pub enum Dialog {
    Confirm { title: String, text: String, button: String, action: Action },
    Prompt { title: String, value: String, action: TextAction },
    Conflict { category: String, active: Vec<String>, never_again: bool, again: Action },
    /// A folder is held by another program; `again` is what to try again.
    Locked { name: String, again: Action },
    Move { paths: Vec<PathBuf>, name: String, from: String, filter: String },
    Tags { paths: Vec<PathBuf>, value: String },
    Batch(Box<Batch>),
    /// Mods from a folder of somewhere else.
    Import,
    /// Which character of GameBanana has the picture for a category.
    Character(Box<CharacterChoice>),
    /// Before that, while GameBanana says what there is.
    Fetching { id: u64, name: String },
    Install(Box<InstallForm>),
    /// Something new, where there is something already: keep that, or replace it.
    There { title: String, text: String, keep: &'static str, replace: &'static str, action: ReplaceAction },
    /// A job needs the password of an archive.
    Password { question: PasswordQuestion, value: String },
    StarterPack { never_again: bool },
    Update,
    About,
}

/// Cancel on the left, the action on the right. `Some(true)`: do it.
pub fn buttons(ui: &mut Ui, cancel: &str, go: &str, bad: bool) -> Option<bool> {
    ui.space(8.0);
    let w = (ui.available_width() - 10.0) * 0.5;
    ui.horizontal(|ui| {
        ui.spacing = 10.0;
        let no = ui.add(Button::new(cancel).width(w)).clicked();
        let b = Button::new(go).width(w);
        let yes = ui.add(if bad { b.tinted(design::BAD) } else { b.prominent() }).clicked();
        if yes { Some(true) } else { no.then_some(false) }
    })
}

impl Shell {
    /// Asks before pictures are downloaded for a mod that has some.
    pub fn ask_pictures(&mut self, title: &str, action: impl FnOnce(&mut Shell, bool) + 'static) {
        self.ask(Dialog::There {
            title: title.into(),
            text: self.lang.get("browse.pictures_there").into(),
            keep: "browse.pictures_add",
            replace: "browse.pictures_replace",
            action: Some(Box::new(action)),
        });
    }

    /// Downloads the pictures of a mod from its page.
    pub fn fetch_pictures(&mut self, dir: &std::path::Path) {
        let dir = dir.to_path_buf();
        if flairx_core::library::previews(&dir).is_empty() {
            self.engine.refetch_previews(&dir, false);
        } else {
            let title = self.mod_name(&dir);
            self.ask_pictures(&title, move |s, replace| s.engine.refetch_previews(&dir, replace));
        }
    }

    pub fn dialogs(&mut self, ctx: &mut Context) {
        self.crop_dialog(ctx);
        self.ask_for_password();
        let Some(mut d) = self.dialog.take() else { return };
        let was_open = self.dialog_open;
        let mut open = was_open;
        let wide = match &d {
            Dialog::Batch(_) => 720.0,
            Dialog::Install(_) | Dialog::Fetching { .. } | Dialog::Import => 640.0,
            Dialog::There { .. } | Dialog::About => 460.0,
            Dialog::Update => 640.0,
            Dialog::Move { .. } | Dialog::Tags { .. } | Dialog::Character(_) => 420.0,
            _ => 400.0,
        };
        let mut done = None;
        if self.dialog_new && matches!(d, Dialog::Confirm { .. }) {
            self.dialog_from = ctx.just_clicked();
        } else if self.dialog_new {
            self.dialog_from = None;
        }
        match self.dialog_from {
            // A plain question grows out of what was clicked.
            Some(rect) => {
                let id = Id::new("question");
                if self.dialog_new || !open {
                    ctx.set_popup(id, open);
                }
                let from = PopupFrom::Fill { rect, corner: Corner::Circular(design::CORNER) };
                popup_from(ctx, id, from, 340.0, |ui| {
                    ui.padded(vec2(10.0, 8.0), |ui| {
                        ui.spacing = 8.0;
                        done = done.or(self.dialog_content(ui, &mut d));
                    });
                });
                open &= ctx.popup_open(id);
            }
            None => modal(ctx, Id::new("dialog"), &mut open, wide, |ui| done = self.dialog_content(ui, &mut d)),
        }
        self.dialog_new = false;
        if was_open && done.is_some() {
            open = false;
        }
        self.dialog_open = open;
        if was_open && !open && done != Some(true) && let Dialog::Password { question, .. } = &d {
            self.engine.queue().answer_password(question.id, None);
        }
        // Stays until it has faded out.
        let showing = ctx.animate_bool(Id::new("dialog-life"), open, Tuning::new(0.3, 1.0)) > 0.02;
        let finished = if was_open && done == Some(true) { self.finish(&mut d) } else { None };
        match finished {
            // The action asked the next question.
            Some(()) if self.dialog.is_some() => {}
            _ if open || showing => self.dialog = self.dialog.take().or(Some(d)),
            _ => {}
        }
    }

    /// Shows the question for a password while a job waits for it. It comes
    /// after a dialog that is open.
    fn ask_for_password(&mut self) {
        let question = self.engine.queue().password_question();
        match &self.dialog {
            Some(Dialog::Password { question: shown, .. }) if question.as_ref() != Some(shown) => {
                self.dialog_open = false;
                if question.is_none() {
                    return;
                }
            }
            Some(_) => return,
            None => {}
        }
        if let Some(question) = question {
            self.ask(Dialog::Password { question, value: String::new() });
        }
    }

    /// Does what was confirmed.
    fn finish(&mut self, d: &mut Dialog) -> Option<()> {
        match d {
            Dialog::Confirm { action, .. } => action.take()?(self),
            Dialog::Prompt { value, action, .. } => action.take()?(self, value.trim().to_owned()),
            Dialog::Conflict { again, never_again, .. } => {
                if *never_again {
                    self.engine.edit(|s| s.dont_ask_category_conflict_again = true);
                }
                again.take()?(self);
            }
            Dialog::Locked { again, .. } => again.take()?(self),
            Dialog::Install(form) => self.engine.install(form.request()),
            Dialog::There { action, .. } => action.take()?(self, false),
            Dialog::Password { question, value } => {
                self.engine.queue().answer_password(question.id, Some(std::mem::take(value)));
            }
            Dialog::StarterPack { .. } => self.engine.install_starter_pack(),
            Dialog::Update => self.apply_release(),
            Dialog::Batch(b) => self.start_batch(b),
            Dialog::Import => self.engine.import_run(),
            Dialog::Move { .. } | Dialog::Tags { .. } | Dialog::Character(_) | Dialog::Fetching { .. } | Dialog::About => {}
        }
        Some(())
    }

    /// `Some(true)` to go ahead, `Some(false)` to close.
    fn dialog_content(&mut self, ui: &mut Ui, d: &mut Dialog) -> Option<bool> {
        let lang = self.lang.clone();
        // Not the key that asked.
        let enter = ui.enabled && !self.dialog_new && ui.ctx.input.key_once(Key::Enter);
        match d {
            Dialog::Confirm { title, text, button, .. } => {
                ui.subheading(title);
                ui.secondary(text);
                buttons(ui, lang.get("common.cancel"), button, *button == lang.get("common.delete")).or(enter.then_some(true))
            }
            Dialog::Prompt { title, value, .. } => {
                ui.subheading(title);
                let w = ui.available_width();
                ui.add(TextEdit::new(value).width(w).grab(self.dialog_new));
                let ok = flairx_core::fsx::is_valid_name(value.trim());
                if !ok && !value.is_empty() {
                    ui.caption(lang.get("errors.invalid_name"));
                }
                let r = buttons(ui, lang.get("common.cancel"), lang.get("common.ok"), false).or(enter.then_some(true));
                r.filter(|go| ok || !go)
            }
            Dialog::Conflict { category, active, never_again, .. } => {
                ui.subheading(category);
                ui.secondary(lang.get("library.conflict_ask"));
                for name in active {
                    c::status(ui, true, name);
                }
                ui.checkbox(never_again, lang.get("library.conflict_dont_ask_again"));
                buttons(ui, lang.get("common.cancel"), lang.get("library.conflict_activate"), false)
            }
            Dialog::Locked { name, .. } => {
                ui.subheading(lang.get("errors.folder_locked"));
                ui.secondary(&lang.format("errors.folder_locked_about", &[name]));
                buttons(ui, lang.get("common.cancel"), lang.get("common.retry"), false)
            }
            Dialog::Tags { paths, value } => self.tags_dialog(ui, paths, value),
            Dialog::Batch(b) => self.batch_dialog(ui, b),
            Dialog::Import => self.import_dialog(ui),
            Dialog::Move { paths, name, from, filter } => {
                ui.subheading(lang.get("library.move"));
                ui.secondary(&lang.format("library.move_to", &[name]));
                let w = ui.available_width();
                ui.add(TextEdit::new(filter).hint(lang.get("common.search")).search().width(w).grab(self.dialog_new));
                let needle = filter.to_lowercase();
                let list: Vec<_> = self
                    .library
                    .categories
                    .iter()
                    .filter(|c| c.name != *from && c.name.to_lowercase().contains(&needle))
                    .cloned()
                    .collect();
                let mut picked = None;
                let scroll = ScrollArea::new().id("move").height(300.0).fade(4.0, 10.0).row_gap(0.0);
                scroll.show_rows(ui, 34.0, list.len(), |ui, rows| {
                    for cat in &list[rows] {
                        let icon = cat.icon.as_ref().and_then(|p| self.pics.file(ui.ctx, p, 64));
                        let row = c::Row::new(c::Lead::Picture(icon), &cat.name).count(cat.count).show(ui).0;
                        if row.clicked {
                            picked = Some(cat.name.clone());
                        }
                    }
                });
                if let Some(target) = picked {
                    self.move_to(paths, &target);
                    return Some(false);
                }
                let w = ui.available_width();
                ui.add(Button::new(lang.get("common.cancel")).width(w)).clicked().then_some(false)
            }
            Dialog::Character(choice) => self.choose_character(ui, choice),
            Dialog::Fetching { name, .. } => self.fetching(ui, name),
            Dialog::Install(form) => self.install_form(ui, form),
            Dialog::There { title, text, keep, replace: over, action } => {
                ui.subheading(title);
                ui.secondary(text);
                ui.space(8.0);
                let w = (ui.available_width() - 10.0) * 0.5;
                let (mut add, mut replace) = (false, false);
                ui.horizontal(|ui| {
                    ui.spacing = 10.0;
                    replace = ui.add(Button::new(lang.get(over)).width(w)).clicked();
                    add = ui.add(Button::new(lang.get(keep)).width(w).prominent()).clicked();
                });
                if replace && let Some(action) = action.take() {
                    action(self, true);
                    return Some(false);
                }
                let w = ui.available_width();
                let cancel = ui.add(Button::new(lang.get("common.cancel")).width(w)).clicked();
                if add || enter { Some(true) } else { cancel.then_some(false) }
            }
            Dialog::Password { question, value } => {
                ui.subheading(lang.get("errors.password_title"));
                ui.secondary(&lang.format("errors.password_ask", &[&question.file]));
                let w = ui.available_width();
                ui.add(TextEdit::new(value).width(w).grab(self.dialog_new));
                if question.again {
                    c::line(ui, lang.get("errors.password_wrong"), TextStyle::new(12.0), design::BAD);
                }
                let r = buttons(ui, lang.get("common.cancel"), lang.get("library.unpack"), false).or(enter.then_some(true));
                r.filter(|go| !go || !value.is_empty())
            }
            Dialog::StarterPack { never_again } => {
                ui.subheading(lang.get("game.starter_pack_ready"));
                ui.secondary(lang.get("game.starter_pack_about"));
                ui.checkbox(never_again, lang.get("game.starter_pack_dont_show_again"));
                let r = buttons(ui, lang.get("game.starter_pack_no_thanks"), lang.get("game.starter_pack_download"), false);
                if let (Some(false), true, Some(game)) = (r, *never_again, self.settings.game()) {
                    self.engine.dismiss_starter_pack(game);
                }
                r
            }
            Dialog::Update => {
                let r = self.engine.release()?;
                ui.subheading(&format!("{}  {}", lang.get("update.new_version_available"), r.version));
                let mut about = format!("{} {}", lang.get("update.current_version"), flairx_core::APP_VERSION);
                if r.changes.len() > 1 {
                    about += &format!("  ·  {}", lang.format("update.versions_since", &[&r.changes.len()]));
                }
                ui.secondary(&about);
                if self.notes.0 != r.version {
                    self.notes = (r.version.clone(), r.changes.iter().map(|c| Document::new(&c.notes)).collect());
                }
                let height = (ui.ctx.screen.height() - 330.0).clamp(160.0, 440.0);
                let notes = ScrollArea::new().id("notes").height(height).fade(4.0, 12.0);
                let link = notes.show(ui, |ui| changes(ui, &r.changes, &self.notes.1));
                if let Some(address) = link {
                    self.engine.report(flairx_core::platform::open(&address));
                }
                if ui.add(Button::new(lang.get("update.skip_version")).plain()).clicked() {
                    self.engine.skip_release();
                    return Some(false);
                }
                buttons(ui, lang.get("common.close"), lang.get("common.download_and_install"), false)
            }
            Dialog::About => self.about(ui),
        }
    }
}

/// What is new in each of these versions. Returns the address of a link that
/// was clicked.
fn changes(ui: &mut Ui, list: &[Change], notes: &[Document]) -> Option<String> {
    let (dim, accent) = (ui.surface.secondary_color(), ui.ctx.theme.accent);
    let mut clicked = None;
    for (n, (c, doc)) in list.iter().zip(notes).enumerate() {
        ui.spacing = 7.0;
        if n > 0 {
            ui.space(8.0);
            ui.separator();
            ui.space(4.0);
        }
        ui.horizontal(|ui| {
            ui.styled_text(&c.version, TextStyle::new(18.0).weight(Weight::Bold), accent);
            ui.styled_text(&c.date, TextStyle::new(12.0), dim);
        });
        clicked = doc.show(ui, &c.version).or(clicked);
    }
    clicked
}
