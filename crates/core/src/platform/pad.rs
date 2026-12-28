//! Game controllers: buttons by the names the settings use (`XB A`, `XB ↑`,
//! `XB L←`). Reads XInput on Windows and evdev, through gilrs, on Linux.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PadEvent {
    /// A button went down, or a stick was pushed. `held` has the buttons that
    /// are down now, this one last; sticks are never part of a combination.
    Pressed { name: &'static str, held: Vec<&'static str> },
    /// What was pressed last is held long enough to repeat.
    Repeat(&'static str),
}

/// How a controller shakes: strength of its heavy and its light motor, and
/// for how many milliseconds.
#[derive(Clone, Copy, Debug)]
pub struct Rumble(pub u16, pub u16, pub u64);

/// Reads controllers until dropped.
pub struct Pad {
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    connected: AtomicBool,
    rumble: Mutex<Option<Rumble>>,
}

/// What chooses a mod in the overlay, whatever the other buttons do.
pub const MOVES: [&str; 4] = ["XB ↑", "XB ↓", "XB ←", "XB →"];

const FIRST_REPEAT: Duration = Duration::from_millis(400);
const NEXT_REPEAT: Duration = Duration::from_millis(100);

/// Names a stick at `x`, `y` (-1 to 1) holds down. One that is pushed already
/// has to come back further than it went, so it does not flicker.
fn stick(x: f32, y: f32, names: [&'static str; 4], before: &BTreeSet<&str>, out: &mut BTreeSet<&'static str>) {
    let far = if names.iter().any(|n| before.contains(n)) { 0.4 } else { 0.55 };
    if x.abs().max(y.abs()) < far {
        return;
    }
    out.insert(if y.abs() >= x.abs() {
        if y > 0.0 { names[0] } else { names[1] }
    } else if x < 0.0 {
        names[2]
    } else {
        names[3]
    });
}

const LEFT: [&str; 4] = ["XB L↑", "XB L↓", "XB L←", "XB L→"];
const RIGHT: [&str; 4] = ["XB R↑", "XB R↓", "XB R←", "XB R→"];

/// Turns what is down now into events.
#[derive(Default)]
struct Tracker {
    before: BTreeSet<&'static str>,
    next: Option<(&'static str, Instant)>,
}

impl Tracker {
    fn step(&mut self, now: BTreeSet<&'static str>, time: Instant, event: &impl Fn(PadEvent)) {
        let is_stick = |n: &str| LEFT.contains(&n) || RIGHT.contains(&n);
        // Two buttons can arrive together. They count one after the other,
        // so only the last one completes a combination.
        let mut held: Vec<&str> = self.before.intersection(&now).copied().filter(|n| !is_stick(n)).collect();
        for &name in now.difference(&self.before) {
            if !is_stick(name) {
                held.push(name);
            }
            event(PadEvent::Pressed { name, held: held.clone() });
            self.next = Some((name, time + FIRST_REPEAT));
        }
        match self.next {
            Some((name, _)) if !now.contains(name) => self.next = None,
            Some((name, at)) if time >= at => {
                event(PadEvent::Repeat(name));
                self.next = Some((name, time + NEXT_REPEAT));
            }
            _ => {}
        }
        self.before = now;
    }
}

impl Pad {
    /// What is held at the start counts once it was let go.
    pub fn start(event: impl Fn(PadEvent) + Send + 'static) -> Self {
        let shared: Arc<Shared> = Arc::default();
        let s = shared.clone();
        std::thread::spawn(move || {
            let Some(mut source) = source::Source::new() else { return };
            let mut tracker = Tracker::default();
            tracker.before = source.read(&tracker.before);
            let mut quiet_at: Option<Instant> = None;
            while !s.stop.load(Ordering::Relaxed) {
                tracker.step(source.read(&tracker.before), Instant::now(), &event);
                s.connected.store(source.connected(), Ordering::Relaxed);
                if let Some(Rumble(heavy, light, ms)) = s.rumble.lock().take() {
                    source.rumble(heavy, light);
                    quiet_at = Some(Instant::now() + Duration::from_millis(ms));
                } else if quiet_at.is_some_and(|t| Instant::now() >= t) {
                    source.rumble(0, 0);
                    quiet_at = None;
                }
                std::thread::sleep(Duration::from_millis(12));
            }
            // Nobody else would stop it.
            if quiet_at.is_some() {
                source.rumble(0, 0);
            }
        });
        Self { shared }
    }

    pub fn is_connected(&self) -> bool {
        self.shared.connected.load(Ordering::Relaxed)
    }

    pub fn rumble(&self, r: Rumble) {
        *self.shared.rumble.lock() = Some(r);
    }
}

impl Drop for Pad {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

/// Our name of a button. Old versions also wrote `A` and `XB L CLICK`.
pub fn button(text: &str) -> String {
    let name = text.trim();
    match name.strip_prefix("XB ").unwrap_or(name) {
        "L CLICK" => "XB LS".into(),
        "R CLICK" => "XB RS".into(),
        "" => String::new(),
        plain => format!("XB {plain}"),
    }
}

/// Names of a combination such as `XB Back+XB Start`, in a fixed order.
pub fn combo(text: &str) -> BTreeSet<String> {
    text.split('+').map(button).filter(|b| !b.is_empty()).collect()
}

/// `held` is exactly the combination.
pub fn matches(text: &str, held: &[&str]) -> bool {
    let c = combo(text);
    !c.is_empty() && c.len() == held.len() && held.iter().all(|b| c.contains(*b))
}

#[cfg(windows)]
mod source {
    use super::{BTreeSet, Duration, Instant, LEFT, RIGHT, stick};
    use windows_sys::Win32::UI::Input::XboxController::{
        XINPUT_STATE, XINPUT_VIBRATION, XInputGetState, XInputSetState,
    };

    const BUTTONS: [(u16, &str); 14] = [
        (0x0001, "XB ↑"), (0x0002, "XB ↓"), (0x0004, "XB ←"), (0x0008, "XB →"), (0x0010, "XB Start"),
        (0x0020, "XB Back"), (0x0040, "XB LS"), (0x0080, "XB RS"), (0x0100, "XB LB"), (0x0200, "XB RB"),
        (0x1000, "XB A"), (0x2000, "XB B"), (0x4000, "XB X"), (0x8000, "XB Y"),
    ];

    pub struct Source {
        active: Option<u32>,
        look_again: Instant,
    }

    impl Source {
        pub fn new() -> Option<Self> {
            Some(Self { active: None, look_again: Instant::now() })
        }

        pub fn read(&mut self, before: &BTreeSet<&str>) -> BTreeSet<&'static str> {
            let mut out = BTreeSet::new();
            if self.active.is_none() {
                // Asking for absent controllers is slow.
                if Instant::now() < self.look_again {
                    return out;
                }
                self.look_again = Instant::now() + Duration::from_secs(2);
                self.active = (0..4).find(|&i| state(i).is_some());
            }
            let Some(s) = self.active.and_then(state) else {
                self.active = None;
                return out;
            };
            let g = s.Gamepad;
            out.extend(BUTTONS.iter().filter(|(bit, _)| g.wButtons & bit != 0).map(|(_, n)| *n));
            if g.bLeftTrigger > 75 {
                out.insert("XB LT");
            }
            if g.bRightTrigger > 75 {
                out.insert("XB RT");
            }
            let f = |v: i16| f32::from(v) / 32767.0;
            stick(f(g.sThumbLX), f(g.sThumbLY), LEFT, before, &mut out);
            stick(f(g.sThumbRX), f(g.sThumbRY), RIGHT, before, &mut out);
            out
        }

        pub fn connected(&self) -> bool {
            self.active.is_some()
        }

        pub fn rumble(&mut self, heavy: u16, light: u16) {
            let Some(i) = self.active else { return };
            let v = XINPUT_VIBRATION { wLeftMotorSpeed: heavy, wRightMotorSpeed: light };
            // SAFETY: `v` is valid for the call.
            unsafe { XInputSetState(i, &v) };
        }
    }

    fn state(i: u32) -> Option<XINPUT_STATE> {
        // SAFETY: zero is a valid state, and the pointer is valid for the call.
        unsafe {
            let mut s: XINPUT_STATE = std::mem::zeroed();
            (XInputGetState(i, &mut s) == 0).then_some(s)
        }
    }
}

#[cfg(not(windows))]
mod source {
    use super::{BTreeSet, LEFT, RIGHT, stick};
    use gilrs::{Axis, Button, Gilrs};

    const BUTTONS: [(Button, &str); 16] = [
        (Button::DPadUp, "XB ↑"), (Button::DPadDown, "XB ↓"), (Button::DPadLeft, "XB ←"),
        (Button::DPadRight, "XB →"), (Button::Start, "XB Start"), (Button::Select, "XB Back"),
        (Button::LeftThumb, "XB LS"), (Button::RightThumb, "XB RS"), (Button::LeftTrigger, "XB LB"),
        (Button::RightTrigger, "XB RB"), (Button::LeftTrigger2, "XB LT"), (Button::RightTrigger2, "XB RT"),
        (Button::South, "XB A"), (Button::East, "XB B"), (Button::West, "XB X"), (Button::North, "XB Y"),
    ];

    pub struct Source(Gilrs);

    impl Source {
        pub fn new() -> Option<Self> {
            Gilrs::new().map(Self).inspect_err(|e| log::warn!("controllers: {e}")).ok()
        }

        pub fn read(&mut self, before: &BTreeSet<&str>) -> BTreeSet<&'static str> {
            while self.0.next_event().is_some() {}
            let mut out = BTreeSet::new();
            for (_, pad) in self.0.gamepads() {
                out.extend(BUTTONS.iter().filter(|(b, _)| pad.is_pressed(*b)).map(|(_, n)| *n));
                stick(pad.value(Axis::LeftStickX), pad.value(Axis::LeftStickY), LEFT, before, &mut out);
                stick(pad.value(Axis::RightStickX), pad.value(Axis::RightStickY), RIGHT, before, &mut out);
            }
            out
        }

        pub fn connected(&self) -> bool {
            self.0.gamepads().next().is_some()
        }

        pub fn rumble(&mut self, _: u16, _: u16) {}
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[test]
    fn combinations() {
        assert!(matches("XB Back+XB Start", &["XB Start", "XB Back"]));
        assert!(!matches("XB Back+XB Start", &["XB Start"]));
        assert!(!matches("", &[]));
        // As versions 3 and 4 wrote them.
        assert!(matches("Back+Start", &["XB Start", "XB Back"]));
        assert!(matches("XB L CLICK", &["XB LS"]));
    }

    #[test]
    fn a_stick_does_not_flicker() {
        let at = |y: f32, before: &[&'static str]| {
            let mut out = BTreeSet::new();
            stick(0.1, y, LEFT, &before.iter().copied().collect(), &mut out);
            out.into_iter().collect::<Vec<_>>()
        };
        assert_eq!(at(-0.9, &[]), ["XB L↓"]);
        assert!(at(-0.5, &[]).is_empty());
        assert_eq!(at(-0.5, &["XB L↓"]), ["XB L↓"]);
    }

    /// Events of what is down every 10 ms.
    fn events(steps: &[&[&'static str]]) -> Vec<PadEvent> {
        let (start, out) = (Instant::now(), RefCell::new(vec![]));
        let mut t = Tracker::default();
        for (i, s) in steps.iter().enumerate() {
            let time = start + Duration::from_millis(10 * i as u64);
            t.step(s.iter().copied().collect(), time, &|e| out.borrow_mut().push(e));
        }
        out.into_inner()
    }

    #[test]
    fn a_combination_fires_once_and_sticks_stay_out_of_it() {
        let all = events(&[&["XB R↓"], &["XB Back", "XB Start", "XB R↓"], &["XB Back", "XB Start", "XB L↑"]]);
        let hits = all.iter().filter(|e| matches!(e, PadEvent::Pressed { name, held }
            if !name.starts_with("XB L") && matches("XB Back+XB Start", held)));
        assert_eq!(hits.count(), 1);
    }

    #[test]
    fn every_button_repeats_until_it_is_let_go() {
        let mut steps: Vec<&[&'static str]> = vec![&["XB RB"]; 65];
        steps.push(&[]);
        let repeats = events(&steps).iter().filter(|e| **e == PadEvent::Repeat("XB RB")).count();
        assert_eq!(repeats, 3);
    }
}
