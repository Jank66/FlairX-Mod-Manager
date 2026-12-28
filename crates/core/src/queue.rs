//! Background jobs in order, with progress, cancel, retry and reordering.
//! Downloads run several at a time, all else alone. The user can start more
//! of the downloads by hand.

use std::collections::VecDeque;
use std::sync::{Arc, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use parking_lot::{Condvar, Mutex, MutexGuard};

use crate::error::{Error, Result};

type Work = Arc<dyn Fn(&JobCtx) -> Result<()> + Send + Sync>;
type Notify = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Debug, PartialEq)]
pub enum JobState {
    Queued,
    Running,
    Done,
    Failed(String),
    Cancelled,
}

/// A job as the UI sees it.
#[derive(Clone, Debug)]
pub struct Job {
    pub id: u64,
    pub title: String,
    pub detail: String,
    pub state: JobState,
    /// 0 to 1, `None` while the length is unknown.
    pub progress: Option<f32>,
    pub can_cancel: bool,
    /// It waits, but could run now, see [`Queue::start_now`].
    pub can_join: bool,
    /// It was cancelled and is about to end.
    pub stopping: bool,
    /// Items of the job that failed, each with the reason.
    pub failed: Arc<[String]>,
}

/// How a job with many items went.
#[derive(Clone, Debug, Default)]
pub struct Summary {
    pub ok: usize,
    pub skipped: usize,
    /// Names, each with what went wrong.
    pub failed: Vec<String>,
}

/// Most jobs at the same time.
pub const MOST: usize = 8;

/// Threads for work that keeps the processor busy. The window gets a core.
pub fn threads() -> usize {
    std::thread::available_parallelism().map_or(3, |n| n.get() - 1).max(1)
}

/// Runs `f` for every item on up to `threads` threads. The results are in the
/// order of the items.
pub fn parallel<T: Sync, R: Send>(items: &[T], threads: usize, f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let work = || -> Vec<(usize, R)> {
        std::iter::from_fn(|| {
            let i = next.fetch_add(1, Ordering::Relaxed);
            items.get(i).map(|item| (i, f(item)))
        })
        .collect()
    };
    let mut all: Vec<(usize, R)> = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..threads.min(items.len()).max(1)).map(|_| s.spawn(work)).collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    all.sort_by_key(|(i, _)| *i);
    all.into_iter().map(|(_, r)| r).collect()
}

struct Entry {
    job: Job,
    key: String,
    /// What it works on, if that is all it touches: it can run beside jobs
    /// that work on something else.
    alone_on: Option<u64>,
    work: Work,
    cancel: Arc<AtomicBool>,
    /// What it does, to start it again after a restart of the program.
    kept: Option<serde_json::Value>,
    /// How often it was started.
    tries: u32,
}

/// What a thread needs to do a job.
struct Started {
    id: u64,
    work: Work,
    cancel: Arc<AtomicBool>,
}

#[derive(Default)]
struct State {
    entries: VecDeque<Entry>,
    next: u64,
}

impl State {
    fn running(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| e.job.state == JobState::Running)
    }

    /// Whether a job gets in the way of none that runs.
    fn fits(&self, i: usize) -> bool {
        let own = self.entries[i].alone_on;
        self.running().all(|e| own.is_some() && e.alone_on.is_some() && e.alone_on != own)
    }

    /// Whether the user can start a job beside those that run. With none the
    /// queue is about to start it anyway.
    fn can_join(&self, i: usize) -> bool {
        let waits = self.entries[i].job.state == JobState::Queued;
        waits && (1..MOST).contains(&self.running().count()) && self.fits(i)
    }

    /// The next job in the order. One that only waits for another of the same
    /// mod lets the others by. One that works on everything lets nobody by,
    /// so it comes after all that was there before.
    fn next_to_start(&self, limit: usize) -> Option<usize> {
        if self.running().count() >= limit {
            return None;
        }
        let waiting = (0..self.entries.len()).filter(|&i| self.entries[i].job.state == JobState::Queued);
        for i in waiting {
            if self.fits(i) {
                return Some(i);
            }
            if self.entries[i].alone_on.is_none() {
                break;
            }
        }
        None
    }

    fn begin(&mut self, i: usize) -> Started {
        let e = &mut self.entries[i];
        e.job.state = JobState::Running;
        e.tries += 1;
        Started { id: e.job.id, work: e.work.clone(), cancel: e.cancel.clone() }
    }
}

