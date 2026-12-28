//! What to download from the page of a mod, and what to do with the old
//! version.

use std::path::{Path, PathBuf};

use flairx_core::gamebanana::{Entry, File};
use flairx_core::install::Request;
use flairx_core::lang::Lang;
use flairx_core::{NoticeKind, fsx, gamebanana, library, modjson};
use rust_glass::input::Key;
use rust_glass::prelude::*;

use crate::browse::{short, size};
use crate::components as c;
use crate::design::CORNER;
use crate::dialogs::Dialog;
use crate::shell::{Shell, gb_id};

/// What happens to the pictures of a mod that is installed.
const PICTURES: [&str; 3] = ["browse.pictures_keep", "browse.pictures_add", "browse.pictures_replace"];
const KEEP: usize = 0;
const REPLACE: usize = 2;

pub struct InstallForm {
    request: Request,
    picked: Vec<bool>,
    /// One of [`PICTURES`]; for a new mod anything but `KEEP` downloads them.
    pictures: usize,
    /// Installed copies, and the one to update.
    copies: Vec<PathBuf>,
    copy: usize,
}

impl InstallForm {
    pub fn new(e: &Entry, category: String, copies: Vec<PathBuf>, copy: usize, only_pictures: bool) -> Self {
        let mut request = Request::of(e, category);
        let installed = !copies.is_empty();
        // An update changes nothing the user did not ask for.
        let pictures = match (installed, only_pictures) {
            _ if request.previews.is_empty() => KEEP,
            (true, false) => KEEP,
            _ => 1,
        };
        if only_pictures {
            request.files.clear();
        }
        Self {
            // One file needs no choice, several need a look.
            picked: vec![request.files.len() == 1; request.files.len()],
            pictures,
            copies,
            copy,
            request,
        }
    }

    pub fn with_files(mut self, picked: &[bool]) -> Self {
        self.picked = picked.to_vec();
        self
    }

    /// What is to be done, as chosen.
    pub fn request(&self) -> Request {
        let mut r = self.request.clone();
        let mut picked = self.picked.iter();
        r.files.retain(|_| picked.next() == Some(&true));
        if self.pictures == KEEP {
            r.previews.clear();
        }
        r.replace_previews = self.pictures == REPLACE;
        r.folder = self.copies.get(self.copy).cloned();
        r
    }

    fn chosen(&self) -> impl Iterator<Item = &File> {
        self.request.files.iter().zip(&self.picked).filter(|(_, on)| **on).map(|(f, _)| f)
    }

    fn is_ready(&self) -> bool {
        let r = &self.request;
        let any = if r.files.is_empty() { self.pictures != KEEP } else { self.chosen().next().is_some() };
        let place = !self.copies.is_empty() || fsx::is_valid_name(r.category.trim()) && fsx::is_valid_name(r.name.trim());
        any && place
    }
}

impl Shell {
    /// Asks what to install of a mod, or to update in `folder`, wherever the
    /// user is. The dialog is there at once and waits for GameBanana.
    pub fn install(&mut self, id: u64, name: &str, folder: Option<&Path>) {
        let folder = folder.map(Path::to_path_buf);
        self.ask(Dialog::Fetching { id, name: name.into() });
        self.work(
            move |_| gamebanana::details(id),
            move |s, result| {
                // Cancelled, or asked for another one since.
                if !s.dialog_open || !matches!(s.dialog, Some(Dialog::Fetching { id: now, .. }) if now == id) {
                    return;
                }
                match result {
                    Ok(e) if e.files.as_ref().is_some_and(|f| !f.is_empty()) => s.ask_install(&e, folder.as_deref(), false),
                    Ok(_) => {
                        s.dialog_open = false;
                        let text = s.lang.get("browse.no_files_available");
                        s.engine.notify(NoticeKind::Warning, text);
                    }
                    Err(e) => {
                        s.dialog_open = false;
                        s.page_failed(id, &e);
                    }
                }
            },
        );
    }

