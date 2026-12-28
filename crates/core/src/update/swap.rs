//! How a new version takes the place of the old one, so that the program
//! still starts when it is killed at any moment:
//!
//! 1. Everything is unpacked to `.fxmm-update/work-...`, written to the disk and
//!    tried. Until here nothing of the program has changed.
//! 2. The folder is renamed to `.fxmm-update/ready`. From here on the update
//!    is sure to happen: every start of the program goes on with it.
//! 3. The new program is started from there. It waits for the old one to end
//!    and moves its files over the old ones, itself last. Each move replaces
//!    a file in one step, and what has been moved is no longer in `ready`.
//! 4. Files that only the old version had go, then the folder.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::error::{Error, IoContext, Result};
use crate::instance::{Instance, Request};
use crate::settings::Paths;
use crate::{APP_VERSION, fsx, platform};

/// The name of the program in a package. The user may call it as he likes.
pub const EXE: &str = if cfg!(windows) { "FlairX-Mod-Manager.exe" } else { "FlairX-Mod-Manager" };
/// Lists what a package brought, one path per line.
pub const MANIFEST: &str = "Assets/files.txt";
const FOLDER: &str = ".fxmm-update";
const VERSION: &str = "version";
/// Marks an update that a start of the program has tried to finish before.
const TRIED: &str = "tried";
/// Virus scanners and closing programs hold files for a moment.
const PATIENCE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 20 });

pub fn patient<T>(mut f: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let until = Instant::now() + PATIENCE;
    loop {
        match f() {
            Err(e) if e.kind() != ErrorKind::NotFound && Instant::now() < until => {
                std::thread::sleep(Duration::from_millis(100));
            }
            result => return result,
        }
    }
}

fn ready(base: &Path) -> PathBuf {
    base.join(FOLDER).join("ready")
}

/// What a package in `dir` brought. Whatever the list says, nothing outside
/// of the program and nothing of the user is in it.
pub fn shipped(dir: &Path) -> Vec<String> {
    let list = fs::read_to_string(dir.join(MANIFEST)).unwrap_or_default();
    let is_ours = |l: &&str| {
        let mut parts = Path::new(l).components();
        let top = parts.next().map(|p| p.as_os_str().to_string_lossy().to_lowercase()).unwrap_or_default();
        !["", "settings", "xxmi", FOLDER].contains(&&*top)
            && Path::new(l).components().all(|p| matches!(p, Component::Normal(_)))
    };
    list.lines().map(str::trim).filter(is_ours).map(str::to_owned).collect()
}

/// The folder an update is prepared in. It is gone after a failure.
pub struct Stage<'a> {
    base: &'a Path,
    pub dir: PathBuf,
}

impl<'a> Stage<'a> {
    /// Fails at once where the program cannot be replaced.
    pub fn new(base: &'a Path, exe: &Path) -> Result<Self> {
        // Something of an earlier try may still be in use, so each has its own.
        let stage = Self { base, dir: base.join(FOLDER).join(format!("work-{}", fsx::unique())) };
        let (folder, ready) = (base.join(FOLDER), ready(base));
        if fs::remove_dir_all(folder).is_err() && ready.exists() {
            patient(|| fs::remove_dir_all(&ready)).at(ready)?;
        }
        fs::create_dir_all(&stage.dir).map_err(|e| Error::writing(base, e))?;
        let beside = exe.with_file_name(format!("{FOLDER}-{}", fsx::unique()));
        fs::write(&beside, "").map_err(|e| Error::writing(exe.parent().unwrap_or(base), e))?;
        let _ = fs::remove_file(beside);
        Ok(stage)
    }

    /// Takes the unpacked `package` if it is complete and runs here.
    pub fn commit(self, package: &Path, version: &str) -> Result<()> {
        let files = shipped(package);
        let missing = files.iter().map(String::as_str).chain([EXE]).find(|f| !package.join(f).is_file());
        if files.is_empty() || missing.is_some() {
            return Err(Error::msg(format!("the package is not complete: {}", missing.unwrap_or(MANIFEST))));
        }
        let exe = package.join(EXE);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).at(&exe)?;
        }
        let said = try_out(&exe)?;
        if said != version {
            return Err(Error::msg(format!("the package has version \"{said}\" instead of {version}")));
        }
        fs::write(package.join(VERSION), version).at(package)?;
        // A power cut must not leave empty files under the final names.
        for file in walkdir::WalkDir::new(package).into_iter().flatten().filter(|e| e.file_type().is_file()) {
            patient(|| fs::OpenOptions::new().write(true).open(file.path())?.sync_all()).at(file.path())?;
        }
        let ready = ready(self.base);
        patient(|| fs::rename(package, &ready)).at(ready)?;
        std::mem::forget(self);
        Ok(())
    }
}

impl Drop for Stage<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.base.join(FOLDER));
    }
}

