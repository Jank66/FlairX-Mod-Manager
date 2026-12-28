//! Pictures from disk and the network, decoded in the background and kept on
//! the GPU while they are in use.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::SystemTime;

use flairx_core::{images, net};
use rust_glass::{Context, ImageId, Pixels, Vec2, Waker, vec2};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Source {
    File(PathBuf),
    Url(String),
}

/// What is asked for: a source and the longest side.
type Key = (Source, u32);

struct Decoded {
    key: Key,
    pixels: Option<Pixels>,
    modified: Option<SystemTime>,
}

enum Slot {
    /// Last wanted in this frame.
    Loading(u64),
    Ready { id: ImageId, size: Vec2, bytes: usize, used: u64, modified: Option<SystemTime> },
    Failed,
}

#[derive(Default)]
struct Todo {
    /// With the frame each was last wanted in.
    load: Vec<(u64, Key)>,
    /// Pictures on the GPU, to be read again if their files changed since.
    check: Vec<(Key, Option<SystemTime>)>,
}

impl Todo {
    /// What is on the screen now, from the top, before what has left it.
    fn next(&mut self) -> Option<(Key, Option<Option<SystemTime>>)> {
        if let Some((key, known)) = self.check.pop() {
            return Some((key, Some(known)));
        }
        let newest = self.load.iter().map(|(frame, _)| *frame).max()?;
        let at = self.load.iter().position(|(frame, _)| *frame == newest)?;
        Some((self.load.remove(at).1, None))
    }
}

/// Work with threads of its own.
#[derive(Default)]
struct Lane {
    todo: Mutex<Todo>,
    ready: Condvar,
}

#[derive(Default)]
struct Shared {
    files: Lane,
    /// Apart from the files, which must not wait for a slow server.
    web: Lane,
    done: Mutex<VecDeque<Decoded>>,
    waker: Mutex<Option<Waker>>,
}

impl Shared {
    fn lane(&self, source: &Source) -> &Lane {
        if matches!(source, Source::File(_)) { &self.files } else { &self.web }
    }
}

pub struct Pictures {
    slots: HashMap<Key, Slot>,
    /// Sizes of whole pictures, read from their headers.
    sizes: HashMap<PathBuf, Option<(u32, u32)>>,
    shared: Arc<Shared>,
}

/// How much is kept on the GPU, except for what is on the screen.
const KEEP_BYTES: usize = 200 << 20;
/// How much goes to the GPU in one frame, so none takes too long.
const BYTES_PER_FRAME: usize = 8 << 20;
/// Pictures that are downloaded at the same time.
const WEB_THREADS: usize = 6;

fn decode(key: &Key) -> Option<Pixels> {
    let data = match &key.0 {
        Source::File(p) => std::fs::read(p).ok()?,
        Source::Url(u) => net::bytes(u).ok()?,
    };
    let (w, h, rgba) = images::thumbnail(&data, key.1).ok()?;
    Some(Pixels::new(w, h, rgba))
}

fn modified(source: &Source) -> Option<SystemTime> {
    match source {
        Source::File(p) => p.metadata().and_then(|m| m.modified()).ok(),
        Source::Url(_) => None,
    }
}

fn work(s: &Shared, lane: &Lane) {
    loop {
        let (key, known) = {
            let mut todo = lane.todo.lock().expect("not poisoned");
            loop {
                match todo.next() {
                    Some(job) => break job,
                    None => todo = lane.ready.wait(todo).expect("not poisoned"),
                }
            }
        };
        // Before reading: a change in between is seen the next time.
        let modified = modified(&key.0);
        if known == Some(modified) {
            continue;
        }
        // A picture that breaks the decoder must not take the thread with it.
        let pixels = std::panic::catch_unwind(|| decode(&key)).unwrap_or_default();
        if pixels.is_none() {
            log::debug!("no picture: {:?}", key.0);
        }
        s.done.lock().expect("not poisoned").push_back(Decoded { key, pixels, modified });
        if let Some(w) = &*s.waker.lock().expect("not poisoned") {
            w.wake();
        }
    }
}

impl Pictures {
    pub fn new() -> Self {
        let shared = Arc::new(Shared::default());
        for _ in 0..std::thread::available_parallelism().map_or(4, usize::from).clamp(2, 6) {
            let s = shared.clone();
            std::thread::spawn(move || work(&s, &s.files));
        }
        for _ in 0..WEB_THREADS {
            let s = shared.clone();
            std::thread::spawn(move || work(&s, &s.web));
        }
        Self { slots: HashMap::new(), sizes: HashMap::new(), shared }
    }

