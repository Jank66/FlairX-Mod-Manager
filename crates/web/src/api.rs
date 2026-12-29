//! What the panel can ask for. It sees, switches, installs and edits (`change.rs`);
//! nothing here deletes mods, takes a path of a file, or takes keys: a shortcut is asked for by
//! its place in a mod, and what is pressed is read there.

use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use flairx_core::chord::Pressed;
use flairx_core::game::Game;
use flairx_core::library::{self, Mod, Query, View};
use flairx_core::queue::{Job, JobState};
use flairx_core::{Engine, error::Error, fsx, hotkeys};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::doors::{Doors, device_name};
use crate::http::{Answer, Request};

/// The secret of a device. Browsers send a cookie with this prefix only over
/// HTTPS, and only to the address that set it.
const COOKIE: &str = "__Host-flairx";
/// How long an answer waits for news.
const WAIT: Duration = Duration::from_secs(25);

const PAGE: &str = include_str!("../www/index.html");
const SCRIPT: &str = include_str!("../www/app.js");
const SCRIPT_GB: &str = include_str!("../www/gb.js");
const SCRIPT_EDIT: &str = include_str!("../www/edit.js");
const STYLE: &str = include_str!("../www/app.css");

/// The texts of the page.
const TEXTS: &[(&str, &str)] = &[
    ("pair", "phone.pair"),
    ("pair_about", "phone.pair_about"),
    ("pair_go", "phone.pair_go"),
    ("cert", "phone.cert_get"),
    ("cert_about", "phone.cert_phone"),
    ("offline", "phone.offline"),
    ("leave", "phone.leave"),
    ("leave_ask", "phone.leave_ask"),
    ("menu", "phone.menu"),
    ("no_game", "game.no_game"),
    ("choose_game", "game.welcome"),
    ("search", "common.search"),
    ("search_all", "phone.search_all"),
    ("clear", "phone.clear"),
    ("mods", "common.mods"),
    ("library", "common.library"),
    ("presets", "common.presets"),
    ("queue", "phone.queue"),
    ("queue_empty", "phone.queue_empty"),
    ("all", "common.all_mods"),
    ("active", "library.active_mods"),
    ("favorites", "common.favorites"),
    ("outdated", "library.outdated_mods"),
    ("broken", "library.broken_mods"),
    ("categories", "phone.categories"),
    ("find_category", "phone.find_category"),
    ("tags", "common.tags"),
    ("sort", "browse.sort"),
    ("sort_usual", "phone.sort_usual"),
    ("sort_az", "phone.sort_az"),
    ("sort_za", "phone.sort_za"),
    ("sort_new", "phone.sort_new"),
    ("sort_size", "library.sort_size"),
    ("sort_active", "library.sort_active"),
    ("tiles", "common.tiles"),
    ("list", "phone.list"),
    ("size", "common.tile_size"),
    ("on", "common.activate"),
    ("off", "common.deactivate"),
    ("favorite", "common.favorite"),
    ("hotkeys", "keys.title"),
    ("no_hotkeys", "phone.no_hotkeys"),
    ("press", "phone.press"),
    ("press_off", "phone.press_off"),
    ("open_page", "phone.open_page"),
    ("note", "common.note"),
    ("reload", "common.reload"),
    ("shuffle", "library.shuffle_active_mods"),
    ("shuffle_ask", "library.ask_shuffle"),
    ("all_off", "library.deactivate_all_mods"),
    ("all_off_ask", "library.ask_all_off"),
    ("f10", "phone.f10"),
    ("f10_none", "game.f10_no_game"),
    ("cancel", "common.cancel"),
    ("continue", "common.continue"),
    ("conflict", "phone.conflict"),
    ("nothing", "common.no_results"),
    ("nothing_here", "phone.nothing_here"),
    ("show_all", "phone.show_all"),
    ("hidden", "phone.hidden"),
    ("apply", "phone.apply"),
    ("in_effect", "phone.in_effect"),
    ("stop", "common.stop"),
    ("retry", "common.retry"),
    ("remove", "queue.remove"),
    ("waits", "phone.waits"),
    ("failed", "queue.failed"),
    ("close", "common.close"),
    ("no_presets", "phone.no_presets"),
    ("done", "common.done"),
    ("gb_search", "browse.search"),
    ("gb_all", "common.all_mods"),
    ("gb_skins", "browse.filter_character_skins"),
    ("gb_character", "browse.filter_character"),
    ("gb_everyone", "browse.filter_all_characters"),
    ("gb_followed", "browse.followed"),
    ("gb_followed_none", "phone.followed_none"),
    ("gb_follow", "browse.follow"),
    ("gb_unfollow", "browse.unfollow"),
    ("gb_authors", "browse.authors"),
    ("gb_hidden", "browse.hidden"),
    ("gb_reached", "browse.reached"),
    ("gb_more", "browse.load_more"),
    ("gb_retry", "common.retry"),
    ("gb_none", "browse.no_mods_found"),
    ("gb_updated", "browse.sort_latest_updated"),
    ("gb_newest", "browse.sort_newest"),
    ("gb_oldest", "browse.sort_oldest"),
    ("gb_likes", "browse.sort_most_liked"),
    ("gb_views", "browse.sort_most_viewed"),
    ("gb_downloads", "browse.sort_most_downloaded"),
    ("gb_comments", "browse.sort_most_commented"),
    ("gb_days", "browse.time_range"),
    ("gb_any_time", "browse.any_time"),
    ("gb_30", "browse.last_30_days"),
    ("gb_90", "browse.last_90_days"),
    ("gb_180", "browse.last_180_days"),
    ("gb_about", "browse.about"),
    ("gb_no_about", "browse.no_about"),
    ("gb_talk", "phone.comments"),
    ("gb_no_talk", "browse.no_comments"),
    ("gb_replies", "phone.replies"),
    ("gb_get", "common.download_and_install"),
    ("gb_renew", "browse.download_and_update"),
    ("gb_pictures_only", "browse.download_previews_only"),
    ("gb_files", "browse.select_files_to_download"),
    ("gb_no_files", "browse.no_files_available"),
    ("gb_installed", "browse.installed"),
    ("gb_name", "browse.mod_name"),
    ("gb_category", "browse.category"),
    ("gb_new_category", "categories.will_be_created"),
    ("gb_pictures", "common.pictures"),
    ("gb_get_pictures", "browse.download_previews"),
    ("gb_keep", "browse.pictures_keep"),
    ("gb_add", "browse.pictures_add"),
    ("gb_replace", "browse.pictures_replace"),
    ("gb_clean", "browse.clean_install"),
    ("gb_clean_about", "browse.clean_about"),
    ("gb_zip", "status_keeper.create_backup"),
    ("gb_zip_about", "browse.zip_about"),
    ("gb_queued", "phone.queued"),
    ("gb_details", "phone.on_gb"),
    ("password", "errors.password_title"),
    ("password_ask", "errors.password_ask"),
    ("password_wrong", "errors.password_wrong"),
    ("settings", "common.settings"),
    ("clear_done", "queue.clear"),
    ("now", "queue.start"),
    ("first", "queue.top"),
    ("asks", "queue.asks"),
    ("crop_hint", "crop.hint"),
    ("crop_hint_free", "crop.hint_free"),
    ("crop_tall", "crop.tall"),
    ("crop_wide", "crop.wide"),
    ("crop_reset", "crop.reset"),
    ("crop_remove", "crop.remove"),
    ("crop_keep", "crop.keep"),
    ("crop_go_on", "crop.go_on"),
    ("crop_skip_about", "crop.skip_about"),
    ("crop_stop_about", "crop.stop_about"),
    ("skip", "common.skip"),
    ("tiles_again", "categories.regenerate_thumbnails"),
    ("pictures_there", "browse.pictures_there"),
    ("edit", "phone.edit"),
    ("save", "phone.save"),
    ("new_tag", "library.new_tag"),
    ("save_preset", "presets.save_preset"),
    ("new_preset", "presets.new_preset"),
    ("preset_over", "presets.overwrite"),
    ("overwrite", "common.overwrite"),
    ("previous", "phone.previous"),
    ("next", "phone.next"),
];