    /// While the files of a mod are on their way.
    pub fn fetching(&mut self, ui: &mut Ui, name: &str) -> Option<bool> {
        ui.subheading(name);
        let w = ui.available_width();
        let r = ui.allocate(vec2(w, 120.0));
        let middle = Rect::from_center_size(r.center(), Vec2::splat(34.0));
        ui.in_rect("wait", middle, |ui| ui.add(Spinner::new().size(34.0)));
        ui.add(Button::new(self.lang.get("common.cancel")).width(w)).clicked().then_some(false)
    }

    /// The same for the mod whose page is open.
    pub fn install_dialog(&mut self, only_pictures: bool) {
        let Some(e) = self.browser.details.clone() else { return };
        let folder = self.browser.installed.clone();
        self.ask_install(&e, folder.as_deref(), only_pictures);
    }

    fn ask_install(&mut self, e: &Entry, folder: Option<&Path>, only_pictures: bool) {
        let mods = self.library.mods.iter().filter(|m| gb_id(&m.url) == Some(e.id));
        let copies: Vec<PathBuf> = mods.map(|m| m.path.clone()).collect();
        let copy = copies.iter().position(|p| Some(&**p) == folder).unwrap_or(0);
        let form = InstallForm::new(e, self.engine.category_of(e), copies, copy, only_pictures);
        self.ask(Dialog::Install(Box::new(form)));
    }

    /// `Some(true)` to start, `Some(false)` to close.
    pub fn install_form(&mut self, ui: &mut Ui, f: &mut InstallForm) -> Option<bool> {
        let lang = self.lang.clone();
        let installed = !f.copies.is_empty();
        let only_pictures = f.request.files.is_empty();
        let (title, go) = match (only_pictures, installed) {
            (true, _) => (lang.get("browse.download_previews").to_owned(), lang.get("browse.download_previews").to_owned()),
            (_, true) => (lang.get("browse.download_and_update_mod").to_owned(), lang.get("browse.download_and_update").to_owned()),
            _ => (lang.get("browse.download_and_install_mod").to_owned(), lang.get("common.download_and_install").to_owned()),
        };
        ui.subheading(&title);
        let about = [f.request.name.as_str(), &f.request.author, &f.request.version];
        let about: Vec<&str> = about.into_iter().skip(usize::from(!installed)).filter(|t| !t.trim().is_empty()).collect();
        let dim = ui.surface.secondary_color();
        c::line(ui, &about.join("  ·  "), TextStyle::new(12.5), dim);
        ui.space(4.0);
        if installed {
            which_copy(ui, &lang, f);
        } else {
            self.name_and_category(ui, &lang, &mut f.request);
        }
        if !only_pictures {
            let count = f.request.files.len();
            let label = lang.get("browse.select_files_to_download").to_owned();
            c::group_label(ui, &if count > 1 { format!("{label} ({count})") } else { label });
            file_list(ui, f);
        }
        pictures(ui, &lang, f);
        if installed && !only_pictures {
            option(ui, &mut f.request.clean, lang.get("browse.clean_install"), lang.get("browse.clean_about"));
            option(ui, &mut f.request.backup, lang.get("status_keeper.create_backup"), lang.get("browse.zip_about"));
        }
        ui.space(8.0);
        let bytes: u64 = f.chosen().map(|f| f.size).sum();
        let go = if bytes > 0 { format!("{go}  ·  {}", size(bytes)) } else { go };
        let ready = f.is_ready();
        let enter = ready && ui.enabled && ui.ctx.input.key(Key::Enter);
        let w = ui.available_width();
        ui.horizontal(|ui| {
            ui.spacing = 10.0;
            let no = ui.add(Button::new(lang.get("common.cancel")).width(w * 0.3)).clicked();
            let go = Button::new(&go).icon(Icon::Download).width(w * 0.7 - 10.0).prominent();
            let yes = ui.add_enabled(ready, |ui| ui.add(go)).clicked() || enter;
            if yes { Some(true) } else { no.then_some(false) }
        })
    }

