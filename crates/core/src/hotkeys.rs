//! Hotkeys of mods: found in the `[Key...]` sections of their ini files,
//! kept in `hotkeys.json`, written back to the ini when changed.
//!
//! The ini files say which hotkeys there are and what they are now.
//! `hotkeys.json` adds what the ini cannot tell: the key the mod came with.

use std::collections::HashMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::{Error, Result};
use crate::fsx::{self, eq_ci};
use crate::inis::{self, Ini};
use crate::chord::Chord;
use crate::platform;

pub const FILE: &str = "hotkeys.json";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Hotkey {
    /// As shown: `CTRL+↑`.
    pub key: String,
    pub description: String,
    /// The ini file inside the mod, the section, and `key` or `back`. Files
    /// of older versions may lack them.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ini_file: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub section: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub key_name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub original_value: String,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Hotkey {
    /// The folder inside the mod its ini file is in, or nothing.
    pub fn folder(&self) -> &str {
        self.ini_file.split_once(['/', '\\']).map_or("", |(folder, _)| folder)
    }

    /// Two files of one folder have the same section with the same name, as
    /// the copies for lower detail do.
    fn is_copy_of(&self, o: &Hotkey) -> bool {
        self.folder() == o.folder()
            && eq_ci(&self.key_name, &o.key_name)
            && section_title(&self.section) == section_title(&o.section)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Hotkeys {
    /// As they are now.
    pub hotkeys: Vec<Hotkey>,
    /// As the mod came.
    pub default_hotkeys: Vec<Hotkey>,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// Names in ini files and how they are shown. The first entry of a shown
/// name is the one written back.
const KEYS: &[(&str, &str)] = &[
    ("VK_UP", "↑"),
    ("VK_DOWN", "↓"),
    ("VK_LEFT", "←"),
    ("VK_RIGHT", "→"),
    ("UP", "↑"),
    ("DOWN", "↓"),
    ("LEFT", "←"),
    ("RIGHT", "→"),
    ("VK_NUMPAD0", "NUM 0"),
    ("VK_NUMPAD1", "NUM 1"),
    ("VK_NUMPAD2", "NUM 2"),
    ("VK_NUMPAD3", "NUM 3"),
    ("VK_NUMPAD4", "NUM 4"),
    ("VK_NUMPAD5", "NUM 5"),
    ("VK_NUMPAD6", "NUM 6"),
    ("VK_NUMPAD7", "NUM 7"),
    ("VK_NUMPAD8", "NUM 8"),
    ("VK_NUMPAD9", "NUM 9"),
    ("NUMPAD0", "NUM 0"),
    ("NUMPAD1", "NUM 1"),
    ("NUMPAD2", "NUM 2"),
    ("NUMPAD3", "NUM 3"),
    ("NUMPAD4", "NUM 4"),
    ("NUMPAD5", "NUM 5"),
    ("NUMPAD6", "NUM 6"),
    ("NUMPAD7", "NUM 7"),
    ("NUMPAD8", "NUM 8"),
    ("NUMPAD9", "NUM 9"),
    ("VK_MULTIPLY", "NUM *"),
    ("VK_ADD", "NUM +"),
    ("VK_SUBTRACT", "NUM -"),
    ("VK_DECIMAL", "NUM ."),
    ("VK_DIVIDE", "NUM /"),
    ("VK_LBUTTON", "LMB"),
    ("VK_RBUTTON", "RMB"),
    ("VK_MBUTTON", "MMB"),
    ("VK_XBUTTON1", "X1"),
    ("VK_XBUTTON2", "X2"),
    ("VK_ALT", "ALT"),
    ("VK_CTRL", "CTRL"),
    ("CONTROL", "CTRL"),
    ("VK_CONTROL", "CTRL"),
    ("VK_LCONTROL", "L-CTRL"),
    ("VK_RCONTROL", "R-CTRL"),
    ("LCTRL", "L-CTRL"),
    ("RCTRL", "R-CTRL"),
    ("VK_SHIFT", "SHIFT"),
    ("VK_LSHIFT", "L-SHIFT"),
    ("VK_RSHIFT", "R-SHIFT"),
    ("LSHIFT", "L-SHIFT"),
    ("RSHIFT", "R-SHIFT"),
    ("VK_MENU", "ALT"),
    ("VK_LMENU", "L-ALT"),
    ("VK_RMENU", "R-ALT"),
    ("LALT", "L-ALT"),
    ("RALT", "R-ALT"),
    ("VK_OEM_MINUS", "-"),
    ("VK_OEM_PLUS", "+"),
    ("VK_BACK", "BACKSPACE"),
    ("VK_BACKSPACE", "BACKSPACE"),
    ("DELETE", "DEL"),
    ("VK_DELETE", "DEL"),
    ("VK_ESCAPE", "ESC"),
    ("VK_RETURN", "ENTER"),
    ("VK_TAB", "TAB"),
    ("VK_SPACE", "SPACE"),
    ("VK_OEM_1", ";"),
    ("VK_OEM_2", "/"),
    ("VK_OEM_3", "`"),
    ("VK_OEM_4", "["),
    ("VK_OEM_5", "\\"),
    ("VK_OEM_6", "]"),
    ("VK_OEM_7", "'"),
    ("VK_OEM_8", "§"),
    ("VK_OEM_COMMA", ","),
    ("VK_OEM_PERIOD", "."),
    ("XB_A", "XB A"),
    ("XB_B", "XB B"),
    ("XB_X", "XB X"),
    ("XB_Y", "XB Y"),
    ("XB_LEFT_SHOULDER", "XB LB"),
    ("XB_RIGHT_SHOULDER", "XB RB"),
    ("XB_LEFT_TRIGGER", "XB LT"),
    ("XB_RIGHT_TRIGGER", "XB RT"),
    ("XB_LEFT_THUMB", "XB LS"),
    ("XB_RIGHT_THUMB", "XB RS"),
    ("XB_START", "XB Start"),
    ("XB_BACK", "XB Back"),
    ("XB_DPAD_UP", "XB ↑"),
    ("XB_DPAD_DOWN", "XB ↓"),
    ("XB_DPAD_LEFT", "XB ←"),
    ("XB_DPAD_RIGHT", "XB →"),
    ("PS_SQUARE", "□"),
    ("PS_CROSS", "×"),
    ("PS_CIRCLE", "○"),
    ("PS_TRIANGLE", "△"),
    ("PS_L1", "L1"),
    ("PS_R1", "R1"),
    ("PS_L2", "L2"),
    ("PS_R2", "R2"),
    ("PS_L3", "L3"),
    ("PS_R3", "R3"),
    ("PS_SHARE", "Share"),
    ("PS_OPTIONS", "Options"),
    ("PS_TOUCHPAD", "Touchpad"),
    ("PS_DPAD_UP", "PS ↑"),
    ("PS_DPAD_DOWN", "PS ↓"),
    ("PS_DPAD_LEFT", "PS ←"),
    ("PS_DPAD_RIGHT", "PS →"),
    ("VK_F1", "F1"),
    ("VK_F2", "F2"),
    ("VK_F3", "F3"),
    ("VK_F4", "F4"),
    ("VK_F5", "F5"),
    ("VK_F6", "F6"),
    ("VK_F7", "F7"),
    ("VK_F8", "F8"),
    ("VK_F9", "F9"),
    ("VK_F10", "F10"),
    ("VK_F11", "F11"),
    ("VK_F12", "F12"),
    ("VK_HOME", "HOME"),
    ("VK_END", "END"),
    ("VK_PRIOR", "PAGE UP"),
    ("VK_NEXT", "PAGE DOWN"),
    ("VK_INSERT", "INS"),
    ("VK_CAPITAL", "CAPS"),
    ("VK_NUMLOCK", "NUM LOCK"),
    ("VK_SCROLL", "SCROLL LOCK"),
    ("VK_LWIN", "WIN"),
    ("VK_RWIN", "WIN"),
    ("VK_APPS", "MENU"),
];

/// Places on the keyboard, by the names browsers use, and how they are shown.
const CODES: &[(&str, &str)] = &[
    ("ArrowUp", "↑"),
    ("ArrowDown", "↓"),
    ("ArrowLeft", "←"),
    ("ArrowRight", "→"),
    ("PageUp", "PAGE UP"),
    ("PageDown", "PAGE DOWN"),
    ("Insert", "INS"),
    ("Delete", "DEL"),
    ("Home", "HOME"),
    ("End", "END"),
    ("Enter", "ENTER"),
    ("NumpadEnter", "ENTER"),
    ("Tab", "TAB"),
    ("Space", "SPACE"),
    ("Backspace", "BACKSPACE"),
    ("Escape", "ESC"),
    ("NumpadMultiply", "NUM *"),
    ("NumpadAdd", "NUM +"),
    ("NumpadSubtract", "NUM -"),
    ("NumpadDecimal", "NUM ."),
    ("NumpadDivide", "NUM /"),
    ("CapsLock", "CAPS"),
    ("NumLock", "NUM LOCK"),
    ("ScrollLock", "SCROLL LOCK"),
    ("ContextMenu", "MENU"),
    ("PrintScreen", "VK_SNAPSHOT"),
    ("Pause", "VK_PAUSE"),
];

/// Keys whose meaning depends on the layout: code, number in Windows, shown.
const SIGNS: &[(&str, u16, &str)] = &[
    ("Semicolon", 0xBA, ";"),
    ("Equal", 0xBB, "+"),
    ("Comma", 0xBC, ","),
    ("Minus", 0xBD, "-"),
    ("Period", 0xBE, "."),
    ("Slash", 0xBF, "/"),
    ("Backquote", 0xC0, "`"),
    ("BracketLeft", 0xDB, "["),
    ("Backslash", 0xDC, "\\"),
    ("BracketRight", 0xDD, "]"),
    ("Quote", 0xDE, "'"),
    ("IntlBackslash", 0xE2, "VK_OEM_102"),
];

/// A pressed key as it is shown. `code` is its place on the keyboard as
/// browsers call it (`KeyA`, `Digit1`, `NumpadAdd`), `plain` what it types
/// without modifiers. `None` for modifiers and keys games do not know.
pub fn pressed(code: &str, plain: Option<char>) -> Option<String> {
    let digit = |rest: &str| rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit();
    if let Some(n) = code.strip_prefix("Digit").filter(|n| digit(n)) {
        return Some(n.into());
    }
    if let Some(n) = code.strip_prefix("Numpad").filter(|n| digit(n)) {
        return Some(format!("NUM {n}"));
    }
    if code.strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok_and(|n| (1..=24).contains(&n))) {
        return Some(code.into());
    }
    if let Some((_, shown)) = CODES.iter().find(|(c, _)| *c == code) {
        return Some((*shown).into());
    }
    let place = code.strip_prefix("Key").or_else(|| SIGNS.iter().find(|(c, ..)| *c == code).map(|s| s.2))?;
    // The layout decides what the key at this place is.
    if let Some(letter) = plain.filter(char::is_ascii_alphabetic) {
        return Some(letter.to_ascii_uppercase().into());
    }
    let sign = plain.and_then(platform::key_of).and_then(|k| SIGNS.iter().find(|(_, n, _)| *n == k));
    Some(sign.map_or(place, |s| s.2).into())
}

fn shown(key: &str) -> String {
    let key = key.to_uppercase();
    KEYS.iter().find(|(k, _)| *k == key).map_or(key, |(_, v)| (*v).to_owned())
}

/// `CTRL+NUM +` to `CTRL` and `NUM +`: a plus that stands where a key should
/// be is one.
fn parts(display: &str) -> Vec<&str> {
    let (mut out, mut from) = (Vec::new(), 0);
    for (i, _) in display.match_indices('+') {
        let part = display[from..i].trim();
        if !part.is_empty() && !part.eq_ignore_ascii_case("NUM") {
            out.push(part);
            from = i + 1;
        }
    }
    out.extend(Some(display[from..].trim()).filter(|p| !p.is_empty()));
    out
}

/// `CTRL+↑` to `VK_CTRL VK_UP`.
pub fn to_ini(display: &str) -> String {
    let key = |p: &str| {
        KEYS.iter().find(|(_, v)| v.eq_ignore_ascii_case(p)).map_or_else(|| p.to_uppercase(), |(k, _)| (*k).to_owned())
    };
    parts(display).into_iter().map(key).collect::<Vec<_>>().join(" ")
}

fn is_off(word: &str) -> bool {
    word.get(..3).is_some_and(|w| w.eq_ignore_ascii_case("no_"))
}

/// `no_shift ctrl VK_UP` to `CTRL+↑`.
pub fn to_display(value: &str) -> Option<String> {
    let words: Vec<&str> = split_comment(value).0.split_whitespace().collect();
    let main = words.iter().rposition(|w| !is_off(w)).or_else(|| words.len().checked_sub(1))?;
    let mut out: Vec<String> = Vec::new();
    for (i, w) in words.iter().enumerate() {
        let key = shown(w);
        if i != main && !is_off(w) && !out.contains(&key) {
            out.push(key);
        }
    }
    out.push(shown(words[main]));
    Some(out.join("+"))
}

/// The value and the comment after it. A `;` at the very end is the key.
fn split_comment(value: &str) -> (&str, &str) {
    let starts = |i: &usize| !value[..*i].trim().is_empty() && !value[i + 2..].trim().is_empty();
    match value.match_indices(" ;").map(|(i, _)| i).find(starts) {
        Some(i) => (value[..i].trim(), value[i..].trim()),
        None => (value.trim(), ""),
    }
}

/// `new` with the keys that must not be held (`no_shift`) of `old`, as far as
/// they do not contradict it.
fn keep_off(old: &str, new: &str) -> String {
    let held: Vec<String> = new.split(' ').map(shown).collect();
    let fits = |w: &&str| {
        let not = shown(&w[3..]);
        if not == "MODIFIERS" { held.len() == 1 } else { !held.iter().any(|h| h.ends_with(&not)) }
    };
    old.split_whitespace().filter(|w| is_off(w)).filter(fits).chain([new]).collect::<Vec<_>>().join(" ")
}

/// `KeySwapVarHat` to `Hat`.
fn section_title(section: &str) -> String {
    const PREFIXES: [&str; 6] = ["swapswapvar", "keyswapvar", "keyswap", "swapvar", "key", "swap"];
    let mut title = section.trim();
    while let Some(p) = PREFIXES.iter().find(|p| title.to_lowercase().starts_with(*p)) {
        title = title[p.len()..].trim();
    }
    if title.is_empty() { "Toggle".into() } else { title.into() }
}

/// The lines of an ini file, with section, name and value of those that are
/// hotkeys.
fn lines(text: &str) -> impl Iterator<Item = (&str, Option<[&str; 3]>)> {
    let mut section = None;
    text.split('\n').map(move |raw| {
        if let Some(rest) = raw.trim_start().strip_prefix('[') {
            section = rest.split(']').next().filter(|s| s.to_lowercase().starts_with("key"));
            return (raw, None);
        }
        let hotkey = section.zip(raw.split_once('=')).and_then(|(section, (name, value))| {
            let (name, value) = (name.trim(), value.trim());
            let is = ["key", "back"].iter().any(|n| name.eq_ignore_ascii_case(n)) && !value.is_empty();
            is.then_some([section, name, value])
        });
        (raw, hotkey)
    })
}

/// The hotkeys in the text of an ini file.
pub fn parse_ini(text: &str, ini_file: &str) -> Vec<Hotkey> {
    let hotkey = |[section, name, value]: [&str; 3]| {
        let suffix = if name.eq_ignore_ascii_case("back") { " (Back)" } else { "" };
        Hotkey {
            key: to_display(value).unwrap_or_default(),
            description: section_title(section) + suffix,
            ini_file: ini_file.to_owned(),
            section: section.to_owned(),
            key_name: name.to_lowercase(),
            original_value: split_comment(value).0.to_owned(),
            other: Map::new(),
        }
    };
    lines(text).filter_map(|(_, h)| h).map(hotkey).collect()
}

/// What tells the hotkeys of a mod apart: ini file, section, name of the key,
/// and a number if the section has it more than once.
pub fn ids(list: &[Hotkey]) -> Vec<String> {
    let mut seen = HashMap::<String, usize>::new();
    list.iter()
        .map(|h| {
            let mut id = if h.ini_file.is_empty() {
                format!("||{}", h.description)
            } else {
                format!("{}|{}|{}", h.ini_file.replace('\\', "/"), h.section, h.key_name).to_lowercase()
            };
            let n = seen.entry(id.clone()).or_default();
            *n += 1;
            if *n > 1 {
                id += &format!("|{n}");
            }
            id
        })
        .collect()
}

/// The favorites in `saved`, by [`ids`]. Older versions stored the key or the
/// description.
pub fn favorites(saved: &[String], list: &[Hotkey]) -> Vec<String> {
    let starred = |id: &String, h: &Hotkey| {
        saved.iter().any(|s| if s.contains('|') { s == id } else { eq_ci(s, &h.key) || eq_ci(s, &h.description) })
    };
    ids(list).into_iter().zip(list).filter(|(id, h)| starred(id, h)).map(|(id, _)| id).collect()
}

pub fn load(mod_dir: &Path) -> Hotkeys {
    fsx::read_text(&mod_dir.join(FILE)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn save(mod_dir: &Path, h: &Hotkeys) -> Result<()> {
    fsx::write_atomic(&mod_dir.join(FILE), serde_json::to_string_pretty(h)?)
}

/// The keys of the hotkey `id` of [`ids`] as the ini file has them now, or
/// `None` if there are none to press.
pub fn chord(mod_dir: &Path, id: &str) -> Option<Chord> {
    let found = hotkeys_in(&inis::read(mod_dir, &inis::find(mod_dir).0));
    let at = ids(&found).iter().position(|f| f == id)?;
    Chord::parse(&found[at].original_value)
}

impl Hotkey {
    /// Whether [`chord`] will find keys for it.
    pub fn can_be_pressed(&self) -> bool {
        !self.ini_file.is_empty() && Chord::parse(&to_ini(&self.key)).is_some()
    }
}

/// Brings `hotkeys.json` in line with the ini files of the mod.
pub fn detect(mod_dir: &Path) -> Result<Hotkeys> {
    detect_in(mod_dir, &inis::read(mod_dir, &inis::find(mod_dir).0))
}

/// The same for files that are read already.
pub fn detect_in(mod_dir: &Path, inis: &[Ini]) -> Result<Hotkeys> {
    let old = load(mod_dir);
    let mut all = old.clone();
    all.follow(&hotkeys_in(inis), inis);
    if all != old {
        save(mod_dir, &all)?;
    }
    Ok(all)
}

fn hotkeys_in(inis: &[Ini]) -> Vec<Hotkey> {
    inis.iter().flat_map(|i| parse_ini(i.text.as_deref().unwrap_or_default(), &i.file)).collect()
}

impl Hotkeys {
    /// Takes over `found`, all hotkeys of the ini files. The lists keep their
    /// order, their descriptions and what the defaults are.
    fn follow(&mut self, found: &[Hotkey], inis: &[Ini]) {
        let found_ids = ids(found);
        let unread = |h: &Hotkey| inis.iter().any(|i| i.text.is_none() && eq_ci(&i.file, &h.ini_file));
        for list in [&mut self.hotkeys, &mut self.default_hotkeys] {
            find_places(list, found);
            // Gone from the files, so there is nothing left to press.
            let mut ids = ids(list).into_iter();
            list.retain(|h| {
                let id = ids.next().expect("one for each");
                h.ini_file.is_empty() || found_ids.contains(&id) || unread(h)
            });
        }
        for (id, h) in ids(&self.hotkeys).iter().zip(&mut self.hotkeys) {
            if let Some(i) = found_ids.iter().position(|f| f == id) {
                h.key.clone_from(&found[i].key);
            }
        }
        for (f, id) in found.iter().zip(&found_ids) {
            if self.copy_of(f, id).is_none() {
                self.hotkeys.push(f.clone());
            }
            let listed = ids(&self.hotkeys).contains(id);
            if listed && !ids(&self.default_hotkeys).contains(id) {
                self.default_hotkeys.push(f.clone());
            }
        }
    }

    /// The entry that stands for `f` of an ini file: its own, or that of a
    /// file it is a copy of.
    fn copy_of(&self, f: &Hotkey, id: &str) -> Option<usize> {
        let ids = ids(&self.hotkeys);
        ids.iter().position(|i| i == id).or_else(|| {
            let default = |i: usize| self.default(&ids[i]).is_some_and(|d| d.key == f.key);
            (0..ids.len()).find(|&i| {
                let h = &self.hotkeys[i];
                !h.ini_file.is_empty() && h.is_copy_of(f) && (h.key == f.key || default(i))
            })
        })
    }

    /// What the mod came with for the hotkey `id` of [`ids`].
    pub fn default(&self, id: &str) -> Option<&Hotkey> {
        let at = ids(&self.default_hotkeys).iter().position(|d| d == id)?;
        self.default_hotkeys.get(at)
    }
}

/// Fills in where a hotkey is for entries that do not know, as the WinUI
/// version left them after "restore defaults".
fn find_places(list: &mut [Hotkey], found: &[Hotkey]) {
    let taken = ids(list);
    let mut free: Vec<&Hotkey> = ids(found).iter().zip(found).filter(|(id, _)| !taken.contains(id)).map(|f| f.1).collect();
    for exact in [true, false] {
        for h in list.iter_mut().filter(|h| h.ini_file.is_empty()) {
            let fits = |f: &&Hotkey| eq_ci(&f.description, &h.description) && (!exact || f.key == h.key);
            let Some(f) = free.iter().position(fits).map(|i| free.remove(i)) else { continue };
            (h.ini_file, h.section, h.key_name) = (f.ini_file.clone(), f.section.clone(), f.key_name.clone());
            if h.original_value.is_empty() && h.key == f.key {
                h.original_value.clone_from(&f.original_value);
            }
        }
    }
}

/// Sets the hotkey `id` of [`ids`] to `key`, in the ini files and in
/// `hotkeys.json`.
pub fn change(mod_dir: &Path, id: &str, key: &str) -> Result<()> {
    set(mod_dir, Some(id), Some(key))
}

/// Puts the hotkey `id`, or every one, back to what the mod came with.
pub fn restore(mod_dir: &Path, id: Option<&str>) -> Result<()> {
    set(mod_dir, id, None)
}

fn set(mod_dir: &Path, only: Option<&str>, key: Option<&str>) -> Result<()> {
    let inis = inis::read(mod_dir, &inis::find(mod_dir).0);
    let found = hotkeys_in(&inis);
    let found_ids = ids(&found);
    let mut all = load(mod_dir);
    all.follow(&found, &inis);
    // What to write, by the id of the line it goes to.
    let mut values: HashMap<&str, String> = HashMap::new();
    let mut known = false;
    for (i, id) in ids(&all.hotkeys).iter().enumerate().filter(|(_, id)| only.is_none_or(|o| o == *id)) {
        known = true;
        let default = all.default(id).cloned();
        let value = match (key, &default) {
            (Some(k), _) => to_ini(k),
            (None, Some(d)) if d.original_value.is_empty() => to_ini(&d.key),
            (None, Some(d)) => split_comment(&d.original_value).0.to_owned(),
            (None, None) => continue,
        };
        for (f, id) in found.iter().zip(&found_ids).filter(|(f, id)| all.copy_of(f, id) == Some(i)) {
            values.insert(id, if key.is_some() { keep_off(&f.original_value, &value) } else { value.clone() });
        }
        all.hotkeys[i].key = to_display(&value).unwrap_or_default();
    }
    if !known {
        return Err(Error::msg("no such hotkey"));
    }
    for ini in &inis {
        if let Some(new) = ini.text.as_ref().and_then(|t| replace(t, &ini.file, &values)) {
            fsx::write_atomic(&mod_dir.join(&ini.file), new)?;
        }
    }
    save(mod_dir, &all)
}

/// The text with other values for the hotkeys in `new`, by their id; `None`
/// if nothing changes. All else stays as it is, down to the line ends.
fn replace(text: &str, file: &str, new: &HashMap<&str, String>) -> Option<String> {
    let mut ids = ids(&parse_ini(text, file)).into_iter();
    let change = |(raw, hotkey): (&str, Option<[&str; 3]>)| {
        let Some((value, [.., old])) = hotkey.and_then(|h| Some((new.get(ids.next()?.as_str())?, h))) else {
            return raw.to_owned();
        };
        let name = raw.split('=').next().unwrap_or_default().trim_end();
        let (old, comment) = split_comment(old);
        let gap = if comment.is_empty() { "" } else { " " };
        let end = if raw.ends_with('\r') { "\r" } else { "" };
        if old == value { raw.to_owned() } else { format!("{name} = {value}{gap}{comment}{end}") }
    };
    let out = lines(text).map(change).collect::<Vec<_>>().join("\n");
    (out != text).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_and_back() {
        assert_eq!(to_display("no_shift ctrl VK_UP").unwrap(), "CTRL+↑");
        assert_eq!(to_display("y").unwrap(), "Y");
        assert_eq!(to_display("VK_UP ; swap").unwrap(), "↑");
        assert_eq!(to_display("ctrl ;").unwrap(), "CTRL+;");
        for (shown, ini) in [
            ("ctrl+↑", "VK_CTRL VK_UP"),
            ("NUM +", "VK_ADD"),
            ("CTRL+NUM +", "VK_CTRL VK_ADD"),
            ("SHIFT++", "VK_SHIFT VK_OEM_PLUS"),
            ("PAGE UP", "VK_PRIOR"),
            ("XB LB+XB ↑", "XB_LEFT_SHOULDER XB_DPAD_UP"),
        ] {
            assert_eq!(to_ini(shown), ini);
            assert_eq!(to_ini(&to_display(ini).unwrap()), ini);
        }
        assert_eq!(section_title("KeySwapVarHat"), "Hat");
        assert_eq!(section_title("KeySwap"), "Toggle");
    }

    #[test]
    fn a_pressed_key_is_the_key_not_what_it_types() {
        let is = |code: &str, plain: Option<char>, ini: &str| {
            assert_eq!(to_ini(&pressed(code, plain).unwrap()), ini, "{code}");
        };
        is("Digit1", Some('1'), "1");
        is("Digit1", Some('&'), "1");
        is("KeyA", Some('a'), "A");
        is("KeyY", Some('z'), "Z");
        is("KeyA", Some('ф'), "A");
        is("Numpad1", Some('1'), "VK_NUMPAD1");
        is("NumpadAdd", Some('+'), "VK_ADD");
        is("PageDown", None, "VK_NEXT");
        is("Insert", None, "VK_INSERT");
        is("BracketLeft", Some('['), "VK_OEM_4");
        is("F13", None, "F13");
        for none in ["ControlLeft", "ShiftRight", "AltRight", "SuperLeft", "Fn", "AudioVolumeUp"] {
            assert_eq!(pressed(none, None), None);
        }
    }

    fn a_mod(files: &[(&str, &str)]) -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        files.iter().for_each(|(f, text)| fsx::write_atomic(&t.path().join(f), text).unwrap());
        t
    }

    fn text(t: &tempfile::TempDir, file: &str) -> String {
        std::fs::read_to_string(t.path().join(file)).unwrap()
    }

    fn keys(h: &Hotkeys) -> Vec<&str> {
        h.hotkeys.iter().map(|h| h.key.as_str()).collect()
    }

    #[test]
    fn change_and_restore_keep_the_rest_of_the_file() {
        let ini = "; mod\r\n[KeyHat]\r\nkey = no_alt VK_UP ; swap\r\nback = VK_DOWN\r\n[TextureOverride]\r\nkey = 1\r\n";
        let t = a_mod(&[("m.ini", ini)]);
        let h = detect(t.path()).unwrap();
        assert_eq!(h.hotkeys[1].description, "Hat (Back)");
        let ids = ids(&h.hotkeys);
        assert_eq!(ids, ["m.ini|keyhat|key", "m.ini|keyhat|back"]);
        change(t.path(), &ids[1], "CTRL+H").unwrap();
        assert_eq!(text(&t, "m.ini"), ini.replace("back = VK_DOWN", "back = VK_CTRL H"));
        // Keys that must not be held stay, unless they are the new ones.
        change(t.path(), &ids[0], "J").unwrap();
        assert!(text(&t, "m.ini").contains("key = no_alt J ; swap\r\n"));
        change(t.path(), &ids[0], "ALT+J").unwrap();
        assert!(text(&t, "m.ini").contains("key = VK_ALT J ; swap\r\n"));
        // A new scan keeps the change.
        assert_eq!(keys(&detect(t.path()).unwrap()), ["ALT+J", "CTRL+H"]);
        restore(t.path(), Some(&ids[0])).unwrap();
        assert_eq!(keys(&load(t.path())), ["↑", "CTRL+H"]);
        restore(t.path(), None).unwrap();
        assert_eq!(keys(&load(t.path())), ["↑", "↓"]);
        assert_eq!(text(&t, "m.ini"), ini);
        assert!(change(t.path(), "m.ini|keygone|key", "H").is_err());
        // What is pressed is in the ini, whatever `hotkeys.json` says.
        let json = std::fs::read_to_string(t.path().join(FILE)).unwrap();
        std::fs::write(t.path().join(FILE), json.replace('↑', "F9")).unwrap();
        assert_eq!(chord(t.path(), &ids[0]), Chord::parse("VK_UP"));
        assert_eq!(chord(t.path(), "m.ini|keygone|key"), None);
    }

    #[test]
    fn the_right_line_changes_when_names_repeat() {
        let t = a_mod(&[
            ("a.ini", "[KeySwap]\nkey = 1\nkey = XB_A\n[KeySwapVar]\nkey = 2\n"),
            ("b.ini", "[KeySwap]\nkey = 3\n"),
        ]);
        let h = detect(t.path()).unwrap();
        assert!(h.hotkeys.iter().all(|h| h.description == "Toggle"));
        assert_eq!(keys(&h), ["1", "XB A", "2", "3"]);
        let ids = ids(&h.hotkeys);
        change(t.path(), &ids[1], "XB B").unwrap();
        change(t.path(), &ids[3], "7").unwrap();
        assert_eq!(text(&t, "a.ini"), "[KeySwap]\nkey = 1\nkey = XB_B\n[KeySwapVar]\nkey = 2\n");
        assert_eq!(text(&t, "b.ini"), "[KeySwap]\nkey = 7\n");
        assert_eq!(keys(&detect(t.path()).unwrap()), ["1", "XB B", "2", "7"]);
    }

    #[test]
    fn copies_of_a_file_go_together_and_folders_do_not() {
        let ini = "[KeyHat]\nkey = h\n";
        let t = a_mod(&[("m.ini", ini), ("m_LOD1.ini", ini), ("Alt/m.ini", ini)]);
        let h = detect(t.path()).unwrap();
        assert_eq!(h.hotkeys.iter().map(Hotkey::folder).collect::<Vec<_>>(), ["", "Alt"]);
        change(t.path(), "m.ini|keyhat|key", "J").unwrap();
        assert_eq!((text(&t, "m.ini"), text(&t, "m_LOD1.ini")), (ini.replace('h', "J").replace("KeyJat", "KeyHat"), text(&t, "m.ini")));
        assert_eq!(text(&t, "Alt/m.ini"), ini);
        assert_eq!(keys(&detect(t.path()).unwrap()), ["J", "H"]);
        restore(t.path(), None).unwrap();
        assert_eq!((text(&t, "m.ini"), text(&t, "m_LOD1.ini")), (ini.into(), ini.into()));
    }

    #[test]
    fn files_of_the_old_version() {
        // After "restore defaults" it kept only key and description. A name
        // given by hand and fields of other tools stay.
        let old = r#"{"hotkeys":[{"key":"CTRL+H","description":"Hat"},{"key":"9","description":"By hand","x":1}],
            "defaultHotkeys":[{"key":"↑","description":"Hat"}],"tool":true}"#;
        let t = a_mod(&[("m.ini", "[KeyHat]\nkey = no_alt VK_CTRL H\n[KeyShoes]\nkey = o\n"), (FILE, old)]);
        let h = detect(t.path()).unwrap();
        assert_eq!(keys(&h), ["CTRL+H", "9", "O"]);
        assert_eq!((h.hotkeys[0].section.as_str(), h.default_hotkeys[0].section.as_str()), ("KeyHat", "KeyHat"));
        assert!(h.hotkeys[1].other.contains_key("x") && h.other.contains_key("tool"));
        restore(t.path(), Some("m.ini|keyhat|key")).unwrap();
        assert!(text(&t, "m.ini").contains("key = VK_UP\n"));
    }

    #[test]
    fn the_files_say_what_the_keys_are() {
        let t = a_mod(&[("m.ini", "[KeyHat]\nkey = h\n[KeyShoes]\nkey = o\n")]);
        detect(t.path()).unwrap();
        // An update of the mod: one section is gone, one key is another.
        fsx::write_atomic(&t.path().join("m.ini"), "[KeyHat]\nkey = k\n").unwrap();
        let h = detect(t.path()).unwrap();
        assert_eq!((keys(&h), h.default_hotkeys.len(), h.default_hotkeys[0].key.as_str()), (vec!["K"], 1, "H"));
    }

    #[test]
    fn favorites_of_older_versions() {
        let h = parse_ini("[KeyHat]\nkey = h\n[KeySwap]\nkey = 1\n[KeySwapVar]\nkey = 2\n", "m.ini");
        let is = |saved: &str| favorites(&[saved.into()], &h);
        assert_eq!(is("H"), ["m.ini|keyhat|key"]);
        assert_eq!(is("Toggle").len(), 2);
        assert_eq!(is("m.ini|keyswapvar|key"), ["m.ini|keyswapvar|key"]);
        assert!(is("CTRL+X").is_empty());
    }
}
