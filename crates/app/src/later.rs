//! Values that take a moment to find out.

use std::sync::mpsc::{Receiver, channel};

use flairx_core::Engine;

/// A value that is worked out on a thread. Until a new one is there, the
/// last one is shown.
pub struct Later<T> {
    value: Option<T>,
    stamp: Option<u64>,
    coming: Option<Receiver<T>>,
}

impl<T> Default for Later<T> {
    fn default() -> Self {
        Self { value: None, stamp: None, coming: None }
    }
}

impl<T: Send + 'static> Later<T> {
    /// The value for `stamp`. `find` runs when the stamp is a new one.
    pub fn get(&mut self, engine: &Engine, stamp: u64, find: impl FnOnce(&Engine) -> T + Send + 'static) -> Option<&T> {
        if let Some(v) = self.coming.as_ref().and_then(|c| c.try_recv().ok()) {
            (self.value, self.coming) = (Some(v), None);
        }
        if self.stamp != Some(stamp) && self.coming.is_none() {
            self.stamp = Some(stamp);
            let (tx, rx) = channel();
            self.coming = Some(rx);
            let e = engine.clone();
            std::thread::spawn(move || {
                let _ = tx.send(find(&e));
                e.wake();
            });
        }
        self.value.as_ref()
    }
}
