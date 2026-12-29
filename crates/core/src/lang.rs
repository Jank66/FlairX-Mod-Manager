//! Translations. `Language/<code>.json` holds all texts of one language in
//! groups: what several places say is in `common`, the rest where it is shown.

use std::collections::HashMap;
use std::path::Path;

use serde_json::Value;

use crate::error::Error;
use crate::settings::{self, Paths, Settings};
use crate::{fsx, platform};

#[derive(Clone, Debug, Default)]
pub struct Lang {
    pub code: String,
    texts: HashMap<String, String>,
    fallback: HashMap<String, String>,
}

/// The texts of a language as `group.name`.
fn read(dir: &Path, code: &str) -> HashMap<String, String> {
    let path = dir.join(format!("{code}.json"));
    let Ok(text) = fsx::read_text(&path) else { return HashMap::new() };
    let groups: HashMap<String, Value> = serde_json::from_str(&text).unwrap_or_else(|e| {
        log::error!("{}: {e}", path.display());
        HashMap::new()
    });
    let mut all = HashMap::new();
    for (group, texts) in &groups {
        for (name, text) in texts.as_object().into_iter().flatten() {
            if let Some(text) = text.as_str() {
                all.insert(format!("{group}.{name}"), text.to_owned());
            }
        }
    }
    all
}

/// Names for a notice: the first ones and how many more there are. The log
/// gets them all.
pub fn few(names: &[impl AsRef<str>]) -> String {
    const MOST: usize = 5;
    let join = |list: &[_]| list.iter().map(AsRef::as_ref).collect::<Vec<&str>>().join(", ");
    if names.len() <= MOST + 1 {
        return join(names);
    }
    log::info!("all {}: {}", names.len(), join(names));
    format!("{}\u{2026} (+{})", join(&names[..MOST]), names.len() - MOST)
}

impl Lang {
    /// Loads `code` (`pl`, or `pl.json` as the settings store it), with
    /// English for texts it lacks.
    pub fn load(dir: &Path, code: &str) -> Self {
        let code = code.trim_end_matches(".json").to_owned();
        let fallback = read(dir, "en");
        let texts = if code == "en" { HashMap::new() } else { read(dir, &code) };
        Self { code, texts, fallback }
    }

    /// The language of the user, before the engine runs.
    pub fn of(paths: &Paths) -> Self {
        let s: Settings = settings::load(&paths.settings("Settings.json"));
        Self::load(&paths.language(), &Self::choose(&paths.language(), s.language_file.as_deref()))
    }

    /// The text for `key`, or the key itself so a gap shows up in the UI.
    pub fn get<'a>(&'a self, key: &'a str) -> &'a str {
        self.texts.get(key).or_else(|| self.fallback.get(key)).map_or_else(
            || {
                log::debug!("no text for {key}");
                key
            },
            String::as_str,
        )
    }

    /// The English text, which many people know a thing by. Empty if there is none.
    pub fn english(&self, key: &str) -> &str {
        self.fallback.get(key).map_or("", String::as_str)
    }

    /// Fills `{0}`, `{1}` and so on.
    pub fn format(&self, key: &str, args: &[&dyn std::fmt::Display]) -> String {
        let mut text = self.get(key).to_owned();
        for (i, a) in args.iter().enumerate() {
            text = text.replace(&format!("{{{i}}}"), &a.to_string());
        }
        text
    }

    /// The error in the words of the user's language, where there are some.
    pub fn explain(&self, e: &Error) -> String {
        match e {
            Error::Exists(name) => self.format("errors.name_taken", &[name]),
            Error::Locked(name) => self.format("errors.folder_locked_about", &[name]),
            Error::Unreachable(host, _) if host.ends_with("gamebanana.com") => {
                self.get("errors.gamebanana_offline").to_owned()
            }
            Error::Gone(host) if host.ends_with("gamebanana.com") => {
                self.get("errors.mod_gone").to_owned()
            }
            Error::NoAccess(dir) => self.format("errors.no_access", &[&dir.display()]),
            Error::Shielded => self.get("errors.needs_admin").to_owned(),
            Error::NoAnswer => self.get("errors.no_answer").to_owned(),
            Error::Refused(host) => self.format("errors.refused", &[host]),
            Error::Password(file) => format!("{file}: {}", self.get("errors.password_protected")),
            e => e.to_string(),
        }
    }

    /// Whether `dir` has languages as this version writes them.
    pub fn is_here(dir: &Path) -> bool {
        read(dir, "en").contains_key("common.cancel")
    }

    /// Installed languages as `(code, name in that language)`.
    pub fn available(dir: &Path) -> Vec<(String, String)> {
        let mut list: Vec<_> = fsx::files(dir)
            .into_iter()
            .filter(|p| fsx::ext_lower(p) == "json")
            .filter_map(|p| {
                let code = p.file_stem()?.to_string_lossy().into_owned();
                let map: HashMap<String, serde_json::Value> =
                    serde_json::from_str(&fsx::read_text(&p).ok()?).ok()?;
                let name = map.get("language").and_then(|v| v.as_str()).unwrap_or(&code).to_owned();
                Some((code, name))
            })
            .collect();
        list.sort_by_key(|(_, name)| name.to_lowercase());
        list
    }

    /// The installed language that fits a system locale such as `pl-PL`.
    pub fn detect(dir: &Path, locale: &str) -> String {
        let have = Self::available(dir);
        fitting(locale)
            .iter()
            .find_map(|code| have.iter().map(|(c, _)| c).find(|c| c.eq_ignore_ascii_case(code)))
            .map_or_else(|| "en".into(), Clone::clone)
    }

    /// The language file from the settings, or else the one for the system.
    pub fn choose(dir: &Path, setting: Option<&str>) -> String {
        match setting {
            Some(file) if !matches!(file, "" | "auto") && dir.join(file).is_file() => file.to_owned(),
            _ => format!("{}.json", Self::detect(dir, &platform::locale())),
        }
    }
}

/// Codes of language files that fit a locale, the best first.
fn fitting(locale: &str) -> Vec<String> {
    let locale = locale.split(['.', '@']).next().unwrap_or_default().replace('_', "-");
    let language = locale.split('-').next().unwrap_or_default().to_lowercase();
    // Languages with a file under another code.
    let other = match language.as_str() {
        "zh" => {
            let traditional = ["hant", "tw", "hk", "mo"];
            if locale.to_lowercase().split('-').any(|p| traditional.contains(&p)) { "zh-TW" } else { "zh-CN" }
        }
        "nb" | "nn" => "no",
        "fil" => "tl",
        "iw" => "he",
        "in" => "id",
        _ => "",
    };
    vec![locale, language, other.to_owned()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_of_the_system() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Language");
        for (locale, code) in [
            ("pl-PL", "pl"),
            ("pt_BR.UTF-8", "pt-BR"),
            ("pt-PT", "pt"),
            ("zh-HK", "zh-TW"),
            ("zh-Hant-MO", "zh-TW"),
            ("zh-SG", "zh-CN"),
            ("zh-Hans-CN", "zh-CN"),
            ("nb-NO", "no"),
            ("sr@latin", "sr"),
            ("eo", "en"),
        ] {
            assert_eq!(Lang::detect(&dir, locale), code, "{locale}");
        }
    }
}
