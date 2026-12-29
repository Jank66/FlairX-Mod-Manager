//! The system around the main window: tray, shortcuts of the whole system,
//! controller, file dialogs, the overlay. What comes from there is handled in
//! [`System::woken`], which needs no frame: the window may be minimized or
//! hidden while the game runs.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use flairx_core::instance::Request;
use flairx_core::library::{self, Switched};
use flairx_core::platform::keys::{GlobalKeys, Shortcut};
use flairx_core::platform::pad::{self, Pad, PadEvent, Rumble};
#[cfg(windows)]
use flairx_core::platform;
use flairx_core::platform::HAS_TRAY;
use flairx_core::settings::Settings;
use flairx_core::{Engine, NoticeKind, Result, fsx, presets};
use rust_glass::context::HostCommand;
use rust_glass::winit::window::Window;
use rust_glass::{Context, Vec2, Waker};

use crate::design::Behind;
use crate::overlay;
use crate::overlay_host::{Order, OverlayHost, Report};
use crate::window::{Backdrop, Handle, Material, place};

/// What a folder or file was picked for.
#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    XxmiRoot,
    /// Linux: the Wine prefix of the game, and its Proton.
    #[cfg(not(windows))]
    Prefix,
    #[cfg(not(windows))]
    Proton,
    Screenshots,
    ImportSource,
    Pictures(PathBuf),
    /// Archives to install.
    Mods,
    /// The preset of somebody else.
    Preset,
    /// Where to write a preset, by name, for somebody else.
    SavePreset(String),
    /// Where to write a pack of these mods.
    SavePack(Vec<PathBuf>),
}

type Picked = (Pick, Vec<PathBuf>);

/// What a shortcut does to the whole library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Reload,
    Shuffle,
    DeactivateAll,
}

impl Action {
    pub fn run(self, engine: &Engine) {
        in_background(engine, move |e| {
            let l = e.lang();
            let done = match self {
                Action::Reload => {
                    e.reload_all();
                    Some(l.get("game.reloaded").to_owned())
                }
                Action::Shuffle => switched(e, "library.shuffled", e.shuffle()),
                Action::DeactivateAll => switched(e, "library.deactivated", e.deactivate_all()),
            };
            if let Some(text) = done {
                e.notify(NoticeKind::Success, text);
            }
        });
    }
}

/// Not every dialog adds it.
fn with_ending(mut file: PathBuf, ext: &str) -> PathBuf {
    if fsx::ext_lower(&file) != ext {
        file.as_mut_os_string().push(format!(".{ext}"));
    }
    file
}

/// Writes a preset for somebody else, and says which mods they have to find
/// themselves.
fn export(e: &Engine, name: &str, file: PathBuf) {
    let file = with_ending(file, presets::SHARED);
    let Some(lost) = e.report(e.export_preset(name, &file)) else { return };
    let l = e.lang();
    if !lost.is_empty() {
        e.notify(NoticeKind::Warning, l.format("presets.no_page", &[&flairx_core::lang::few(&lost)]));
    }
    e.notify(NoticeKind::Success, l.format("presets.exported", &[&fsx::name_of(&file)]));
}

