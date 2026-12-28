//! Keyboard shortcuts such as `Ctrl+Shift+F5`, in and outside the window.

/// A shortcut, with its modifiers in a fixed order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Shortcut {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    /// Upper case, as in `A`, `F5` or `SPACE`. Empty when not set.
    pub key: String,
}

impl Shortcut {
    pub fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for part in text.split('+').map(|p| p.trim().to_uppercase()) {
            match part.as_str() {
                "CTRL" | "CONTROL" => s.ctrl = true,
                "ALT" => s.alt = true,
                "SHIFT" => s.shift = true,
                "WIN" => s.win = true,
                _ => s.key = part,
            }
        }
        s
    }

    pub fn is_set(&self) -> bool {
        !self.key.is_empty()
    }

    #[cfg(windows)]
    fn modifiers(&self) -> u32 {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN};
        let all = [(self.ctrl, MOD_CONTROL), (self.alt, MOD_ALT), (self.shift, MOD_SHIFT), (self.win, MOD_WIN)];
        all.iter().filter(|(on, _)| *on).fold(0, |m, (_, bit)| m | bit)
    }
}

impl std::fmt::Display for Shortcut {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        for (on, name) in [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift"), (self.win, "Win")] {
            if on {
                write!(f, "{name}+")?;
            }
        }
        f.write_str(&self.key)
    }
}

/// Takes shortcuts from the whole system: they reach only us, whatever is in
/// front, until this is dropped.
pub struct GlobalKeys {
    /// Shortcuts another program has already taken.
    pub refused: Vec<Shortcut>,
    #[cfg(windows)]
    thread: (u32, Option<std::thread::JoinHandle<()>>),
}

#[cfg(windows)]
impl GlobalKeys {
    /// `pressed` gets the index into `list`. Empty shortcuts are left out.
    pub fn take(list: &[Shortcut], pressed: impl Fn(usize) + Send + 'static) -> Self {
        use windows_sys::Win32::System::Threading::GetCurrentThreadId;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey};
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            AllowSetForegroundWindow, GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, WM_HOTKEY,
        };
        const ANY_PROCESS: u32 = u32::MAX;

        let list = list.to_vec();
        let (tx, rx) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            // SAFETY: plain calls on this thread, which owns the shortcuts;
            // `msg` is valid for the loop.
            unsafe {
                // Makes the queue, so `drop` has somewhere to write to.
                let mut msg: MSG = std::mem::zeroed();
                PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE);
                let mut refused = vec![];
                let mut taken = vec![];
                for (i, s) in list.iter().enumerate().filter(|(_, s)| s.is_set()) {
                    let key = virtual_key(&s.key).map(u32::from);
                    let done = |k| RegisterHotKey(std::ptr::null_mut(), i as i32, s.modifiers() | MOD_NOREPEAT, k) != 0;
                    if key.is_some_and(done) { taken.push(i as i32) } else { refused.push(s.clone()) }
                }
                let _ = tx.send((GetCurrentThreadId(), refused));
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    if msg.message == WM_HOTKEY {
                        // Windows lets us choose the window in front now, and
                        // the overlay is another process.
                        AllowSetForegroundWindow(ANY_PROCESS);
                        pressed(msg.wParam);
                    }
                }
                for id in taken {
                    UnregisterHotKey(std::ptr::null_mut(), id);
                }
            }
        });
        let (id, refused) = rx.recv().unwrap_or_default();
        Self { refused, thread: (id, Some(thread)) }
    }
}

#[cfg(windows)]
impl Drop for GlobalKeys {
    fn drop(&mut self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
        // SAFETY: a thread that is gone only makes the call fail.
        unsafe { PostThreadMessageW(self.thread.0, WM_QUIT, 0, 0) };
        // The shortcuts are free again before anybody asks for them.
        let _ = self.thread.1.take().map(std::thread::JoinHandle::join);
    }
}

/// Wayland and X11 without extra rights offer no such thing; the desktop's
/// own shortcuts can call `FlairX-Mod-Manager --toggle-overlay` instead.
#[cfg(not(windows))]
impl GlobalKeys {
    pub fn take(_: &[Shortcut], _: impl Fn(usize) + Send + 'static) -> Self {
        Self { refused: vec![] }
    }
}

/// The key code of Windows for the name of a key.
#[cfg(any(windows, test))]
fn virtual_key(name: &str) -> Option<u16> {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return match c {
            'A'..='Z' | '0'..='9' => Some(c as u16),
            _ => key_that_types(c),
        };
    }
    let number = |prefix: &str| name.strip_prefix(prefix).and_then(|n| n.parse::<u16>().ok());
    if let Some(n) = number("F") {
        return (1..=24).contains(&n).then(|| 0x6F + n);
    }
    if let Some(n) = number("NUM") {
        return (0..=9).contains(&n).then(|| 0x60 + n);
    }
    Some(match name {
        "BACKSPACE" => 0x08,
        "TAB" => 0x09,
        "ENTER" => 0x0D,
        "PAUSE" => 0x13,
        "ESC" | "ESCAPE" => 0x1B,
        "SPACE" => 0x20,
        "PAGEUP" => 0x21,
        "PAGEDOWN" => 0x22,
        "END" => 0x23,
        "HOME" => 0x24,
        "LEFT" => 0x25,
        "UP" => 0x26,
        "RIGHT" => 0x27,
        "DOWN" => 0x28,
        "INSERT" => 0x2D,
        "DELETE" => 0x2E,
        "NUMMULTIPLY" => 0x6A,
        "NUMADD" => 0x6B,
        "NUMSUBTRACT" => 0x6D,
        "NUMDECIMAL" => 0x6E,
        "NUMDIVIDE" => 0x6F,
        "PLUS" => return key_that_types('+'),
        _ => return None,
    })
}

/// Signs such as `;` are on other keys in other countries.
#[cfg(windows)]
fn key_that_types(c: char) -> Option<u16> {
    let c = u16::try_from(u32::from(c.to_lowercase().next()?)).ok()?;
    // SAFETY: the function has no requirements.
    let found = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::VkKeyScanW(c) };
    (found != -1).then_some(found as u16 & 0xFF)
}

#[cfg(all(test, not(windows)))]
fn key_that_types(_: char) -> Option<u16> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts() {
        let s = Shortcut::parse("shift+control+f5");
        assert_eq!(s.to_string(), "Ctrl+Shift+F5");
        assert_eq!(virtual_key(&s.key), Some(0x74));
        assert_eq!(Shortcut::parse("Alt+W"), Shortcut { alt: true, key: "W".into(), ..Default::default() });
        assert!(!Shortcut::parse("Ctrl").is_set());
        assert_eq!([virtual_key("NUM7"), virtual_key("F25"), virtual_key("NUM12")], [Some(0x67), None, None]);
    }
}
