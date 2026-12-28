//! Backups of mod information: `mod.json` and pictures, three generations,
//! stored inside each mod as `<folder>.mib1.zip` to `.mib3.zip`.

use std::path::{Path, PathBuf};

use crate::error::{IoContext, Result};
use crate::queue::{self, JobCtx, Summary};
use crate::{archive, fsx, images};

#[derive(Clone, Debug, Default)]
pub struct Generation {
    pub count: usize,
    pub newest: Option<std::time::SystemTime>,
}

/// The base name of the archives in a folder. Found by suffix, because a mod
/// that was switched on or off since has another folder name now.
fn find(dir: &Path, n: usize) -> Option<PathBuf> {
    let suffix = format!(".mib{n}.zip");
    fsx::files(dir).into_iter().find(|p| fsx::name_of(p).to_lowercase().ends_with(&suffix))
}

fn targets(mods: &Path) -> Vec<PathBuf> {
    fsx::subdirs(mods).into_iter().chain(fsx::mod_dirs(mods)).collect()
}

fn content(dir: &Path) -> Vec<(String, PathBuf)> {
    fsx::files(dir)
        .into_iter()
        .filter(|p| {
            let name = fsx::name_of(p).to_lowercase();
            name == "mod.json"
                || name == "hotkeys.json"
                || (images::is_image(p) && ["preview", "minitile", "catprev", "catmini", "gbicon"].iter().any(|s| name.starts_with(s)))
        })
        .map(|p| (fsx::name_of(&p), p))
        .collect()
}

pub fn info(mods: &Path) -> [Generation; 3] {
    let mut out: [Generation; 3] = Default::default();
    for dir in fsx::mod_dirs(mods) {
        for (n, g) in out.iter_mut().enumerate() {
            if let Some(p) = find(&dir, n + 1) {
                g.count += 1;
                g.newest = g.newest.max(p.metadata().and_then(|m| m.modified()).ok());
            }
        }
    }
    out
}

/// Backs up every category and mod. The summary counts the mods.
pub fn create(mods: &Path, ctx: &JobCtx) -> Result<Summary> {
    ctx.each(&targets(mods), queue::threads(), |d| fsx::name_of(d), |dir| {
        let is_mod = dir.parent() != Some(mods);
        Ok(create_one(dir, is_mod)? && is_mod)
    })
}

fn create_one(dir: &Path, is_mod: bool) -> Result<bool> {
    let files = content(dir);
    if files.is_empty() {
        return Ok(false);
    }
    let base = if is_mod { fsx::name_of(dir) } else { format!("{}_category", fsx::name_of(dir)) };
    let name = |n: usize| dir.join(format!("{base}.mib{n}.zip"));
    // The others move up once the new one is complete.
    archive::create_zip(&name(0), &files)?;
    if let Some(oldest) = find(dir, 3) {
        std::fs::remove_file(&oldest).at(oldest)?;
    }
    for n in [2, 1, 0] {
        if let Some(old) = find(dir, n) {
            std::fs::rename(&old, name(n + 1)).at(old)?;
        }
    }
    Ok(true)
}

pub fn restore(mods: &Path, n: usize, ctx: &JobCtx) -> Result<Summary> {
    ctx.each(&targets(mods), 1, |d| fsx::name_of(d), |dir| {
        let Some(zip) = find(dir, n) else { return Ok(false) };
        archive::extract(&zip, dir, None, &mut |_| ctx.check())?;
        Ok(true)
    })
}

pub fn delete(mods: &Path, n: usize) -> usize {
    targets(mods).iter().filter_map(|d| find(d, n)).filter(|p| std::fs::remove_file(p).is_ok()).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs `f` as a job and waits for it.
    fn job(f: impl Fn(&JobCtx) -> Result<Summary> + Send + Sync + 'static) -> Summary {
        let (tx, rx) = std::sync::mpsc::channel();
        let q = queue::Queue::new(std::sync::Arc::new(|| {}));
        q.push("t", "t", move |ctx| {
            tx.send(f(ctx)?).unwrap();
            Ok(())
        });
        rx.recv().unwrap()
    }

    #[test]
    fn a_damaged_backup_does_not_stop_the_others() {
        let t = tempfile::tempdir().unwrap();
        let mods = t.path().to_path_buf();
        for m in ["A/One", "A/DISABLED_Two"] {
            fsx::write_atomic(&mods.join(m).join("mod.json"), "1").unwrap();
        }
        for text in ["2", "3", "4"] {
            let m = mods.clone();
            assert_eq!(job(move |ctx| create(&m, ctx)).ok, 2);
            fsx::write_atomic(&mods.join("A/One/mod.json"), text).unwrap();
        }
        let zips = fsx::files(&mods.join("A/One")).len() - 1;
        assert_eq!((zips, info(&mods)[2].count), (3, 2));
        // The one in the middle was made when the file said 2.
        std::fs::write(mods.join("A/DISABLED_Two/DISABLED_Two.mib2.zip"), "not a zip").unwrap();
        let m = mods.clone();
        let s = job(move |ctx| restore(&m, 2, ctx));
        assert_eq!((s.ok, s.failed.len()), (1, 1));
        assert_eq!(std::fs::read_to_string(mods.join("A/One/mod.json")).unwrap(), "2");
    }
}
