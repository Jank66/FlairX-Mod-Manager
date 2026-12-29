//! File helpers shared by the engine: atomic writes, guarded names, staged
//! directory moves.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use crate::error::{Error, IoContext, Result};

/// A name no other call in this process or an earlier one produced.
pub fn unique() -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    let t = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{t:x}{:x}", N.fetch_add(1, Ordering::Relaxed))
}

/// Reads UTF-8 text, dropping a byte order mark and replacing invalid bytes.
pub fn read_text(path: &Path) -> Result<String> {
    let bytes = fs::read(path).at(path)?;
    let text = String::from_utf8_lossy(&bytes);
    Ok(text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned())
}

/// Writes next to the target and renames over it, so an interrupted write
/// never leaves half a file.
pub fn write_atomic(path: &Path, content: impl AsRef<[u8]>) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).at(dir)?;
    }
    let tmp = path.with_file_name(format!("{}.tmp-{}", name_of(path), unique()));
    let result = fs::write(&tmp, content).at(&tmp).and_then(|()| fs::rename(&tmp, path).at(path));
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Folders with this in their name belong to an operation, not to the user.
/// Ours start with `DISABLED`, so a game that runs does not load them.
const STAGING: &str = ".fxmm-";

/// Subdirectories of `path`, sorted by name. Staging folders are skipped.
pub fn subdirs(path: &Path) -> Vec<PathBuf> {
    let mut dirs = all_subdirs(path);
    dirs.retain(|p| !name_of(p).contains(STAGING));
    dirs.sort_by_key(|p| name_of(p).to_lowercase());
    dirs
}

fn all_subdirs(path: &Path) -> Vec<PathBuf> {
    // Only a link has to be followed to know.
    let is_dir = |e: &fs::DirEntry| e.file_type().is_ok_and(|t| t.is_dir() || t.is_symlink() && e.path().is_dir());
    fs::read_dir(path).into_iter().flatten().flatten().filter(is_dir).map(|e| e.path()).collect()
}

/// Every `category/mod` folder below a mods directory.
pub fn mod_dirs(mods: &Path) -> Vec<PathBuf> {
    subdirs(mods).iter().flat_map(|c| subdirs(c)).collect()
}

pub fn files(path: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> =
        fs::read_dir(path).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    files.sort();
    files
}

/// Bytes of all files in a folder.
pub fn size_of(dir: &Path) -> u64 {
    let files = walkdir::WalkDir::new(dir).into_iter().flatten().filter(|e| e.file_type().is_file());
    files.filter_map(|e| Some(e.metadata().ok()?.len())).sum()
}

pub fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

pub fn stem_lower(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase()
}

pub fn ext_lower(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

pub fn eq_ci(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

pub fn contains_ci(list: &[String], name: &str) -> bool {
    list.iter().any(|x| eq_ci(x, name))
}

/// Finds `rel` below `base` ignoring case, for paths written by Windows
/// programs and read on a case sensitive file system.
pub fn resolve_ci(base: &Path, rel: &str) -> Option<PathBuf> {
    let mut current = base.to_path_buf();
    for part in rel.split(['/', '\\']).filter(|p| !p.is_empty() && *p != ".") {
        if part == ".." {
            return None;
        }
        let direct = current.join(part);
        current = if direct.exists() {
            direct
        } else {
            fs::read_dir(&current).ok()?.flatten().map(|e| e.path()).find(|p| eq_ci(&name_of(p), part))?
        };
    }
    Some(current)
}

/// Copies the content of `from` into `to`, overwriting files.
pub fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    walk_tree(from, to, |a, b| fs::copy(a, b).map(drop))
}

/// Like [`copy_tree`] for a source nobody needs any more, which is quicker.
pub fn move_tree(from: &Path, to: &Path) -> Result<()> {
    walk_tree(from, to, |a, b| fs::rename(a, b).or_else(|_| fs::copy(a, b).map(drop)))
}

fn walk_tree(from: &Path, to: &Path, put: impl Fn(&Path, &Path) -> std::io::Result<()>) -> Result<()> {
    fs::create_dir_all(to).at(to)?;
    for entry in walkdir::WalkDir::new(from).min_depth(1) {
        let entry = entry.map_err(|e| Error::msg(e.to_string()))?;
        let rel = entry.path().strip_prefix(from).map_err(|e| Error::msg(e.to_string()))?;
        let target = to.join(rel);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target).at(&target)?;
        } else if entry.file_type().is_file() {
            put(entry.path(), &target).at(entry.path())?;
        }
    }
    Ok(())
}

