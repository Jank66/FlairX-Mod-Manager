//! What differs between Windows and Linux. The rest of the engine and the
//! UI call only the functions here.

pub mod keys;
pub mod pad;
#[cfg(windows)]
pub mod tray;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as os;
#[cfg(not(windows))]
mod linux;
#[cfg(not(windows))]
use linux as os;

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::chord::{Chord, Pressed};
use crate::error::Result;
use crate::game::Game;

/// Moves a file or folder to the recycle bin.
pub fn trash(path: &Path) -> Result<()> {
    os::trash(path)
}

/// Opens a folder, file or web address with its default program.
pub fn open(target: &str) -> Result<()> {
    os::open(target)
}

/// Starts a program from its own folder.
#[cfg(windows)]
pub fn launch(program: &Path, args: &[&str]) -> Result<()> {
    os::launch(program, args)
}

/// Bytes that are free on the disk of `dir`, and all it has.
pub fn disk(dir: &Path) -> Option<(u64, u64)> {
    os::disk(dir)
}

/// Makes a file one with holes, so that writing to its middle does not first
/// fill all before that with zeros. Elsewhere files are like that anyway.
pub fn allow_holes(file: &std::fs::File) {
    os::allow_holes(file);
}

/// Presses F10, which makes XXMI read the mods again. Takes half a second.
/// False if no game runs, which only Linux has to know. `dir` is for a file
/// that Linux needs.
pub fn send_f10(dir: &Path) -> Result<bool> {
    os::send_f10(dir)
}

/// Presses a shortcut of a mod once, for `game` alone. Takes a moment.
pub fn press(dir: &Path, game: Game, chord: &Chord) -> Result<Pressed> {
    os::press(dir, game, chord)
}

/// Puts an authority where Windows, and the browsers there, look for those to
/// trust: for all users if this program may do that. False if the user said
/// no to Windows. `der` is the certificate.
#[cfg(windows)]
pub fn trust(der: &[u8]) -> Result<bool> {
    os::trust(der)
}

/// What this program is called with to open something for the user, see
/// [`open`].
pub const OPEN: &str = "--open";

/// This program could have the rights of an administrator, and has not.
pub fn lacks_admin() -> bool {
    #[cfg(windows)]
    return !os::is_admin();
    #[cfg(not(windows))]
    false
}

/// Opens something with the rights this process has.
#[cfg(windows)]
pub fn open_here(target: &str) -> Result<()> {
    os::open_here(target)
}

/// Starts this program once more, as administrator and with `args`. False if
/// the user said no to Windows.
#[cfg(windows)]
pub fn start_as_admin(args: &str) -> Result<bool> {
    os::start_as_admin(args)
}

/// Whether `game` runs. Only where the overlay waits for that.
#[cfg(windows)]
pub fn game_runs(game: Game) -> bool {
    os::game_runs(game)
}

/// Ends this process at once, without asking anything in it.
pub fn end_now() -> ! {
    os::end_now()
}

/// Lets `child` end with this process, however that ends.
pub fn tie(child: &std::process::Child) {
    os::tie(child);
}

/// A folder for this user alone that is empty again some day.
pub fn user_dir() -> Option<PathBuf> {
    os::user_dir()
}

/// Language of the system, such as `pl-PL`.
pub fn locale() -> String {
    os::locale()
}

/// The number of the key that types `c` in the layout in use, where the
/// system has such numbers.
pub fn key_of(c: char) -> Option<u16> {
    os::key_of(c)
}

pub fn screenshots_dir() -> PathBuf {
    os::screenshots_dir()
}

/// Keeps a console program from opening a window.
pub fn hide_console(command: &mut Command) {
    os::hide_console(command);
}

pub const HAS_TRAY: bool = cfg!(windows);
pub const HAS_ADMIN: bool = cfg!(windows);
pub const HAS_GLOBAL_KEYS: bool = cfg!(windows);
