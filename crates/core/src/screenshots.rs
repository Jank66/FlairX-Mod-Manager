//! Takes new screenshots from the system's folder into a mod while it runs.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use parking_lot::Mutex;

use crate::error::Result;
use crate::settings::Paths;
use crate::{fsx, images, platform};

/// How often a picture is tried before it is given up. The game may still be
/// writing it, or the mod may be moving to another folder.
const TRIES: u32 = 25;

/// Stops watching when dropped.
pub struct Capture {
    stop: Arc<AtomicBool>,
    /// Names of the pictures in the mod. Locked while one is added.
    taken: Arc<Mutex<Vec<String>>>,
    count: Arc<AtomicUsize>,
    /// Where the mod was at the start.
    pub mod_dir: PathBuf,
}

pub fn directory(paths: &Paths, configured: &str) -> PathBuf {
    if configured.trim().is_empty() { platform::screenshots_dir() } else { paths.resolve(configured) }
}

impl Capture {
    /// Watches `from`. `take` puts a new picture into the mod and returns the
    /// copy; `changed` is called afterwards.
    pub fn start(
        from: PathBuf,
        mod_dir: PathBuf,
        take: impl Fn(&Path) -> Result<PathBuf> + Send + 'static,
        changed: impl Fn() + Send + 'static,
    ) -> Self {
        let capture = Self { stop: Arc::default(), taken: Arc::default(), count: Arc::default(), mod_dir };
        let (stop, taken, count) = (capture.stop.clone(), capture.taken.clone(), capture.count.clone());
        let list = move || fsx::files(&from).into_iter().filter(|p| images::is_image(p));
        let mut seen: HashSet<PathBuf> = list().collect();
        std::thread::spawn(move || {
            let mut tries = HashMap::<PathBuf, u32>::new();
            loop {
                std::thread::sleep(Duration::from_millis(400));
                for p in list().filter(|p| !seen.contains(p)).collect::<Vec<_>>() {
                    let mut taken = taken.lock();
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    match images::open(&p).and_then(|_| take(&p)) {
                        Ok(copy) => {
                            taken.push(fsx::name_of(&copy));
                            count.store(taken.len(), Ordering::Relaxed);
                            changed();
                        }
                        Err(e) => {
                            let n = tries.entry(p.clone()).or_default();
                            *n += 1;
                            if *n < TRIES {
                                continue;
                            }
                            log::error!("screenshot {}: {e}", p.display());
                        }
                    }
                    seen.insert(p);
                }
                if stop.load(Ordering::Relaxed) {
                    return;
                }
            }
        });
        capture
    }

    /// Ends it and returns the names of the pictures it took. Waits for one
    /// that is being copied.
    pub fn finish(self) -> Vec<String> {
        self.stop.store(true, Ordering::Relaxed);
        std::mem::take(&mut *self.taken.lock())
    }

    pub fn count(&self) -> usize {
        self.count.load(Ordering::Relaxed)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}
