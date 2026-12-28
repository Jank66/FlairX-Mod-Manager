//! The one line of 3DMigoto's `d3dx.ini` that is ours: whether the game
//! listens for keys while another window is in front. Without it the F10 that
//! follows a switched mod is lost.

use std::path::Path;

use crate::error::{Error, IoContext, Result};
use crate::fsx;

const KEY: &str = "check_foreground_window";
const OFF: &str = "; Disabled by FlairX";
/// How a byte order mark looks when every byte is taken for a character.
const MARK: &str = "\u{ef}\u{bb}\u{bf}";

/// Lets the game next to `mods` listen for keys in the background, or takes
/// that back. True if the file was changed.
pub fn listen_in_background(mods: &Path, on: bool) -> Result<bool> {
    let ini = mods.with_file_name("d3dx.ini");
    if !ini.is_file() {
        return Ok(false);
    }
    let old = std::fs::read(&ini).at(&ini)?;
    if old.contains(&0) {
        return Err(Error::msg(format!("{}: unknown encoding", ini.display())));
    }
    // One character per byte, so whatever the comments are written in stays.
    let text: String = old.into_iter().map(char::from).collect();
    let Some(new) = changed(&text, on) else { return Ok(false) };
    fsx::write_atomic(&ini, new.chars().map(|c| c as u8).collect::<Vec<_>>())?;
    Ok(true)
}

/// The new text, if it has to be another one.
fn changed(text: &str, on: bool) -> Option<String> {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.split(newline).map(str::to_owned).collect();
    let is_section = |l: &str| l.trim_start_matches(MARK).trim().starts_with('[');
    let system = lines.iter().position(|l| l.trim_start_matches(MARK).trim().eq_ignore_ascii_case("[system]"));
    let rest = system.map_or(0..0, |s| {
        let end = lines[s + 1..].iter().position(|l| is_section(l)).map_or(lines.len(), |n| s + 1 + n);
        s + 1..end
    });
    let value = |l: &str| {
        let (key, value) = l.split_once('=')?;
        key.trim().eq_ignore_ascii_case(KEY).then(|| value.trim().to_owned())
    };
    let line = rest.clone().find(|&i| value(&lines[i]).is_some());
    let ours = format!("{KEY} = 0");
    match (on, line) {
        (true, Some(i)) if value(&lines[i]).as_deref() == Some("0") => return None,
        (true, Some(i)) => lines[i] = ours,
        (true, None) => match (rest.clone().find(|&i| lines[i].contains(OFF)), system) {
            (Some(i), _) => lines[i] = ours,
            (None, Some(s)) => lines.insert(s + 1, ours),
            (None, None) => {
                let marked = lines[0].starts_with(MARK);
                lines[0] = lines[0].trim_start_matches(MARK).to_owned();
                let first = if marked { format!("{MARK}[System]") } else { "[System]".into() };
                lines.splice(0..0, [first, ours, String::new()]);
            }
        },
        (false, Some(i)) if value(&lines[i]).as_deref() == Some("0") => lines[i] = format!("; {ours}  {OFF}"),
        (false, _) => return None,
    }
    Some(lines.join(newline))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_the_line_and_nothing_else() {
        let ini = "; mine\r\n[Loader]\r\ncheck_foreground_window = 5\r\n[System]\r\n; note\r\ncheck_foreground_window=1\r\n[Next]\r\n";
        let on = changed(ini, true).unwrap();
        assert_eq!(on, ini.replace("window=1", "window = 0"));
        assert_eq!(changed(&on, true), None);
        let off = changed(&on, false).unwrap();
        assert!(off.contains("\r\n; check_foreground_window = 0  ; Disabled by FlairX\r\n[Next]"));
        assert_eq!(changed(&off, false), None);
        // Back in the same place.
        assert_eq!(changed(&off, true).unwrap(), on);
        // What the user chose stays when it is not ours.
        assert_eq!(changed(ini, false), None);
    }

    #[test]
    fn adds_what_is_missing() {
        assert_eq!(changed("[system]\na = 1\n", true).unwrap(), "[system]\ncheck_foreground_window = 0\na = 1\n");
        assert_eq!(
            changed(&format!("{MARK}[Logging]\n"), true).unwrap(),
            format!("{MARK}[System]\ncheck_foreground_window = 0\n\n[Logging]\n")
        );
    }

    #[test]
    fn finds_the_file_beside_the_mods() {
        let t = tempfile::tempdir().unwrap();
        let mods = t.path().join("Mods");
        assert!(!listen_in_background(&mods, true).unwrap());
        let ini = t.path().join("d3dx.ini");
        std::fs::write(&ini, b"\xEF\xBB\xBF[System]\n; \xB9\xFF\n").unwrap();
        assert!(listen_in_background(&mods, true).unwrap());
        assert!(!listen_in_background(&mods, true).unwrap());
        let now = std::fs::read(&ini).unwrap();
        assert_eq!(now, b"\xEF\xBB\xBF[System]\ncheck_foreground_window = 0\n; \xB9\xFF\n");
    }
}