/// Archives often hold one folder with everything in it.
pub fn content_root(dir: &Path) -> PathBuf {
    let mut entries = fs::read_dir(dir).into_iter().flatten().flatten();
    match (entries.next(), entries.next()) {
        (Some(only), None) if only.path().is_dir() => only.path(),
        _ => dir.to_path_buf(),
    }
}

/// Renames a folder. Explorer, antivirus and indexers hold folders open for
/// moments, so a failure is tried again before it is reported as a lock.
pub fn move_dir(from: &Path, to: &Path) -> Result<()> {
    if to.exists() && !eq_ci(&from.to_string_lossy(), &to.to_string_lossy()) {
        return Err(Error::msg(format!("\"{}\" already exists", name_of(to))));
    }
    for attempt in 0..5u64 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(e).at(from),
            Err(_) => std::thread::sleep(Duration::from_millis(60 * (attempt + 1))),
        }
    }
    Err(Error::Locked(name_of(from)))
}

/// A folder beside `target` for the time of an operation.
fn aside(target: &Path, what: &str) -> Result<PathBuf> {
    let parent = target.parent().ok_or_else(|| Error::msg("target has no parent folder"))?;
    fs::create_dir_all(parent).at(parent)?;
    Ok(parent.join(format!("DISABLED{STAGING}{what}-{}-{}", unique(), name_of(target))))
}

/// Puts a copy of the folder `source` in place of `target`. The old content
/// is moved aside first and comes back if anything fails.
pub fn swap_in(source: &Path, target: &Path) -> Result<()> {
    swap(target, |stage| copy_tree(source, stage))
}

/// The same for a folder that was made for this and is gone afterwards.
pub fn move_in(work: &Path, target: &Path) -> Result<()> {
    swap(target, |stage| fs::rename(work, stage).or_else(|_| move_tree(work, stage)))
}

/// Like [`swap_in`], but the old content goes to the recycle bin.
pub fn replace_with_copy(source: &Path, target: &Path) -> Result<()> {
    recycle_and(target, |stage| copy_tree(source, stage))
}

/// Like [`move_in`], but the old content goes to the recycle bin.
pub fn replace_with(work: &Path, target: &Path) -> Result<()> {
    recycle_and(target, |stage| fs::rename(work, stage).or_else(|_| move_tree(work, stage)))
}

fn recycle_and(target: &Path, fill: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    let stage = aside(target, "stage")?;
    let result = fill(&stage).and_then(|()| {
        if target.is_dir() {
            crate::platform::trash(target)?;
        }
        move_dir(&stage, target)
    });
    let _ = fs::remove_dir_all(&stage);
    result
}

fn swap(target: &Path, fill: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    let (stage, rollback) = (aside(target, "stage")?, aside(target, "rollback")?);
    let result = fill(&stage).and_then(|()| {
        let had_old = target.is_dir();
        if had_old {
            move_dir(target, &rollback)?;
        }
        move_dir(&stage, target).inspect_err(|_| {
            if had_old {
                let _ = move_dir(&rollback, target);
            }
        })
    });
    let _ = fs::remove_dir_all(&stage);
    if result.is_ok() {
        let _ = fs::remove_dir_all(&rollback);
    }
    result
}

/// Clears what a crash before `start` left in a mods folder: unfinished
/// copies go, and an old version whose place is empty comes back. True if
/// there was something.
pub fn recover(mods: &Path, start: SystemTime) -> bool {
    let mut found = false;
    let is_old = |p: &Path| p.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < start);
    let is = |p: &Path, what: &str| name_of(p).contains(&format!("{STAGING}{what}"));
    for category in subdirs(mods) {
        let left: Vec<_> = all_subdirs(&category).into_iter().filter(|p| is(p, "") && is_old(p)).collect();
        found |= !left.is_empty();
        // Version 4 did not write whose copy it was. Without a stage beside
        // it the new version was in place already.
        let interrupted = left.iter().any(|p| is(p, "stage"));
        for dir in left {
            let name = name_of(&dir);
            let owner = name.split_once(".fxmm-rollback-").and_then(|(_, rest)| rest.split_once('-')).map(|(_, owner)| owner);
            let place = match owner {
                Some(owner) => Some(category.join(owner)),
                None if is(&dir, "rollback") && interrupted => {
                    (1..).map(|n| category.join(format!("DISABLED_recovered {n}"))).find(|p| !p.exists())
                }
                None => None,
            };
            let result = match place.filter(|p| !p.exists()) {
                Some(place) => move_dir(&dir, &place),
                None if is(&dir, "stage") => fs::remove_dir_all(&dir).at(&dir),
                None => crate::platform::trash(&dir),
            };
            match result {
                Ok(()) => log::warn!("cleaned up {}", dir.display()),
                Err(e) => log::error!("{}: {e}", dir.display()),
            }
        }
    }
    found
}

