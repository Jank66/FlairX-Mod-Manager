//! From version 4, written in C#. That one had a launcher, and everything
//! else in `app`:
//!
//! ```text
//! FlairX Mod Manager Launcher.exe
//! app\FlairX Mod Manager.exe, hundreds of files of .NET
//! app\Settings, app\XXMI
//! ```
//!
//! The package for it has this version where it belongs, and a tiny program
//! (`crates/launcher`) under both of the old names, which only starts it:
//!
//! 1. The updater of version 4 starts the new launcher with `--apply-update`,
//!    and that starts this program from the unpacked package. [`install`]
//!    puts the new files beside the old ones, which changes nothing yet, then
//!    the tiny program in the place of both old ones.
//! 2. From here on every start leads to this program. [`move_in`] brings
//!    settings and mods up from `app`. All of that is renaming, so it takes
//!    no time and no space, and what was interrupted goes on where it was.
//! 3. [`clean_up`] removes what is left of version 4, the launcher too.
//!
//! Unpacking the package over an old folder starts at step 2.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::swap::{EXE, MANIFEST, patient, shipped};
use crate::error::{Error, IoContext, Result};
use crate::fsx;
use crate::logging::Logger;

/// The archive version 4 updates from.
pub const PACKAGE: &str = "FlairX Mod Manager.zip";
pub const LAUNCHER: &str = "FlairX Mod Manager Launcher.exe";
pub const PROGRAM: &str = "FlairX Mod Manager.exe";

/// Does what the updater of version 4 is asked to do. `args` are the ones it
/// gets: `--source DIR --target DIR --wait-pid N [--clear-settings]`.
pub fn install(args: &[String]) -> Result<()> {
    let folder = |name: &str| {
        let dir = value(args, name).map(PathBuf::from).filter(|p| p.is_dir());
        dir.ok_or_else(|| Error::msg(format!("{name}: no such folder")))
    };
    let (source, root) = (folder("--source")?, folder("--target")?);
    let old = root.join("app");
    wait_for_end(&old)?;

    let mut files = shipped(&source);
    files.push(EXE.into());
    files.push(MANIFEST.into());
    let launchers = [(source.join("app").join(PROGRAM), old.join(PROGRAM)), (source.join(LAUNCHER), root.join(LAUNCHER))];
    let all = files.iter().map(|f| source.join(f)).chain(launchers.iter().map(|l| l.0.clone()));
    if let Some(missing) = all.into_iter().find(|f| !f.is_file()) {
        return Err(Error::msg(format!("the package is not complete: {}", missing.display())));
    }
    for name in &files {
        let to = root.join(name);
        let dir = to.parent().unwrap_or(&root);
        fs::create_dir_all(dir).map_err(|e| Error::writing(dir, e))?;
        put(&source.join(name), &to)?;
    }
    // Now version 4 is over.
    for (from, to) in launchers {
        put(&from, &to)?;
    }
    let settings = old.join("Settings");
    if args.iter().any(|a| a == "--clear-settings") && settings.exists() {
        patient(|| fs::remove_dir_all(&settings)).at(settings)?;
    }
    Ok(())
}

/// The name of `file` while it is copied.
fn part(file: &Path) -> PathBuf {
    file.with_file_name(format!("{}.new", fsx::name_of(file)))
}

/// Copies a file so that there is always a whole one under its name.
fn put(from: &Path, to: &Path) -> Result<()> {
    let part = part(to);
    let copy = || {
        fs::copy(from, &part)?;
        fs::OpenOptions::new().write(true).open(&part)?.sync_all()
    };
    patient(copy).map_err(|e| Error::writing(to.parent().unwrap_or(to), e))?;
    patient(|| fs::rename(&part, to)).map_err(|_| {
        let _ = fs::remove_file(&part);
        Error::Locked(fsx::name_of(to))
    })
}

pub fn value<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(String::as_str)
}

