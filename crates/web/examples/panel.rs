//! Runs the panel without the window, to work on its page:
//! `cargo run -p flairx-web --example panel -- FOLDER`, with the folder of a
//! FlairX. The one of `FlairX-Mod-Manager --demo` is `flairx-demo` in the
//! folder for temporary files.

use std::time::Duration;

use flairx_core::Engine;
use flairx_core::settings::Paths;
use flairx_web::{PORT, Panel};

fn main() {
    let base = std::env::args_os().nth(1).expect("the folder of a FlairX").into();
    let panel = Panel::new(Engine::start(Paths { base }));
    panel.configure(true, PORT.into(), "");
    loop {
        std::thread::sleep(Duration::from_secs(1));
        println!("{:?}, code {}", panel.status(), panel.code().digits);
        std::thread::sleep(Duration::from_secs(20));
    }
}
