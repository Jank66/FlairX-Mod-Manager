//! The settings the panel can change, and jobs it can begin. This list is all
//! there is: folders, the panel itself and the rights of the program can only be
//! changed at the computer.

use flairx_core::Engine;
use flairx_core::settings::Settings;
use serde_json::{Value, json};

use crate::api::{Api, Result, refuse};

enum Kind {
    Switch(fn(&mut Settings) -> &mut bool),
    /// The same the other way round.
    Unless(fn(&mut Settings) -> &mut bool),
    /// Its texts are the title, `_` and the value in small letters.
    Choice(fn(&mut Settings) -> &mut String, &'static [&'static str]),
    Number(fn(&mut Settings) -> &mut i32, i32, i32),
    Job(fn(&Engine)),
}

/// Its name is the key of its title, and then there is the key of what it says.
type Entry = (&'static str, &'static str, Kind);

const OPTIONS: &[(&str, &[Entry])] = &[
    ("settings_library.switching", &[
        ("settings_library.auto_reload_mods", "settings_library.reload_about", Kind::Switch(|s| &mut s.send_f10_on_mod_change)),
        (
            "settings_library.auto_deactivate_conflicting_mods",
            "settings_library.one_mod_about",
            Kind::Switch(|s| &mut s.auto_deactivate_conflicting_mods),
        ),
        (
            "settings_library.ask_conflict",
            "settings_library.ask_conflict_about",
            Kind::Unless(|s| &mut s.dont_ask_category_conflict_again),
        ),
    ]),
    ("common.status_keeper", &[
        ("status_keeper.dynamic_sync", "status_keeper.sync_about", Kind::Switch(|s| &mut s.status_keeper_dynamic_sync_enabled)),
    ]),
    ("settings_library.visibility", &[
        ("settings.theme", "", Kind::Choice(|s| &mut s.theme, &["Auto", "Light", "Dark"])),
        ("library.active_mods_to_top", "", Kind::Switch(|s| &mut s.active_mods_to_top_enabled)),
        ("library.hide_broken", "", Kind::Switch(|s| &mut s.hide_broken_mods)),
        ("settings_library.hide_empty_categories", "", Kind::Switch(|s| &mut s.hide_empty_categories)),
    ]),
    ("common.nsfw", &[
        ("settings.hide_nsfw", "settings.hide_nsfw_about", Kind::Switch(|s| &mut s.hide_nsfw_mods)),
        ("settings.cover_nsfw", "settings.cover_nsfw_about", Kind::Switch(|s| &mut s.blur_nsfw_thumbnails)),
    ]),
    ("common.gamebanana", &[
        (
            "settings_gamebanana.auto_update_enabled",
            "settings_gamebanana.auto_update_enabled_about",
            Kind::Switch(|s| &mut s.game_banana_auto_update_enabled),
        ),
        ("settings_gamebanana.max_jobs", "settings_gamebanana.max_jobs_about", Kind::Number(|s| &mut s.max_download_jobs, 1, 8)),
        (
            "pictures.auto_create_mod_thumbnails",
            "pictures.auto_create_mod_thumbnails_about",
            Kind::Switch(|s| &mut s.auto_create_mod_thumbnails),
        ),
    ]),
    ("settings.tools", &[
        ("settings_gamebanana.fetch_authors", "settings_gamebanana.fetch_authors_about", Kind::Job(Engine::fetch_metadata)),
        (
            "settings_gamebanana.fetch_missing_previews",
            "settings_gamebanana.fetch_missing_previews_about",
            Kind::Job(|e| e.fetch_all_previews(true, false)),
        ),
        ("backups.create", "backups.create_about", Kind::Job(Engine::backup_create)),
    ]),
];

/// Some make sense only beside another one, as in the program.
fn is_shown(name: &str, s: &Settings) -> bool {
    match name {
        "settings_library.ask_conflict" => !s.auto_deactivate_conflicting_mods,
        "settings.cover_nsfw" => !s.hide_nsfw_mods,
        _ => true,
    }
}

impl Api<'_> {
    pub fn options(&self) -> Value {
        let l = self.engine.lang();
        let mut s = (*self.engine.settings()).clone();
        let mut groups = Vec::new();
        for (title, list) in OPTIONS {
            let mut out = Vec::new();
            for (name, about, kind) in list.iter() {
                if !is_shown(name, &s) {
                    continue;
                }
                let text = |key: &str| l.get(key).trim_end_matches(':').to_owned();
                let mut one = match kind {
                    Kind::Switch(f) => json!({ "kind": "switch", "value": *f(&mut s) }),
                    Kind::Unless(f) => json!({ "kind": "switch", "value": !*f(&mut s) }),
                    Kind::Number(f, least, most) => json!({ "kind": "number", "value": *f(&mut s), "least": least, "most": most }),
                    Kind::Choice(f, values) => {
                        let names: Vec<Value> = values.iter().map(|v| json!([v, l.get(&format!("{name}_{}", v.to_lowercase()))])).collect();
                        json!({ "kind": "choice", "value": *f(&mut s), "values": names })
                    }
                    Kind::Job(_) => json!({ "kind": "job", "go": l.get("common.start") }),
                };
                one["id"] = (*name).into();
                one["title"] = text(name).into();
                one["about"] = if about.is_empty() { "".into() } else { text(about).into() };
                out.push(one);
            }
            groups.push(json!({ "title": l.get(title), "options": out }));
        }
        groups.into()
    }

    pub fn set_option(&self, body: &Value) -> Result<()> {
        let (id, value) = (body["id"].as_str().unwrap_or_default(), &body["value"]);
        let all = OPTIONS.iter().flat_map(|(_, list)| list.iter());
        let kind = all.into_iter().find(|(name, ..)| *name == id).map(|o| &o.2).ok_or_else(|| refuse(404, ""))?;
        let wrong = || refuse(400, "");
        let e = self.engine;
        match kind {
            Kind::Switch(f) => {
                let on = value.as_bool().ok_or_else(wrong)?;
                e.edit(|s| *f(s) = on);
            }
            Kind::Unless(f) => {
                let on = value.as_bool().ok_or_else(wrong)?;
                e.edit(|s| *f(s) = !on);
            }
            Kind::Number(f, least, most) => {
                let n = value.as_i64().filter(|n| (i64::from(*least)..=i64::from(*most)).contains(n)).ok_or_else(wrong)?;
                e.edit(|s| *f(s) = n as i32);
            }
            Kind::Choice(f, values) => {
                let v = values.iter().find(|v| value.as_str() == Some(**v)).ok_or_else(wrong)?;
                e.edit(|s| *f(s) = (*v).to_owned());
            }
            Kind::Job(f) => f(e),
        }
        Ok(())
    }
}

/// Every text it needs.
#[cfg(test)]
pub fn text_keys() -> Vec<String> {
    let mut keys = Vec::new();
    for (title, list) in OPTIONS {
        keys.push((*title).to_owned());
        for (name, about, kind) in list.iter() {
            keys.extend([*name, *about].into_iter().filter(|k| !k.is_empty()).map(str::to_owned));
            if let Kind::Choice(_, values) = kind {
                keys.extend(values.iter().map(|v| format!("{name}_{}", v.to_lowercase())));
            }
        }
    }
    keys
}
