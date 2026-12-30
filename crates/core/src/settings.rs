//! `Settings.json` and `Favorites.json`, in the format the WinUI version of
//! FlairX wrote, so an existing installation keeps its configuration.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;

use crate::update::{self, Source};
use crate::error::Result;
use crate::fsx::{self, contains_ci};
use crate::game::Game;
use crate::gamebanana::{Author, Entry};

/// Category or mod names by game tag.
pub type PerGame = BTreeMap<String, Vec<String>>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Settings {
    pub language_file: Option<String>,
    /// The file above is the one that fits the system, and changes with it.
    pub language_of_system: bool,
    #[serde(rename = "XXMIRootDirectory")]
    pub xxmi_root_directory: String,
    #[serde(rename = "GameXXMIRootPaths")]
    pub game_xxmi_root_paths: BTreeMap<String, String>,
    /// Where games run on Linux, by tag: the Wine prefix and the Proton.
    /// Without one it is looked for.
    pub linux_prefixes: BTreeMap<String, String>,
    pub linux_protons: BTreeMap<String, String>,
    /// Games whose launch options in Steam the user has set.
    pub linux_steam_ready: Vec<String>,
    pub theme: String,
    pub backdrop_effect: String,
    /// The panel in the browser, for the local network.
    pub web_panel_enabled: bool,
    pub web_panel_port: i32,
    /// Of the network it is in. Empty: the one to the router.
    pub web_panel_address: String,
    /// `Errors`, `Normal` or `Detailed`.
    pub log_level: String,
    pub anonymize_logs_enabled: bool,
    pub minimize_to_tray_enabled: bool,
    pub hotkeys_enabled: bool,
    pub overlay_hotkeys_enabled: bool,
    pub show_orange_animation: bool,
    pub selected_preset_index: usize,
    pub selected_game_index: usize,
    pub window_width: f64,
    pub window_height: f64,
    pub window_x: f64,
    pub window_y: f64,
    pub window_maximized: bool,
    pub status_keeper_d3dx_user_ini_path: String,
    pub status_keeper_dynamic_sync_enabled: bool,
    pub active_mods_to_top_enabled: bool,
    pub auto_deactivate_conflicting_mods: bool,
    #[serde(rename = "SkipXXMILauncherEnabled")]
    pub skip_xxmi_launcher_enabled: bool,
    pub view_mode: String,
    pub reload_manager_hotkey: String,
    pub shuffle_active_mods_hotkey: String,
    pub deactivate_all_mods_hotkey: String,
    /// The two above are no longer the ones of versions before 5.0.2. Off in
    /// a file that does not say so.
    #[serde(default)]
    pub library_hotkeys_moved: bool,
    pub toggle_overlay_hotkey: String,
    pub overlay_theme: String,
    pub overlay_backdrop: String,
    /// Draw with the faster one of two graphics cards.
    pub strong_graphics: bool,
    pub overlay_width: i32,
    pub overlay_height: i32,
    pub overlay_x: i32,
    pub overlay_y: i32,
    pub send_f10_on_mod_change: bool,
    /// See [`Settings::wants_admin`].
    pub run_as_admin: Option<bool>,
    pub gamepad_enabled: bool,
    pub gamepad_toggle_overlay_combo: String,
    pub gamepad_select_button: String,
    pub gamepad_back_button: String,
    pub gamepad_next_view_button: String,
    pub gamepad_prev_view_button: String,
    pub gamepad_next_category_button: String,
    pub gamepad_prev_category_button: String,
    pub gamepad_category_favorite_button: String,
    pub gamepad_mod_favorite_button: String,
    /// Hides the overlay but for the hotkeys of the mod, and brings it back.
    pub gamepad_hotkeys_button: String,
    /// `Left` or `Right`: where the hotkeys are then.
    pub overlay_hotkeys_side: String,
    pub gamepad_vibrate_on_navigation: bool,
    pub overlay_last_category_path: Option<String>,
    pub overlay_last_mod_index: i32,
    pub overlay_last_mod_directory: Option<String>,
    pub overlay_last_show_active_only: bool,
    pub overlay_last_scroll_position: f64,
    pub dont_ask_category_conflict_again: bool,
    pub last_selected_category: Option<String>,
    pub last_selected_page: String,
    pub last_view_mode: Option<String>,
    pub remember_last_position: bool,
    #[serde(rename = "BlurNSFWThumbnails")]
    pub blur_nsfw_thumbnails: bool,
    pub game_banana_blacklisted_authors: Vec<String>,
    pub game_banana_blacklisted_tags: Vec<String>,
    /// Authors whose new mods the user wants to see.
    pub followed_authors: Vec<Author>,
    /// When the user looked at these last, by game, as a Unix time.
    pub followed_seen: BTreeMap<String, i64>,
    pub game_banana_auto_update_enabled: bool,
    pub game_banana_auto_update_interval_days: i32,
    pub game_banana_last_auto_update: String,
    /// Where new versions are looked for first: `GitHub` or `GitLab`.
    pub update_source: String,
    /// The page that says where they are, and the addresses.
    pub update_page: String,
    pub update_github: String,
    pub update_gitlab: String,
    /// What the page said last.
    pub update_said: Vec<String>,
    /// The update the user does not want to hear of.
    pub skipped_version: Option<String>,
    pub hide_broken_mods: bool,
    #[serde(rename = "HideNSFWMods")]
    pub hide_nsfw_mods: bool,
    /// In the GameBanana browser.
    pub hide_installed_mods: bool,
    pub hide_empty_categories: bool,
    pub fast_download_enabled: bool,
    pub max_download_connections: i32,
    /// Mods that are downloaded at the same time.
    pub max_download_jobs: i32,
    pub comments_login_prompt_dismissed: bool,
    pub game_banana_user_agent: Option<String>,
    pub runtime_check_dismissed_version: Option<String>,
    pub image_optimizer_jpeg_quality: i32,
    #[serde(rename = "ImageOptimizerWebPQuality")]
    pub image_optimizer_webp_quality: i32,
    pub image_format: String,
    pub image_optimizer_thread_count: i32,
    pub image_optimizer_create_backups: bool,
    pub image_optimizer_keep_originals: bool,
    pub image_crop_type: String,
    pub preview_before_crop: bool,
    pub use_wide_tile_format: bool,
    pub auto_create_mod_thumbnails: bool,
    pub image_optimizer_reoptimize: bool,
    pub screenshot_capture_directory: String,
    pub starter_pack_dismissed_games: String,
    pub pinned_categories: PerGame,
    pub hidden_categories: PerGame,
    pub shuffle_excluded_categories: PerGame,
    pub conflict_excluded_categories: PerGame,
    /// Shuffle, deactivate and reload also work outside the window. Off by
    /// default: other programs would not get them any more.
    pub library_hotkeys_global: bool,
    /// Folders of an import source are categories.
    pub import_nested: bool,
    /// What the window is made of: `Glass`, `Acrylic`, `Mica` or `None`.
    pub window_material: String,
    /// How much of what is behind the window shows, 0 to 100.
    pub glass_clarity: i32,
    pub reduce_motion: bool,
    /// What the pointer leaves behind: `Off`, `Lcd`, `Heat` or `Wind`.
    pub cursor_trail: String,
    /// Hands drawn by Kenney as the mouse pointer.
    pub hand_cursor: bool,
    pub increase_contrast: bool,
    /// Width of a tile in points.
    pub tile_size: i32,
    /// The same for GameBanana.
    pub browse_tile_size: i32,
    /// Width of the column at the left in points.
    pub rail_width: i32,
    /// Keys this version does not know, kept for the version that does.
    #[serde(flatten)]
    pub other: serde_json::Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language_file: None,
            language_of_system: false,
            xxmi_root_directory: r".\XXMI".into(),
            game_xxmi_root_paths: Default::default(),
            linux_prefixes: Default::default(),
            linux_protons: Default::default(),
            linux_steam_ready: Default::default(),
            theme: "Auto".into(),
            backdrop_effect: "Mica".into(),
            web_panel_enabled: false,
            web_panel_port: 8473,
            web_panel_address: String::new(),
            log_level: "Normal".into(),
            anonymize_logs_enabled: true,
            minimize_to_tray_enabled: false,
            hotkeys_enabled: true,
            overlay_hotkeys_enabled: true,
            show_orange_animation: true,
            selected_preset_index: 0,
            selected_game_index: 0,
            window_width: 1300.0,
            window_height: 720.0,
            window_x: -1.0,
            window_y: -1.0,
            window_maximized: false,
            status_keeper_d3dx_user_ini_path: String::new(),
            status_keeper_dynamic_sync_enabled: false,
            active_mods_to_top_enabled: true,
            auto_deactivate_conflicting_mods: true,
            skip_xxmi_launcher_enabled: false,
            view_mode: "Mods".into(),
            reload_manager_hotkey: "Ctrl+R".into(),
            shuffle_active_mods_hotkey: "Ctrl+Shift+M".into(),
            deactivate_all_mods_hotkey: "Ctrl+Shift+D".into(),
            library_hotkeys_moved: true,
            toggle_overlay_hotkey: "Alt+W".into(),
            overlay_theme: "Auto".into(),
            overlay_backdrop: "AcrylicThin".into(),
            strong_graphics: true,
            overlay_width: 1200,
            overlay_height: 720,
            overlay_x: -1,
            overlay_y: -1,
            send_f10_on_mod_change: true,
            run_as_admin: None,
            gamepad_enabled: false,
            gamepad_toggle_overlay_combo: "XB Back+XB Start".into(),
            gamepad_select_button: "XB A".into(),
            gamepad_back_button: "XB B".into(),
            gamepad_next_view_button: "XB RT".into(),
            gamepad_prev_view_button: "XB LT".into(),
            gamepad_next_category_button: "XB RB".into(),
            gamepad_prev_category_button: "XB LB".into(),
            gamepad_category_favorite_button: "XB X".into(),
            gamepad_mod_favorite_button: "XB Y".into(),
            gamepad_hotkeys_button: "XB RS".into(),
            overlay_hotkeys_side: "Right".into(),
            update_source: "GitHub".into(),
            update_page: update::PAGE.into(),
            update_github: update::default_address(Source::GitHub),
            update_gitlab: update::default_address(Source::GitLab),
            update_said: Vec::new(),
            gamepad_vibrate_on_navigation: false,
            overlay_last_category_path: None,
            overlay_last_mod_index: -1,
            overlay_last_mod_directory: None,
            overlay_last_show_active_only: false,
            overlay_last_scroll_position: 0.0,
            dont_ask_category_conflict_again: false,
            last_selected_category: None,
            last_selected_page: "ModGridPage".into(),
            last_view_mode: None,
            remember_last_position: true,
            blur_nsfw_thumbnails: true,
            game_banana_blacklisted_authors: Default::default(),
            game_banana_blacklisted_tags: Default::default(),
            followed_authors: Default::default(),
            followed_seen: Default::default(),
            game_banana_auto_update_enabled: false,
            game_banana_auto_update_interval_days: 7,
            game_banana_last_auto_update: "0001-01-01T00:00:00".into(),
            skipped_version: None,
            hide_broken_mods: false,
            hide_nsfw_mods: true,
            hide_installed_mods: false,
            hide_empty_categories: false,
            fast_download_enabled: true,
            max_download_connections: 4,
            max_download_jobs: 4,
            comments_login_prompt_dismissed: false,
            game_banana_user_agent: None,
            runtime_check_dismissed_version: None,
            image_optimizer_jpeg_quality: 85,
            image_optimizer_webp_quality: 90,
            image_format: "Classic".into(),
            image_optimizer_thread_count: 0,
            image_optimizer_create_backups: false,
            image_optimizer_keep_originals: false,
            image_crop_type: "Center".into(),
            preview_before_crop: false,
            use_wide_tile_format: false,
            auto_create_mod_thumbnails: false,
            image_optimizer_reoptimize: false,
            screenshot_capture_directory: String::new(),
            starter_pack_dismissed_games: String::new(),
            pinned_categories: Default::default(),
            hidden_categories: Default::default(),
            shuffle_excluded_categories: Default::default(),
            conflict_excluded_categories: Default::default(),
            library_hotkeys_global: false,
            import_nested: false,
            window_material: "Glass".into(),
            glass_clarity: 45,
            reduce_motion: false,
            cursor_trail: "Off".into(),
            hand_cursor: false,
            increase_contrast: false,
            tile_size: 186,
            browse_tile_size: 250,
            rail_width: 252,
            other: Default::default(),
        }
    }
}

