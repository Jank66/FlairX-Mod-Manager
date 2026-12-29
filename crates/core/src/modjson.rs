//! `mod.json`: what is known about one mod. Kept as a JSON object so fields
//! of other tools survive an edit.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime};
use serde::{Deserialize, Serialize};
use parking_lot::Mutex;
use serde_json::{Map, Value, json};

use crate::error::Result;
use crate::fsx;

pub const FILE: &str = "mod.json";

/// Fields the manager uses. The cleanup tool removes all others.
pub const KNOWN_FIELDS: [&str; 22] = [
    "author", "url", "version", "name", "character", "dateChecked", "dateUpdated", "dateAdded", "gbChangeDate",
    "isNSFW", "modBroken", "statusKeeperSync", "syncMethod", "namespaces", "hotkeys", "defaultHotkeys",
    "favoriteHotkeys", "tags", "note", "gbFiles", "gbGone", "dateUsed",
];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Namespace {
    pub namespace: String,
    pub ini_files: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct ModJson {
    pub map: Map<String, Value>,
}

impl ModJson {
    pub fn path(mod_dir: &Path) -> PathBuf {
        mod_dir.join(FILE)
    }

    pub fn load(mod_dir: &Path) -> Result<Self> {
        Ok(Self { map: serde_json::from_str(&fsx::read_text(&Self::path(mod_dir))?)? })
    }

    pub fn save(&self, mod_dir: &Path) -> Result<()> {
        fsx::write_atomic(&Self::path(mod_dir), serde_json::to_string_pretty(&self.map)?)
    }

    /// Reads the file, changes it and writes it if `f` returns true. One
    /// change at a time, so none is lost.
    pub fn edit(mod_dir: &Path, f: impl FnOnce(&mut Self) -> bool) -> Result<bool> {
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock();
        let mut json = Self::load(mod_dir)?;
        let changed = f(&mut json);
        if changed {
            json.save(mod_dir)?;
        }
        Ok(changed)
    }

    /// The file written for a folder that has none.
    pub fn new_default() -> Self {
        let today = today();
        let Value::Object(map) = json!({
            "author": "", "url": "", "character": "other", "isNSFW": false, "modBroken": false,
            "statusKeeperSync": true, "dateChecked": today, "dateUpdated": today,
        }) else {
            unreachable!()
        };
        Self { map }
    }

    pub fn text(&self, key: &str) -> &str {
        self.map.get(key).and_then(Value::as_str).unwrap_or_default().trim()
    }

    pub fn flag(&self, key: &str) -> bool {
        self.map.get(key) == Some(&Value::Bool(true))
    }

    pub fn set(&mut self, key: &str, value: impl Into<Value>) {
        self.map.insert(key.into(), value.into());
    }

    pub fn date(&self, key: &str) -> Option<NaiveDateTime> {
        parse_date(self.text(key))
    }

    /// GameBanana changed the mod after this copy was installed.
    pub fn has_update(&self) -> bool {
        matches!((self.date("gbChangeDate"), self.date("dateUpdated")), (Some(gb), Some(have)) if gb > have)
    }

    /// Its page on GameBanana was removed or hidden, as the last check found.
    pub fn is_gone(&self) -> bool {
        self.flag("gbGone") && crate::gamebanana::parse_url(self.text("url")).is_some()
    }

    pub fn set_gone(&mut self, gone: bool) {
        if gone {
            self.set("gbGone", true);
        } else {
            self.map.remove("gbGone");
        }
    }

    /// On unless it was switched off.
    pub fn status_keeper_sync(&self) -> bool {
        self.map.get("statusKeeperSync") != Some(&Value::Bool(false))
    }

    pub fn namespaces(&self) -> Vec<Namespace> {
        if self.text("syncMethod") != "namespace" {
            return Vec::new();
        }
        let list = self.map.get("namespaces").and_then(Value::as_array);
        list.into_iter().flatten().filter_map(|n| serde_json::from_value(n.clone()).ok()).collect()
    }

    /// Takes over the namespaces of the ini files; true if that changed
    /// something. When not all files could be read (`sure` is false), what is
    /// missing is no reason to forget what is known.
    pub fn take_namespaces(&mut self, found: &[Namespace], sure: bool) -> bool {
        let known = self.namespaces();
        if same(found, &known) || !sure && !known.is_empty() {
            return false;
        }
        if found.is_empty() {
            self.set("syncMethod", "classic");
            self.map.remove("namespaces");
        } else {
            self.set("syncMethod", "namespace");
            self.set("namespaces", json!(found));
        }
        self.map.entry("statusKeeperSync").or_insert(true.into());
        true
    }

    /// A list of texts.
    pub fn texts(&self, key: &str) -> Vec<String> {
        let list = self.map.get(key).and_then(Value::as_array);
        list.into_iter().flatten().filter_map(|v| v.as_str()).map(Into::into).collect()
    }

    pub fn favorite_hotkeys(&self) -> Vec<String> {
        self.texts("favoriteHotkeys")
    }

    /// True if that changed something.
    pub fn set_tag(&mut self, tag: &str, on: bool) -> bool {
        let mut tags = self.texts("tags");
        if tags.iter().any(|t| fsx::eq_ci(t, tag)) == on {
            return false;
        }
        if on {
            tags.push(tag.to_owned());
        } else {
            tags.retain(|t| !fsx::eq_ci(t, tag));
        }
        self.set("tags", tags);
        true
    }
}

/// The order of the files and the kind of slash do not matter.
fn same(a: &[Namespace], b: &[Namespace]) -> bool {
    let set = |list: &[Namespace]| -> BTreeMap<String, BTreeSet<String>> {
        let files = |n: &Namespace| n.ini_files.iter().map(|f| f.replace('\\', "/").to_lowercase()).collect();
        list.iter().map(|n| (n.namespace.to_lowercase(), files(n))).collect()
    };
    set(a) == set(b)
}

/// An address the browser can open, from what is in a `url` field. Without a
/// scheme it gets `https://`; anything but a web page is none.
pub fn web_address(text: &str) -> Option<String> {
    let text = text.trim();
    let url = if text.contains("://") { text.to_owned() } else { format!("https://{text}") };
    let (scheme, rest) = url.split_once("://")?;
    let web = ["http", "https"].iter().any(|s| scheme.eq_ignore_ascii_case(s));
    let host = rest.split(['/', '?', '#']).next()?;
    (web && host.contains('.') && !rest.contains(char::is_whitespace)).then_some(url)
}

/// Accepts `2026-12-18` and ISO timestamps; `0000-00-00` is no date.
pub fn parse_date(text: &str) -> Option<NaiveDateTime> {
    let text = text.trim();
    DateTime::parse_from_rfc3339(text)
        .map(|d| d.naive_utc())
        .or_else(|_| NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M:%S%.f"))
        .or_else(|_| NaiveDate::parse_from_str(text, "%Y-%m-%d").map(|d| d.and_time(NaiveTime::MIN)))
        .ok()
}

pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

pub fn unix_date(seconds: i64) -> Option<String> {
    (seconds > 0).then(|| DateTime::from_timestamp(seconds, 0))?.map(|d| d.format("%Y-%m-%d").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namespaces_follow_the_files() {
        let found = |files: &[&str]| {
            vec![Namespace { namespace: "Lumen".into(), ini_files: files.iter().map(|f| (*f).to_owned()).collect() }]
        };
        let mut m = ModJson::default();
        assert!(m.status_keeper_sync(), "missing means on");
        assert!(!m.take_namespaces(&[], true) && m.map.is_empty());
        assert!(m.take_namespaces(&found(&["a.ini", "x\\b.ini"]), true));
        assert_eq!(m.map["namespaces"], json!([{"namespace": "Lumen", "iniFiles": ["a.ini", "x\\b.ini"]}]));
        assert!(m.flag("statusKeeperSync") && m.text("syncMethod") == "namespace");
        assert!(!m.take_namespaces(&found(&["x/b.ini", "a.ini"]), true));
        assert!(!m.take_namespaces(&[], false), "a file that cannot be read says nothing");
        assert!(m.take_namespaces(&[], true));
        assert!(m.text("syncMethod") == "classic" && m.namespaces().is_empty());
    }

    #[test]
    fn addresses() {
        assert_eq!(web_address("www.nexusmods.com/a").as_deref(), Some("https://www.nexusmods.com/a"));
        assert_eq!(web_address(" http://a.b ").as_deref(), Some("http://a.b"));
        for bad in ["", "https://", "unknown", "file:///C:/x.exe", "ms-settings://a.b", "a.b c"] {
            assert_eq!(web_address(bad), None, "{bad}");
        }
    }

    #[test]
    fn updates() {
        let mut m = ModJson::new_default();
        m.set("dateUpdated", "2026-01-02");
        m.set("gbChangeDate", "2026-01-03");
        assert!(m.has_update());
        m.set("dateUpdated", "2026-01-03T10:00:00.1234567Z");
        assert!(!m.has_update());
        m.set("gbChangeDate", "0000-00-00");
        assert!(!m.has_update());
    }
}