const INVALID: [char; 9] = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];

fn is_reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim().to_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| ('1'..='9').contains(&c)))
}

/// Whether `name` is one plain folder name that Windows accepts. The same
/// rule holds on Linux, so a library can move between systems.
pub fn is_valid_name(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= 255
        && !name.contains(|c: char| INVALID.contains(&c) || c.is_control())
        && !name.ends_with(['.', ' '])
        && !is_reserved(name)
}

/// Turns any text into a folder name [`is_valid_name`] accepts.
pub fn sanitize(name: &str, fallback: &str) -> String {
    let spaced: String =
        name.chars().map(|c| if INVALID.contains(&c) || c.is_control() { ' ' } else { c }).collect();
    let clean = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean: String = clean.trim_end_matches('.').chars().take(80).collect();
    let clean = clean.trim_end_matches(['.', ' ']);
    if clean.is_empty() {
        return fallback.to_owned();
    }
    if is_reserved(clean) { format!("_{clean}") } else { clean.to_owned() }
}

/// The same for a file. However long it is, it keeps its extension, which
/// tells what to do with it.
pub fn sanitize_file(name: &str, fallback: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if (1..=8).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric()) => {
            format!("{}.{ext}", sanitize(stem, fallback))
        }
        _ => sanitize(name, fallback),
    }
}

/// A folder that is removed when dropped.
#[derive(Debug)]
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(root: &Path, name: &str) -> Result<Self> {
        let path = root.join(format!("{name}-{}", unique()));
        fs::create_dir_all(&path).at(&path)?;
        Ok(Self(path))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert!(is_valid_name("Raiden [v2]"));
        for bad in ["..", "a/b", "a\\b", "CON", "com1.txt", "x.", "", "a:b"] {
            assert!(!is_valid_name(bad), "{bad}");
            assert!(is_valid_name(&sanitize(bad, "mod")), "{bad}");
            assert!(is_valid_name(&sanitize_file(bad, "file")), "{bad}");
        }
        assert_eq!(sanitize("Coat: red / blue ", "mod"), "Coat red blue");
        let long = sanitize_file(&format!("{}.7z", "long name ".repeat(20)), "file");
        assert!(long.ends_with(".7z") && long.len() < 90, "{long}");
        assert_eq!(sanitize_file("CON.zip", "file"), "_CON.zip");
    }

    #[test]
    fn a_swap_that_was_interrupted_is_undone() {
        let t = tempfile::tempdir().unwrap();
        let put = |name: &str| write_atomic(&t.path().join("Raiden").join(name).join("a.ini"), name).unwrap();
        // Between the two renames, and in version 4, which wrote no names.
        put("DISABLED.fxmm-rollback-18f-DISABLED_Red");
        put("DISABLED.fxmm-stage-18f-DISABLED_Red");
        put(".fxmm-rollback-0a1b");
        put("Casual");
        assert_eq!(mod_dirs(t.path()).len(), 1);
        assert!(!recover(t.path(), SystemTime::UNIX_EPOCH));
        assert!(recover(t.path(), SystemTime::now() + Duration::from_secs(9)));
        let names: Vec<_> = mod_dirs(t.path()).iter().map(|p| name_of(p)).collect();
        assert_eq!(names, ["Casual", "DISABLED_recovered 1", "DISABLED_Red"]);
        assert_eq!(all_subdirs(&t.path().join("Raiden")).len(), 3);
    }

    #[test]
    fn moving_in_replaces_the_folder() {
        let t = tempfile::tempdir().unwrap();
        let (work, target) = (t.path().join("work"), t.path().join("A/Mod"));
        write_atomic(&work.join("sub/new.ini"), "1").unwrap();
        write_atomic(&target.join("old.ini"), "1").unwrap();
        move_in(&work, &target).unwrap();
        assert!(target.join("sub/new.ini").is_file() && !target.join("old.ini").exists() && !work.exists());
        assert_eq!(all_subdirs(&t.path().join("A")).len(), 1);
    }
}
