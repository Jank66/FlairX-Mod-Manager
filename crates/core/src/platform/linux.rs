use std::ffi::{OsStr, OsString};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::error::{Error, IoContext, Result};
use crate::fsx;
use crate::game::Game;
use crate::chord::{Chord, Pressed};

/// The program of Windows that presses keys, F10 without a choice, made from `f10/f10.c`.
const F10: &[u8] = include_bytes!("f10/f10.exe");

pub fn trash(path: &Path) -> Result<()> {
    trash::delete(path).map_err(|e| Error::msg(format!("{}: {e}", path.display())))
}

/// Starts a program and forgets it, without leaving a zombie behind.
fn spawn(mut command: Command) -> std::io::Result<()> {
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

pub fn open(target: &str) -> Result<()> {
    let mut c = Command::new("xdg-open");
    c.arg(target);
    spawn(c).at(target)
}

pub fn send_f10(dir: &Path) -> Result<bool> {
    let Some(game) = running_game(&Game::ALL) else { return Ok(false) };
    press_in(dir, &game, &[]).map(|()| true)
}

pub fn press(dir: &Path, game: Game, chord: &Chord) -> Result<Pressed> {
    let Some(game) = running_game(&[game]) else { return Ok(Pressed::NoGame) };
    press_in(dir, &game, chord.codes()).map(|()| Pressed::Sent)
}

/// Presses the keys from inside of the Wine the game runs in: it is the one
/// way that works on every desktop, with the game in front or not. No other
/// program of Linux can get them.
fn press_in(dir: &Path, game: &Running, codes: &[u16]) -> Result<()> {
    let program = dir.join("f10.exe");
    if std::fs::read(&program).ok().as_deref() != Some(F10) {
        fsx::write_atomic(&program, F10)?;
    }
    let mut command = Command::new(&game.wine);
    // The same prefix and the same way to talk to its server.
    command.arg(&program).args(codes.iter().map(|c| format!("{c:X}")));
    command.current_dir(dir).env_clear().envs(game.env.iter().map(|(k, v)| (k, v))).env("WINEDEBUG", "-all");
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = command.spawn().at(&game.wine)?;
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        match child.try_wait().at(&game.wine)? {
            Some(status) if status.success() => return Ok(()),
            Some(status) => return Err(Error::msg(format!("the key could not be sent: {status}"))),
            None if Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Error::msg("the key could not be sent: Wine does not answer"));
            }
        }
    }
}

struct Running {
    wine: PathBuf,
    env: Vec<(OsString, OsString)>,
}

/// One of `games` that runs now, with the Wine it runs in.
fn running_game(games: &[Game]) -> Option<Running> {
    let processes = std::fs::read_dir("/proc").ok()?.flatten();
    processes.filter(|p| p.file_name().as_bytes().iter().all(u8::is_ascii_digit)).find_map(|p| {
        let dir = p.path();
        let command = std::fs::read(dir.join("cmdline")).ok()?;
        let is_game = |arg: &[u8]| {
            let name = arg.rsplit(|b| matches!(b, b'/' | b'\\')).next().unwrap_or(arg);
            let name = String::from_utf8_lossy(name);
            games.iter().any(|g| g.is_program(&name))
        };
        if !command.split(|b| *b == 0).any(is_game) {
            return None;
        }
        // Not Steam or a script, which have the name in their arguments too.
        let wine = loader(&std::fs::read_link(dir.join("exe")).ok()?)?;
        let env = std::fs::read(dir.join("environ")).ok()?;
        wine.is_file().then(|| Running { wine, env: variables(&env) })
    })
}

/// The program that starts others in the same Wine.
fn loader(exe: &Path) -> Option<PathBuf> {
    let name = exe.file_name()?.to_str()?;
    name.starts_with("wine").then(|| exe.with_file_name(name.trim_end_matches("-preloader")))
}

/// The environment of a process, without the overlay of Steam: that is for
/// the game alone.
fn variables(environ: &[u8]) -> Vec<(OsString, OsString)> {
    let own = |v: &[u8]| OsString::from_vec(v.to_vec());
    environ
        .split(|b| *b == 0)
        .filter_map(|v| {
            let at = v.iter().position(|b| *b == b'=').filter(|at| *at > 0)?;
            Some((own(&v[..at]), own(&v[at + 1..])))
        })
        .filter(|(name, _)| name != OsStr::new("LD_PRELOAD"))
        .collect()
}

pub fn locale() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .find(|v| !v.is_empty() && v != "C" && v != "POSIX")
        .unwrap_or_else(|| "en".into())
}

pub fn end_now() -> ! {
    // Not `exit`, which runs what others left to do at the end.
    let _ = rustix::process::kill_process(rustix::process::getpid(), rustix::process::Signal::KILL);
    std::process::abort()
}

/// The overlay sees the end of its input, and it has no driver that hangs.
pub fn tie(_: &std::process::Child) {}

pub fn user_dir() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|d| d.is_dir())
}

pub fn key_of(_: char) -> Option<u16> {
    None
}

pub fn screenshots_dir() -> PathBuf {
    let pictures = PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Pictures");
    let own = pictures.join("Screenshots");
    if own.is_dir() { own } else { pictures }
}

pub fn hide_console(_: &mut Command) {}

pub fn allow_holes(_: &std::fs::File) {}

pub fn disk(dir: &Path) -> Option<(u64, u64)> {
    let s = rustix::fs::statvfs(dir).ok()?;
    Some((s.f_bavail * s.f_frsize, s.f_blocks * s.f_frsize))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_wine_of_a_game() {
        let wine = |exe: &str| loader(Path::new(exe)).map(|p| p.to_string_lossy().into_owned());
        assert_eq!(wine("/p/files/bin/wine64-preloader").as_deref(), Some("/p/files/bin/wine64"));
        assert_eq!(wine("/usr/lib/wine/wine64").as_deref(), Some("/usr/lib/wine/wine64"));
        assert_eq!(wine("/usr/bin/python3.12"), None);
        let env = variables(b"WINEPREFIX=/a=b\0LD_PRELOAD=x.so\0=odd\0\0");
        assert_eq!(env, [(OsString::from("WINEPREFIX"), OsString::from("/a=b"))]);
    }
}