/// Says how many mods were switched, after a warning about those that were not.
fn switched(e: &Engine, done: &str, result: Result<Switched>) -> Option<String> {
    let result = e.report(result)?;
    let l = e.lang();
    if !result.failed.is_empty() {
        e.notify(NoticeKind::Warning, l.format("errors.switch_failed", &[&flairx_core::lang::few(&result.failed)]));
    }
    Some(l.format(done, &[&result.count]))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Signal {
    Show,
    #[cfg(windows)]
    Quit,
    /// Opens the overlay with this order, or closes it.
    Overlay(Order),
    PadCombo,
    /// The game has started, or ended: the overlay is there meanwhile, so it
    /// opens at once when it is wanted.
    #[cfg(windows)]
    Game(bool),
    Library(Action),
    FromOverlay(u32, Report),
}

/// Sends signals from any thread and wakes the window for them.
#[derive(Clone)]
pub struct Remote {
    tx: Sender<Signal>,
    engine: Engine,
}

impl Remote {
    fn send(&self, s: Signal) {
        let _ = self.tx.send(s);
        self.engine.wake();
    }

    /// Closes the window and ends the program.
    #[cfg(windows)]
    pub fn quit(&self) {
        self.send(Signal::Quit);
    }

    /// What a later start of the program asks for.
    pub fn request(&self, r: Request) {
        self.send(match r {
            Request::Show => Signal::Show,
            Request::ToggleOverlay => Signal::Overlay(Order::Show),
        });
    }
}

/// Shortcuts of the whole system with what they do.
#[derive(Default)]
struct Keys {
    list: Vec<(Shortcut, Signal)>,
    taken: Option<GlobalKeys>,
}

impl Keys {
    fn set(&mut self, list: Vec<(&str, Signal)>, to: &Remote) {
        let list: Vec<_> = list.into_iter().map(|(text, s)| (Shortcut::parse(text), s)).collect();
        if list == self.list {
            return;
        }
        // The old ones have to be free first.
        self.taken = None;
        if !list.is_empty() {
            let (keys, signals): (Vec<_>, Vec<_>) = list.iter().cloned().unzip();
            let to = to.clone();
            self.taken = Some(GlobalKeys::take(&keys, move |i| to.send(signals[i])));
        }
        self.list = list;
    }

    fn refused(&self, s: &Shortcut) -> bool {
        self.taken.as_ref().is_some_and(|k| k.refused.contains(s))
    }
}

/// What [`System::configure`] has set up last.
type Configured = (Arc<Settings>, bool, bool);

pub struct System {
    remote: Remote,
    signals: Receiver<Signal>,
    picked: (Sender<Picked>, Receiver<Picked>),
    /// Files from programs with fewer rights, see [`Handle::take_drops`].
    dropped: (Sender<Vec<PathBuf>>, Receiver<Vec<PathBuf>>),
    backdrop: Backdrop,
    /// Pictures of pages have no window; they say what would be behind it.
    pub pretend: Option<Behind>,
    configured: Option<Configured>,
    /// The key of the overlay stays taken while the others come and go: it is
    /// still held when they change.
    overlay_key: Keys,
    other_keys: Keys,
    pad: Option<(String, Pad)>,
    overlay: Option<OverlayHost>,
    /// The revision of the engine the overlay knows of.
    told: Arc<AtomicU64>,
    #[cfg(windows)]
    tray: Option<platform::tray::Tray>,
}

impl System {
    pub fn new(engine: &Engine) -> Self {
        let (tx, signals) = channel();
        Self {
            remote: Remote { tx, engine: engine.clone() },
            signals,
            picked: channel(),
            dropped: channel(),
            backdrop: Backdrop::default(),
            pretend: None,
            configured: None,
            overlay_key: Keys::default(),
            other_keys: Keys::default(),
            pad: None,
            overlay: None,
            told: Arc::default(),
            #[cfg(windows)]
            tray: None,
        }
    }

    pub fn remote(&self) -> Remote {
        self.remote.clone()
    }

    // ---- Window ----

    /// Called once with the new window, before it is shown.
    pub fn window(&mut self, w: &Window, s: &Settings) {
        let at = Some((s.window_x as i32, s.window_y as i32)).filter(|p| *p != (-1, -1));
        // Without a place the size is in points, and the window has it. It
        // comes to the middle of the screen then.
        place(w, at, at.map(|_| (s.window_width as u32, s.window_height as u32)));
        if s.window_maximized {
            w.set_maximized(true);
        }
        self.backdrop.handle = Handle::of(w);
        #[cfg(windows)]
        if let Some(h) = self.backdrop.handle.filter(|_| !platform::lacks_admin()) {
            let (tx, engine) = (self.dropped.0.clone(), self.remote.engine.clone());
            h.take_drops(move |files| {
                let _ = tx.send(files);
                engine.wake();
            });
        }
        // Before it is shown, so it does not flash.
        let system_dark = w.theme() != Some(rust_glass::winit::window::Theme::Light);
        self.backdrop.get(Material::of(s), crate::design::is_dark(&s.theme, system_dark), system_dark);
        if overlay::STAYS && self.remote.engine.paths().settings(overlay::PLACE).is_file() {
            // It was used before.
            #[cfg(windows)]
            self.watch_game();
        }
    }

    #[cfg(windows)]
    fn watch_game(&self) {
        let to = self.remote();
        std::thread::spawn(move || {
            let mut ran = false;
            loop {
                std::thread::sleep(std::time::Duration::from_secs(3));
                let runs = to.engine.game().is_some_and(platform::game_runs);
                if runs != ran {
                    ran = runs;
                    to.send(Signal::Game(runs));
                }
            }
        });
    }

    /// What the glass of the window has behind it now.
    pub fn behind(&mut self, ctx: &Context, s: &Settings, dark: bool) -> Behind {
        let got = self.pretend.unwrap_or_else(|| self.backdrop.get(Material::of(s), dark, ctx.window.system_dark));
        if ctx.window.see_through { got } else { Behind::Nothing }
    }

    pub fn take_dropped(&self) -> Vec<PathBuf> {
        self.dropped.1.try_iter().flatten().collect()
    }

    /// Where the pointer is while files are dragged over the window.
    pub fn pointer(&self, ctx: &Context) -> Option<Vec2> {
        self.backdrop.handle.and_then(|h| h.pointer(ctx.pixels_per_point)).or(ctx.input.pointer)
    }

    /// The window was minimized. It goes to the tray if the settings say so.
    pub fn minimized(&mut self, ctx: &mut Context, engine: &Engine) {
        #[cfg(windows)]
        if self.tray.is_some() {
            return;
        }
        if HAS_TRAY && engine.settings().minimize_to_tray_enabled && self.tray_on(engine) {
            ctx.host_commands.push(HostCommand::Hide);
        }
    }

    #[cfg(windows)]
    fn tray_on(&mut self, engine: &Engine) -> bool {
        use platform::tray::{Tray, TrayEvent};
        let lang = engine.lang();
        let labels = [lang.get("game.show"), lang.get("game.exit")];
        let icon = engine.paths().assets().join("app.ico");
        let to = self.remote();
        self.tray = Tray::new(icon, "FlairX Mod Manager", labels, move |e| {
            to.send(if e == TrayEvent::Quit { Signal::Quit } else { Signal::Show });
        });
        self.tray.is_some()
    }

    #[cfg(not(windows))]
    fn tray_on(&mut self, _: &Engine) -> bool {
        false
    }

    fn tray_off(&mut self) {
        #[cfg(windows)]
        drop(self.tray.take());
    }

    /// The window closes and the program ends.
    pub fn close(&mut self, ctx: &Context, engine: &Engine) {
        self.overlay = None;
        let place = ctx.window.place;
        engine.edit(|s| {
            s.window_maximized = ctx.window.maximized;
            if let Some((x, y)) = place.at {
                (s.window_x, s.window_y) = (x.into(), y.into());
            }
            if place.size.0 > 0 {
                let unit = if place.at.is_some() { 1.0 } else { f64::from(ctx.pixels_per_point) };
                (s.window_width, s.window_height) = (f64::from(place.size.0) / unit, f64::from(place.size.1) / unit);
            }
        });
        engine.tell_the_game();
    }

    // ---- Signals ----

    /// Starts and stops what the settings switch. While a shortcut is being
    /// recorded none of them does anything.
    pub fn configure(&mut self, recording: bool) {
        let s = self.remote.engine.settings();
        let open = self.overlay_is_open();
        if self.configured.as_ref().is_some_and(|(c, r, o)| Arc::ptr_eq(c, &s) && (*r, *o) == (recording, open)) {
            return;
        }
        let on = s.overlay_hotkeys_enabled && !recording;
        let overlay_key = on.then_some((&*s.toggle_overlay_hotkey, Signal::Overlay(Order::Show)));
        self.overlay_key.set(overlay_key.into_iter().collect(), &self.remote);
        let others = if s.hotkeys_enabled && s.library_hotkeys_global && !recording && !open {
            library_keys(&s).map(|(text, a)| (text, Signal::Library(a))).to_vec()
        } else {
            vec![]
        };
        self.other_keys.set(others, &self.remote);

        let combo = &s.gamepad_toggle_overlay_combo;
        if !s.gamepad_enabled {
            self.pad = None;
        } else if self.pad.as_ref().is_none_or(|(have, _)| have != combo) {
            let (to, c) = (self.remote(), combo.clone());
            let pad = Pad::start(move |e| {
                if let PadEvent::Pressed { held, .. } = e
                    && pad::matches(&c, &held)
                {
                    to.send(Signal::PadCombo);
                }
            });
            self.pad = Some((combo.clone(), pad));
        }
        self.configured = Some((s, recording, open));
    }

    /// Runs after every wake of the window, also without a frame.
    pub fn woken(&mut self, ctx: &mut Context, engine: &Engine, recording: bool) {
        while let Ok(s) = self.signals.try_recv() {
            match s {
                Signal::Show => {
                    self.tray_off();
                    ctx.host_commands.push(HostCommand::Show);
                }
                #[cfg(windows)]
                Signal::Quit => ctx.host_commands.push(HostCommand::RequestClose),
                Signal::Overlay(order) => self.toggle_overlay(engine, order),
                Signal::PadCombo if !recording => self.toggle_overlay(engine, Order::ShowForPad),
                Signal::PadCombo => {}
                #[cfg(windows)]
                Signal::Game(false) if !self.overlay_is_open() => self.overlay = None,
                #[cfg(windows)]
                Signal::Game(runs) => {
                    let s = engine.settings();
                    if runs && (s.overlay_hotkeys_enabled || s.gamepad_enabled) {
                        self.start_overlay(engine);
                    }
                }
                Signal::Library(action) => action.run(engine),
                Signal::FromOverlay(id, report) => self.overlay_reports(engine, id, report),
            }
        }
        let now = engine.revision();
        if self.told.swap(now, Ordering::Relaxed) != now {
            self.tell_overlay(Order::Reload);
        }
        self.configure(recording);
    }

    /// Whether another program has this shortcut.
    pub fn is_refused(&self, text: &str) -> bool {
        let s = Shortcut::parse(text);
        self.overlay_key.refused(&s) || self.other_keys.refused(&s)
    }

    /// `None`: controllers are off.
    pub fn pad_connected(&self) -> Option<bool> {
        self.pad.as_ref().map(|(_, p)| p.is_connected())
    }

    pub fn shake_pad(&self) {
        if let Some((_, p)) = &self.pad {
            p.rumble(Rumble(40_000, 40_000, 200));
        }
    }

    /// Answers of the file dialogs. Returns archives to install.
    pub fn take_picked(&mut self, engine: &Engine) -> Vec<PathBuf> {
        let mut list = vec![];
        while let Ok((why, mut files)) = self.picked.1.try_recv() {
            match why {
                Pick::Pictures(dir) => engine.add_previews(&dir, files, false),
                _ if files.is_empty() => {}
                // Both read a whole folder tree.
                Pick::XxmiRoot => in_background(engine, move |e| e.set_xxmi_root(Some(&files.remove(0)))),
                #[cfg(not(windows))]
                Pick::Prefix | Pick::Proton => engine.edit(|s| {
                    let Some(tag) = s.game().map(|g| g.tag().to_owned()) else { return };
                    let map = if matches!(why, Pick::Prefix) { &mut s.linux_prefixes } else { &mut s.linux_protons };
                    map.insert(tag, files.remove(0).to_string_lossy().into_owned());
                }),
                Pick::ImportSource => in_background(engine, move |e| {
                    let nested = e.settings().import_nested;
                    e.report(e.import_scan(&files.remove(0), nested));
                }),
                Pick::Screenshots => engine.set_screenshots_dir(Some(&files.remove(0))),
                Pick::Mods | Pick::Preset => list.extend(files),
                Pick::SavePreset(name) => in_background(engine, move |e| export(e, &name, files.remove(0))),
                Pick::SavePack(mods) => engine.export_pack(mods, &with_ending(files.remove(0), "7z")),
            }
        }
        list
    }

    /// Opens the dialog of the system on a thread, so the window keeps
    /// drawing.
    pub fn pick(&self, why: Pick) {
        let tx = self.picked.0.clone();
        std::thread::spawn(move || {
            let d = rfd::FileDialog::new();
            let files = match why {
                Pick::Pictures(_) => d.add_filter("Images", &["png", "jpg", "jpeg", "webp", "bmp", "gif"]).pick_files(),
                Pick::Mods => d.add_filter("Mods", &flairx_core::archive::EXTENSIONS).pick_files(),
                Pick::Preset => d.add_filter("FlairX", &[presets::SHARED]).pick_files(),
                Pick::SavePreset(ref name) => {
                    let d = d.add_filter("FlairX", &[presets::SHARED]);
                    d.set_file_name(format!("{name}.{}", presets::SHARED)).save_file().map(|f| vec![f])
                }
                Pick::SavePack(ref mods) => {
                    let name = match &mods[..] {
                        [one] => library::clean_name(&fsx::name_of(one)).to_owned(),
                        _ => "FlairX mods".into(),
                    };
                    d.add_filter("7z", &["7z"]).set_file_name(format!("{name}.7z")).save_file().map(|f| vec![f])
                }
                _ => d.pick_folder().map(|f| vec![f]),
            }
            .unwrap_or_default();
            if !files.is_empty() {
                let _ = tx.send((why, files));
            }
        });
    }

    // ---- Overlay ----

    pub fn overlay_is_open(&self) -> bool {
        self.overlay.as_ref().is_some_and(|o| o.open)
    }

    pub fn toggle_overlay(&mut self, engine: &Engine, how: Order) {
        if self.overlay_is_open() {
            self.tell_overlay(Order::Hide);
        } else if engine.game().is_none() {
            engine.notify(NoticeKind::Info, engine.lang().get("game.no_game"));
        } else {
            self.start_overlay(engine);
            self.tell_overlay(how);
        }
    }

    fn start_overlay(&mut self, engine: &Engine) {
        if self.overlay.is_some() {
            return;
        }
        let to = self.remote();
        match OverlayHost::start(engine, move |id, r| to.send(Signal::FromOverlay(id, r))) {
            Ok(o) => self.overlay = Some(o),
            Err(e) => engine.notify(NoticeKind::Error, e.to_string()),
        }
    }

    fn tell_overlay(&mut self, order: Order) {
        if let Some(o) = &mut self.overlay {
            o.tell(order);
        }
    }

    fn overlay_reports(&mut self, engine: &Engine, id: u32, report: Report) {
        let current = self.overlay.as_mut().filter(|o| o.id == id);
        match report {
            Report::Switched | Report::Changed => {
                let told = self.told.clone();
                in_background(engine, move |e| {
                    e.overlay_changed(report == Report::Switched);
                    // The overlay knows that already.
                    told.store(e.revision(), Ordering::Relaxed);
                });
            }
            Report::Hidden => current.into_iter().for_each(|o| o.open = false),
            Report::Gone if current.is_some() => self.overlay = None,
            Report::Gone => {}
        }
    }

    /// Hands over to the new version, which waits for this process to end.
    pub fn update(&mut self, engine: &Engine) -> flairx_core::Result<()> {
        self.overlay = None;
        let exe = std::env::current_exe().map_err(|e| flairx_core::Error::msg(e.to_string()))?;
        flairx_core::update::start_staged(&engine.paths().base, &exe)
    }
}

/// Switches to a preset and says how it went. False if nothing came of it.
pub fn load_preset(e: &Engine, name: &str) -> bool {
    let Some(failed) = e.report(e.apply_preset(name)) else { return false };
    let l = e.lang();
    if failed.is_empty() {
        e.notify(NoticeKind::Success, l.get("presets.loaded"));
    } else {
        e.notify(NoticeKind::Warning, format!("{}: {}", l.get("presets.apply_failed"), flairx_core::lang::few(&failed)));
    }
    true
}

/// The shortcuts of the library and what they do.
pub fn library_keys(s: &Settings) -> [(&str, Action); 3] {
    [
        (&s.reload_manager_hotkey, Action::Reload),
        (&s.shuffle_active_mods_hotkey, Action::Shuffle),
        (&s.deactivate_all_mods_hotkey, Action::DeactivateAll),
    ]
}

fn in_background<R>(engine: &Engine, f: impl FnOnce(&Engine) -> R + Send + 'static) {
    let e = engine.clone();
    std::thread::spawn(move || {
        f(&e);
    });
}

/// Records the buttons that are held together on the controller.
pub struct PadRecorder {
    _pad: Pad,
    got: Receiver<String>,
    last: Option<String>,
}

impl PadRecorder {
    pub fn start(waker: Option<Waker>) -> Self {
        let (tx, got) = channel();
        let pad = Pad::start(move |e| {
            let PadEvent::Pressed { name, held } = e else { return };
            if held.contains(&name) {
                let _ = tx.send(held.join("+"));
                waker.iter().for_each(Waker::wake);
            }
        });
        Self { _pad: pad, got, last: None }
    }

    /// The latest of it.
    pub fn poll(&mut self) -> Option<String> {
        self.last = self.got.try_iter().last().or(self.last.take());
        self.last.clone()
    }
}
