//! What the search of the settings finds: its pages and single settings.

use flairx_core::lang::Lang;
use flairx_core::platform;
use flairx_core::settings::Settings;
use rust_glass::prelude::*;
use rust_glass::widgets::scroll::{scroll_offset, set_scroll_offset};

use crate::components::{self as c, Lead, ROW, Row};
use crate::design;
use crate::library_page::Grid;
use crate::settings_page::{TABS, Tab};
use crate::shell::{Page, Shell};

const MOST: usize = 40;
const HEIGHT: f32 = ROW + 12.0;
const WIDE: f32 = 380.0;
const STEP: f32 = HEIGHT + 8.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum To {
    Tab(Tab),
    /// A setting, by the key of its title.
    Setting(Tab, &'static str),
}

#[derive(Clone, Copy, Debug)]
pub struct Place {
    to: To,
    icon: Icon,
    title: &'static str,
    /// Of what it belongs to.
    part: &'static str,
}

/// Titles and descriptions of the settings, as their pages show them. The
/// robot in `robot.rs` fails when one of a page is not here.
const SETTINGS: [(Tab, &[(&str, &str)]); 11] = [
    (Tab::General, &[
        ("settings.language", ""),
        ("settings.theme", ""),
        ("common.tile_size", ""),
        ("settings.material", "settings.material_about"),
        ("settings.clarity", "settings.clarity_about"),
        ("settings.strong_graphics", "settings.strong_graphics_about"),
        ("settings.reduce_motion", "settings.reduce_motion_about"),
        ("settings.trail", ""),
        ("settings.hand_cursor", "settings.hand_cursor_about"),
        ("settings.more_contrast", "settings.more_contrast_about"),
        ("settings.hide_nsfw", "settings.hide_nsfw_about"),
        ("settings.cover_nsfw", "settings.cover_nsfw_about"),
        ("settings.remember_place", "settings.remember_place_about"),
        ("settings.minimize_to_tray", "settings.minimize_to_tray_about"),
        ("settings.as_admin", "settings.as_admin_about"),
        ("settings.skip_xxmi_launcher", "settings.skip_xxmi_launcher_about"),
        ("update.updates", "update.check_for_updates"),
        ("update.source", "update.source_about"),
        ("update.page", "update.page_about"),
        ("update.github", ""),
        ("update.gitlab", ""),
        ("update.official", "update.official_about"),
        ("update.force", "update.force_about"),
    ]),
    (Tab::Library, &[
        ("settings_library.xxmi_root", ""),
        ("game.prefix", "game.prefix_about"),
        ("game.proton", "game.proton_about"),
        ("game.vcrun", "game.vcrun_about"),
        ("game.steam_options", "game.steam_options_about"),
        ("settings_library.auto_reload_mods", "settings_library.reload_about"),
        ("settings_library.auto_deactivate_conflicting_mods", "settings_library.one_mod_about"),
        ("settings_library.ask_conflict", "settings_library.ask_conflict_about"),
        ("library.active_mods_to_top", ""),
        ("library.hide_broken", ""),
        ("settings_library.hide_empty_categories", ""),
        ("settings_library.pinned_categories", "settings_library.pinned_about"),
        ("settings_library.hidden_categories", "settings_library.hidden_categories_about"),
        ("settings_library.shuffle_excluded_categories", "settings_library.shuffle_excluded_categories_about"),
        ("settings_library.conflict_excluded_categories", "settings_library.conflict_excluded_categories_about"),
    ]),
    (Tab::GameBanana, &[
        ("settings_gamebanana.fetch_authors", "settings_gamebanana.fetch_authors_about"),
        ("settings_gamebanana.fetch_missing_previews", "settings_gamebanana.fetch_missing_previews_about"),
        ("settings_gamebanana.fetch_all_previews", "settings_gamebanana.fetch_all_previews_about"),
        ("settings_gamebanana.create_category_folders", "settings_gamebanana.create_category_folders_about"),
        ("game.starter_pack_get", "game.starter_pack_get_about"),
        ("settings_gamebanana.auto_update_enabled", "settings_gamebanana.auto_update_enabled_about"),
        ("settings.auto_update_interval", ""),
        ("settings_gamebanana.fast_download", "settings_gamebanana.fast_download_about"),
        ("settings_gamebanana.max_connections", "settings_gamebanana.max_connections_about"),
        ("settings_gamebanana.max_jobs", "settings_gamebanana.max_jobs_about"),
        ("settings_gamebanana.blacklisted_authors", ""),
        ("settings_gamebanana.blacklisted_keywords", ""),
    ]),
    (Tab::Pictures, &[
        ("pictures.optimize_previews", "pictures.manual_mode_about"),
        ("pictures.image_format", "pictures.image_format_about"),
        ("pictures.conversion_quality", "pictures.quality_about"),
        (
            "pictures.auto_create_mod_thumbnails",
            "pictures.auto_create_mod_thumbnails_about",
        ),
        ("pictures.image_crop_type", ""),
        (
            "pictures.preview_before_crop",
            "pictures.preview_before_crop_about",
        ),
        ("pictures.thread_count", ""),
        ("pictures.reoptimize", "pictures.reoptimize_about"),
        ("pictures.create_backups", "pictures.create_backups_about"),
        ("pictures.keep_originals", "pictures.keep_originals_about"),
        ("pictures.screenshot_directory", ""),
    ]),
    (Tab::Keys, &[
        ("keys.on", ""),
        ("common.reload", ""),
        ("library.shuffle_active_mods", ""),
        ("library.deactivate_all_mods", ""),
        ("keys.global", "keys.global_about"),
    ]),
    (Tab::Overlay, &[
        ("keys.section_preview", "keys.overlay_about"),
        ("settings.theme", ""),
        ("keys.hotkeys_side", ""),
        ("keys.toggle_hotkey", ""),
        ("keys.overlay_linux", "keys.overlay_linux_about"),
        ("keys.gamepad_enabled", "keys.gamepad_enabled_about"),
        ("keys.vibrate_on_nav", ""),
        ("keys.toggle_overlay_combo", ""),
        ("keys.select_button", ""),
        ("keys.back_button", ""),
        ("keys.pad_next_view", ""),
        ("keys.pad_prev_view", ""),
        ("keys.next_category", ""),
        ("keys.prev_category", ""),
        ("keys.mod_favorite", ""),
        ("keys.category_favorite", ""),
        ("keys.hotkeys_button", ""),
        ("keys.pad_layout", "keys.pad_layout_about"),
    ]),
    (Tab::Web, &[
        ("panel.on", "panel.on_about"),
        ("panel.address", ""),
        ("panel.new_device", "panel.scan"),
        ("panel.cert", "panel.cert_here_about"),
        ("panel.cert_here", "panel.cert_here_about"),
        ("panel.cert_print", ""),
        ("panel.cert_own", "panel.cert_own_about"),
        ("panel.network", "panel.network_about"),
        ("panel.port", ""),
    ]),
    (Tab::StatusKeeper, &[
        ("status_keeper.manual_sync", "status_keeper.manual_sync_about"),
        ("status_keeper.dynamic_sync", "status_keeper.sync_about"),
        ("status_keeper.create_backup", ""),
        ("status_keeper.restore_backup", "status_keeper.restore_backup_about"),
    ]),
    (Tab::Backups, &[("backups.create", "backups.create_about")]),
    (Tab::Log, &[
        ("log.level", ""),
        ("log.anonymize_logs", "log.anonymize_logs_about"),
        ("Application.log", "log.file_about"),
        ("log.report", "log.report_about"),
        ("log.last", ""),
    ]),
    (Tab::Advanced, &[
        ("settings.folders", ""),
        ("keys.search_title", "keys.hotkeys_about"),
        ("settings.clean_json", "settings.clean_json_about"),
        ("F10", "settings.f10_about"),
        ("settings.report_issue", ""),
        ("settings.reset", "settings.reset_about"),
    ]),
];

/// Some settings are only on their page where they make sense.
fn is_shown(title: &str, s: &Settings) -> bool {
    match title {
        "settings.trail" => !s.reduce_motion,
        "settings.cover_nsfw" => !s.hide_nsfw_mods,
        "settings_library.ask_conflict" => !s.auto_deactivate_conflicting_mods,
        "settings.minimize_to_tray" => platform::HAS_TRAY,
        "settings_gamebanana.max_connections" => s.fast_download_enabled,
        "game.starter_pack_get" => s.game().is_some_and(flairx_core::install::has_starter_pack),
        "game.prefix" | "game.proton" | "game.vcrun" | "game.steam_options" => cfg!(not(windows)),
        "keys.global" | "keys.toggle_hotkey" => platform::HAS_GLOBAL_KEYS,
        "settings.as_admin" => platform::HAS_ADMIN,
        "panel.cert_here" => cfg!(windows) && s.web_panel_enabled,
        web if web.starts_with("panel.") => s.web_panel_enabled || web == "panel.on",
        "keys.overlay_linux" => !platform::HAS_GLOBAL_KEYS,
        "keys.vibrate_on_nav" => cfg!(windows) && s.gamepad_enabled,
        "keys.toggle_overlay_combo" => s.gamepad_enabled,
        "keys.select_button" | "keys.back_button" => s.gamepad_enabled,
        "keys.next_category" | "keys.prev_category" => s.gamepad_enabled,
        "keys.mod_favorite" | "keys.category_favorite" => s.gamepad_enabled,
        pad if pad.starts_with("keys.pad_") => s.gamepad_enabled,
        _ => true,
    }
}

/// Small letters without the marks that people leave out when they type.
fn plain(text: &str) -> String {
    let simple = |c: char| match c {
        'ą' | 'á' | 'à' | 'â' | 'ä' | 'ã' => 'a',
        'ć' | 'ç' | 'č' => 'c',
        'ę' | 'é' | 'è' | 'ê' | 'ë' | 'ě' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ł' => 'l',
        'ń' | 'ñ' | 'ň' => 'n',
        'ó' | 'ò' | 'ô' | 'ö' | 'õ' => 'o',
        'ś' | 'š' => 's',
        'ú' | 'ù' | 'û' | 'ü' | 'ů' => 'u',
        'ź' | 'ż' | 'ž' => 'z',
        c => c,
    };
    text.to_lowercase().chars().map(simple).collect()
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

/// Every word that is looked for starts one of `text`, or all of them are in
/// it when spaces do not count, as in "status keeper".
fn fits(text: &str, needle: &str) -> bool {
    let text = plain(text);
    let (all, wanted): (String, String) = (words(&text).collect(), words(needle).collect());
    wanted.chars().count() >= 4 && all.contains(&wanted)
        || words(needle).all(|n| words(&text).any(|w| w.starts_with(stem(n))))
}

/// Longer words may end in another way, as they do in many languages.
fn stem(word: &str) -> &str {
    let last = word.char_indices().last().map_or(0, |(i, _)| i);
    if word.chars().count() >= 5 { &word[..last] } else { word }
}

/// The places for a search, the best first. English names count as well.
fn find(l: &Lang, s: &Settings, search: &str) -> Vec<Place> {
    let needle = plain(search.trim());
    if words(&needle).map(|w| w.chars().count()).sum::<usize>() < 2 {
        return Default::default();
    }
    let has = |key: &str| !key.is_empty() && (fits(l.get(key), &needle) || fits(l.english(key), &needle));
    let mut found = Vec::new();
    for (tab, icon, part) in TABS {
        let page = has(part);
        if page {
            found.push((1, Place { to: To::Tab(tab), icon, title: part, part: "common.settings" }));
        }
        let of_tab = SETTINGS.iter().filter(|(t, _)| *t == tab).flat_map(|(_, list)| *list);
        for &(title, about) in of_tab.filter(|(title, _)| is_shown(title, s)) {
            let place = Place { to: To::Setting(tab, title), icon, title, part };
            if has(title) {
                found.push((2, place));
            } else if page {
                found.push((3, place));
            } else if has(about) {
                found.push((4, place));
            }
        }
    }
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, p)| p).take(MOST).collect()
}

