//! Shortcuts of mods as keys to press. Whatever asks for a press, only what
//! an ini file of a mod says gets here, and only keys that games use.

/// Keys that are held together, those like Ctrl first. There is no way to
/// make one but from the ini value of a mod.
#[derive(Clone, Debug, PartialEq)]
pub struct Chord(Vec<u16>);

/// Nobody has more fingers for one shortcut.
const MOST: usize = 8;

const SHIFT: u16 = 0xA0;
const CTRL: u16 = 0xA2;
const ALT: u16 = 0xA4;
const TAB: u16 = 0x09;
const ESCAPE: u16 = 0x1B;
const SPACE: u16 = 0x20;
const DELETE: u16 = 0x2E;
const F4: u16 = 0x73;

/// Names of 3DMigoto without their `VK_`, and the numbers Windows has for
/// them. Not here, so never pressed: the Windows key, Print Screen, the keys
/// for sound, sleep and browsers, and the buttons of mouse and controller.
const NAMES: &[(&str, u16)] = &[
    ("SHIFT", SHIFT),
    ("LSHIFT", SHIFT),
    ("RSHIFT", 0xA1),
    ("CTRL", CTRL),
    ("CONTROL", CTRL),
    ("LCTRL", CTRL),
    ("LCONTROL", CTRL),
    ("RCTRL", 0xA3),
    ("RCONTROL", 0xA3),
    ("ALT", ALT),
    ("MENU", ALT),
    ("LALT", ALT),
    ("LMENU", ALT),
    ("RALT", 0xA5),
    ("RMENU", 0xA5),
    ("UP", 0x26),
    ("DOWN", 0x28),
    ("LEFT", 0x25),
    ("RIGHT", 0x27),
    ("PRIOR", 0x21),
    ("NEXT", 0x22),
    ("END", 0x23),
    ("HOME", 0x24),
    ("INSERT", 0x2D),
    ("DELETE", DELETE),
    ("BACK", 0x08),
    ("BACKSPACE", 0x08),
    ("TAB", TAB),
    ("RETURN", 0x0D),
    ("ENTER", 0x0D),
    ("ESCAPE", ESCAPE),
    ("ESC", ESCAPE),
    ("SPACE", SPACE),
    ("PAUSE", 0x13),
    ("CAPITAL", 0x14),
    ("NUMLOCK", 0x90),
    ("SCROLL", 0x91),
    ("MULTIPLY", 0x6A),
    ("ADD", 0x6B),
    ("SEPARATOR", 0x6C),
    ("SUBTRACT", 0x6D),
    ("DECIMAL", 0x6E),
    ("DIVIDE", 0x6F),
    ("OEM_1", 0xBA),
    (";", 0xBA),
    ("OEM_PLUS", 0xBB),
    ("=", 0xBB),
    ("+", 0xBB),
    ("OEM_COMMA", 0xBC),
    (",", 0xBC),
    ("OEM_MINUS", 0xBD),
    ("-", 0xBD),
    ("OEM_PERIOD", 0xBE),
    (".", 0xBE),
    ("OEM_2", 0xBF),
    ("/", 0xBF),
    ("OEM_3", 0xC0),
    ("`", 0xC0),
    ("OEM_4", 0xDB),
    ("[", 0xDB),
    ("OEM_5", 0xDC),
    ("\\", 0xDC),
    ("OEM_6", 0xDD),
    ("]", 0xDD),
    ("OEM_7", 0xDE),
    ("'", 0xDE),
    ("OEM_8", 0xDF),
    ("OEM_102", 0xE2),
];

fn code(word: &str) -> Option<u16> {
    let word = word.to_ascii_uppercase();
    // 3DMigoto takes the bare number, too.
    if let Some(hex) = word.strip_prefix("0X") {
        return u16::from_str_radix(hex, 16).ok().map(sided).filter(|&c| is_known(c));
    }
    let name = word.strip_prefix("VK_").unwrap_or(&word);
    if let &[c] = name.as_bytes()
        && c.is_ascii_alphanumeric()
    {
        return Some(c.into());
    }
    let number = |prefix: &str| name.strip_prefix(prefix).filter(|n| n.bytes().all(|b| b.is_ascii_digit()))?.parse::<u16>().ok();
    if let Some(n) = number("NUMPAD").filter(|n| *n <= 9) {
        return Some(0x60 + n);
    }
    if let Some(n) = number("F").filter(|n| (1..=24).contains(n)) {
        return Some(0x6F + n);
    }
    NAMES.iter().find(|(n, _)| *n == name).map(|(_, c)| *c)
}