/// How tiles and generated images are stored on disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    Jpeg,
    Webp,
}

impl ImageFormat {
    pub fn ext(self) -> &'static str {
        match self {
            ImageFormat::Jpeg => "jpg",
            ImageFormat::Webp => "webp",
        }
    }

    pub fn other(self) -> Self {
        match self {
            ImageFormat::Jpeg => ImageFormat::Webp,
            ImageFormat::Webp => ImageFormat::Jpeg,
        }
    }
}

/// The four lists of categories a user can keep per game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CategoryList {
    Pinned,
    Hidden,
    ShuffleExcluded,
    ConflictExcluded,
}

impl Settings {
    /// The game has to hear keys while another window is in front: F10, and
    /// what the panel in the browser presses.
    pub fn game_listens(&self) -> bool {
        self.send_f10_on_mod_change || self.web_panel_enabled
    }

    /// The game runs as administrator, and Windows lets no ordinary program
    /// press a key while it is in front. That is always so with the panel, as
    /// nobody is at the computer, unless the user decided otherwise.
    pub fn wants_admin(&self) -> bool {
        self.run_as_admin.unwrap_or(self.web_panel_enabled)
    }

    /// Whether a mod of GameBanana is not to be shown.
    pub fn blocks(&self, e: &Entry) -> bool {
        let name = e.name.to_lowercase();
        contains_ci(&self.game_banana_blacklisted_authors, e.author())
            || self.game_banana_blacklisted_tags.iter().any(|w| name.contains(&w.to_lowercase()))
            || self.hide_nsfw_mods && e.is_nsfw()
    }