    /// Takes in what was decoded, and frees what was not drawn lately.
    pub fn begin(&mut self, ctx: &mut Context) {
        if let Some(w) = ctx.waker() {
            self.shared.waker.lock().expect("not poisoned").get_or_insert(w);
        }
        self.take_decoded(ctx);
        self.cancel(ctx.frame);
        self.free(ctx);
    }

    fn take_decoded(&mut self, ctx: &mut Context) {
        let mut bytes = 0;
        while bytes < BYTES_PER_FRAME {
            // The oldest first, so that of two of the same the newer one stays.
            let Some(d) = self.shared.done.lock().expect("not poisoned").pop_front() else { return };
            // The old picture is shown until the new one is here.
            self.drop_slot(ctx, &d.key);
            let slot = d.pixels.map_or(Slot::Failed, |p| {
                bytes += p.bytes();
                Slot::Ready {
                    size: vec2(p.width() as f32, p.height() as f32),
                    bytes: p.bytes(),
                    id: ctx.add_pixels(p),
                    used: ctx.frame,
                    modified: d.modified,
                }
            });
            self.slots.insert(d.key, slot);
        }
        ctx.request_repaint();
    }

    /// Forgets what was asked for and scrolled away before its turn.
    fn cancel(&mut self, now: u64) {
        let slots = &mut self.slots;
        for lane in [&self.shared.files, &self.shared.web] {
            lane.todo.lock().expect("not poisoned").load.retain_mut(|(frame, key)| {
                let Some(Slot::Loading(wanted)) = slots.get(key) else { return false };
                *frame = *wanted;
                let keep = *wanted + 2 >= now;
                if !keep {
                    slots.remove(key);
                }
                keep
            });
        }
    }

    fn free(&mut self, ctx: &mut Context) {
        let bytes = |s: &Slot| if let Slot::Ready { bytes, .. } = s { *bytes } else { 0 };
        let mut total: usize = self.slots.values().map(bytes).sum();
        if total <= KEEP_BYTES {
            return;
        }
        let old = |(k, s): (&Key, &Slot)| match s {
            Slot::Ready { used, bytes, .. } if *used + 2 < ctx.frame => Some((*used, *bytes, k.clone())),
            _ => None,
        };
        let mut ages: Vec<_> = self.slots.iter().filter_map(old).collect();
        ages.sort_unstable_by_key(|(used, ..)| *used);
        for (_, size, key) in ages {
            if total <= KEEP_BYTES {
                break;
            }
            total -= size;
            self.drop_slot(ctx, &key);
        }
    }

    fn drop_slot(&mut self, ctx: &mut Context, key: &Key) {
        if let Some(Slot::Ready { id, .. }) = self.slots.remove(key) {
            ctx.remove_image(id);
        }
    }

    /// Everything on the GPU is gone. What is wanted is loaded again.
    pub fn forget(&mut self) {
        self.slots.clear();
    }

    /// Reads files again that changed on disk, and lets failures try again.
    pub fn revalidate(&mut self) {
        self.sizes.clear();
        self.slots.retain(|_, s| !matches!(s, Slot::Failed));
        let known = |(k, s): (&Key, &Slot)| match (&k.0, s) {
            (Source::File(_), Slot::Ready { modified, .. }) => Some((k.clone(), *modified)),
            _ => None,
        };
        let files = &self.shared.files;
        files.todo.lock().expect("not poisoned").check = self.slots.iter().filter_map(known).collect();
        files.ready.notify_one();
    }

    fn get(&mut self, ctx: &Context, key: Key) -> Option<(ImageId, Vec2)> {
        match self.slots.get_mut(&key) {
            Some(Slot::Ready { id, size, used, .. }) => {
                *used = ctx.frame;
                Some((*id, *size))
            }
            Some(Slot::Loading(wanted)) => {
                *wanted = ctx.frame;
                None
            }
            Some(Slot::Failed) => None,
            None => {
                self.slots.insert(key.clone(), Slot::Loading(ctx.frame));
                let lane = self.shared.lane(&key.0);
                lane.todo.lock().expect("not poisoned").load.push((ctx.frame, key));
                lane.ready.notify_one();
                None
            }
        }
    }

    pub fn file(&mut self, ctx: &Context, path: &Path, max: u32) -> Option<(ImageId, Vec2)> {
        self.get(ctx, (Source::File(path.into()), max))
    }

    pub fn url(&mut self, ctx: &Context, url: &str, max: u32) -> Option<(ImageId, Vec2)> {
        self.get(ctx, (Source::Url(url.into()), max))
    }

    /// Width and height of a picture file as it is shown.
    pub fn size(&mut self, path: &Path) -> Option<(u32, u32)> {
        *self.sizes.entry(path.into()).or_insert_with(|| images::dimensions(path).ok())
    }
}