/// Shift, Ctrl and Alt of no side are those of the left.
fn sided(code: u16) -> u16 {
    match code {
        0x10 => SHIFT,
        0x11 => CTRL,
        0x12 => ALT,
        c => c,
    }
}

fn is_known(c: u16) -> bool {
    matches!(c, 0x30..=0x39 | 0x41..=0x5A | 0x60..=0x69 | 0x70..=0x87) || NAMES.iter().any(|(_, n)| *n == c)
}

fn is_modifier(c: u16) -> bool {
    (SHIFT..=0xA5).contains(&c)
}

impl Chord {
    /// `no_alt ctrl shift VK_UP` to Ctrl, Shift and the arrow. `None` if one
    /// of them is not to be pressed, or if all together belong to Windows.
    pub(crate) fn parse(value: &str) -> Option<Self> {
        let mut codes = Vec::new();
        for word in value.split_whitespace() {
            if word.get(..3).is_some_and(|w| w.eq_ignore_ascii_case("no_")) {
                continue;
            }
            let c = code(word)?;
            if !codes.contains(&c) {
                codes.push(c);
            }
        }
        // Another shortcut may be the same key without them.
        codes.sort_by_key(|c| !is_modifier(*c));
        let has = |c| codes.contains(&c);
        let (ctrl, alt) = (has(CTRL) || has(CTRL + 1), has(ALT) || has(ALT + 1));
        let of_windows = alt && [TAB, ESCAPE, SPACE, F4].into_iter().any(has) || ctrl && (has(ESCAPE) || alt && has(DELETE));
        (!codes.is_empty() && codes.len() <= MOST && !of_windows).then_some(Self(codes))
    }

    /// The numbers Windows has for the keys, in the order they go down.
    pub fn codes(&self) -> &[u16] {
        &self.0
    }
}

/// What became of a wish to press a shortcut.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pressed {
    Sent,
    /// The mod has no such shortcut, or it is not one to press.
    NoKey,
    /// A mod that is off does not listen.
    ModOff,
    NoGame,
    /// Another program would get the keys.
    NotInFront,
    /// Windows keeps keys of ordinary programs from the game, which runs as
    /// administrator.
    Shielded,
    /// The one before is not done.
    Busy,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(value: &str) -> Option<Vec<u16>> {
        Chord::parse(value).map(|c| c.0)
    }

    #[test]
    fn any_number_of_keys() {
        assert_eq!(codes("ctrl shift VK_UP"), Some(vec![0xA2, 0xA0, 0x26]));
        assert_eq!(codes("VK_UP no_alt SHIFT Control"), Some(vec![0xA0, 0xA2, 0x26]));
        assert_eq!(codes("RCTRL RALT RSHIFT vk_numpad7 F13"), Some(vec![0xA3, 0xA5, 0xA1, 0x67, 0x7C]));
        assert_eq!(codes("no_modifiers h"), Some(vec![0x48]));
        assert_eq!(codes("ctrl ;"), codes("0x11 VK_OEM_1"));
        assert_eq!(codes("z x c v"), Some(vec![0x5A, 0x58, 0x43, 0x56]));
        assert_eq!(codes("ctrl"), Some(vec![0xA2]));
    }

    #[test]
    fn nothing_that_is_no_key_of_a_game() {
        for value in [
            "", "no_ctrl", "VK_LWIN R", "0x5B R", "WIN", "alt F4", "VK_RMENU VK_F4", "0x12 0x73", "alt tab", "alt space", "ctrl esc",
            "ctrl shift escape", "ctrl alt delete", "VK_SNAPSHOT", "VK_VOLUME_MUTE", "0xAD", "VK_SLEEP", "VK_LBUTTON", "0x01", "XB_A",
            "H calc.exe", "0xZZ", "0x10041", "F25", "F0", "NUMPAD10", "NUMPAD", "F+1", "ł", "1 2 3 4 5 6 7 8 9",
        ] {
            assert_eq!(codes(value), None, "{value}");
        }
    }

    /// Everything the program can write into an ini and that has a key.
    #[test]
    fn knows_what_the_recorder_writes() {
        for shown in ["CTRL+SHIFT+↑", "NUM +", "CTRL+NUM -", "PAGE DOWN", "INS", "§", "\\", "CAPS", "ALT+[", "BACKSPACE", "+", "R-SHIFT+F12"] {
            assert!(codes(&crate::hotkeys::to_ini(shown)).is_some(), "{shown}");
        }
    }
}
