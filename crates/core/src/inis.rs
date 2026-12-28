//! The ini files of a mod: which ones the game reads, whether they changed,
//! and the namespaces they declare.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use crate::fsx::{self, eq_ci};
use crate::modjson::Namespace;

pub struct Ini {
    /// Path inside the mod.
    pub file: String,
    /// `None`: it could not be read.
    pub text: Option<String>,
}

/// The files 3DMigoto loads from a mod, those in the folder itself first, and
/// a number that changes when one of them does. It leaves out files and
/// folders whose name starts with "disabled"; the mod itself may be off.
pub fn find(mod_dir: &Path) -> (Vec<PathBuf>, u64) {
    let name = |e: &walkdir::DirEntry| e.file_name().to_string_lossy().to_lowercase();
    let mut stamp = DefaultHasher::new();
    let files = walkdir::WalkDir::new(mod_dir)
        .sort_by_key(|e| (e.file_type().is_dir(), e.file_name().to_owned()))
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || !name(e).starts_with("disabled"))
        .flatten()
        .filter(|e| !e.file_type().is_dir() && name(e).ends_with(".ini") && name(e) != "desktop.ini")
        .map(|e| {
            e.path().strip_prefix(mod_dir).unwrap_or(e.path()).hash(&mut stamp);
            e.metadata().ok().map(|m| (m.len(), m.modified().ok())).hash(&mut stamp);
            e.into_path()
        })
        .collect();
    (files, stamp.finish())
}

pub fn read(mod_dir: &Path, files: &[PathBuf]) -> Vec<Ini> {
    let read = |p: &PathBuf| {
        let text = fsx::read_text(p).inspect_err(|e| log::warn!("{e}")).ok();
        Ini { file: p.strip_prefix(mod_dir).unwrap_or(p).to_string_lossy().into_owned(), text }
    };
    files.iter().map(read).collect()
}

/// The namespaces the files declare, each with its files.
pub fn namespaces(inis: &[Ini]) -> Vec<Namespace> {
    let mut out: Vec<Namespace> = Vec::new();
    for ini in inis {
        let Some(name) = ini.text.as_deref().and_then(namespace) else { continue };
        match out.iter_mut().find(|n| eq_ci(&n.namespace, name)) {
            Some(n) => n.ini_files.push(ini.file.clone()),
            None => out.push(Namespace { namespace: name.to_owned(), ini_files: vec![ini.file.clone()] }),
        }
    }
    out
}

/// An ini names its own before its first section.
fn namespace(text: &str) -> Option<&str> {
    text.lines().map(str::trim).take_while(|l| !l.starts_with('[')).find_map(|l| {
        let (key, value) = l.split_once('=')?;
        let value = value.trim();
        (key.trim().eq_ignore_ascii_case("namespace") && !value.is_empty()).then_some(value)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_the_game_loads() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("DISABLED_Coat");
        let ini = |file: &str, text: &str| fsx::write_atomic(&dir.join(file), text).unwrap();
        ini("b/part.ini", "; a part\nNameSpace = Lumen\\Coat\n[Constants]\n");
        ini("main.ini", "namespace = lumen\\coat\n");
        ini("plain.ini", "[Constants]\nnamespace = not this\n");
        ini("DISABLED old/x.ini", "namespace = Old\n");
        ini("disabled_x.ini", "namespace = Old\n");
        ini("desktop.ini", "");
        let (files, stamp) = find(&dir);
        let read = read(&dir, &files);
        assert_eq!(read.iter().map(|i| i.file.replace('\\', "/")).collect::<Vec<_>>(), ["main.ini", "plain.ini", "b/part.ini"]);
        let found = namespaces(&read);
        assert_eq!((found.len(), found[0].ini_files.len()), (1, 2));
        assert_eq!(find(&dir).1, stamp);
        ini("main.ini", "namespace = lumen\\coat2\n");
        assert_ne!(find(&dir).1, stamp);
    }
}
