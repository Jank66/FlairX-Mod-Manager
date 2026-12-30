//! FlairX Mod Manager.
//!
//! ```text
//! FlairX-Mod-Manager                  the program
//!   --version                         prints the version
//!   --toggle-overlay                  asks the running copy for the overlay
//!   --overlay                         the overlay; the program starts it itself
//!   --xxmi ZZMI -- COMMAND            Linux: runs COMMAND with XXMI in place of the game
//!   --demo [LANGUAGE]                 a made-up library, to work on the look
//!   --shot PAGE FILE.png [LANGUAGE]   renders a page of the demo to a file
//!   --bench [PAGE] [SCALE] [FILE.png] frame times with the library that is installed
//! ```
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod about;
mod accent;
mod arrive;
mod bar;
mod batch;
mod browse;
mod browse_detail;
mod bubble;
mod components;
mod crop;
mod dates;
mod demo;
mod design;
mod detail;
mod dialogs;
mod drop;
mod fonts;
mod game_effects;
mod game_picker;
mod import_dialog;
mod install_dialog;
mod later;
mod library_page;
mod markdown;
mod overlay;
mod overlay_host;
mod panels;
mod pictures;
mod places;
mod presets_page;
mod prompts;
mod queue_key;
mod rail;
#[cfg(test)]
mod robot;
mod select;
mod settings_page;
mod shell;
mod shot;
mod side;
mod sparks;
mod stage;
mod system;
mod thanks;
mod window;

use flairx_core::{Engine, update};
use flairx_core::instance::{self, Instance, Request};
use flairx_core::lang::Lang;
#[cfg(windows)]
use flairx_core::platform;
use flairx_core::settings::{self, Paths, Settings};
use rust_glass::{Graphics, Options, WindowIcon};

/// The smallest main window, in points.
const MIN_SIZE: (f32, f32) = (1060.0, 640.0);

/// How the program starts itself as administrator, and does not try it again.
const ADMIN: &str = "--admin";

/// Compiled shaders, in the folder of the settings.
const SHADERS: &str = "Shaders";

fn icon(paths: &Paths) -> Option<WindowIcon> {
    let img = image::open(paths.assets().join("icon.png")).ok()?.into_rgba8();
    Some(WindowIcon { width: img.width(), height: img.height(), rgba: img.into_raw() })
}

/// The demo has data of its own but uses the installed texts and fonts.
fn demo_engine(language: &str) -> Result<Engine, String> {
    let home = Paths::portable();
    let base = demo::build(language).map_err(|e| e.to_string())?;
    for dir in ["Language", "Assets"] {
        flairx_core::fsx::copy_tree(&home.base.join(dir), &base.join(dir)).map_err(|e| e.to_string())?;
    }
    Ok(Engine::start(Paths { base }))
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map(String::as_str);
    if let Some(result) = update::take_over(&args, show_error) {
        return result;
    }
    #[cfg(windows)]
    if let (Some(platform::OPEN), Some(target)) = (arg(0), arg(1)) {
        return platform::open_here(target).map_err(|e| e.to_string());
    }
    let paths = Paths::portable();
    #[cfg(not(windows))]
    if arg(0) == Some(flairx_core::proton::WRAP) {
        // Steam shows no window for what goes wrong; this one is seen.
        return Err(flairx_core::proton::wrap(&paths, &args));
    }
    if arg(0) == Some("--bench") {
        let scale = arg(2).and_then(|s| s.parse().ok()).unwrap_or(1.0);
        return shot::bench(demo_engine("pl")?, arg(1).unwrap_or("library"), scale, arg(3));
    }
    if arg(0) == Some("--shot") {
        let engine = demo_engine(arg(3).unwrap_or("en"))?;
        return shot::take(engine, arg(1).unwrap_or("library"), arg(2).unwrap_or("shot.png"));
    }
    if arg(0) == Some("--overlay") {
        return overlay::run(paths);
    }
    // Started by the copy that is closing, which may take a moment.
    let wait = std::time::Duration::from_secs(if matches!(arg(0), Some("--wait" | ADMIN)) { 10 } else { 0 });

    let is_demo = arg(0) == Some("--demo");
    let request = if arg(0) == Some("--toggle-overlay") { Request::ToggleOverlay } else { Request::Show };
    let instance = if is_demo {
        None
    } else {
        let explained = |e| Lang::of(&paths).explain(&e);
        let instance = Instance::only(&paths, request, wait).map_err(explained)?;
        if instance.is_some() {
            update::move_in(&paths).map_err(explained)?;
        }
        match instance {
            // The new version waits for the lock.
            Some(_lock) if update::resume(&paths) => return Ok(()),
            // The other one waits for the lock.
            #[cfg(windows)]
            Some(_lock) if arg(0) != Some(ADMIN) && becomes_admin(&paths) => return Ok(()),
            Some(i) => Some(i),
            None => return Ok(()),
        }
    };
    let own: Settings = settings::load(&paths.settings("Settings.json"));
    let mut options = Options {
        title: "FlairX Mod Manager".into(),
        // The one that saves power is too slow for this much glass. The
        // overlay stays there, as the game needs the other one.
        low_power: !own.strong_graphics,
        min_size: Some(MIN_SIZE),
        // The bar over the pages is the title bar, and the window is glass.
        decorations: false,
        // The system would not tell of a change of its theme any more.
        title_bar_follows_theme: false,
        see_through: true,
        ..Default::default()
    };
    let graphics = Graphics::prepare(&options, Some(paths.settings(SHADERS)));
    let engine = if is_demo { demo_engine(arg(1).unwrap_or("en"))? } else { Engine::open(paths) };
    if !is_demo {
        engine.start_background();
    }
    let system = system::System::new(&engine);
    if let Some(i) = instance {
        let remote = system.remote();
        i.listen(move |r| remote.request(r));
        // Holds the lock until the program ends.
        std::mem::forget(i);
    }
    let s = engine.settings();
    // A guess in points; `System::window` puts it where it was.
    options.size = (s.window_width as f32, s.window_height as f32);
    options.icon = icon(engine.paths());
    rust_glass::run_with(graphics, options, shell::Shell::new(engine, system))
}

/// Starts the program as administrator if the settings ask for it. Windows
/// asks the user; when he says no it goes on without.
#[cfg(windows)]
fn becomes_admin(paths: &Paths) -> bool {
    let s: Settings = settings::load(&paths.settings("Settings.json"));
    s.wants_admin() && platform::lacks_admin() && platform::start_as_admin(ADMIN).unwrap_or(false)
}

fn show_error(text: &str) {
    rfd::MessageDialog::new().set_title("FlairX").set_description(text).set_level(rfd::MessageLevel::Error).show();
}

fn main() -> std::process::ExitCode {
    // The log has the details of a panic, and nobody sees the console.
    let result = std::panic::catch_unwind(run)
        .unwrap_or_else(|_| Err("FlairX stopped because of an error. See Settings/Application.log.".into()));
    match result {
        Ok(()) => {
            instance::end_soon();
            overlay_host::finish();
            #[cfg(windows)]
            flairx_core::platform::end_now();
            #[cfg(not(windows))]
            std::process::ExitCode::SUCCESS
        }
        Err(e) => {
            instance::stay();
            log::error!("{e}");
            show_error(&e);
            std::process::ExitCode::FAILURE
        }
    }
}