/// The version a program says it has, which shows that it runs here.
fn try_out(exe: &Path) -> Result<String> {
    let mut command = Command::new(exe);
    command.arg("--version").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    platform::hide_console(&mut command);
    let does_not_run = |e: String| Error::msg(format!("the new version does not run here: {e}"));
    let mut child = patient(|| command.spawn()).map_err(|e| does_not_run(e.to_string()))?;
    let until = Instant::now() + Duration::from_secs(30);
    while child.try_wait().at(exe)?.is_none() {
        if Instant::now() > until {
            let _ = child.kill();
            let _ = child.wait();
            return Err(does_not_run("no answer".into()));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let out = child.wait_with_output().at(exe)?;
    if !out.status.success() {
        return Err(does_not_run(out.status.to_string()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Starts the program `exe`, which waits for this one to end.
pub fn start(exe: &Path, base: &Path) -> Result<()> {
    Command::new(exe).arg("--wait").current_dir(base).spawn().map(drop).at(exe)
}

/// Lets the prepared version replace `exe`. This program has to end now.
pub fn start_staged(base: &Path, exe: &Path) -> Result<()> {
    let new = ready(base).join(EXE);
    Command::new(&new).arg("--finish-update").args([base, exe]).current_dir(base).spawn().map(drop).at(new)
}

/// Goes on with an update that was interrupted. True if this program has to
/// end for that. It holds the instance lock.
pub fn resume(base: &Path, exe: &Path) -> bool {
    let ready = ready(base);
    if !ready.join(EXE).is_file() {
        // The program is the new one already.
        if ready.is_dir() && let Err(e) = complete(base) {
            log::warn!("update: {e}");
        }
        return false;
    }
    let version = fs::read_to_string(ready.join(VERSION)).unwrap_or_default();
    let started = !ready.join(TRIED).exists()
        && !version.is_empty()
        && !super::is_newer(&version, APP_VERSION)
        && fs::write(ready.join(TRIED), "").is_ok()
        && start_staged(base, exe).inspect_err(|e| log::error!("update: {e}")).is_ok();
    if !started {
        log::warn!("the update to {version} is given up");
        discard(base);
    }
    started
}

/// Gives up an update. What was not replaced stays as it is.
pub fn discard(base: &Path) {
    // Without its version it is not taken up again, even if the rest is in
    // use and cannot be removed yet.
    let _ = fs::remove_file(ready(base).join(VERSION));
    let _ = fs::remove_dir_all(base.join(FOLDER));
}

/// Moves of the files, in this order.
fn moves(base: &Path, exe: &Path) -> Vec<(PathBuf, PathBuf)> {
    let ready = ready(base);
    let files = shipped(&ready).into_iter().filter(|f| f != MANIFEST);
    let files = files.map(|f| (ready.join(&f), base.join(f)));
    files.chain([(ready.join(EXE), exe.into())]).collect()
}

/// The new version puts itself in the place of `exe`. False if another copy
/// of the program does not end: then its next start goes on with this.
pub fn finish(base: &Path, exe: &Path) -> Result<bool> {
    let wait = Duration::from_secs(if cfg!(test) { 1 } else { 60 });
    let Some(_lock) = Instance::acquire(&Paths { base: base.into() }, Request::Show, wait)? else {
        return Ok(false);
    };
    // The one file that may be in use for long, before anything is changed.
    if cfg!(windows) && exe.is_file() {
        patient(|| fs::OpenOptions::new().append(true).open(exe)).map_err(|_| Error::Locked(fsx::name_of(exe)))?;
    }
    for (from, to) in moves(base, exe) {
        if !from.exists() {
            continue;
        }
        if let Some(dir) = to.parent() {
            fs::create_dir_all(dir).at(dir)?;
        }
        patient(|| fs::rename(&from, &to)).map_err(|e| {
            if to == exe { Error::Locked(fsx::name_of(exe)) } else { Error::Io { path: to.clone(), source: e } }
        })?;
    }
    if let Err(e) = complete(base) {
        // Only leftovers; the next start tries again.
        log::warn!("update: {e}");
    }
    Ok(true)
}

/// Removes what the new version has no use for.
fn complete(base: &Path) -> Result<()> {
    let ready = ready(base);
    if ready.join(MANIFEST).is_file() {
        let new: Vec<String> = shipped(&ready).iter().map(|f| f.to_lowercase()).collect();
        for old in shipped(base).iter().filter(|f| !new.contains(&f.to_lowercase())) {
            let path = base.join(old);
            if path.is_file() {
                patient(|| fs::remove_file(&path)).at(&path)?;
            }
            // Fails for a folder that still has something in it.
            let folders = path.ancestors().skip(1).take_while(|d| *d != base);
            folders.take_while(|d| fs::remove_dir(d).is_ok()).for_each(drop);
        }
        let list = base.join(MANIFEST);
        patient(|| fs::rename(ready.join(MANIFEST), &list)).at(list)?;
    }
    let folder = base.join(FOLDER);
    fs::remove_dir_all(&folder).at(folder)
}

/// Removes an update that was not finished preparing.
pub fn clean_up(base: &Path) {
    let folder = base.join(FOLDER);
    if folder.exists() && !ready(base).exists() {
        let _ = fs::remove_dir_all(folder);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, files: &[(&str, &str)]) {
        for (f, text) in files {
            fsx::write_atomic(&root.join(f), text).unwrap();
        }
    }

    fn tree(root: &Path) -> Vec<(String, String)> {
        let files = walkdir::WalkDir::new(root).sort_by_file_name().into_iter().flatten();
        let files = files.filter(|e| e.file_type().is_file() && e.file_name() != "instance.lock");
        files
            .map(|e| {
                let name = e.path().strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
                (name, fs::read_to_string(e.path()).unwrap())
            })
            .collect()
    }

    /// An installed version 1, with files of the user, and version 2 ready.
    fn installed(base: &Path) -> PathBuf {
        let list = "Assets/files.txt\nAssets/a\nAssets/Old/b\nAssets/gone\nLanguage/en.json\n../outside\nSettings/x";
        write(base, &[
            ("Renamed.exe", "1"),
            ("Assets/a", "1"),
            ("Assets/Old/b", "1"),
            ("Assets/gone", "1"),
            ("Assets/mine", "mine"),
            (MANIFEST, list),
            ("Language/en.json", "1"),
            ("Language/mine.json", "mine"),
            ("Settings/x", "mine"),
        ]);
        write(&ready(base), &[
            (EXE, "2"),
            (VERSION, "99"),
            ("Assets/a", "2"),
            ("Assets/New/c", "2"),
            ("Language/en.json", "2"),
            (MANIFEST, "Assets/New/c\nAssets/a\nAssets/files.txt\nLanguage/en.json"),
        ]);
        base.join("Renamed.exe")
    }

    const DONE: [(&str, &str); 8] = [
        ("Assets/New/c", "2"),
        ("Assets/a", "2"),
        (MANIFEST, "Assets/New/c\nAssets/a\nAssets/files.txt\nLanguage/en.json"),
        ("Assets/mine", "mine"),
        ("Language/en.json", "2"),
        ("Language/mine.json", "mine"),
        ("Renamed.exe", "2"),
        ("Settings/x", "mine"),
    ];

    #[test]
    fn goes_on_after_every_step() {
        let steps = {
            let t = tempfile::tempdir().unwrap();
            let exe = installed(t.path());
            moves(t.path(), &exe).len()
        };
        for killed_after in 0..=steps {
            let t = tempfile::tempdir().unwrap();
            let (base, exe) = (t.path(), installed(t.path()));
            write(base.parent().unwrap(), &[]);
            for (from, to) in moves(base, &exe).into_iter().take(killed_after) {
                fs::create_dir_all(to.parent().unwrap()).unwrap();
                fs::rename(from, to).unwrap();
                assert!(exe.is_file(), "there is always a program to start");
            }
            if killed_after == steps {
                assert!(!resume(base, &exe));
            } else {
                assert!(finish(base, &exe).unwrap());
            }
            let done = tree(base);
            assert_eq!(done.iter().map(|(a, b)| (&**a, &**b)).collect::<Vec<_>>(), DONE, "{killed_after}");
            assert!(!base.join("Assets/Old").exists() && !base.join(FOLDER).exists());
            // Once more changes nothing.
            assert!(finish(base, &exe).unwrap() && !resume(base, &exe));
            assert_eq!(tree(base), done);
        }
    }

    #[test]
    fn gives_up_what_does_not_work() {
        let t = tempfile::tempdir().unwrap();
        let (base, exe) = (t.path(), installed(t.path()));
        // The new "program" is a text. The old one goes on.
        assert!(!resume(base, &exe));
        assert!(!ready(base).exists() && fs::read_to_string(&exe).unwrap() == "1");
        // Tried before, and older than what runs.
        for (name, text) in [(TRIED, ""), (VERSION, "1.0")] {
            installed(base);
            write(&ready(base), &[(name, text)]);
            assert!(!resume(base, &exe) && !base.join(FOLDER).exists());
        }
        // Another copy runs.
        installed(base);
        let _other = Instance::acquire(&Paths { base: base.into() }, Request::Show, Duration::ZERO).unwrap().unwrap();
        assert!(!finish(base, &exe).unwrap() && ready(base).join(EXE).is_file());
    }

    #[test]
    fn takes_only_a_complete_package() {
        let t = tempfile::tempdir().unwrap();
        let (base, package) = (t.path(), t.path().join("p"));
        let commit = || Stage::new(base, &base.join("x")).unwrap().commit(&package, "2").unwrap_err().to_string();
        write(&package, &[(EXE, "2"), ("Assets/a", "2")]);
        assert!(commit().ends_with(MANIFEST));
        write(&package, &[(MANIFEST, "Assets/a\nAssets/b")]);
        assert!(commit().ends_with("Assets/b"));
        write(&package, &[("Assets/b", "2")]);
        assert!(commit().contains("does not run"));
        assert!(!base.join(FOLDER).exists());
    }
}
