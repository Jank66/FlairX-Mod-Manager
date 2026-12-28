//! `Settings/Application.log`: the one log of the program, its overlay and
//! StatusKeeper.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};

use parking_lot::Mutex;
use regex::Regex;

use crate::fsx;

const MAX_SIZE: u64 = 4 << 20;

/// Replaces what tells who the user is.
struct Anonymizer {
    /// Patterns and what is written instead, in the order they apply.
    rules: Vec<(Regex, &'static str)>,
}

impl Anonymizer {
    fn new(home: &str, user: &str, machine: &str) -> Self {
        let word = |name: &str| {
            // Whole words only: a user called "G" is in every "Log".
            (!name.is_empty()).then(|| format!(r"(?i)\b{{start-half}}{}\b{{end-half}}", regex::escape(name)))
        };
        let home = (home.len() > 3).then(|| format!("(?i){}", regex::escape(home)));
        let others = r#"(?i)([/\\](?:users|home)[/\\]+)[^/\\:*?"<>|\r\n]+"#.to_owned();
        let rules = [(home, "~"), (Some(others), "${1}<user>"), (word(user), "<user>"), (word(machine), "<computer>")];
        Self { rules: rules.into_iter().filter_map(|(r, to)| Some((Regex::new(&r?).ok()?, to))).collect() }
    }

    fn of_the_system() -> Self {
        let var = |names: [&str; 2]| names.iter().find_map(|n| std::env::var(n).ok()).unwrap_or_default();
        Self::new(&var(["USERPROFILE", "HOME"]), &var(["USERNAME", "USER"]), &var(["COMPUTERNAME", "HOSTNAME"]))
    }

    fn apply(&self, text: String) -> String {
        self.rules.iter().fold(text, |t, (r, to)| match r.replace_all(&t, *to) {
            std::borrow::Cow::Borrowed(_) => t,
            std::borrow::Cow::Owned(new) => new,
        })
    }
}

/// How much is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Detail {
    /// What went wrong.
    Errors,
    /// Also what was done.
    Normal,
    /// Also how: requests, times, single files.
    Detailed,
}

impl Detail {
    /// From the settings.
    pub fn of(text: &str) -> Self {
        match text {
            "Errors" => Self::Errors,
            "Detailed" => Self::Detailed,
            _ => Self::Normal,
        }
    }
}

/// One entry of the log, as it was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub time: String,
    pub level: log::Level,
    /// The part of the program it is from, such as `status`.
    pub area: String,
    pub text: String,
}

impl Line {
    /// `None` for what belongs to the entry before.
    fn parse(line: &str) -> Option<Self> {
        let (time, rest) = (line.get(..TIME)?, line.get(TIME..)?);
        chrono::NaiveDateTime::parse_from_str(time, STAMP).ok()?;
        let (level, rest) = rest.trim_start().split_once(' ')?;
        let level = level.parse().ok()?;
        // Before version 5.6 the area was missing.
        let (area, text) = match rest.trim_start().split_once("] ") {
            Some((area, text)) if area.starts_with('[') => (&area[1..], text),
            _ => ("", rest.trim_start()),
        };
        Some(Self { time: time.into(), level, area: area.into(), text: text.into() })
    }
}

const STAMP: &str = "%Y-%m-%d %H:%M:%S%.3f";
/// Length of a time in the log.
const TIME: usize = "2026-12-24 18:00:00.000".len();

pub struct Logger {
    file: Mutex<Option<std::fs::File>>,
    path: PathBuf,
    who: Anonymizer,
    anonymize: AtomicBool,
    detail: AtomicU8,
    /// Bytes in the file, more or less: the overlay writes to it as well.
    size: AtomicU64,
}

fn open(path: &Path) -> Option<std::fs::File> {
    std::fs::OpenOptions::new().create(true).append(true).open(path).ok()
}

impl log::Log for Logger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        // The engine, the program, which is named after its file, and the
        // window library. Of the others only what went wrong.
        let own = ["flairx", "FlairX", "rust_glass"].iter().any(|name| m.target().starts_with(name));
        let most = match self.detail.load(Ordering::Relaxed) {
            0 => log::Level::Warn,
            1 => log::Level::Info,
            _ => log::Level::Debug,
        };
        m.level() <= if own { most } else { log::Level::Error }
    }

    fn log(&self, r: &log::Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let mut text = r.args().to_string();
        if self.anonymize.load(Ordering::Relaxed) {
            text = self.who.apply(text);
        }
        let area = r.target().rsplit("::").next().unwrap_or_default();
        let time = chrono::Local::now().format(STAMP);
        let line = format!("{time} {:5} [{area}] {text}\n", r.level());
        let mut file = self.file.lock();
        if self.size.fetch_add(line.len() as u64, Ordering::Relaxed) > MAX_SIZE {
            // Closed first, or Windows keeps it where it is.
            *file = None;
            *file = self.start_over();
        }
        if let Some(f) = &mut *file {
            let _ = f.write_all(line.as_bytes());
        }
    }

    fn flush(&self) {}
}

