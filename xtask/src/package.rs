use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use flairx_core::{archive, update};

use crate::{Result, VERSION, dist, root, zig};

const WINDOWS_EXE: &str = "FlairX-Mod-Manager.exe";
const LAUNCHER_EXE: &str = "flairx-launcher.exe";

/// Files by their name in the package.
type Files = Vec<(String, PathBuf)>;

pub fn run(target: &str, exe: Option<PathBuf>) -> Result<()> {
    if !["windows", "linux"].contains(&target) {
        return Err(format!("no packages for {target}").into());
    }
    let exe = exe.map_or_else(|| build(target), Ok)?;
    check_version(&exe)?;
    let launcher = exe.with_file_name(LAUNCHER_EXE);
    if target == "windows" && !launcher.is_file() {
        return Err(format!("{} is missing: build the package flairx-launcher, too", launcher.display()).into());
    }
    fs::create_dir_all(dist())?;
    let made = pack(target, &exe, &shipped()?, &dist())?;
    if target == "windows" {
        for_v4(&dist(), &launcher)?;
    }
    checksums(&dist())?;
    println!("{} ({} MB)", made.display(), made.metadata()?.len() >> 20);
    Ok(())
}

fn build(target: &str) -> Result<PathBuf> {
    if target == "linux" && (std::env::consts::OS != "linux" || zig::is_here()) {
        return zig::build();
    }
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    command.current_dir(root()).args(["build", "--release", "--package", "flairx-app"]);
    if target == "windows" {
        command.args(["--package", "flairx-launcher"]);
    }
    let mut out = target_dir();
    if target != std::env::consts::OS {
        // Linux has only this one, Windows does not come here.
        const TRIPLE: &str = "x86_64-pc-windows-gnu";
        command.args(["--target", TRIPLE]);
        out.push(TRIPLE);
    }
    if !command.status()?.success() {
        return Err("the build failed".into());
    }
    let name = if target == "windows" { "FlairX-Mod-Manager.exe" } else { "FlairX-Mod-Manager" };
    Ok(out.join("release").join(name))
}

pub fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root().join("target"), PathBuf::from)
}

/// The program sends its version with every request, so the text is in it.
/// This also works for a program of the other system.
fn check_version(exe: &Path) -> Result<()> {
    let wanted = format!("FlairX-Mod-Manager/{VERSION}");
    let data = fs::read(exe).map_err(|e| format!("{}: {e}", exe.display()))?;
    if !data.windows(wanted.len()).any(|w| w == wanted.as_bytes()) {
        return Err(format!("{} is not version {VERSION}", exe.display()).into());
    }
    Ok(())
}

/// What a package has besides the program. Only what git knows, so nothing of
/// the developer gets in; all there is where the source came as an archive.
fn shipped() -> Result<Files> {
    let mut git = Command::new("git");
    git.current_dir(root()).args(["ls-files", "-z", "Assets", "Language", "LICENSE"]);
    let list = git.output().map(|o| o.stdout).unwrap_or_default();
    let mut files: Files =
        String::from_utf8(list)?.split_terminator('\0').map(|f| (f.to_owned(), root().join(f))).collect();
    if files.is_empty() {
        for name in ["Assets", "Language", "LICENSE"] {
            collect(name, &mut files)?;
        }
    }
    Ok(files)
}

fn collect(name: &str, files: &mut Files) -> Result<()> {
    let path = root().join(name);
    if !path.is_dir() {
        files.push((name.into(), path));
        return Ok(());
    }
    for entry in fs::read_dir(path)? {
        collect(&format!("{name}/{}", entry?.file_name().to_string_lossy()), files)?;
    }
    Ok(())
}

fn pack(target: &str, exe: &Path, shipped: &Files, dist: &Path) -> Result<PathBuf> {
    // The updater removes what an old list has and the new one has not.
    let list = dist.join("files.txt");
    let other_system = if target == "windows" { "Assets/7zip/7zz" } else { "Assets/7zip/7zz.exe" };
    let shipped: Files = shipped.iter().filter(|f| f.0 != other_system).cloned().collect();
    let names = shipped.iter().map(|f| f.0.as_str()).chain([update::MANIFEST]);
    fs::write(&list, names.collect::<Vec<_>>().join("\n"))?;
    let mut files = shipped.clone();
    files.push((update::MANIFEST.into(), list.clone()));

    let made = if target == "windows" {
        let target = dist.join(update::WINDOWS_PACKAGE);
        files.push((WINDOWS_EXE.into(), exe.into()));
        archive::create_zip(&target, &within("FlairX-Mod-Manager/", &files))?;
        target
    } else {
        let target = dist.join(update::LINUX_PACKAGE);
        files.push(("FlairX-Mod-Manager".into(), exe.into()));
        create_tar(&target, &within("FlairX-Mod-Manager/", &files))?;
        target
    };
    fs::remove_file(list)?;
    Ok(made)
}

