//! The overlay as the main window sees it: another process, spoken to over
//! its standard streams, one word per line.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use flairx_core::{Engine, platform};

/// What the main window asks of the overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    Show,
    /// Opened with the controller, which gets an answer it can feel.
    ShowForPad,
    Hide,
    /// Settings or library are different now.
    Reload,
}

/// What the overlay did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Report {
    /// Switched mods on or off.
    Switched,
    /// Changed something else about them, such as a star.
    Changed,
    Hidden,
    /// Its process has ended.
    Gone,
}

const ORDERS: [(Order, &str); 4] = [
    (Order::Show, "show"),
    (Order::ShowForPad, "show-for-pad"),
    (Order::Hide, "hide"),
    (Order::Reload, "reload"),
];
const REPORTS: [(Report, &str); 3] =
    [(Report::Switched, "switched"), (Report::Changed, "changed"), (Report::Hidden, "hidden")];

impl Order {
    pub fn read(line: &str) -> Option<Self> {
        ORDERS.iter().find(|(_, w)| *w == line.trim()).map(|(o, _)| *o)
    }
}

impl Report {
    /// Tells the main window, if it is still there.
    pub fn send(self) {
        if let Some((_, word)) = REPORTS.iter().find(|(r, _)| *r == self) {
            let _ = writeln!(std::io::stdout(), "{word}");
        }
    }
}

/// All that were started and may still run.
static STARTED: Mutex<Vec<Child>> = Mutex::new(Vec::new());

/// Waits a moment for the overlay to end, which it does by itself once its
/// input is closed, and ends it if not.
pub fn finish() {
    let mut all = STARTED.lock().expect("not poisoned");
    let until = Instant::now() + Duration::from_secs(2);
    for child in all.iter_mut() {
        while child.try_wait().is_ok_and(|end| end.is_none()) {
            if Instant::now() > until {
                log::warn!("the overlay did not end");
                let _ = child.kill();
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    all.clear();
}

/// The running overlay. Dropping it ends it.
pub struct OverlayHost {
    input: ChildStdin,
    /// Tells its reports from those of an earlier process.
    pub id: u32,
    pub open: bool,
}

impl OverlayHost {
    /// Starts the overlay without showing it. `report` gets its id with
    /// everything it reports, on a thread.
    pub fn start(engine: &Engine, report: impl Fn(u32, Report) + Send + 'static) -> std::io::Result<Self> {
        let mut child: Child = Command::new(std::env::current_exe()?)
            .arg("--overlay")
            .env("FLAIRX_HOME", &engine.paths().base)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let id = child.id();
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(std::io::ErrorKind::BrokenPipe.into());
        };
        platform::tie(&child);
        STARTED.lock().expect("not poisoned").push(child);
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if let Some((r, _)) = REPORTS.iter().find(|(_, w)| *w == line.trim()) {
                    report(id, *r);
                }
            }
            // Its output is closed, so it is about to end.
            let mut all = STARTED.lock().expect("not poisoned");
            if let Some(at) = all.iter().position(|c| c.id() == id) {
                let _ = all.remove(at).wait();
            }
            drop(all);
            report(id, Report::Gone);
        });
        Ok(Self { input, id, open: false })
    }

    pub fn tell(&mut self, order: Order) {
        match order {
            Order::Show | Order::ShowForPad => self.open = true,
            Order::Hide => self.open = false,
            Order::Reload => {}
        }
        if let Some((_, word)) = ORDERS.iter().find(|(o, _)| *o == order) {
            let _ = writeln!(self.input, "{word}").and_then(|()| self.input.flush());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_order_arrives() {
        for (order, word) in ORDERS {
            assert_eq!(Order::read(&format!("{word}\r\n")), Some(order));
        }
        assert_eq!(Order::read("dance"), None);
    }
}