    /// Takes over what differs between `before` and `after`, and keeps the
    /// rest: something else may have changed in the meantime.
    pub fn merge(&mut self, before: &Self, after: &Self) {
        let value = |s: &Self| serde_json::to_value(s).unwrap_or_default();
        let (mut now, before, after) = (value(self), value(before), value(after));
        let Some(after) = after.as_object() else { return };
        for (key, v) in after.iter().filter(|(key, v)| before.get(key) != Some(v)) {
            now[key] = v.clone();
        }
        match serde_json::from_value(now) {
            Ok(s) => *self = s,
            Err(e) => log::error!("settings: {e}"),
        }
    }

    /// Ctrl+S and Ctrl+D did their work at once, where every other program
    /// saves or makes a bookmark. Once: who wants them can choose them again.
    pub fn move_old_hotkeys(&mut self) {
        if std::mem::replace(&mut self.library_hotkeys_moved, true) {
            return;
        }
        let new = Self::default();
        for (key, old, new) in [
            (&mut self.shuffle_active_mods_hotkey, "Ctrl+S", new.shuffle_active_mods_hotkey),
            (&mut self.deactivate_all_mods_hotkey, "Ctrl+D", new.deactivate_all_mods_hotkey),
        ] {
            if key.eq_ignore_ascii_case(old) {
                *key = new;
            }
        }
    }