/// Makes the package for the updater of version 4 out of the one for Windows:
/// the same files, and the `launcher` under both names that version 4 knows.
/// See `crates/core/src/update/from_v4.rs`.
fn for_v4(dist: &Path, launcher: &Path) -> Result<PathBuf> {
    let out = dist.join("v4");
    archive::extract(&dist.join(update::WINDOWS_PACKAGE), &out, None, &mut |_| Ok(()))?;
    let from = out.join("FlairX-Mod-Manager");
    let list = fs::read_to_string(from.join(update::MANIFEST))?;
    let mut files: Files = list.lines().chain([WINDOWS_EXE]).map(|f| (f.to_owned(), from.join(f))).collect();
    files.push((update::V4_LAUNCHER.into(), launcher.into()));
    files.push((format!("app/{}", update::V4_PROGRAM), launcher.into()));
    let target = dist.join(update::V4_PACKAGE);
    archive::create_zip(&target, &files)?;
    fs::remove_dir_all(out)?;
    Ok(target)
}

fn within(folder: &str, files: &Files) -> Files {
    files.iter().map(|(name, path)| (format!("{folder}{name}"), path.clone())).collect()
}

/// A `.tar.gz`, which keeps the right to run a program.
fn create_tar(target: &Path, files: &Files) -> Result<()> {
    let tar = target.with_extension("");
    archive::create(&tar, &["-ttar"], files)?;
    let name = tar.file_name().unwrap_or_default().to_string_lossy().into_owned();
    archive::create(target, &["-tgzip", "-mx9"], &[(name, tar.clone())])?;
    Ok(fs::remove_file(tar)?)
}

/// Writes the checksums of the packages that are there.
pub fn checksums(dist: &Path) -> Result<()> {
    let mut text = String::new();
    for name in [update::WINDOWS_PACKAGE, update::V4_PACKAGE, update::LINUX_PACKAGE] {
        if dist.join(name).is_file() {
            text += &format!("{}  {name}\n", update::sha256_of(&dist.join(name))?);
        }
    }
    Ok(fs::write(dist.join(update::CHECKSUMS), text)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_have_what_the_updaters_look_for() {
        let t = tempfile::tempdir().unwrap();
        let exe = t.path().join("built");
        fs::write(&exe, format!("..FlairX-Mod-Manager/{VERSION}..")).unwrap();
        check_version(&exe).unwrap();
        let shipped = shipped().unwrap();
        for target in ["windows", "linux"] {
            pack(target, &exe, &shipped, t.path()).unwrap();
        }
        for_v4(t.path(), &exe).unwrap();
        checksums(t.path()).unwrap();
        assert_eq!(fs::read_to_string(t.path().join(update::CHECKSUMS)).unwrap().lines().count(), 3);

        let open = |name: &str| {
            let out = t.path().join(format!("{name}.d"));
            archive::extract(&t.path().join(name), &out, None, &mut |_| Ok(())).unwrap();
            flairx_core::fsx::content_root(&out)
        };
        let (windows, linux) = (open(update::WINDOWS_PACKAGE), open(update::LINUX_PACKAGE));
        assert!(windows.join("Assets/7zip/7zz.exe").is_file() && !windows.join("Assets/7zip/7zz").exists());
        assert!(linux.join("Assets/7zip/7zz").is_file() && !linux.join("Assets/7zip/7zz.exe").exists());
        let v4 = open(update::V4_PACKAGE);
        assert!(windows.join("FlairX-Mod-Manager.exe").is_file() && linux.join("FlairX-Mod-Manager").is_file());
        assert!(v4.join(update::V4_LAUNCHER).is_file() && v4.join("app").join(update::V4_PROGRAM).is_file());
        assert!(v4.join("FlairX-Mod-Manager.exe").is_file());
        for package in [windows, linux.clone(), v4] {
            let list = fs::read_to_string(package.join(update::MANIFEST)).unwrap();
            assert!(list.lines().count() > 40 && list.lines().all(|f| package.join(f).is_file()));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |f: &str| linux.join(f).metadata().unwrap().permissions().mode() & 0o111;
            assert!(mode("Assets/7zip/7zz") != 0 && mode("LICENSE") == 0);
        }
    }
}
