//! FlairX engine.
//!
//! Everything the mod manager *does* lives here; nothing in this crate knows
//! what a window, a button or a colour is. A user interface holds an
//! [`Engine`], reads its state, calls methods for actions, and gets woken
//! through [`Engine::on_change`] when background work moves on. Any UI can be
//! swapped in on top.

pub mod archive;
pub mod backup;
pub mod chord;
pub mod d3dx;
pub mod engine;
pub mod error;
pub mod fsx;
pub mod game;
pub mod gamebanana;
pub mod hotkeys;
pub mod images;
pub mod importer;
pub mod inis;
pub mod install;
pub mod lang;
pub mod instance;
pub mod library;
pub mod logging;
pub mod modjson;
pub mod net;
pub mod pack;
pub mod platform;
pub mod presets;
#[cfg(not(windows))]
pub mod proton;
pub mod queue;
pub mod screenshots;
pub mod settings;
pub mod status_keeper;
pub mod update;

pub use engine::{Engine, Notice, NoticeKind};
pub use error::{Error, Result};
pub use game::Game;

/// Version shown to the user and compared against published releases.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