    /// The two switches for the log of older versions became one choice.
    pub fn take_old_logging(&mut self) {
        let mut was_on = |key| self.other.shift_remove(key) == Some(Value::Bool(true));
        let (errors, details) = (was_on("ErrorOnlyLogging"), was_on("GridLoggingEnabled"));
        if errors || details {
            self.log_level = if errors { "Errors" } else { "Detailed" }.into();
        }
    }

    pub fn game(&self) -> Option<Game> {
        Game::from_index(self.selected_game_index)
    }

    pub fn image_format(&self) -> ImageFormat {
        if self.image_format.eq_ignore_ascii_case("webp") { ImageFormat::Webp } else { ImageFormat::Jpeg }
    }

    pub fn list(&self, which: CategoryList, game: Game) -> &[String] {
        let map = match which {
            CategoryList::Pinned => &self.pinned_categories,
            CategoryList::Hidden => &self.hidden_categories,
            CategoryList::ShuffleExcluded => &self.shuffle_excluded_categories,
            CategoryList::ConflictExcluded => &self.conflict_excluded_categories,
        };
        map.get(game.tag()).map_or(&[], Vec::as_slice)
    }

    pub fn list_mut(&mut self, which: CategoryList, game: Game) -> &mut Vec<String> {
        let map = match which {
            CategoryList::Pinned => &mut self.pinned_categories,
            CategoryList::Hidden => &mut self.hidden_categories,
            CategoryList::ShuffleExcluded => &mut self.shuffle_excluded_categories,
            CategoryList::ConflictExcluded => &mut self.conflict_excluded_categories,
        };
        map.entry(game.tag().into()).or_default()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Favorites {
    pub favorite_categories: PerGame,
    pub favorite_mods: PerGame,
}

impl Favorites {
    pub fn toggle(map: &mut PerGame, game: Game, name: &str) -> bool {
        let list = map.entry(game.tag().into()).or_default();
        match list.iter().position(|x| fsx::eq_ci(x, name)) {
            Some(i) => {
                list.remove(i);
                false
            }
            None => {
                list.push(name.into());
                true
            }
        }
    }

    /// Takes over favorites that old versions kept in the settings. True if
    /// there were any.
    pub fn take_from(&mut self, s: &mut Settings) -> bool {
        let mut any = false;
        for (key, map) in [("FavoriteCategories", &mut self.favorite_categories), ("FavoriteMods", &mut self.favorite_mods)] {
            let Some(old) = s.other.shift_remove(key) else { continue };
            any = true;
            for (tag, names) in PerGame::deserialize(old).unwrap_or_default() {
                let list = map.entry(tag).or_default();
                let new: Vec<String> = names.into_iter().filter(|n| !fsx::contains_ci(list, n)).collect();
                list.extend(new);
            }
        }
        any
    }

    pub fn has(map: &PerGame, game: Game, name: &str) -> bool {
        map.get(game.tag()).is_some_and(|l| fsx::contains_ci(l, name))
    }
}

/// Where the program keeps its files. Everything sits next to the executable,
/// so the folder can be moved or copied to another machine as it is.
#[derive(Clone, Debug)]
pub struct Paths {
    pub base: PathBuf,
}

impl Paths {
    /// The folder of the executable, or `FLAIRX_HOME` when set.
    pub fn portable() -> Self {
        let beside = || std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
        let base = std::env::var_os("FLAIRX_HOME").map(PathBuf::from).or_else(beside);
        Self { base: base.unwrap_or_else(|| PathBuf::from(".")) }
    }

    pub fn settings(&self, file: &str) -> PathBuf {
        self.base.join("Settings").join(file)
    }

    pub fn temp(&self) -> PathBuf {
        self.settings("Temp")
    }

    pub fn language(&self) -> PathBuf {
        self.base.join("Language")
    }

    pub fn assets(&self) -> PathBuf {
        self.base.join("Assets")
    }

    /// Resolves a path from the settings: absolute as it is, otherwise
    /// relative to the program, with either slash. `%NAME%` stands for a
    /// variable of the system.
    pub fn resolve(&self, path: &str) -> PathBuf {
        let path = &expand(path);
        let p = Path::new(path);
        if p.is_absolute() {
            return self.on_own_drive(p).unwrap_or_else(|| p.to_path_buf());
        }
        path.split(['/', '\\']).filter(|s| !s.is_empty() && *s != ".").fold(self.base.clone(), |b, s| b.join(s))
    }

    /// A portable drive has another letter on every computer. What is gone
    /// from its old one is looked for on the drive of the program.
    #[cfg(windows)]
    fn on_own_drive(&self, p: &Path) -> Option<PathBuf> {
        use std::path::{Component, Prefix};
        let mut parts = p.components();
        let on_a_drive = matches!(parts.next(), Some(Component::Prefix(x)) if matches!(x.kind(), Prefix::Disk(_)));
        // Joining a path that starts at the root keeps the drive.
        on_a_drive.then(|| self.base.join(parts.as_path())).filter(|here| !p.exists() && here.exists())
    }

    #[cfg(not(windows))]
    fn on_own_drive(&self, _: &Path) -> Option<PathBuf> {
        None
    }

    /// The way a chosen folder is stored: relative when it is inside the
    /// folder of the program, so a copy on another drive still finds it.
    pub fn portable_form(&self, path: &Path) -> String {
        match path.strip_prefix(&self.base) {
            Ok(inside) => format!(r".\{}", inside.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join(r"\")),
            Err(_) => path.to_string_lossy().into_owned(),
        }
    }

    /// The XXMI root a game uses: its own if set and present, otherwise the
    /// `XXMI` folder next to the program.
    pub fn xxmi_root(&self, s: &Settings, game: Game) -> PathBuf {
        s.game_xxmi_root_paths
            .get(game.tag())
            .filter(|p| !p.is_empty())
            .map(|p| self.resolve(p))
            .filter(|p| p.is_dir())
            .unwrap_or_else(|| self.base.join("XXMI"))
    }

    pub fn mods(&self, s: &Settings, game: Game) -> PathBuf {
        game.dir(&self.xxmi_root(s, game)).join("Mods")
    }
}

fn expand(path: &str) -> String {
    let mut parts = path.split('%');
    let mut out = parts.next().unwrap_or_default().to_owned();
    while let Some(name) = parts.next() {
        match (std::env::var(name), parts.next()) {
            (Ok(value), Some(rest)) => out += &(value + rest),
            (_, Some(rest)) => out += &format!("%{name}%{rest}"),
            (_, None) => out += &format!("%{name}"),
        }
    }
    out
}

/// Reads a JSON file, falling back to its `.bak` and then to the defaults.
pub fn load<T: Serialize + DeserializeOwned + Default>(path: &Path) -> T {
    let read = |p: &Path| -> Result<T> { Ok(lenient(serde_json::from_str(&fsx::read_text(p)?)?)) };
    if !path.exists() {
        return T::default();
    }
    read(path)
        .or_else(|e| {
            log::error!("{}: {e}; trying the backup", path.display());
            // The next save would replace it.
            let _ = std::fs::copy(path, path.with_file_name(format!("{}.broken", fsx::name_of(path))));
            read(&backup_of(path))
        })
        .unwrap_or_default()
}

/// Takes over what fits. A value of the wrong kind gets its default and
/// costs nothing else.
fn lenient<T: Serialize + DeserializeOwned + Default>(file: Value) -> T {
    let error = match T::deserialize(&file) {
        Ok(v) => return v,
        Err(e) => e,
    };
    let (Value::Object(file), Ok(Value::Object(mut good))) = (file, serde_json::to_value(T::default())) else {
        log::error!("{error}");
        return T::default();
    };
    for (key, value) in file {
        let before = good.insert(key.clone(), value);
        if let Err(e) = T::deserialize(&Value::Object(good.clone())) {
            log::warn!("{key}: {e}; using the default");
            match before {
                Some(v) => drop(good.insert(key, v)),
                None => drop(good.shift_remove(&key)),
            }
        }
    }
    T::deserialize(Value::Object(good)).unwrap_or_default()
}

/// Writes JSON atomically and keeps the previous generation as `.bak`.
pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let text = serde_json::to_string_pretty(value)?;
    if path.exists() {
        let _ = std::fs::copy(path, backup_of(path));
    }
    fsx::write_atomic(path, text)
}

fn backup_of(path: &Path) -> PathBuf {
    path.with_file_name(format!("{}.bak", fsx::name_of(path)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merging_keeps_changes_of_others() {
        let before = Settings::default();
        let after = Settings { theme: "Light".into(), ..before.clone() };
        let mut now = Settings { tile_size: 240, ..before.clone() };
        now.merge(&before, &after);
        assert_eq!((now.theme.as_str(), now.tile_size), ("Light", 240));
    }

    #[test]
    fn reads_the_old_format_and_keeps_unknown_keys() {
        let old = r#"{"Theme":"Dark","HideNSFWMods":false,"GameXXMIRootPaths":{"GIMI":"D:\\XXMI"},
            "SelectedGameIndex":1,"ImageOptimizerWebPQuality":70,"FutureKey":5}"#;
        let s: Settings = serde_json::from_str(old).unwrap();
        assert_eq!(s.game(), Some(Game::Genshin));
        assert!(!s.hide_nsfw_mods && s.send_f10_on_mod_change);
        assert_eq!(s.image_optimizer_webp_quality, 70);
        let back = serde_json::to_value(&s).unwrap();
        assert_eq!(back["FutureKey"], 5);
        assert_eq!(back["GamepadToggleOverlayCombo"], "XB Back+XB Start");
        assert_eq!(back["XXMIRootDirectory"], r".\XXMI");
    }

    #[test]
    fn the_old_switches_for_the_log() {
        let read = |text: &str| {
            let mut s: Settings = serde_json::from_str(text).unwrap();
            s.take_old_logging();
            assert!(s.other.is_empty());
            s.log_level
        };
        assert_eq!(read(r#"{"ErrorOnlyLogging":true,"GridLoggingEnabled":true}"#), "Errors");
        assert_eq!(read(r#"{"ErrorOnlyLogging":false,"GridLoggingEnabled":true}"#), "Detailed");
        assert_eq!(read(r#"{"ErrorOnlyLogging":false,"GridLoggingEnabled":false}"#), "Normal");
    }

    #[test]
    fn old_hotkeys_move_once() {
        let read = |text: &str| {
            let mut s: Settings = serde_json::from_str(text).unwrap();
            s.move_old_hotkeys();
            (s.shuffle_active_mods_hotkey.clone(), s.deactivate_all_mods_hotkey.clone(), s)
        };
        let (shuffle, off, s) = read(r#"{"ShuffleActiveModsHotkey":"ctrl+s","DeactivateAllModsHotkey":"Alt+K"}"#);
        assert_eq!((&*shuffle, &*off), ("Ctrl+Shift+M", "Alt+K"), "what the user chose stays");
        // Chosen again, it stays.
        let again = Settings { shuffle_active_mods_hotkey: "Ctrl+S".into(), ..s };
        assert_eq!(read(&serde_json::to_string(&again).unwrap()).0, "Ctrl+S");
        assert!(Settings::default().library_hotkeys_moved);
    }

    #[test]
    fn one_bad_value_costs_only_itself() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("Settings.json");
        let old = r#"{"Theme":null,"SelectedGameIndex":-1,"WindowWidth":"wide","TileSize":240,"Future":[1],
            "HiddenCategories":{"GIMI":["A"]},"HotkeysEnabled":false}"#;
        std::fs::write(&file, old).unwrap();
        let s: Settings = load(&file);
        assert_eq!((s.theme.as_str(), s.selected_game_index, s.window_width), ("Auto", 0, 1300.0));
        assert_eq!((s.tile_size, s.hotkeys_enabled), (240, false));
        assert_eq!(s.hidden_categories["GIMI"], ["A"]);
        assert_eq!(s.other["Future"][0], 1);
    }

    #[test]
    fn a_broken_file_is_kept_and_the_backup_read() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("Settings.json");
        std::fs::write(&file, r#"{"TileSize":2"#).unwrap();
        std::fs::write(backup_of(&file), r#"{"TileSize":200}"#).unwrap();
        assert_eq!(load::<Settings>(&file).tile_size, 200);
        assert!(t.path().join("Settings.json.broken").is_file());
    }

    #[test]
    fn favorites_move_out_of_old_settings() {
        let mut s: Settings = serde_json::from_str(r#"{"FavoriteMods":{"GIMI":["A","b"]},"FavoriteCategories":3}"#).unwrap();
        let mut f = Favorites::default();
        f.favorite_mods.insert("GIMI".into(), vec!["B".into()]);
        assert!(f.take_from(&mut s) && s.other.is_empty());
        assert_eq!(f.favorite_mods["GIMI"], ["B", "A"]);
        assert!(!f.take_from(&mut s));
    }

    #[test]
    fn variables_in_paths() {
        let (name, value) = std::env::vars().find(|(_, v)| !v.is_empty() && !v.contains('%')).unwrap();
        assert_eq!(expand(&format!("%{name}%/x")), format!("{value}/x"));
        assert_eq!(expand("100% of %no such%"), "100% of %no such%");
    }

    #[test]
    fn folders_inside_the_program_are_stored_relative() {
        let t = tempfile::tempdir().unwrap();
        let paths = Paths { base: t.path().into() };
        let inside = t.path().join("Games").join("XXMI");
        assert_eq!(paths.portable_form(&inside), r".\Games\XXMI");
        assert_eq!(paths.resolve(&paths.portable_form(&inside)), inside);
        let outside = t.path().parent().unwrap().join("elsewhere");
        assert_eq!(paths.resolve(&paths.portable_form(&outside)), outside);
    }

    #[cfg(windows)]
    #[test]
    fn a_drive_may_get_another_letter() {
        let t = tempfile::tempdir().unwrap();
        let (base, mods) = (t.path().join("FlairX"), t.path().join("Games"));
        std::fs::create_dir_all(&mods).unwrap();
        let paths = Paths { base };
        // The program and the folder beside it were on Q: before.
        let old = |p: &Path| format!("Q:{}", &p.to_str().unwrap()[2..]);
        assert_eq!(paths.resolve(&old(&mods)), mods);
        let gone = old(&t.path().join("gone"));
        assert_eq!(paths.resolve(&gone), Path::new(&gone));
        assert_eq!(paths.resolve(mods.to_str().unwrap()), mods);
    }
}