struct Inner {
    state: Mutex<State>,
    wake: Condvar,
    notify: Notify,
    password: Mutex<PasswordState>,
    answered: Condvar,
    /// Held by the job that asks for a password, and by the one that asks
    /// about pictures: the user gets one question of a kind at a time.
    asks_password: Mutex<()>,
    asks_pictures: Mutex<()>,
    limit: AtomicUsize,
    /// Hears when the list of the open jobs is another one.
    changed: OnceLock<Notify>,
}

/// A job came to an archive that needs a password.
#[derive(Clone, Debug, PartialEq)]
pub struct PasswordQuestion {
    pub id: u64,
    /// Name of the archive.
    pub file: String,
    /// The answer before did not fit.
    pub again: bool,
}

#[derive(Default)]
struct PasswordState {
    question: Option<PasswordQuestion>,
    /// `None` inside: the user does not know it.
    answer: Option<Option<String>>,
    asked: u64,
}

#[derive(Clone)]
pub struct Queue(Arc<Inner>);

/// What a running job talks to.
pub struct JobCtx {
    id: u64,
    cancel: Arc<AtomicBool>,
    queue: Queue,
}

impl JobCtx {
    pub fn report(&self, detail: impl Into<String>, progress: Option<f32>) {
        let detail = detail.into();
        self.queue.edit(self.id, |j| {
            if !detail.is_empty() {
                j.detail = detail;
            }
            j.progress = progress.map(|p| p.clamp(0.0, 1.0));
        });
    }

    pub fn progress(&self, progress: f32) {
        self.report("", Some(progress));
    }

    /// Reports progress, and ends the work if the job was cancelled.
    pub fn step(&self, progress: f32) -> Result<()> {
        self.progress(progress);
        self.check()
    }

