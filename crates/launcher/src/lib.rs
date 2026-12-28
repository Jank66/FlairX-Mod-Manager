//! The last launcher. It has the names of the two programs of version 4, so
//! its updater and its old launcher lead here, and only starts the new program. That one moves everything out of `app` and then
//! deletes this one; see `crates/core/src/update/from_v4.rs`.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const NEW: &str = if cfg!(windows) { "FlairX-Mod-Manager.exe" } else { "FlairX-Mod-Manager" };

/// The new program, for this one in `dir` that is called with `args`.
fn find(dir: &Path, args: &[String]) -> Option<PathBuf> {
    // The updater of version 4 starts a copy of this from another folder and
    // says where the package is.
    let source = args.iter().position(|a| a == "--source").and_then(|i| args.get(i + 1)).map(Path::new);
    let places = if source.is_some() { [source, None] } else { [Some(dir), dir.parent()] };
    places.into_iter().flatten().map(|d| d.join(NEW)).find(|p| p.is_file())
}

/// Starts the new program with the same arguments and does not wait for it.
pub fn run() -> io::Result<()> {
    let me = std::env::current_exe()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = me.parent().unwrap_or(Path::new("."));
    let new = find(dir, &args).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{NEW} is missing")))?;
    // Not in `app` or in the folder of the update, which have to go.
    Command::new(&new).args(args).current_dir(new.parent().unwrap_or(dir)).spawn().map(drop)
}