/// A setting that was found: its page scrolls to it and lights it up.
#[derive(Clone, Copy)]
struct Reveal {
    title: Id,
    since: f64,
    /// How far it is from the middle of the page.
    away: Option<f32>,
}

/// For how long the page moves while its layout settles, and the light stays.
const SETTLES: f64 = 0.35;
const LIGHT: f64 = 2.4;

fn reveal_id() -> Id {
    Id::new("reveal")
}

/// Called with the place of every setting and block: lights up the one that was found.
pub fn mark(ui: &mut Ui, title: &str, r: Rect) {
    let Some(mut v) = ui.ctx.try_get::<Reveal>(reveal_id()) else { return };
    let age = ui.ctx.time - v.since;
    if age > LIGHT || v.title != Id::new(title) {
        return;
    }
    v.away = Some(r.center().y - ui.clip.center().y);
    ui.ctx.set(reveal_id(), v);
    let light = (age / 0.2).min((LIGHT - age) / 0.8).clamp(0.0, 1.0) as f32;
    let accent = ui.ctx.theme.accent;
    let r = r.expand(6.0);
    let mut p = ui.painter();
    p.fill(r, design::CORNER, accent.alpha(0.22 * light));
    p.stroke(r, design::CORNER, 1.5, accent.fade(light));
    ui.ctx.request_repaint();
}

