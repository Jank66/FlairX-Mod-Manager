//! Updates of the program itself, from GitLab releases. There is no separate
//! updater. The new version is unpacked beside the program, tried, and then
//! puts itself in the place of the old one, see [`swap`].

mod changes;
mod from_v4;
mod swap;

use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::error::{Error, IoContext, Result};
use crate::queue::JobCtx;
use crate::lang::Lang;
use crate::logging::Logger;
use crate::settings::{self, Paths, Settings};
use crate::{APP_VERSION, fsx, net};

pub use changes::Change;
pub use from_v4::{LAUNCHER as V4_LAUNCHER, PACKAGE as V4_PACKAGE, PROGRAM as V4_PROGRAM};
pub use swap::{EXE, MANIFEST, finish, start_staged};
use swap::{discard, start};

const RELEASES: &str = "https://gitlab.com/api/v4/projects/Jank8%2Fflairx-mod-manager/releases?per_page=100";

/// The archives of a release, by system. Version 4 takes [`V4_PACKAGE`].
pub const WINDOWS_PACKAGE: &str = "FlairX-Mod-Manager-windows.zip";
pub const LINUX_PACKAGE: &str = "FlairX-Mod-Manager-linux.tar.gz";
/// The checksums of all archives of a release. Version 4 looks for "sha256".
pub const CHECKSUMS: &str = "SHA256SUMS.txt";
const PACKAGE: &str = if cfg!(windows) { WINDOWS_PACKAGE } else { LINUX_PACKAGE };

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    /// What is new in it and in every version the user skipped.
    pub changes: Vec<Change>,
    url: String,
    sha256: String,
}

/// The numbers of a version, and whether it is a finished one: `5.4-beta` is
/// older than `5.4`.
fn version_key(version: &str) -> (Vec<u64>, bool) {
    let start = version.find(|c: char| c.is_ascii_digit()).unwrap_or(version.len());
    let (numbers, rest) = version[start..].split_once(['-', '+', ' ']).unwrap_or((&version[start..], ""));
    let mut numbers: Vec<u64> = numbers.split('.').map_while(|p| p.trim().parse().ok()).collect();
    while numbers.last() == Some(&0) {
        numbers.pop();
    }
    (numbers, rest.is_empty())
}

pub fn is_newer(have: &str, offered: &str) -> bool {
    version_key(offered) > version_key(have)
}

/// The checksum of the file `name` in a list as `sha256sum` writes it.
fn find_sha256(list: &str, name: &str) -> Option<String> {
    let line = list.lines().find(|l| l.trim_end().strip_suffix(name).is_some_and(|l| l.ends_with([' ', '*'])))?;
    line.split_whitespace().next().filter(|w| w.len() == 64).map(str::to_lowercase)
}

/// The files of a release as `(name, address)`.
fn assets(release: &Value) -> Vec<(&str, String)> {
    let links = release["assets"]["links"].as_array().into_iter().flatten();
    links
        .filter_map(|l| {
            let url = l["direct_asset_url"].as_str().or(l["url"].as_str())?;
            let url = if url.starts_with('/') { format!("https://gitlab.com{url}") } else { url.to_owned() };
            Some((l["name"].as_str()?, url))
        })
        .collect()
}

/// The newest release with the archive `package` that is newer than `have`.
/// One without a checksum is refused.
fn pick(releases: &Value, have: &str, package: &str, text: impl Fn(&str) -> Result<String>) -> Result<Option<Release>> {
    let offered = releases.as_array().into_iter().flatten().filter_map(|r| {
        let version = r["tag_name"].as_str()?.trim_start_matches(['v', 'V']);
        let wanted = is_newer(have, version) && version_key(version).1 && r["upcoming_release"] != true;
        let url = assets(r).into_iter().find(|(n, _)| *n == package).filter(|_| wanted)?.1;
        Some((version, url, r))
    });
    let Some((version, url, release)) = offered.max_by_key(|(v, ..)| version_key(v)) else { return Ok(None) };
    let sums = assets(release).into_iter().find(|(n, _)| *n == CHECKSUMS).map(|(_, url)| text(&url)).transpose()?;
    let sha256 = sums
        .and_then(|s| find_sha256(&s, package))
        .ok_or_else(|| Error::msg(format!("release {version} has no checksum")))?;
    let changes = changes::between(releases, have, version);
    Ok(Some(Release { version: version.to_owned(), changes, url, sha256 }))
}

/// The release this program should be replaced with, if there is one.
pub fn check() -> Result<Option<Release>> {
    // Tests with the real program have a server of their own.
    let url = std::env::var("FLAIRX_RELEASES").ok().filter(|_| cfg!(debug_assertions));
    check_at(url.as_deref().unwrap_or(RELEASES))
}