    /// While false, cancelling waits: the job is at a step that has to finish.
    pub fn set_can_cancel(&self, on: bool) {
        self.queue.edit(self.id, |j| j.can_cancel = on);
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Cancels the job from within.
    pub fn stop(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn check(&self) -> Result<()> {
        if self.cancelled() { Err(Error::Cancelled) } else { Ok(()) }
    }

    /// Waits until no other job asks about pictures, for as long as the result
    /// is kept.
    pub fn turn_to_ask(&self) -> Result<MutexGuard<'_, ()>> {
        self.turn(&self.queue.0.asks_pictures)
    }

    fn turn<'a>(&self, asks: &'a Mutex<()>) -> Result<MutexGuard<'a, ()>> {
        loop {
            self.check()?;
            if let Some(turn) = asks.try_lock_for(Duration::from_millis(200)) {
                return Ok(turn);
            }
        }
    }

    /// Asks the user for the password of `file` and waits. Without one the job
    /// is cancelled.
    pub fn ask_password(&self, file: &str, again: bool) -> Result<String> {
        let inner = &self.queue.0;
        let _turn = self.turn(&inner.asks_password)?;
        let mut p = inner.password.lock();
        p.asked += 1;
        (p.question, p.answer) = (Some(PasswordQuestion { id: p.asked, file: file.into(), again }), None);
        (inner.notify)();
        let answer = loop {
            if let Some(answer) = p.answer.take() {
                break answer;
            }
            if self.cancelled() {
                break None;
            }
            inner.answered.wait_for(&mut p, Duration::from_millis(200));
        };
        p.question = None;
        drop(p);
        (inner.notify)();
        answer.ok_or_else(|| {
            self.stop();
            Error::Cancelled
        })
    }

    /// The number of the job.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Does `work` for every item on up to `threads` threads. What fails is
    /// noted and the rest goes on. `Ok(false)` says there was nothing to do.
    pub fn each<T: Sync>(
        &self,
        items: &[T],
        threads: usize,
        name: impl Fn(&T) -> String + Sync,
        work: impl Fn(&T) -> Result<bool> + Sync,
    ) -> Result<Summary> {
        let done = AtomicUsize::new(0);
        let results = parallel(items, threads, |item| {
            self.check()?;
            let name = name(item);
            self.report(&name, Some(done.load(Ordering::Relaxed) as f32 / items.len() as f32));
            let result = work(item);
            done.fetch_add(1, Ordering::Relaxed);
            match result {
                Err(Error::Cancelled) => {
                    self.stop();
                    Err(Error::Cancelled)
                }
                Err(e) => {
                    log::warn!("{name}: {e}");
                    Err(Error::msg(format!("{name}: {e}")))
                }
                done => done,
            }
        });
        self.check()?;
        let mut s = Summary::default();
        for r in results {
            match r {
                Ok(true) => s.ok += 1,
                Ok(false) => s.skipped += 1,
                Err(e) => s.failed.push(e.to_string()),
            }
        }
        Ok(s)
    }

    /// What the queue shows about the job from now on, and what failed in it.
    pub fn sum_up(&self, text: &str, failed: Vec<String>) {
        self.queue.edit(self.id, |j| (j.detail, j.failed) = (text.to_owned(), failed.into()));
    }
}

impl Queue {
    /// What a job waits for, if it needs a password.
    pub fn password_question(&self) -> Option<PasswordQuestion> {
        self.0.password.lock().question.clone()
    }

    /// `None` cancels the job.
    pub fn answer_password(&self, id: u64, password: Option<String>) {
        let mut p = self.0.password.lock();
        if p.question.take_if(|q| q.id == id).is_some() {
            p.answer = Some(password);
            self.0.answered.notify_all();
        }
    }

    pub fn new(notify: Notify) -> Self {
        let q = Queue(Arc::new(Inner {
            state: Mutex::default(),
            wake: Condvar::new(),
            notify,
            password: Mutex::default(),
            answered: Condvar::new(),
            asks_password: Mutex::default(),
            asks_pictures: Mutex::default(),
            limit: AtomicUsize::new(1),
            changed: OnceLock::new(),
        }));
        let worker = q.clone();
        std::thread::Builder::new().name("queue".into()).spawn(move || worker.run()).expect("spawn the queue thread");
        q
    }

    /// Adds a job. One with the same `key` that still waits or runs is kept
    /// instead, so a double click does not do the work twice.
    pub fn push(
        &self,
        title: impl Into<String>,
        key: impl Into<String>,
        work: impl Fn(&JobCtx) -> Result<()> + Send + Sync + 'static,
    ) -> u64 {
        self.push_alone_on(title, key, None, work)
    }

    /// Adds a job that touches nothing but `alone_on`, a number for a mod or
    /// the like. The user can start it while jobs for others run.
    pub fn push_alone_on(
        &self,
        title: impl Into<String>,
        key: impl Into<String>,
        alone_on: Option<u64>,
        work: impl Fn(&JobCtx) -> Result<()> + Send + Sync + 'static,
    ) -> u64 {
        let key = key.into();
        let mut s = self.0.state.lock();
        if let Some(e) = s.entries.iter().find(|e| e.key == key && is_open(&e.job.state)) {
            return e.job.id;
        }
        s.next += 1;
        let id = s.next;
        s.entries.push_back(Entry {
            job: Job {
                id,
                title: title.into(),
                detail: String::new(),
                state: JobState::Queued,
                progress: None,
                can_cancel: true,
                can_join: false,
                stopping: false,
                failed: Arc::default(),
            },
            key,
            alone_on,
            work: Arc::new(work),
            cancel: Arc::default(),
            kept: None,
            tries: 0,
        });
        drop(s);
        self.0.wake.notify_one();
        (self.0.notify)();
        id
    }

