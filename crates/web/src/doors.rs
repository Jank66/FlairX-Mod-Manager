//! Who may come in: devices are paired once, with a code from the window of
//! FlairX, and can be sent away again.

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use chrono::{Local, NaiveDate};
use flairx_core::settings;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// How long a code is good for after it was last on the screen.
const GOOD_FOR: Duration = Duration::from_secs(120);
/// After so many wrong ones there is a new code.
const TRIES: u32 = 8;
/// Each wrong one takes this long, one after the other.
const SLOW: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 700 });
/// How often a QR code is good again for the same device: what reads it may
/// show the page first, and the browser that opens it then is another one.
const AGAIN: u32 = 3;
const MOST_DEVICES: usize = 50;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Device {
    pub name: String,
    /// Of its secret, which only the device has.
    hash: String,
    pub added: NaiveDate,
    pub seen: NaiveDate,
}

#[derive(Clone, Debug)]
pub struct Code {
    /// In the QR code.
    pub link: String,
    /// To type.
    pub digits: String,
    shown: Instant,
    tries: u32,
}

pub struct Doors {
    file: PathBuf,
    devices: Mutex<Vec<Device>>,
    code: Mutex<Option<Code>>,
    wrong: Mutex<()>,
    used: Mutex<Option<Used>>,
}

/// The link of a code that was used, and by whom.
struct Used {
    link: String,
    by: Ipv4Addr,
    at: Instant,
    left: u32,
}

