//! StatusKeeper: copies the variables 3DMigoto stores in `d3dx_user.ini`
//! back into the `[Constants]` of each mod, so a chosen variant survives a
//! reinstall or a cleared `d3dx_user.ini`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

use crate::error::{IoContext, Result};
use crate::fsx;
use crate::library::Mod;
use crate::queue::Summary;

static BY_PATH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\$\\mods\\(.+\.ini)\\([^=]+?)\s*=\s*(.+)$").expect("valid"));
static BY_NAMESPACE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\$\\([^\\]+(?:\\[^\\]+)*)\\([^=]+?)\s*=\s*(.+)$").expect("valid"));
static ASSIGNMENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(.*?\$([^=\s]+))\s*=\s*(.*)$").expect("valid"));

type Vars = BTreeMap<String, String>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SyncReport {
    pub variables: usize,
    pub files: usize,
    pub lod_files: usize,
    /// Files that could not be read or written, with the reason.
    pub failed: Vec<String>,
}

/// Variables in `d3dx_user.ini` by ini file, relative to the mods folder.
fn parse(text: &str, mods: &[Mod]) -> BTreeMap<String, Vars> {
    let mut namespaces: HashMap<String, Vec<String>> = HashMap::new();
    for m in mods.iter().filter(|m| m.active && m.status_sync) {
        for ns in m.namespaces.iter().filter(|n| !n.namespace.is_empty()) {
            let files = ns.ini_files.iter().map(|f| format!("{}/{}/{f}", m.category, m.folder));
            namespaces.entry(ns.namespace.to_lowercase()).or_default().extend(files);
        }
    }
    let synced = |ini: &str| {
        let folder = ini.split(['/', '\\']).nth(1).unwrap_or(ini);
        mods.iter().find(|m| fsx::eq_ci(&m.folder, folder)).is_none_or(|m| m.status_sync)
    };
    let mut out: BTreeMap<String, Vars> = BTreeMap::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with(';')) {
        let (files, c) = if let Some(c) = BY_PATH.captures(line) {
            if !synced(&c[1]) {
                continue;
            }
            (vec![c[1].replace('\\', "/")], c)
        } else if let Some(c) = BY_NAMESPACE.captures(line) {
            (namespaces.get(&c[1].to_lowercase()).cloned().unwrap_or_default(), c)
        } else {
            continue;
        };
        for f in files {
            out.entry(f).or_default().insert(c[2].trim().to_lowercase(), c[3].trim().to_owned());
        }
    }
    out
}

fn section_of(line: &str) -> Option<String> {
    let t = line.trim();
    Some(t.strip_prefix('[')?.strip_suffix(']')?.trim().to_lowercase())
}

/// Goes through a text line by line. `f` gets each line without its ending
/// and, in `[Constants]`, the assignment on it.
fn each_line<'a>(text: &'a str, mut f: impl FnMut(&'a str, Option<regex::Captures<'a>>)) {
    let mut inside = false;
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let mut found = None;
        if let Some(name) = section_of(line) {
            inside = name == "constants";
        } else if inside && !line.trim_start().starts_with(';') {
            found = ASSIGNMENT.captures(line);
        }
        f(line, found);
    }
}

/// Changes assignments in `[Constants]`; returns the text and the count.
fn update_constants(text: &str, vars: &Vars) -> (String, usize) {
    let mut count = 0;
    let mut lines: Vec<String> = Vec::new();
    each_line(text, |line, found| {
        let change = found.and_then(|c| {
            let new = vars.get(&c[2].to_lowercase()).filter(|new| c[3].trim() != *new)?;
            Some(format!("{} = {new}", &c[1]))
        });
        count += usize::from(change.is_some());
        lines.push(change.unwrap_or_else(|| line.to_owned()));
    });
    (lines.join(newline(text)), count)
}