pub fn check_at(url: &str) -> Result<Option<Release>> {
    pick(&net::json(url)?, APP_VERSION, PACKAGE, net::text)
}

/// What is wrong with a published release, for whoever publishes it: whether
/// each program, version 4 too, finds its own archive.
pub fn check_published(release: &Value, version: &str, text: impl Fn(&str) -> Result<String>) -> Result<()> {
    let list = Value::Array(vec![release.clone()]);
    for package in [WINDOWS_PACKAGE, LINUX_PACKAGE] {
        if pick(&list, "0", package, &text)?.is_none_or(|r| r.version != version) {
            return Err(Error::msg(format!("{package} is not offered")));
        }
    }
    match assets(release).into_iter().find(|(name, url)| name.ends_with(".zip") || url.ends_with(".zip")) {
        Some((V4_PACKAGE, _)) => Ok(()),
        first => Err(Error::msg(format!("version 4 would take {:?} instead of {V4_PACKAGE}", first.map(|f| f.0)))),
    }
}

pub fn sha256_of(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path).at(path)?;
    let (mut hash, mut part) = (Sha256::new(), vec![0; 128 << 10]);
    while let n @ 1.. = file.read(&mut part).at(path)? {
        hash.update(&part[..n]);
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Downloads, verifies, unpacks and tries the new version. After that only
/// [`start_staged`] is left to do, now or at the next start.
pub fn prepare(r: &Release, paths: &Paths, exe: &Path, ctx: &JobCtx) -> Result<()> {
    let stage = swap::Stage::new(&paths.base, exe)?;
    let archive = stage.dir.join(PACKAGE);
    let report = |done: u64, total: Option<u64>| {
        ctx.report(&r.version, total.map(|t| done as f32 / t.max(1) as f32 * 0.8));
    };
    net::download(&r.url, &archive, 4, &net::Progress { report: &report, cancelled: &|| ctx.cancelled() })?;
    if sha256_of(&archive)? != r.sha256 {
        return Err(Error::msg("the checksum of the download does not match"));
    }
    let new = stage.dir.join("new");
    crate::archive::extract(&archive, &new, None, &mut |p| ctx.step(0.8 + p * 0.15))?;
    ctx.set_can_cancel(false);
    stage.commit(&fsx::content_root(&new), &r.version)
}

/// Goes on with an update that was interrupted. True if this program has to
/// end for that. Only for the copy that holds the instance lock.
pub fn resume(paths: &Paths) -> bool {
    std::env::current_exe().is_ok_and(|exe| swap::resume(&paths.base, &exe))
}

/// The parts of an update that are done by starting the program with
/// arguments: `--version`, `--finish-update BASE EXE`, and `--apply-update`
/// from version 4. `None` if this is a start like any other. `tell` shows the
/// user why an update failed, before the program starts again.
pub fn take_over(args: &[String], tell: impl FnOnce(&str)) -> Option<Result<(), String>> {
    let (result, base, exe) = match args {
        [a] if a == "--version" => {
            println!("{APP_VERSION}");
            return Some(Ok(()));
        }
        [a, base, exe] if a == "--finish-update" => {
            let (base, exe) = (PathBuf::from(base), PathBuf::from(exe));
            (finish(&base, &exe), base, exe)
        }
        [a, ..] if a == "--apply-update" => {
            let root = PathBuf::from(from_v4::value(args, "--target")?);
            // After a failure this is still the old launcher, or leads here.
            match from_v4::install(args) {
                Ok(()) => (Ok(true), root.clone(), root.join(EXE)),
                Err(e) => (Err(e), root.join("app"), root.join(V4_LAUNCHER)),
            }
        }
        _ => return None,
    };
    // Another copy runs and was asked to show itself.
    if matches!(result, Ok(false)) {
        return Some(Ok(()));
    }
    if let Err(e) = result {
        discard(&base);
        Logger::install(&base.join("Settings").join("Application.log"));
        log::error!("update: {e}");
        let source = from_v4::value(args, "--source").map(PathBuf::from);
        let mut dirs = [source.as_ref(), Some(&base)].into_iter().flatten().map(|d| d.join("Language"));
        let dir = dirs.find(|d| Lang::is_here(d)).unwrap_or_default();
        let s: Settings = settings::load(&base.join("Settings").join("Settings.json"));
        let lang = Lang::load(&dir, &Lang::choose(&dir, s.language_file.as_deref()));
        let why = match &e {
            Error::Locked(name) => lang.format("errors.program_in_use", &[name]),
            e => lang.explain(e),
        };
        tell(&lang.format("update.update_failed", &[&why]));
    }
    // The old one, if it is still in its place. Not in `app`, which has to go.
    Some(start(&exe, &base).map_err(|e| e.to_string()))
}

/// Brings everything of a version 4 in this folder to its new place. Only for
/// the copy that holds the instance lock, before it reads any settings.
pub fn move_in(paths: &Paths) -> Result<()> {
    from_v4::move_in(&paths.base)
}

/// Removes what an update or a crash left behind. Only for the one copy that
/// holds the instance lock: the folder for temporary files is in use while
/// it installs something.
pub fn clean_up(paths: &Paths) {
    swap::clean_up(&paths.base);
    // Out of the way at once, then deleted in the background: an unfinished
    // download can be gigabytes, and version 4 has hundreds of files.
    let old = paths.settings(&format!("Temp-{}", fsx::unique()));
    let _ = std::fs::rename(paths.temp(), old);
    let left: Vec<PathBuf> =
        fsx::subdirs(&paths.settings("")).into_iter().filter(|d| fsx::name_of(d).starts_with("Temp-")).collect();
    let base = paths.base.clone();
    std::thread::spawn(move || {
        left.iter().for_each(|d| drop(std::fs::remove_dir_all(d)));
        from_v4::clean_up(&base);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn versions() {
        for (old, new) in [
            ("4.3.0.1", "5.0"),
            ("4.3.0.1", "5.3.0"),
            ("5.0.0", "v5.0.0.1"),
            ("5.9.9", "5.10.0"),
            ("5.4.0-beta.2", "5.4.0"),
            ("5.3.0", "5.4.0-beta.2"),
        ] {
            assert!(is_newer(old, new) && !is_newer(new, old), "{old} {new}");
        }
        assert!(!is_newer("5.0.0", "5.0") && !is_newer("5.0", "v5.0.0"));
    }

    fn release(tag: &str, files: &[&str]) -> Value {
        let links: Vec<_> = files.iter().map(|f| json!({ "name": f, "url": format!("/{tag}/{f}") })).collect();
        json!({ "tag_name": tag, "description": "new", "assets": { "links": links } })
    }

    fn sums(_: &str) -> Result<String> {
        Ok(format!("{}  x-{WINDOWS_PACKAGE}\n{} *{WINDOWS_PACKAGE}\n", "a".repeat(64), "B".repeat(64)))
    }

    #[test]
    fn picks_the_newest_release_for_this_system() {
        let all = [WINDOWS_PACKAGE, CHECKSUMS];
        let list = json!([
            release("9.0", &[LINUX_PACKAGE, CHECKSUMS]),
            release("8.0-rc1", &all),
            release("6.0", &all),
            release("v7.0", &all),
            release("5.0", &all),
        ]);
        let r = pick(&list, "5.3.0", WINDOWS_PACKAGE, sums).unwrap().unwrap();
        // Not only its own.
        assert_eq!(r.changes.iter().map(|c| &*c.version).collect::<Vec<_>>(), ["7.0", "6.0"]);
        let changes = r.changes.clone();
        let url = format!("https://gitlab.com/v7.0/{WINDOWS_PACKAGE}");
        assert_eq!(r, Release { version: "7.0".into(), changes, url, sha256: "b".repeat(64) });
        assert_eq!(pick(&list, "7", WINDOWS_PACKAGE, sums).unwrap(), None);
        // Nothing to compare the download with.
        let bare = json!([release("7.0", &[WINDOWS_PACKAGE])]);
        assert!(pick(&bare, "5.3.0", WINDOWS_PACKAGE, sums).is_err());
        assert!(pick(&list, "5.3.0", WINDOWS_PACKAGE, |_| Ok("A".repeat(64))).is_err());
    }

    #[test]
    fn a_published_release_serves_version_4_too() {
        let sums = |_: &str| {
            Ok([WINDOWS_PACKAGE, LINUX_PACKAGE].map(|n| format!("{}  {n}", "a".repeat(64))).join("\n"))
        };
        let good = release("6.0", &[V4_PACKAGE, WINDOWS_PACKAGE, LINUX_PACKAGE, CHECKSUMS]);
        check_published(&good, "6.0", sums).unwrap();
        let wrong_order = release("6.0", &[WINDOWS_PACKAGE, V4_PACKAGE, LINUX_PACKAGE, CHECKSUMS]);
        assert!(check_published(&wrong_order, "6.0", sums).is_err());
        let half = release("6.0", &[V4_PACKAGE, WINDOWS_PACKAGE, CHECKSUMS]);
        assert!(check_published(&half, "6.0", sums).is_err());
    }
}