/// Moves the scroll area `id` of the settings to what was found. Call before
/// the area is shown.
pub fn scroll_to_found(ui: &mut Ui, id: &'static str) {
    let Some(mut v) = ui.ctx.try_get::<Reveal>(reveal_id()) else { return };
    if ui.ctx.time - v.since > SETTLES {
        return;
    }
    if let Some(away) = v.away.take() {
        let at = scroll_offset(ui, id);
        set_scroll_offset(ui, id, at + vec2(0.0, away));
        ui.ctx.set(reveal_id(), v);
    }
    ui.ctx.request_repaint();
}

impl Shell {
    /// The settings that fit what is looked for, in the place of a page.
    pub fn found_settings(&mut self, ui: &mut Ui) {
        let places = find(&self.lang, &self.settings, &self.settings_page.search);
        if places.is_empty() {
            // The list it stands in scrolls, so it has no height of its own.
            ui.space(ui.ctx.screen.height() * 0.18);
            c::empty(ui, Icon::Search, self.lang.get("common.no_results"));
        } else {
            self.place_cards(ui, &places);
        }
    }

    fn place_cards(&mut self, ui: &mut Ui, places: &[Place]) {
        let lang = self.lang.clone();
        let (top, w) = (ui.next_pos(), ui.available_width());
        let grid = Grid::new(w, WIDE, 0.0);
        let mut go = None;
        for (i, p) in places.iter().enumerate() {
            let line = (i / grid.columns()) as f32 * STEP;
            let at = grid.place(i % grid.columns()).translate(top + vec2(0.0, line));
            let card = Rect::from_min_size(at.min, vec2(at.width(), HEIGHT));
            let fill = ui.surface.fill_color();
            ui.painter().fill(card, design::CORNER, fill);
            ui.in_rect(("place", i), card.shrink(6.0), |ui| {
                let part = if p.part.is_empty() { "" } else { lang.get(p.part) };
                if Row::new(Lead::Icon(p.icon), lang.get(p.title)).note(part).show(ui).0.clicked {
                    go = Some(*p);
                }
            });
        }
        ui.allocate(vec2(0.0, places.len().div_ceil(grid.columns()) as f32 * STEP));
        if let Some(p) = go {
            self.go_to(ui.ctx, p);
        }
    }