    fn name_and_category(&mut self, ui: &mut Ui, lang: &Lang, r: &mut Request) {
        ui.grid(2, 12.0, |ui, i| {
            let (key, value) = if i == 0 { ("browse.mod_name", &mut r.name) } else { ("browse.category", &mut r.category) };
            c::group_label(ui, lang.get(key).trim_end_matches(':'));
            let w = ui.available_width();
            ui.add(TextEdit::new(value).width(w));
        });
        let typed = r.category.trim().to_owned();
        if self.library.categories.iter().any(|c| fsx::eq_ci(&c.name, &typed)) {
            return;
        }
        // Categories of the library that fit what is typed.
        let needle = typed.to_lowercase();
        let near = self.library.categories.iter().filter(|c| c.name.to_lowercase().contains(&needle)).take(3);
        ui.horizontal(|ui| {
            if fsx::is_valid_name(&typed) {
                ui.caption(&lang.format("categories.will_be_created", &[&typed]));
                for c in near {
                    if ui.add(Button::new(&c.name).small()).clicked() {
                        r.category.clone_from(&c.name);
                    }
                }
            } else {
                ui.caption(lang.get("browse.enter_category_name"));
            }
        });
    }
}

/// The folder that is updated. With several copies it can be chosen.
fn which_copy(ui: &mut Ui, lang: &Lang, f: &mut InstallForm) {
    let label = |p: &PathBuf| {
        let category = p.parent().map(fsx::name_of).unwrap_or_default();
        format!("{category} / {}", library::clean_name(&fsx::name_of(p)))
    };
    let names: Vec<String> = f.copies.iter().map(label).collect();
    c::group_label(ui, lang.get("browse.installed"));
    if let [one] = &names[..] {
        let color = ui.surface.text_color();
        c::line(ui, one, TextStyle::new(13.5), color);
        return;
    }
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let w = ui.available_width();
    ComboBox::new(&mut f.copy, &names).width(w).show(ui);
}

pub const FILE: f32 = 50.0;

fn file_list(ui: &mut Ui, f: &mut InstallForm) {
    const GAP: f32 = 4.0;
    let files = &f.request.files;
    // What the rest of the dialog leaves in the window, in whole rows.
    let rest = if f.copies.is_empty() { 440.0 } else { 540.0 };
    let most = ((ui.ctx.screen.height() - rest) / (FILE + GAP)).floor().clamp(3.0, 9.0);
    let h = (files.len() as f32).min(most) * (FILE + GAP) - GAP;
    let scroll = ScrollArea::new().id("files").height(h).fade(2.0, 6.0).row_gap(GAP);
    scroll.show_rows(ui, FILE, files.len(), |ui, rows| {
        for i in rows {
            if file_row(ui, &files[i], f.picked[i]) {
                f.picked[i] ^= true;
            }
        }
    });
}

/// Name and description, and size, downloads and day at the end. True when
/// it was clicked.
pub fn file_row(ui: &mut Ui, f: &File, on: bool) -> bool {
    let w = ui.available_width();
    let row = ui.allocate_response(vec2(w, FILE), Sense::Click);
    ui.ctx.focusable(row.id);
    let (fill, strong, accent) = (ui.surface.fill_color(), ui.surface.strong_fill_color(), ui.ctx.theme.accent);
    let (text, dim) = (ui.surface.text_color(), ui.surface.secondary_color());
    let r = row.rect;
    let tick = rect(r.min.x + 12.0, r.center().y - 9.0, 18.0, 18.0);
    {
        let mut p = ui.painter();
        p.fill(r, CORNER, if row.hovered { strong } else { fill });
        if on {
            p.stroke(r.shrink(0.5), CORNER, 1.0, accent);
            p.fill(tick, 5.0, accent);
            p.icon(tick.center(), 12.0, Icon::Check, Color::WHITE);
        } else {
            p.stroke(tick, 5.0, 1.5, dim);
        }
    }
    ui.focus_ring(row.id, r, CORNER);
    if let Some(n) = ui.access(row.id, rust_glass::accessibility::Role::CheckBox, r) {
        n.label(&f.name).selected(on);
    }
    let (bold, small) = (TextStyle::new(13.5).weight(Weight::Medium), TextStyle::new(11.5));
    let day = modjson::unix_date(f.added).unwrap_or_default();
    let ends = [size(f.size), format!("{}   {day}", if f.downloads > 0 { short(f.downloads) } else { String::new() })];
    let mut taken = 0.0_f32;
    for (i, end) in ends.iter().enumerate() {
        let l = ui.layout_text(end.trim(), &small);
        let at = vec2(r.max.x - 12.0 - l.size.x, r.min.y + 9.0 + 18.0 * i as f32);
        ui.painter().text(at, &l, if i == 0 { text } else { dim });
        taken = taken.max(l.size.x);
        if i == 1 && f.downloads > 0 {
            ui.painter().icon(vec2(at.x - 9.0, at.y + l.size.y * 0.5), 11.0, Icon::Download, dim);
            taken += 18.0;
        }
    }
    let left = r.min.x + 42.0;
    let room = r.max.x - 28.0 - taken - left;
    let about = f.description.as_deref().unwrap_or_default().trim();
    let name = c::fit(ui, &f.name, &bold, room);
    let y = if about.is_empty() { 16.0 } else { 7.0 };
    c::text_at(ui, vec2(left, r.min.y + y), &name, bold, text);
    let about = c::fit(ui, about, &small, room);
    c::text_at(ui, vec2(left, r.min.y + 27.0), &about, small, dim);
    row.clicked
}

