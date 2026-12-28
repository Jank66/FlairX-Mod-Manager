//! One running copy, whatever folder it is started from. A second start asks
//! the first to come to the front (or to toggle the overlay) and ends. And a
//! copy that closes is gone soon, whatever still holds it up.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::error::{Error, Result};
use crate::platform;
use crate::settings::Paths;

/// How long the end of the program may take once its window is closed: the
/// drivers of the graphics card and the network are asked to finish, too.
const END: Duration = Duration::from_secs(4);
/// A copy that runs hears the next one well within this. One that closes is
/// gone by then.
const ANSWER: Duration = Duration::from_secs(8);

static ENDS: AtomicBool = AtomicBool::new(false);

/// The window is closed. Whatever hangs now, the process ends.
pub fn end_soon() {
    if ENDS.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        std::thread::sleep(END);
        if ENDS.load(Ordering::SeqCst) {
            log::warn!("something kept the program from ending");
            platform::end_now();
        }
    });
}

/// There is something to tell the user first.
pub fn stay() {
    ENDS.store(false, Ordering::SeqCst);
}

pub struct Instance {
    _lock: File,
    /// The lock for all folders, where there is a place for it.
    _shared: Option<File>,
    inbox: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Show,
    ToggleOverlay,
}

const INBOX: &str = "instance.request";

impl Request {
    fn word(self) -> &'static str {
        if self == Request::ToggleOverlay { "overlay" } else { "show" }
    }
}

enum Taken {
    Ours(File),
    /// The folder of the copy that runs.
    By(PathBuf),
    NoPlace,
}

/// The lock for all folders. Beside it is where the copy that has it is: a
/// locked file cannot be read on Windows.
fn take_shared(dir: &Path, paths: &Paths) -> Taken {
    let place = dir.join("flairx-mod-manager.txt");
    let Ok(lock) = File::create(dir.join("flairx-mod-manager.lock")) else { return Taken::NoPlace };
    if lock.try_lock().is_ok() {
        let _ = std::fs::write(place, &*paths.base.to_string_lossy());
        return Taken::Ours(lock);
    }
    match std::fs::read_to_string(place) {
        Ok(base) if !base.is_empty() => Taken::By(base.into()),
        _ => Taken::NoPlace,
    }
}

impl Instance {
    /// `None` when another copy runs, from this folder or another one;
    /// `request` was passed on to it. With `wait`, it gets that long to end.
    ///
    /// Fails when the folder of the program cannot be written to, or when the
    /// other copy neither answers nor ends.
    pub fn only(paths: &Paths, request: Request, wait: Duration) -> Result<Option<Self>> {
        Self::only_in(paths, platform::user_dir().as_deref(), request, wait)
    }

    fn only_in(paths: &Paths, shared: Option<&Path>, request: Request, wait: Duration) -> Result<Option<Self>> {
        let start = Instant::now();
        let mut asked: Option<(PathBuf, Instant)> = None;
        loop {
            let other = match Self::take(paths)? {
                Some(mut i) => match shared.map(|dir| take_shared(dir, paths)) {
                    None | Some(Taken::NoPlace) => return Ok(Some(i)),
                    Some(Taken::Ours(lock)) => {
                        i._shared = Some(lock);
                        return Ok(Some(i));
                    }
                    Some(Taken::By(base)) => Paths { base },
                },
                None => paths.clone(),
            };
            match &asked {
                _ if start.elapsed() < wait => {}
                None => {
                    let inbox = other.settings(INBOX);
                    if std::fs::write(&inbox, request.word()).is_err() {
                        return Ok(None);
                    }
                    asked = Some((inbox, Instant::now()));
                }
                Some((inbox, _)) if !inbox.exists() => return Ok(None),
                Some((inbox, since)) if since.elapsed() > ANSWER => {
                    let _ = std::fs::remove_file(inbox);
                    return Err(Error::NoAnswer);
                }
                Some(_) => {}
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// The lock of this folder, if it is free.
    fn take(paths: &Paths) -> Result<Option<Self>> {
        let dir = paths.settings("");
        std::fs::create_dir_all(&dir).map_err(|e| Error::writing(&paths.base, e))?;
        let lock = File::create(paths.settings("instance.lock")).map_err(|e| Error::writing(&paths.base, e))?;
        if lock.try_lock().is_err() {
            return Ok(None);
        }
        let inbox = paths.settings(INBOX);
        let _ = std::fs::remove_file(&inbox);
        Ok(Some(Self { _lock: lock, _shared: None, inbox }))
    }

    /// The lock of the folder alone, for whoever changes the files there.
    /// `None` when another copy runs; `request` was passed on to it. With
    /// `wait`, another copy gets that long to end first.
    ///
    /// Fails when the folder of the program cannot be written to.
    pub fn acquire(paths: &Paths, request: Request, wait: Duration) -> Result<Option<Self>> {
        let until = Instant::now() + wait;
        loop {
            if let Some(i) = Self::take(paths)? {
                return Ok(Some(i));
            }
            if Instant::now() >= until {
                let _ = std::fs::write(paths.settings(INBOX), request.word());
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Calls `on` for every request of a later start.
    pub fn listen(&self, on: impl Fn(Request) + Send + 'static) {
        let inbox = self.inbox.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(200));
                // The next copy waits for the lock then, and starts.
                if ENDS.load(Ordering::SeqCst) {
                    return;
                }
                if let Ok(word) = std::fs::read_to_string(&inbox) {
                    let _ = std::fs::remove_file(&inbox);
                    on(if word.trim() == "overlay" { Request::ToggleOverlay } else { Request::Show });
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_copy_passes_its_request_on() {
        let t = tempfile::tempdir().unwrap();
        let paths = Paths { base: t.path().into() };
        let first = Instance::acquire(&paths, Request::Show, Duration::ZERO).unwrap().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        first.listen(move |r| { let _ = tx.send(r); });
        assert!(Instance::acquire(&paths, Request::ToggleOverlay, Duration::ZERO).unwrap().is_none());
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(Request::ToggleOverlay));
        // A restart waits for the old copy.
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(first);
        });
        assert!(Instance::acquire(&paths, Request::Show, Duration::from_secs(5)).unwrap().is_some());
    }

    #[test]
    fn one_copy_from_all_folders() {
        let t = tempfile::tempdir().unwrap();
        let [a, b] = ["a", "b"].map(|n| Paths { base: t.path().join(n) });
        let only = |p: &Paths| Instance::only_in(p, Some(t.path()), Request::Show, Duration::ZERO);
        let first = only(&a).unwrap().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        first.listen(move |r| { let _ = tx.send(r); });
        for again in [&a, &b] {
            assert!(only(again).unwrap().is_none());
            assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(Request::Show));
        }
        // One that is about to end hears nothing, and the next one follows it.
        let deaf = a.settings(INBOX);
        drop(first);
        let second = only(&b).unwrap().unwrap();
        std::thread::scope(|s| {
            let next = s.spawn(|| only(&a).unwrap().is_some());
            std::thread::sleep(Duration::from_millis(400));
            drop(second);
            assert!(next.join().unwrap(), "it starts");
        });
        assert!(!deaf.exists());
    }
}