    /// Notes what an open job does. See [`Self::kept`].
    pub fn keep(&self, id: u64, what: serde_json::Value) {
        if let Some(e) = self.0.state.lock().entries.iter_mut().find(|e| e.job.id == id && is_open(&e.job.state)) {
            e.kept = Some(what);
        }
        self.list_changed();
    }

    /// How often the job was started before it came back.
    pub fn set_tries(&self, id: u64, tries: u32) {
        if let Some(e) = self.0.state.lock().entries.iter_mut().find(|e| e.job.id == id) {
            e.tries += tries;
        }
    }

    /// What the open jobs do and how often they were started, those that run
    /// first. With `leaves` the current start does not count.
    pub fn kept(&self, leaves: bool) -> Vec<(serde_json::Value, u32)> {
        let s = self.0.state.lock();
        let mut open: Vec<&Entry> = s.entries.iter().filter(|e| is_open(&e.job.state)).collect();
        open.sort_by_key(|e| e.job.state != JobState::Running);
        let tries = |e: &Entry| e.tries - u32::from(leaves && e.job.state == JobState::Running && e.tries > 0);
        open.into_iter().filter_map(|e| Some((e.kept.clone()?, tries(e)))).collect()
    }

    /// `f` runs whenever [`Self::kept`] may give something else.
    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        let _ = self.0.changed.set(Arc::new(f));
    }

    /// Somebody keeps the list.
    pub fn is_kept(&self) -> bool {
        self.0.changed.get().is_some()
    }

    fn list_changed(&self) {
        if let Some(f) = self.0.changed.get() {
            f();
        }
    }

    /// The number of the newest job.
    pub fn last(&self) -> u64 {
        self.0.state.lock().next
    }

    fn run(&self) {
        loop {
            let mut s = self.0.state.lock();
            let i = loop {
                if let Some(i) = s.next_to_start(self.0.limit.load(Ordering::Relaxed)) {
                    break i;
                }
                self.0.wake.wait(&mut s);
            };
            let started = s.begin(i);
            drop(s);
            let queue = self.clone();
            std::thread::spawn(move || queue.execute(started));
        }
    }

    /// How many jobs run at a time by themselves, if they do not get in each
    /// other's way.
    pub fn set_limit(&self, limit: usize) {
        let _s = self.0.state.lock();
        self.0.limit.store(limit.clamp(1, MOST), Ordering::Relaxed);
        self.0.wake.notify_one();
    }

    /// Starts a waiting job beside those that run, if [`Job::can_join`].
    pub fn start_now(&self, id: u64) {
        let mut s = self.0.state.lock();
        let Some(i) = s.entries.iter().position(|e| e.job.id == id).filter(|&i| s.can_join(i)) else { return };
        let started = s.begin(i);
        drop(s);
        let queue = self.clone();
        std::thread::spawn(move || queue.execute(started));
    }

    fn execute(&self, Started { id, work, cancel }: Started) {
        (self.0.notify)();
        self.list_changed();
        let ctx = JobCtx { id, cancel, queue: self.clone() };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&ctx)));
        let state = match result {
            Ok(Ok(())) => JobState::Done,
            Ok(Err(Error::Cancelled)) => JobState::Cancelled,
            Ok(Err(e)) => JobState::Failed(e.to_string()),
            Err(_) => JobState::Failed("internal error, see the log".into()),
        };
        if let JobState::Failed(e) = &state {
            log::error!("job {id} failed: {e}");
        }
        self.edit(id, |j| {
            if state == JobState::Done {
                j.progress = Some(1.0);
            }
            j.state = state;
        });
        self.list_changed();
        // The next one may have waited for this.
        self.0.wake.notify_one();
    }

    fn edit(&self, id: u64, f: impl FnOnce(&mut Job)) {
        if let Some(e) = self.0.state.lock().entries.iter_mut().find(|e| e.job.id == id) {
            f(&mut e.job);
        }
        (self.0.notify)();
    }

    pub fn jobs(&self) -> Vec<Job> {
        let s = self.0.state.lock();
        let job = |(i, e): (usize, &Entry)| Job {
            can_join: s.can_join(i),
            stopping: e.job.state == JobState::Running && e.cancel.load(Ordering::Relaxed),
            ..e.job.clone()
        };
        s.entries.iter().enumerate().map(job).collect()
    }

    pub fn is_open(&self, id: u64) -> bool {
        self.0.state.lock().entries.iter().any(|e| e.job.id == id && is_open(&e.job.state))
    }

    pub fn cancel(&self, id: u64) {
        let mut s = self.0.state.lock();
        if let Some(e) = s.entries.iter_mut().find(|e| e.job.id == id) {
            e.cancel.store(true, Ordering::Relaxed);
            if e.job.state == JobState::Queued {
                e.job.state = JobState::Cancelled;
            }
        }
        drop(s);
        // Another one is the next now.
        self.0.wake.notify_one();
        (self.0.notify)();
        self.list_changed();
    }

    pub fn retry(&self, id: u64) {
        let mut s = self.0.state.lock();
        if let Some(i) = s.entries.iter().position(|e| e.job.id == id && !is_open(&e.job.state)) {
            let mut e = s.entries.remove(i).expect("index is valid");
            (e.cancel, e.tries) = Default::default();
            e.job.state = JobState::Queued;
            (e.job.progress, e.job.can_cancel) = (None, true);
            (e.job.detail, e.job.failed) = Default::default();
            s.entries.push_back(e);
        }
        drop(s);
        self.0.wake.notify_one();
        (self.0.notify)();
        self.list_changed();
    }

    /// Puts the waiting jobs into the order of `ids`. Jobs that are not in it
    /// go last.
    pub fn arrange(&self, ids: &[u64]) {
        let mut s = self.0.state.lock();
        let slots: Vec<usize> = (0..s.entries.len()).filter(|&i| s.entries[i].job.state == JobState::Queued).collect();
        let mut waiting: Vec<Entry> = slots.iter().rev().filter_map(|&i| s.entries.remove(i)).collect();
        waiting.reverse();
        waiting.sort_by_key(|e| ids.iter().position(|id| *id == e.job.id).unwrap_or(usize::MAX));
        for (i, e) in slots.into_iter().zip(waiting) {
            s.entries.insert(i, e);
        }
        drop(s);
        self.0.wake.notify_one();
        (self.0.notify)();
        self.list_changed();
    }

    pub fn remove(&self, id: u64) {
        self.0.state.lock().entries.retain(|e| e.job.id != id || e.job.state == JobState::Running);
        (self.0.notify)();
        self.list_changed();
    }

    pub fn clear_finished(&self) {
        self.0.state.lock().entries.retain(|e| is_open(&e.job.state));
        (self.0.notify)();
    }
}