fn pictures(ui: &mut Ui, lang: &Lang, f: &mut InstallForm) {
    let count = f.request.previews.len();
    if count == 0 {
        ui.space(2.0);
        ui.caption(lang.get("browse.no_previews_available"));
    } else if f.copies.is_empty() {
        let mut on = f.pictures != KEEP;
        let label = format!("{} ({count})", lang.get("browse.download_previews"));
        ui.space(2.0);
        ui.checkbox(&mut on, &label);
        f.pictures = usize::from(on);
    } else {
        c::group_label(ui, &format!("{} ({count})", lang.get("common.pictures")));
        // Only pictures: keeping the old ones would do nothing.
        let first = usize::from(f.request.files.is_empty());
        let names: Vec<&str> = PICTURES[first..].iter().map(|k| lang.get(k)).collect();
        let mut at = f.pictures.saturating_sub(first);
        let w = ui.available_width();
        ui.add(Segmented::new(&mut at, &names).width(w));
        f.pictures = at + first;
    }
}

/// A choice with what it means below it.
pub fn option(ui: &mut Ui, on: &mut bool, title: &str, about: &str) {
    ui.space(2.0);
    ui.checkbox(on, title);
    let before = std::mem::replace(&mut ui.spacing, 0.0);
    ui.padded(vec2(31.0, 0.0), |ui| ui.caption(about));
    ui.spacing = before;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(files: usize) -> Entry {
        let files: Vec<String> = (0..files).map(|i| format!(r#"{{"_idRow":{i},"_sFile":"{i}.zip"}}"#)).collect();
        let media = r#"[{"_sType":"screenshot","_sBaseUrl":"https://i","_sFile":"a.jpg"}]"#;
        let text = format!(r#"{{"_idRow":1,"_sName":"A/B","_aFiles":[{}],"_aPreviewMedia":{media}}}"#, files.join(","));
        serde_json::from_str(&text).expect("valid")
    }

    #[test]
    fn an_update_takes_nothing_away_by_itself() {
        let copies = vec![PathBuf::from("A/One"), PathBuf::from("A/Two")];
        let f = InstallForm::new(&entry(1), "A".into(), copies, 1, false);
        let r = f.request();
        assert!(f.is_ready() && !r.clean && !r.replace_previews && r.previews.is_empty());
        assert_eq!((r.files.len(), r.folder), (1, Some("A/Two".into())));
    }

    #[test]
    fn of_several_files_none_is_chosen() {
        let mut f = InstallForm::new(&entry(2), "A".into(), vec![], 0, false);
        assert!(!f.is_ready() && f.request().files.is_empty());
        assert_eq!((f.request().previews.len(), f.request().name.as_str()), (1, "A B"));
        f.picked[1] = true;
        assert!(f.is_ready());
        assert_eq!(f.request().files[0].name, "1.zip");
    }
}