impl Logger {
    /// Opens the log and makes it the log of the program. Later calls keep
    /// the first one.
    pub fn install(path: &Path) -> &'static Logger {
        static LOGGER: std::sync::OnceLock<Logger> = std::sync::OnceLock::new();
        let logger = LOGGER.get_or_init(|| {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            Logger {
                file: Mutex::new(open(path)),
                size: AtomicU64::new(path.metadata().map_or(0, |m| m.len())),
                path: path.into(),
                who: Anonymizer::of_the_system(),
                anonymize: AtomicBool::new(true),
                detail: AtomicU8::new(Detail::Normal as u8),
            }
        });
        if log::set_logger(logger).is_ok() {
            log::set_max_level(log::LevelFilter::Debug);
            log_panics();
        }
        logger
    }

    pub fn configure(&self, anonymize: bool, detail: Detail) {
        self.anonymize.store(anonymize, Ordering::Relaxed);
        self.detail.store(detail as u8, Ordering::Relaxed);
    }

    /// The file before this one. There is only one, so the log stays small.
    fn old(&self) -> PathBuf {
        self.path.with_extension("old.log")
    }

    fn start_over(&self) -> Option<std::fs::File> {
        let _ = std::fs::rename(&self.path, self.old());
        self.size.store(0, Ordering::Relaxed);
        open(&self.path)
    }

    /// Empties it.
    pub fn clear(&self) -> std::io::Result<()> {
        let _file = self.file.lock();
        let _ = std::fs::remove_file(self.old());
        // The overlay may have it open, so it is not deleted.
        std::fs::OpenOptions::new().write(true).open(&self.path)?.set_len(0)?;
        self.size.store(0, Ordering::Relaxed);
        Ok(())
    }

    /// The last entries, oldest first.
    pub fn entries(&self) -> Vec<Line> {
        const ENOUGH: u64 = 512 << 10;
        let read = || -> std::io::Result<String> {
            let mut f = std::fs::File::open(&self.path)?;
            let size = f.metadata()?.len();
            f.seek(SeekFrom::Start(size.saturating_sub(ENOUGH)))?;
            let mut bytes = Vec::new();
            f.read_to_end(&mut bytes)?;
            Ok(String::from_utf8_lossy(&bytes).into_owned())
        };
        let mut all: Vec<Line> = Vec::new();
        for line in read().unwrap_or_default().lines() {
            match Line::parse(line) {
                Some(l) => all.push(l),
                None => {
                    if let Some(last) = all.last_mut() {
                        last.text.push('\n');
                        last.text.push_str(line);
                    }
                }
            }
        }
        all
    }

    /// Everything there is, without names of the user, below `head`. `more`
    /// are logs of others.
    pub fn report(&self, head: &str, more: &[PathBuf]) -> String {
        let mut out = self.who.apply(head.to_owned());
        for file in [&self.old(), &self.path].into_iter().chain(more) {
            if let Ok(bytes) = std::fs::read(file) {
                let text = String::from_utf8_lossy(&bytes);
                out += &format!("\n==== {} ====\n", fsx::name_of(file));
                out += &self.who.apply(text.into_owned());
            }
        }
        out
    }
}

/// A panic ends a thread or the program without a word otherwise.
fn log_panics() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("?");
        log::error!("thread {name}: {info}\n{}", std::backtrace::Backtrace::force_capture());
        before(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_who_the_user_is() {
        let a = Anonymizer::new(r"C:\Users\Jan", "G", "PC-7");
        let hidden = |t: &str| a.apply(t.into());
        assert_eq!(hidden(r"open c:\users\jan\Mods\x.ini"), r"open ~\Mods\x.ini");
        assert_eq!(hidden(r"D:\Users\Ola Nowak\a"), r"D:\Users\<user>\a");
        assert_eq!(hidden("/home/ola/a and G on pc-7"), "/home/<user>/a and <user> on <computer>");
        assert_eq!(hidden("Loading Game"), "Loading Game");
    }

    #[test]
    fn reads_what_it_writes() {
        let l = Line::parse("2026-12-24 18:00:00.123 WARN  [net] HTTP 404 for x").unwrap();
        assert_eq!((l.level, &*l.area, &*l.text), (log::Level::Warn, "net", "HTTP 404 for x"));
        let old = Line::parse("2026-12-24 18:00:00.123 INFO  FlairX 5.5.0 started").unwrap();
        assert_eq!((&*old.area, &*old.text), ("", "FlairX 5.5.0 started"));
        assert_eq!(Line::parse("   0: std::backtrace"), None);
        assert_eq!(Line::parse("ąęćżźąęćżźąęćżźąęćżźąęćżź"), None);
    }
}