fn is_open(s: &JobState) -> bool {
    matches!(s, JobState::Queued | JobState::Running)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(q: &Queue, id: u64) -> JobState {
        while q.is_open(id) {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        q.jobs().into_iter().find(|j| j.id == id).unwrap().state
    }

    #[test]
    fn order_dedupe_cancel_and_panics() {
        let q = Queue::new(Arc::new(|| {}));
        let a = q.push("a", "a", |c| {
            while !c.cancelled() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            c.check()
        });
        assert_eq!(q.push("a", "a", |_| Ok(())), a);
        let b = q.push("b", "b", |_| panic!("boom"));
        let c = q.push("c", "c", |_| Ok(()));
        q.arrange(&[a, c, b]);
        let order: Vec<_> = q.jobs().iter().map(|j| j.id).collect();
        assert_eq!(order, [a, c, b]);
        q.cancel(a);
        assert_eq!(wait(&q, a), JobState::Cancelled);
        assert!(matches!(wait(&q, b), JobState::Failed(_)));
        assert_eq!(wait(&q, c), JobState::Done);
    }

    #[test]
    fn some_jobs_run_beside_others() {
        let q = Queue::new(Arc::new(|| {}));
        q.set_limit(2);
        let open = Arc::new(AtomicBool::new(false));
        let push = |name: &str, alone_on| {
            let open = open.clone();
            q.push_alone_on(name, name, alone_on, move |c| {
                while !open.load(Ordering::Relaxed) {
                    c.check()?;
                    std::thread::sleep(Duration::from_millis(1));
                }
                Ok(())
            })
        };
        let ids = [push("a", Some(1)), push("a again", Some(1)), push("all", None), push("b", Some(2))];
        let state = |i: usize| q.jobs().into_iter().find(|j| j.id == ids[i]).unwrap();
        while state(0).state != JobState::Running {
            std::thread::sleep(Duration::from_millis(1));
        }
        // Not the same mod, and not what works on everything.
        assert_eq!([0, 1, 2, 3].map(|i| state(i).can_join), [false, false, false, true]);
        ids.iter().for_each(|id| q.start_now(*id));
        assert_eq!([1, 2, 3].map(|i| state(i).state == JobState::Running), [false, false, true]);
        // The first ends, and the one for its mod is next, beside the other.
        q.cancel(ids[0]);
        assert_eq!(wait(&q, ids[0]), JobState::Cancelled);
        while state(1).state != JobState::Running {
            std::thread::sleep(Duration::from_millis(1));
        }
        // What works on everything waits for both.
        q.cancel(ids[1]);
        assert_eq!(wait(&q, ids[1]), JobState::Cancelled);
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(state(2).state, JobState::Queued);
        open.store(true, Ordering::Relaxed);
        assert_eq!((wait(&q, ids[3]), wait(&q, ids[2])), (JobState::Done, JobState::Done));
    }

    #[test]
    fn several_run_by_themselves_up_to_the_limit() {
        let q = Queue::new(Arc::new(|| {}));
        q.set_limit(3);
        let open = Arc::new(AtomicBool::new(false));
        let ids = [Some(1), Some(1), Some(2), Some(3), Some(4), None].map(|alone_on| {
            let (open, key) = (open.clone(), format!("{alone_on:?} {}", q.jobs().len()));
            q.push_alone_on("", key, alone_on, move |_| {
                while !open.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Ok(())
            })
        });
        std::thread::sleep(Duration::from_millis(50));
        let runs: Vec<bool> = q.jobs().iter().map(|j| j.state == JobState::Running).collect();
        // The second is for the same mod as the first.
        assert_eq!(runs, [true, false, true, true, false, false]);
        open.store(true, Ordering::Relaxed);
        assert!(ids.iter().all(|id| wait(&q, *id) == JobState::Done));
    }

    #[test]
    fn one_bad_item_does_not_stop_the_others() {
        let q = Queue::new(Arc::new(|| {}));
        let id = q.push("t", "t", |c| {
            let s = c.each(&[1, 2, 3, 4], 3, i32::to_string, |n| match n {
                2 => Err(Error::msg("bad")),
                n => Ok(n % 2 == 1),
            })?;
            assert_eq!((s.ok, s.skipped, &s.failed[..]), (2, 1, &["2: bad".to_owned()][..]));
            c.sum_up("done", s.failed);
            Ok(())
        });
        assert_eq!(wait(&q, id), JobState::Done);
        assert_eq!((q.jobs()[0].detail.as_str(), q.jobs()[0].failed.len()), ("done", 1));
        assert_eq!(parallel(&[3, 1, 2], 2, |n| n * 2), [6, 2, 4]);
    }
}