    fn go_to(&mut self, ctx: &mut Context, p: Place) {
        let tab = match p.to {
            To::Tab(tab) => tab,
            To::Setting(tab, title) => {
                let title = Id::new(self.lang.get(title));
                ctx.set(reveal_id(), Reveal { title, since: ctx.time, away: None });
                tab
            }
        };
        self.settings_page.search.clear();
        self.page = Page::Settings;
        self.settings_page.tab = tab;
        self.settings_page.recording = None;
    }
}

#[cfg(test)]
thread_local! {
    /// Titles of the settings that were drawn, for the robot.
    pub static SEEN: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Whether the search knows a setting with this title.
#[cfg(test)]
pub fn knows(l: &Lang, title: &str) -> bool {
    SETTINGS.iter().any(|(_, list)| list.iter().any(|(key, _)| l.get(key) == title))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn lang(code: &str) -> Lang {
        Lang::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Language"), code)
    }

    #[test]
    fn finds_places() {
        let s = Settings::default();
        for code in ["en", "pl"] {
            let l = lang(code);
            let first = |text: &str| find(&l, &s, text).first().map(|p| p.to);
            for text in ["status keeper", "StatusKeeper", "statusk"] {
                assert_eq!(first(text), Some(To::Tab(Tab::StatusKeeper)), "{text}");
            }
            assert_eq!(first("downloads at"), Some(To::Setting(Tab::GameBanana, "settings_gamebanana.max_jobs")));
            assert!(first("s").is_none() && first("").is_none() && first(" . ").is_none());
            assert!(find(&l, &s, "xqzv").is_empty() && find(&l, &s, "mod").len() > 6);
        }
        assert!(!find(&lang("pl"), &s, "kopia").is_empty(), "kopie, kopię");
        assert!(find(&lang("en"), &s, "gamebanana").iter().any(|p| p.to == To::Tab(Tab::GameBanana)));
        // Without the marks of the letters.
        assert_eq!(find(&lang("pl"), &s, "jezyk")[0].to, To::Setting(Tab::General, "settings.language"));
    }

    #[test]
    fn every_place_has_a_text() {
        let l = lang("en");
        for (title, about) in SETTINGS.iter().flat_map(|(_, list)| *list) {
            let literal = ["F10", "Application.log"].contains(title);
            assert!(literal || l.get(title) != *title, "{title}");
            assert!(about.is_empty() || l.get(about) != *about, "{about}");
        }
    }
}