fn secret() -> String {
    let bytes: [u8; 32] = rand::random();
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hash(secret: &str) -> String {
    Sha256::digest(secret).iter().map(|b| format!("{b:02x}")).collect()
}

impl Doors {
    pub fn new(file: PathBuf) -> Self {
        let devices = settings::load(&file);
        Self { file, devices: Mutex::new(devices), code: Mutex::default(), wrong: Mutex::default(), used: Mutex::default() }
    }

    /// The code to show. It is good while it is on the screen, and a moment
    /// longer.
    pub fn code(&self) -> Code {
        let mut code = self.code.lock();
        let c = code.get_or_insert_with(|| Code {
            link: secret(),
            digits: format!("{:08}", rand::random_range(0..100_000_000)),
            shown: Instant::now(),
            tries: 0,
        });
        c.shown = Instant::now();
        c.clone()
    }

    /// Whether `by` comes once more with the link it was let in with.
    fn is_again(&self, given: &str, by: Ipv4Addr) -> bool {
        let mut used = self.used.lock();
        let fits = |u: &&mut Used| u.left > 0 && u.by == by && u.at.elapsed() < GOOD_FOR && hash(&u.link) == hash(given);
        used.as_mut().filter(fits).map(|u| u.left -= 1).is_some()
    }

    /// Takes a code from `by` and returns the secret of the new device. A code
    /// works once.
    pub fn pair(&self, given: &str, name: &str, by: Ipv4Addr) -> Option<String> {
        let given: String = given.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        let right = self.is_again(&given, by) || {
            let mut code = self.code.lock();
            let c = code.as_mut().filter(|c| c.shown.elapsed() < GOOD_FOR)?;
            // Compared by their hashes, so the time says nothing.
            let right = [&c.link, &c.digits].iter().any(|c| hash(c) == hash(&given));
            c.tries += 1;
            if right {
                *self.used.lock() = Some(Used { link: c.link.clone(), by, at: Instant::now(), left: AGAIN });
            }
            if right || c.tries >= TRIES {
                *code = None;
            }
            right
        };
        if !right {
            log::warn!("a wrong code from {name}");
            let _one_by_one = self.wrong.lock();
            std::thread::sleep(SLOW);
            return None;
        }
        let secret = secret();
        let today = Local::now().date_naive();
        let mut devices = self.devices.lock();
        if devices.len() >= MOST_DEVICES {
            let oldest = (0..devices.len()).min_by_key(|&i| devices[i].seen).unwrap_or(0);
            devices.remove(oldest);
        }
        devices.push(Device { name: name.to_owned(), hash: hash(&secret), added: today, seen: today });
        self.save(&devices);
        log::info!("paired with {name}");
        Some(secret)
    }

    pub fn knows(&self, secret: &str) -> bool {
        let hash = hash(secret);
        let today = Local::now().date_naive();
        let mut devices = self.devices.lock();
        let Some(d) = devices.iter_mut().find(|d| d.hash == hash) else { return false };
        if d.seen != today {
            d.seen = today;
            self.save(&devices);
        }
        true
    }

    pub fn devices(&self) -> Vec<Device> {
        self.devices.lock().clone()
    }

    pub fn send_away(&self, d: &Device) {
        let mut devices = self.devices.lock();
        devices.retain(|o| o.hash != d.hash);
        self.save(&devices);
        log::info!("{} may not come in any more", d.name);
    }

    pub fn leave(&self, secret: &str) {
        let hash = hash(secret);
        let found = self.devices().into_iter().find(|d| d.hash == hash);
        if let Some(d) = found {
            self.send_away(&d);
        }
    }

    fn save(&self, devices: &Vec<Device>) {
        if let Err(e) = settings::save(&self.file, devices) {
            log::error!("devices: {e}");
        }
    }
}

/// What to call a device, from what its browser says of itself.
pub fn device_name(agent: &str) -> String {
    let has = |t: &str| agent.contains(t);
    let system = [
        ("iPhone", "iPhone"),
        ("iPad", "iPad"),
        ("Android", "Android"),
        ("Windows", "Windows"),
        ("Macintosh", "Mac"),
        ("Linux", "Linux"),
    ];
    let system = system.iter().find(|(t, _)| has(t)).map_or("?", |(_, n)| n);
    let browser = [("Firefox", "Firefox"), ("FxiOS", "Firefox"), ("Edg", "Edge"), ("OPR", "Opera"), ("SamsungBrowser", "Samsung"), ("CriOS", "Chrome"), ("Chrome", "Chrome"), ("Safari", "Safari")];
    match browser.iter().find(|(t, _)| has(t)) {
        Some((_, b)) => format!("{system}, {b}"),
        None => system.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: Ipv4Addr = Ipv4Addr::new(192, 168, 0, 7);

    #[test]
    fn a_code_works_once_and_only_while_it_is_shown() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("devices.json");
        let doors = Doors::new(file.clone());
        assert!(doors.pair("", "x", HERE).is_none() && doors.pair("00000000", "x", HERE).is_none(), "nothing is shown");
        let code = doors.code();
        assert_eq!(doors.code().digits, code.digits);
        let typed = format!("{} {}", &code.digits[..4], &code.digits[4..]);
        let secret = doors.pair(&typed, "phone", HERE).unwrap();
        assert!(doors.pair(&code.digits, "x", HERE).is_none());
        assert!(doors.knows(&secret) && !doors.knows("") && !doors.knows(&code.link));
        let second = doors.pair(&doors.code().link, "tablet", HERE).unwrap();

        // The link is good for a moment longer, but only there.
        let there = Ipv4Addr::new(192, 168, 0, 8);
        let link = doors.code().link;
        let third = doors.pair(&link, "phone", HERE).unwrap();
        assert!(doors.pair(&link, "x", there).is_none());
        for _ in 0..AGAIN {
            doors.leave(&doors.pair(&link, "phone", HERE).unwrap());
        }
        assert!(doors.pair(&link, "x", HERE).is_none());
        doors.leave(&third);

        // They are known after a start, and the file has no secret.
        assert!(!std::fs::read_to_string(&file).unwrap().contains(&secret));
        let doors = Doors::new(file);
        assert!(doors.knows(&secret) && doors.knows(&second));
        doors.send_away(&doors.devices()[0]);
        assert!(!doors.knows(&secret) && doors.knows(&second));
        doors.leave(&second);
        assert!(doors.devices().is_empty());
    }

    #[test]
    fn guessing_gets_nowhere() {
        let t = tempfile::tempdir().unwrap();
        let doors = Doors::new(t.path().join("devices.json"));
        let code = doors.code();
        for _ in 0..TRIES {
            assert!(doors.pair("wrong", "x", HERE).is_none());
        }
        assert!(doors.pair(&code.digits, "x", HERE).is_none() && doors.code().digits != code.digits);
        doors.code.lock().as_mut().unwrap().shown = Instant::now().checked_sub(GOOD_FOR).unwrap();
        let digits = doors.code.lock().as_ref().unwrap().digits.clone();
        assert!(doors.pair(&digits, "x", HERE).is_none(), "it is off the screen");
    }

    #[test]
    fn names_of_devices() {
        let iphone = "Mozilla/5.0 (iPhone; CPU iPhone OS 26_0 like Mac OS X) AppleWebKit/605 Version/26.0 Mobile Safari/604";
        assert_eq!(device_name(iphone), "iPhone, Safari");
        assert_eq!(device_name("Mozilla/5.0 (Linux; Android 16) Chrome/140 Mobile Safari/537"), "Android, Chrome");
        assert_eq!(device_name("curl/8"), "?");
    }
}