/// A program that runs cannot be written to.
fn wait_for_end(old: &Path) -> Result<()> {
    let program = old.join(PROGRAM);
    let is_free = || match fs::OpenOptions::new().append(true).open(&program) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    };
    // It may have work to finish.
    (0..3).find_map(|_| patient(is_free).ok()).ok_or_else(|| Error::Locked(PROGRAM.into()))
}

/// The folder `app` of a version 4 in `root` that is not cleaned up yet.
fn old_folder(root: &Path) -> Option<PathBuf> {
    let old = root.join("app");
    old.join(PROGRAM).is_file().then_some(old)
}

/// Brings settings and mods from the folder `app` to where this version has
/// them. Does nothing without a version 4. Only for the copy that holds
/// the instance lock, before anything is read from the settings.
pub fn move_in(root: &Path) -> Result<()> {
    let Some(old) = old_folder(root) else { return Ok(()) };
    wait_for_end(&old)?;
    // Copies that were not finished.
    let names = shipped(root).into_iter().chain([EXE, MANIFEST, LAUNCHER].map(str::to_owned));
    for file in names.map(|n| root.join(n)).chain([old.join(PROGRAM)]) {
        let _ = fs::remove_file(part(&file));
    }
    // The mods first: only they can be in use, by the game or by XXMI, and
    // then all stays as it is.
    merge(&old.join("XXMI"), &root.join("XXMI"))?;
    let settings = old.join("Settings");
    for from in fsx::subdirs(&settings).into_iter().chain(fsx::files(&settings)).filter(|f| !is_old_setting(f)) {
        let to = root.join("Settings");
        fs::create_dir_all(&to).at(&to)?;
        merge(&from, &to.join(fsx::name_of(&from)))?;
    }
    // Its place is there now.
    Logger::install(&root.join("Settings").join("Application.log"));
    correct_paths(root);
    log::info!("moved in from version 4");
    Ok(())
}

/// Renames `from` to `to`. Where there is a folder already, that gets what it
/// does not have; the rest stays where it was, so nothing is ever lost.
fn merge(from: &Path, to: &Path) -> Result<()> {
    if !from.exists() {
        return Ok(());
    }
    if !to.exists() {
        return patient(|| fs::rename(from, to)).map_err(|_| Error::Locked(fsx::name_of(from)));
    }
    if from.is_dir() && to.is_dir() {
        let entries = fs::read_dir(from).at(from)?.flatten().map(|e| e.path());
        for entry in entries.collect::<Vec<_>>() {
            merge(&entry, &to.join(fsx::name_of(&entry)))?;
        }
        let _ = fs::remove_dir(from);
    } else {
        log::warn!("{} stays, as there is another one", from.display());
    }
    Ok(())
}

/// Whether only version 4 has a use for this file or folder of its settings:
/// logs, lists of mods, half written copies and the like.
fn is_old_setting(path: &Path) -> bool {
    let name = fsx::name_of(path).to_lowercase();
    if path.is_dir() {
        return name == "functions" || name.starts_with("temp");
    }
    let used = ["settings.json", "favorites.json", "mod_importer_aliases.json"];
    !used.contains(&name.strip_suffix(".bak").unwrap_or(&name))
}

/// Whether version 4 brought this file, by its kind: nothing of the user is
/// called like that.
fn is_program_file(file: &Path) -> bool {
    let name = fsx::name_of(file).to_lowercase();
    let ends = [".dll", ".winmd", ".pri", ".mui", ".xbf", ".pdb", ".deps.json", ".runtimeconfig.json", ".lic"];
    let names = ["createdump.exe", "restartagent.exe"];
    ends.iter().any(|end| name.ends_with(end)) || names.contains(&&*name) || fsx::eq_ci(&name, PROGRAM)
}