fn newline(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

/// Variables of `[Constants]` with their declaration, such as
/// `global persist $hat`, and value.
fn constants(text: &str) -> BTreeMap<String, (String, String)> {
    let mut out = BTreeMap::new();
    each_line(text, |_, found| {
        if let Some(c) = found {
            out.insert(c[2].to_lowercase(), (c[1].trim().to_owned(), c[3].trim().to_owned()));
        }
    });
    out
}

/// Gives the lower detail copy of a mod the constants of the main file,
/// those it lacks too. `None`: it has them already.
fn follow_constants(text: &str, main: &BTreeMap<String, (String, String)>) -> Option<String> {
    let vars = main.iter().map(|(name, (_, value))| (name.clone(), value.clone())).collect();
    let (text, changed) = update_constants(text, &vars);
    let have = constants(&text);
    let missing: Vec<String> = main
        .iter()
        .filter(|(name, _)| !have.contains_key(*name))
        .map(|(_, (declaration, value))| format!("    {declaration} = {value}"))
        .collect();
    if missing.is_empty() {
        return (changed > 0).then_some(text);
    }
    let end = newline(&text);
    let mut lines: Vec<&str> = text.split(end).collect();
    // Below the last line of the section that says something.
    let head = lines.iter().position(|l| section_of(l).as_deref() == Some("constants"));
    let at = match head {
        Some(head) => {
            let rest = lines[head + 1..].iter().position(|l| section_of(l).is_some());
            let next = rest.map_or(lines.len(), |n| head + 1 + n);
            (head..next).rfind(|&i| !lines[i].trim().is_empty()).unwrap_or(head) + 1
        }
        None => {
            lines.extend(["", "[Constants]"]);
            lines.len()
        }
    };
    lines.splice(at..at, missing.iter().map(String::as_str));
    Some(lines.join(end))
}

fn is_lod(path: &Path) -> bool {
    fsx::name_of(path).to_lowercase().contains("_lod")
}

/// Where the game's `d3dx_user.ini` is: the configured file if it exists,
/// otherwise next to the mods folder.
pub fn find_user_ini(configured: &Path, mods: &Path) -> Option<PathBuf> {
    let beside = mods.parent().map(|p| p.join("d3dx_user.ini"));
    // A path configured for another game must not be used for this one.
    let same_game = |p: &Path| p.parent().map(fsx::name_of) == mods.parent().map(fsx::name_of);
    beside.filter(|p| p.is_file()).or_else(|| (configured.is_file() && same_game(configured)).then(|| configured.into()))
}

pub fn sync(user_ini: &Path, mods_dir: &Path, mods: &[Mod]) -> Result<SyncReport> {
    let entries = parse(&fsx::read_text(user_ini)?, mods);
    let mut report = SyncReport::default();
    for (file, vars) in entries {
        let Some(path) = fsx::resolve_ci(mods_dir, &file).filter(|p| p.is_file() && !is_lod(p)) else { continue };
        if let Err(e) = sync_file(&path, &vars, &mut report) {
            report.failed.push(e.to_string());
        }
    }
    Ok(report)
}

fn sync_file(path: &Path, vars: &Vars, report: &mut SyncReport) -> Result<()> {
    let (text, count) = update_constants(&fsx::read_text(path)?, vars);
    if count == 0 {
        return Ok(());
    }
    back_up(path)?;
    fsx::write_atomic(path, &text)?;
    report.variables += count;
    report.files += 1;
    // Lower detail copies of the mod follow the main file.
    let main = constants(&text);
    let beside = path.parent().map(fsx::files).unwrap_or_default();
    for lod in beside.iter().filter(|p| fsx::ext_lower(p) == "ini" && is_lod(p)) {
        if let Some(text) = follow_constants(&fsx::read_text(lod)?, &main) {
            back_up(lod)?;
            fsx::write_atomic(lod, text)?;
            report.lod_files += 1;
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, Default)]
pub struct IniBackups {
    pub inis: usize,
    pub backups: usize,
}

fn walk(mods: &Path, ext: &str) -> Vec<PathBuf> {
    walkdir::WalkDir::new(mods)
        .into_iter()
        .flatten()
        .filter(|e| e.file_type().is_file() && fsx::ext_lower(e.path()) == ext)
        .map(|e| e.into_path())
        .collect()
}

fn wants_backup(p: &Path) -> bool {
    !fsx::name_of(p).to_lowercase().contains("disabled")
}

fn backup_path(ini: &Path) -> PathBuf {
    ini.with_file_name(format!("{}.msk", fsx::name_of(ini)))
}

/// Copies an ini as the mod came with it, before the first change. Without
/// the copy nothing is changed.
fn back_up(ini: &Path) -> Result<()> {
    let to = backup_path(ini);
    if to.exists() { Ok(()) } else { std::fs::copy(ini, &to).at(to).map(drop) }
}

/// After an update from `old`: a copy of an ini that is another one now would
/// bring back the old version.
pub fn drop_old_backups(old: &Path, new: &Path) {
    for msk in walk(new, "msk") {
        let ini = msk.with_extension("");
        let before = ini.strip_prefix(new).ok().and_then(|p| std::fs::read(old.join(p)).ok());
        if before.is_none() || before != std::fs::read(&ini).ok() {
            let _ = std::fs::remove_file(&msk);
        }
    }
}

pub fn count_backups(mods: &Path) -> IniBackups {
    IniBackups { inis: walk(mods, "ini").iter().filter(|p| wants_backup(p)).count(), backups: walk(mods, "msk").len() }
}

/// Copies each ini to `<name>.msk` unless one is there.
pub fn create_backups(mods: &Path) -> Summary {
    let new = |p: &PathBuf| wants_backup(p) && !backup_path(p).exists();
    for_each(walk(mods, "ini").into_iter().filter(new), back_up)
}

pub fn restore_backups(mods: &Path) -> Summary {
    for_each(walk(mods, "msk"), |msk| fsx::write_atomic(&msk.with_extension(""), std::fs::read(msk).at(msk)?))
}

/// One file that is locked does not keep the others from being done.
fn for_each(files: impl IntoIterator<Item = PathBuf>, f: impl Fn(&Path) -> Result<()>) -> Summary {
    let mut s = Summary::default();
    for file in files {
        match f(&file) {
            Ok(()) => s.ok += 1,
            Err(e) => s.failed.push(e.to_string()),
        }
    }
    s
}

pub fn delete_backups(mods: &Path) -> usize {
    walk(mods, "msk").into_iter().filter(|p| std::fs::remove_file(p).is_ok()).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syncs_main_and_lod_files() {
        let t = tempfile::tempdir().unwrap();
        let mods = t.path().join("Mods");
        let dir = mods.join("Raiden/Casual");
        std::fs::create_dir_all(&dir).unwrap();
        let ini = "[Constants]\r\nglobal persist $Skirt = 0\r\n; $skirt = 9\r\n[Other]\r\n$skirt = 0\r\n";
        std::fs::write(dir.join("Main.ini"), ini).unwrap();
        std::fs::write(dir.join("Main_LOD1.ini"), ini).unwrap();
        let user = t.path().join("d3dx_user.ini");
        std::fs::write(&user, "[Constants]\n$\\mods\\raiden\\casual\\main.ini\\skirt = 2\n$\\my\\ns\\hat = 1\n").unwrap();
        let mut m = Mod { category: "Raiden".into(), folder: "Casual".into(), active: true, status_sync: true, ..Default::default() };
        let r = sync(&user, &mods, std::slice::from_ref(&m)).unwrap();
        assert_eq!(r, SyncReport { variables: 1, files: 1, lod_files: 1, failed: vec![] });
        let text = std::fs::read_to_string(dir.join("Main.ini")).unwrap();
        assert_eq!(text, ini.replace("$Skirt = 0", "$Skirt = 2"));
        assert_eq!(sync(&user, &mods, std::slice::from_ref(&m)).unwrap(), SyncReport::default());
        // Both are kept as they came, also after more changes.
        for name in ["Main.ini.msk", "Main_LOD1.ini.msk"] {
            assert_eq!(std::fs::read_to_string(dir.join(name)).unwrap(), ini);
        }
        std::fs::write(&user, "$\\mods\\raiden\\casual\\main.ini\\skirt = 3\n").unwrap();
        assert_eq!(sync(&user, &mods, std::slice::from_ref(&m)).unwrap().variables, 1);
        assert_eq!(std::fs::read_to_string(dir.join("Main.ini.msk")).unwrap(), ini);
        assert_eq!(restore_backups(&mods).ok, 2);
        assert_eq!(std::fs::read_to_string(dir.join("Main.ini")).unwrap(), ini);
        // Where no copy can be made nothing is written.
        delete_backups(&mods);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/gone/away", dir.join("Main.ini.msk")).unwrap();
            assert_eq!(sync(&user, &mods, std::slice::from_ref(&m)).unwrap().failed.len(), 1);
            assert_eq!(std::fs::read_to_string(dir.join("Main.ini")).unwrap(), ini);
            std::fs::remove_file(dir.join("Main.ini.msk")).unwrap();
        }
        m.status_sync = false;
        std::fs::write(dir.join("Main.ini"), ini).unwrap();
        assert_eq!(sync(&user, &mods, &[m]).unwrap(), SyncReport::default());
    }

    #[test]
    fn an_update_drops_copies_of_what_it_replaced() {
        let t = tempfile::tempdir().unwrap();
        let (old, new) = (t.path().join("old"), t.path().join("new"));
        for (file, before, after) in [("a.ini", "1", "2"), ("sub/b.ini", "1", "1")] {
            for (dir, text) in [(&old, before), (&new, after)] {
                fsx::write_atomic(&dir.join(file), text).unwrap();
                fsx::write_atomic(&dir.join(format!("{file}.msk")), "0").unwrap();
            }
        }
        drop_old_backups(&old, &new);
        assert!(!new.join("a.ini.msk").exists() && new.join("sub/b.ini.msk").exists());
        assert!(old.join("a.ini.msk").exists());
    }

    #[test]
    fn syncs_namespaces() {
        let m = Mod {
            category: "A".into(),
            folder: "B".into(),
            active: true,
            status_sync: true,
            namespaces: vec![crate::modjson::Namespace { namespace: "My\\NS".into(), ini_files: vec!["x.ini".into()] }],
            ..Default::default()
        };
        let p = parse("$\\my\\ns\\hat = 1", &[m]);
        assert_eq!(p["A/B/x.ini"]["hat"], "1");
    }

    #[test]
    fn lod_files_get_the_constants_they_lack() {
        let main = constants("[Constants]\nglobal persist $hat = 1\nglobal $skirt = 2\n[Present]\npost $x = 1\n");
        assert_eq!(main.len(), 2);
        let lod = "[Constants]\r\nglobal $skirt = 0\r\n\r\n[Other]\r\na = b\r\n";
        let new = follow_constants(lod, &main).unwrap();
        assert_eq!(new, "[Constants]\r\nglobal $skirt = 2\r\n    global persist $hat = 1\r\n\r\n[Other]\r\na = b\r\n");
        assert_eq!(follow_constants(&new, &main), None);
        let none = follow_constants("[Other]\na = b", &main).unwrap();
        assert_eq!(none, "[Other]\na = b\n\n[Constants]\n    global persist $hat = 1\n    global $skirt = 2");
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_copied_does_not_stop_the_others() {
        let t = tempfile::tempdir().unwrap();
        for f in ["A/One/a.ini", "A/Two/b.ini"] {
            fsx::write_atomic(&t.path().join(f), "x").unwrap();
        }
        // The copy would go to a folder that does not exist.
        std::os::unix::fs::symlink("/gone/away", t.path().join("A/One/a.ini.msk")).unwrap();
        let s = create_backups(t.path());
        assert_eq!((s.ok, s.failed.len()), (1, 1));
    }
}