pub struct Api<'a> {
    pub engine: &'a Engine,
    pub doors: &'a Doors,
    pub dir: &'a Path,
    pub accent: [u8; 3],
    pub peer: Ipv4Addr,
    /// The panel is about to stop.
    pub ends: &'a dyn Fn() -> bool,
}

pub type Result<T = Value> = std::result::Result<T, Answer>;

pub fn refuse(status: u16, text: impl Into<String>) -> Answer {
    Answer::json(status, &json!({ "error": text.into() }))
}

impl Api<'_> {
    pub fn answer(&self, r: &Request) -> Answer {
        let answer = match &*r.method {
            "GET" => self.get(r),
            "POST" => self.post(r),
            _ => return refuse(405, ""),
        };
        answer.unwrap_or_else(|refused| refused)
    }

    fn get(&self, r: &Request) -> Result<Answer> {
        // What everyone may have: the page itself has nothing of the user.
        let page = |kind, text: &str| Ok(Answer::new(200, kind, text).with("Cache-Control", "no-cache"));
        match &*r.path {
            "/" => return page("text/html; charset=utf-8", PAGE),
            "/app.js" => return page("text/javascript; charset=utf-8", SCRIPT),
            "/gb.js" => return page("text/javascript; charset=utf-8", SCRIPT_GB),
            "/edit.js" => return page("text/javascript; charset=utf-8", SCRIPT_EDIT),
            "/app.css" => return page("text/css; charset=utf-8", STYLE),
            "/manifest.webmanifest" => return page("application/manifest+json", &self.manifest()),
            "/icon.png" => {
                let icon = std::fs::read(self.engine.paths().assets().join("icon.png"));
                return icon.map(|i| Answer::new(200, "image/png", i)).map_err(|_| refuse(404, ""));
            }
            path if path.starts_with("/fonts/") => return self.font(&path[7..]),
            "/texts" => return Ok(Answer::json(200, &self.texts())),
            // Phones install it when it comes with this type.
            "/FlairX-CA.crt" => {
                let der = crate::cert::authority_der(self.dir).ok_or_else(|| refuse(404, ""))?;
                let name = format!("attachment; filename=\"{}\"", crate::cert::AUTHORITY);
                return Ok(Answer::new(200, "application/x-x509-ca-cert", der).with("Content-Disposition", name));
            }
            _ => {}
        }
        self.known(r)?;
        let found = match &*r.path {
            "/api/known" => json!({}),
            "/api/state" => self.state(),
            "/api/news" => self.news(r),
            "/api/crop" => self.crop_get(r)?,
            "/api/settings" => self.options(),
            "/crop/picture" => return self.crop_picture(r),
            "/api/mod" => self.details(&self.find(r.query("id"))?),
            "/picture" => return self.picture(r),
            "/gb/picture" => return self.gb_picture(r),
            path if path.starts_with("/api/gb/") => self.gb_get(&path[8..], r)?,
            _ => return Err(refuse(404, "")),
        };
        Ok(Answer::json(200, &found))
    }

    /// A font the style of the page names, and no other file.
    fn font(&self, name: &str) -> Result<Answer> {
        if !STYLE.contains(&format!("url(/fonts/{name})")) || name.contains(['/', '\\']) {
            return Err(refuse(404, ""));
        }
        let font = std::fs::read(self.engine.paths().assets().join("Fonts").join(name)).map_err(|_| refuse(404, ""))?;
        Ok(Answer::new(200, "font/ttf", font).with("Cache-Control", "public, max-age=31536000, immutable"))
    }

    fn post(&self, r: &Request) -> Result<Answer> {
        // Pages of others cannot set this header, nor send JSON unasked.
        let origin = r.header("origin");
        let own = origin.is_empty() || origin.strip_prefix("https://") == Some(r.header("host"));
        if !own || r.header("x-flairx").is_empty() {
            return Err(refuse(403, ""));
        }
        let body: Value = serde_json::from_slice(&r.body).map_err(|e| refuse(400, e.to_string()))?;
        let text = |key: &str| body[key].as_str().map(str::to_owned);
        if r.path == "/api/pair" {
            let name = device_name(r.header("user-agent"));
            let secret = self.doors.pair(&text("code").unwrap_or_default(), &name, self.peer);
            let secret = secret.ok_or_else(|| refuse(403, self.engine.lang().get("phone.pair_wrong")))?;
            self.engine.wake();
            let cookie = format!("{COOKIE}={secret}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=34560000");
            return Ok(Answer::json(200, &json!({})).with("Set-Cookie", cookie));
        }
        self.known(r)?;
        let e = self.engine;
        let mut out = json!({});
        match &*r.path {
            "/api/toggle" => {
                let m = self.find(text("id"))?;
                // The page may show what was a moment ago; two taps are one wish.
                if body["on"].as_bool() == Some(!m.active) {
                    self.did(e.toggle(&m.path, body["force"] == true))?;
                }
            }
            "/api/favorite" => e.toggle_favorite_mod(&self.find(text("id"))?),
            "/api/reload" => e.reload_all(),
            "/api/shuffle" => out["failed"] = json!(self.did(e.shuffle())?.failed),
            "/api/all_off" => out["failed"] = json!(self.did(e.deactivate_all())?.failed),
            "/api/f10" => out["sent"] = json!(self.did(e.press_f10())?),
            "/api/hotkey" => {
                let m = self.find(text("id"))?;
                let pressed = self.did(e.press_hotkey(&m.path, &text("hotkey").unwrap_or_default()))?;
                let say = |status, key: &str| Err(refuse(status, e.lang().get(key)));
                match pressed {
                    Pressed::Sent => {}
                    Pressed::NoKey => return say(404, "phone.press_gone"),
                    Pressed::ModOff => return say(409, "phone.press_off"),
                    Pressed::NoGame => return say(409, "game.f10_no_game"),
                    Pressed::NotInFront => return say(409, "phone.press_front"),
                    Pressed::Shielded => return say(409, "errors.needs_admin"),
                    Pressed::Busy => return say(429, "phone.press_busy"),
                }
            }
            "/api/preset" => {
                let name = text("name").filter(|n| e.presets().contains(n)).ok_or_else(|| refuse(404, ""))?;
                out["failed"] = json!(self.did(e.apply_preset(&name))?);
            }
            "/api/game" => {
                let game = Game::ALL.into_iter().find(|g| Some(g.tag()) == body["game"].as_str());
                e.set_game(Some(game.ok_or_else(|| refuse(404, ""))?));
            }
            "/api/queue" => self.change_queue(&body)?,
            "/api/crop" => self.crop_answer(&body)?,
            "/api/pictures" => self.renew_pictures(&body)?,
            "/api/setting" => self.set_option(&body)?,
            "/api/edit" => out = self.edit_mod(&body)?,
            "/api/preset/save" => self.save_preset(&body)?,
            "/api/gb/install" => out = self.gb_install(&body)?,
            "/api/gb/follow" => out = self.gb_follow(&body)?,
            "/api/password" => {
                let id = body["id"].as_u64().ok_or_else(|| refuse(400, ""))?;
                e.queue().answer_password(id, text("password").filter(|p| !p.is_empty()));
            }
            "/api/leave" => {
                self.doors.leave(r.cookie(COOKIE).unwrap_or_default());
                e.wake();
                let gone = format!("{COOKIE}=; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=0");
                return Ok(Answer::json(200, &out).with("Set-Cookie", gone));
            }
            _ => return Err(refuse(404, "")),
        }
        Ok(Answer::json(200, &out))
    }

    fn known(&self, r: &Request) -> Result<()> {
        if r.cookie(COOKIE).is_some_and(|c| self.doors.knows(c)) { Ok(()) } else { Err(refuse(401, "")) }
    }

    /// An error in the words of the user; one with a question has its parts.
    pub fn did<T>(&self, result: flairx_core::error::Result<T>) -> Result<T> {
        result.map_err(|e| match e {
            Error::Conflict { category, active } => {
                Answer::json(409, &json!({ "category": category, "active": active }))
            }
            e => {
                log::warn!("asked by the panel: {e}");
                refuse(500, self.engine.explain(&e))
            }
        })
    }

    pub fn find(&self, id: Option<String>) -> Result<Mod> {
        let id = id.unwrap_or_default();
        let found = self.engine.library().mods.iter().find(|m| m.key() == id).cloned();
        // What the settings hide is not here either.
        let hidden = |m: &Mod| m.nsfw && self.engine.settings().hide_nsfw_mods;
        found.filter(|m| !hidden(m)).ok_or_else(|| refuse(404, ""))
    }

    fn texts(&self) -> Value {
        let l = self.engine.lang();
        TEXTS.iter().map(|(name, key)| ((*name).to_owned(), Value::from(l.get(key)))).collect::<serde_json::Map<_, _>>().into()
    }

    fn manifest(&self) -> String {
        let icon = json!({ "src": "/icon.png", "sizes": "any", "type": "image/png" });
        json!({ "name": "FlairX", "short_name": "FlairX", "start_url": "/", "display": "standalone",
            "background_color": "#101214", "theme_color": "#101214", "icons": [icon] })
        .to_string()
    }

    fn state(&self) -> Value {
        let e = self.engine;
        let revision = e.revision();
        let (s, lib) = (e.settings(), e.library());
        let query = Query {
            view: View::All,
            hide_broken: s.hide_broken_mods,
            hide_nsfw: s.hide_nsfw_mods,
            active_to_top: s.active_mods_to_top_enabled,
            ..Default::default()
        };
        let mods: Vec<Value> = library::query(&lib.mods, &query)
            .into_iter()
            .map(|i| {
                let m = &lib.mods[i];
                json!({
                    "id": m.key(), "gb": crate::gb::mod_id(&m.url), "name": m.name, "category": m.category, "author": m.author, "tags": m.tags,
                    "on": m.active, "favorite": m.favorite, "broken": m.broken, "outdated": m.outdated, "size": m.size,
                    "updated": m.updated.map(|d| d.and_utc().timestamp()),
                    "cover": m.nsfw && s.blur_nsfw_thumbnails, "picture": m.tile.as_deref().and_then(stamp),
                    "wide": m.tile_wide.as_deref().and_then(stamp),
                })
            })
            .collect();
        let categories: Vec<Value> = lib
            .visible_categories(&s)
            .iter()
            .map(|c| {
                let [icon, tile, wide] = [&c.icon, &c.tile, &c.tile_wide].map(|p| p.as_deref().and_then(stamp));
                json!({ "name": c.name, "favorite": c.favorite, "icon": icon, "tile": tile, "wide": wide })
            })
            .collect();
        let preset = |name: String| {
            let (mods, on) = e.preset(&name);
            json!({ "name": name, "on": on, "mods": mods })
        };
        let presets: Vec<Value> = e.presets().into_iter().map(preset).collect();
        let games: Vec<Value> = Game::ALL.iter().map(|g| json!({ "id": g.tag(), "name": g.title() })).collect();
        let accent = self.accent.map(|c| format!("{c:02x}")).concat();
        json!({
            "revision": revision, "game": s.game().map(Game::tag), "games": games,
            "hidden": lib.mods.len() - mods.len(), "mods": mods,
            "categories": categories, "presets": presets, "accent": format!("#{accent}"), "light": s.theme == "Light",
            "followed": self.followed(), "dark": s.theme == "Dark", "code": s.language_file,
        })
    }

    /// Waits until the library or the queue changes.
    fn news(&self, r: &Request) -> Value {
        let known = r.query("revision").and_then(|v| v.parse().ok()).unwrap_or(0_u64);
        let jobs = r.query("jobs").unwrap_or_default();
        let start = Instant::now();
        loop {
            let (now, list) = (self.engine.revision(), queue(&self.engine.queue().jobs()));
            let question = self.engine.queue().password_question();
            let question = question.map(|q| json!({ "id": q.id, "file": q.file, "again": q.again }));
            let crop = self.crop_news();
            let mark: String = Sha256::digest(json!([list, question, crop]).to_string()).iter().take(6).map(|b| format!("{b:02x}")).collect();
            if now != known || mark != jobs || start.elapsed() > WAIT || (self.ends)() {
                return json!({ "revision": now, "jobs": mark, "queue": list, "question": question, "crop": crop });
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    fn details(&self, m: &Mod) -> Value {
        let keys = hotkeys::load(&m.path).hotkeys;
        let one = |(id, h): (String, &hotkeys::Hotkey)| {
            json!({ "key": h.key, "about": h.description, "id": h.can_be_pressed().then_some(id) })
        };
        let keys: Vec<Value> = hotkeys::ids(&keys).into_iter().zip(&keys).map(one).collect();
        let url = Some(&m.url).filter(|u| u.starts_with("https://"));
        let pictures: Vec<Option<u64>> = library::previews(&m.path).iter().map(|p| stamp(p)).collect();
        json!({ "note": m.note, "version": m.version, "url": url, "hotkeys": keys, "pictures": pictures })
    }

    /// A tile, which phones have wide, a preview of a mod by its number, or the
    /// icon of a category.
    fn picture(&self, r: &Request) -> Result<Answer> {
        let file: Option<PathBuf> = if let Some(name) = r.query("category") {
            let lib = self.engine.library();
            let c = lib.categories.iter().find(|c| c.name == name);
            c.and_then(|c| match r.query("tile").as_deref() {
                Some("wide") => c.tile_wide.clone(),
                Some(_) => c.tile.clone(),
                None => c.icon.clone(),
            })
        } else {
            let m = self.find(r.query("id"))?;
            match r.query("n") {
                Some(n) => n.parse().ok().and_then(|n: usize| library::previews(&m.path).into_iter().nth(n)),
                None if r.query("wide").is_some() => m.tile_wide,
                None => m.tile,
            }
        };
        let file = file.ok_or_else(|| refuse(404, ""))?;
        send_picture(&file)
    }
}

pub fn send_picture(file: &Path) -> Result<Answer> {
    let kind = match &*fsx::ext_lower(file) {
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        _ => "image/jpeg",
    };
    let data = std::fs::read(file).map_err(|_| refuse(404, ""))?;
    // Its address changes with it.
    Ok(Answer::new(200, kind, data).with("Cache-Control", "private, max-age=31536000, immutable"))
}

/// When a picture was made. It is in its address, so browsers can keep it.
pub fn stamp(file: &Path) -> Option<u64> {
    let time = file.metadata().ok()?.modified().ok()?;
    Some(time.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as u64)
}

fn queue(jobs: &[Job]) -> Value {
    let one = |j: &Job| {
        let (state, error) = match &j.state {
            JobState::Queued => ("waits", None),
            JobState::Running => ("runs", None),
            JobState::Done => ("done", None),
            JobState::Cancelled => ("cancelled", None),
            JobState::Failed(e) => ("failed", Some(e)),
        };
        json!({
            "id": j.id, "title": j.title, "detail": j.detail, "state": state, "error": error,
            "progress": j.progress.map(|p| (p * 100.0).round()), "stops": j.can_cancel && !j.stopping, "joins": j.can_join,
        })
    };
    jobs.iter().map(one).collect::<Vec<_>>().into()
}

/// Every text of the page is there.
#[cfg(test)]
pub fn text_keys() -> impl Iterator<Item = &'static str> {
    TEXTS.iter().map(|(_, key)| *key)
}