fn is_program_folder(dir: &Path) -> bool {
    let name = fsx::name_of(dir).to_lowercase();
    if ["settings", "xxmi"].contains(&&*name) {
        return false;
    }
    if ["assets", "language", "microsoft.ui.xaml"].contains(&&*name) || fsx::eq_ci(&name, &format!("{PROGRAM}.WebView2")) {
        return true;
    }
    let files = walkdir::WalkDir::new(dir).into_iter().flatten().filter(|e| !e.file_type().is_dir());
    files.into_iter().all(|e| is_program_file(e.path()))
}

/// Writes the new places into the settings, and into those of the XXMI
/// Launcher. One that cannot be corrected is not worth failing for.
fn correct_paths(root: &Path) {
    let settings = fsx::files(&root.join("Settings")).into_iter();
    let settings = settings.filter(|f| [".json", ".json.bak"].iter().any(|e| fsx::name_of(f).to_lowercase().ends_with(e)));
    for file in settings.chain([root.join("XXMI").join("XXMI Launcher Config.json")]) {
        let json = fsx::read_text(&file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
        let Some(mut json) = json else { continue };
        let mut changed = correct(&mut json, &root.to_string_lossy());
        for key in ["XXMIRootDirectory", "StatusKeeperD3dxUserIniPath", "ScreenshotCaptureDirectory"] {
            changed |= json.get_mut(key).is_some_and(one_up);
        }
        let own = json.get_mut("GameXXMIRootPaths").and_then(Value::as_object_mut);
        for path in own.into_iter().flat_map(|m| m.values_mut()) {
            changed |= one_up(path);
        }
        if changed && let Ok(text) = serde_json::to_string_pretty(&json) {
            let saved = fsx::write_atomic(&file, text);
            saved.unwrap_or_else(|e| log::warn!("the paths in {} are the old ones: {e}", file.display()));
        }
    }
}

/// Changes all paths into `app` in it. True if there was one.
fn correct(json: &mut Value, root: &str) -> bool {
    match json {
        Value::String(s) => match moved(s, root) {
            Some(new) => {
                *s = new;
                true
            }
            None => false,
        },
        Value::Array(list) => list.iter_mut().fold(false, |c, v| correct(v, root) | c),
        Value::Object(map) => map.values_mut().fold(false, |c, v| correct(v, root) | c),
        _ => false,
    }
}

/// A path beside `app` was `..\Name` and is `.\Name` now.
fn one_up(path: &mut Value) -> bool {
    let new = path.as_str().and_then(|p| p.strip_prefix(r"..\").or(p.strip_prefix("../")));
    let new = new.map(|p| if p.starts_with("..") { p.to_owned() } else { format!(r".\{p}") });
    new.map(|n| *path = n.into()).is_some()
}

/// Where `path` is now, if it was in the `app` of `root`. A portable drive
/// may have had another letter when it was written.
fn moved(path: &str, root: &str) -> Option<String> {
    let plain = |s: &str| s.replace('/', r"\").to_lowercase();
    let root = root.trim_end_matches(['\\', '/']);
    let old = format!(r"{root}\app");
    let (start, rest) = (path.get(..old.len())?, path.get(old.len()..)?);
    if !rest.is_empty() && !rest.starts_with(['\\', '/']) {
        return None;
    }
    let (start, old) = (plain(start), plain(&old));
    let no_letter = |s: &str| s.get(1..).filter(|s| s.starts_with(':')).map(str::to_owned);
    let other_drive = no_letter(&start).is_some_and(|s| Some(s) == no_letter(&old)) && !Path::new(path).exists();
    (start == old || other_drive).then(|| format!("{root}{rest}"))
}

/// Removes what is left of version 4 once settings and mods are out of it.
/// Something that it did not bring stays in `app`.
pub fn clean_up(root: &Path) {
    let Some(old) = old_folder(root) else {
        // Killed right after the last step below.
        let _ = fs::remove_file(root.join(LAUNCHER));
        return;
    };
    // Windows blocks files that a browser brought.
    #[cfg(windows)]
    for name in shipped(root).iter().map(String::as_str).chain([EXE, MANIFEST]) {
        let _ = fs::remove_file(root.join(format!("{name}:Zone.Identifier")));
    }
    let settings = old.join("Settings");
    let folders = fsx::subdirs(&old).into_iter().filter(|d| is_program_folder(d));
    for dir in folders.chain(fsx::subdirs(&settings).into_iter().filter(|d| is_old_setting(d))) {
        let _ = patient(|| fs::remove_dir_all(&dir));
    }
    for file in fsx::files(&settings).iter().filter(|f| is_old_setting(f)) {
        let _ = patient(|| fs::remove_file(file));
    }
    let _ = fs::remove_dir(settings);
    for file in fsx::files(&old).iter().filter(|f| is_program_file(f) && !fsx::eq_ci(&fsx::name_of(f), PROGRAM)) {
        let _ = patient(|| fs::remove_file(file));
    }
    // Its updater may still be ending. It used the second place where it
    // could not write to the first one.
    let local = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join("FlairX-Mod-Manager"));
    let own = local.iter().flat_map(|d| [d.join("Temp"), d.join("Update")]);
    for dir in own.chain([root.join(".fxmm-update")]) {
        let _ = patient(|| if dir.exists() { fs::remove_dir_all(&dir) } else { Ok(()) });
    }
    local.map(fs::remove_dir);
    // Last, as they say that there is something to do.
    let _ = patient(|| fs::remove_file(old.join(PROGRAM)));
    let _ = fs::remove_dir(&old);
    let _ = patient(|| fs::remove_file(root.join(LAUNCHER)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const ROOT: &str = r"D:\Gry\FlairX ąę";

    #[test]
    fn paths_follow_the_move() {
        for (old, new) in [
            (r"D:\Gry\FlairX ąę\app\XXMI", Some(r"D:\Gry\FlairX ąę\XXMI")),
            (r"d:/gry/flairx ĄĘ/APP/XXMI/ZZMI", Some(r"D:\Gry\FlairX ąę/XXMI/ZZMI")),
            (r"E:\Gry\FlairX ąę\app\XXMI", Some(r"D:\Gry\FlairX ąę\XXMI")),
            (r"D:\Gry\FlairX ąę\app", Some(ROOT)),
            (r"D:\Gry\FlairX ąę\apps\XXMI", None),
            (r"D:\Gry\Other\app\XXMI", None),
            (r".\XXMI", None),
            ("ążź", None),
        ] {
            assert_eq!(moved(old, ROOT).as_deref(), new, "{old}");
        }
    }

    #[test]
    fn settings_get_the_new_places() {
        let mut json = json!({ "a": [r"D:\Gry\FlairX ąę\app\x", 1], "b": { "c": "app" } });
        assert!(correct(&mut json, ROOT));
        assert_eq!(json, json!({ "a": [r"D:\Gry\FlairX ąę\x", 1], "b": { "c": "app" } }));
        assert!(!correct(&mut json, ROOT));
        for (old, new) in [(r"..\XXMI", r".\XXMI"), (r"..\..\XXMI", r"..\XXMI"), (r".\XXMI", r".\XXMI"), ("", "")] {
            let mut path = json!(old);
            assert_eq!(one_up(&mut path), old != new);
            assert_eq!(path, new);
        }
    }

    #[test]
    fn nothing_is_lost_where_both_have_it() {
        let t = tempfile::tempdir().unwrap();
        let at = |f: &str| t.path().join(f);
        for (f, text) in [("a/both", "a"), ("a/dir/only a", "a"), ("b/both", "b"), ("b/dir/only b", "b")] {
            fsx::write_atomic(&at(f), text).unwrap();
        }
        merge(&at("a"), &at("b")).unwrap();
        let read = |f: &str| fs::read_to_string(at(f)).unwrap();
        assert_eq!((read("a/both"), read("b/both"), read("b/dir/only a")), ("a".into(), "b".into(), "a".into()));
        assert!(at("b/dir/only b").is_file() && !at("a/dir").exists());
    }
}
