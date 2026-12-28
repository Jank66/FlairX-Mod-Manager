//! Archives. 7-Zip does all of it, reading and writing: the copy in
//! `Assets/7zip`, or else an installed one.

use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::error::{Error, IoContext, Result};
use crate::fsx;
use crate::settings::Paths;

/// What mods come in.
pub const EXTENSIONS: [&str; 14] =
    ["zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "tbz2", "xz", "txz", "zst", "tzst", "lzma", "cab"];

/// Packed files with one file in them, which may be a tar.
const SINGLE: [&str; 9] = ["gz", "tgz", "bz2", "tbz2", "xz", "txz", "zst", "tzst", "lzma"];

fn has_known_extension(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(stem, ext)| !stem.is_empty() && EXTENSIONS.contains(&ext))
}

/// Whether this can be unpacked. Of an archive in parts, the first one stands
/// for all.
pub fn is_archive(name: &str) -> bool {
    let name = name.to_lowercase();
    has_known_extension(name.strip_suffix(".001").unwrap_or(&name)) && !is_later_part(&name)
}

/// Whether this is a part of an archive that is read together with the first:
/// `a.part2.rar`, `a.r00`, `a.7z.002`, `a.z01`.
pub fn is_later_part(name: &str) -> bool {
    let name = name.to_lowercase();
    let Some((stem, ext)) = name.rsplit_once('.') else { return false };
    let number = |text: &str| text.parse::<u32>().ok().filter(|_| text.bytes().all(|b| b.is_ascii_digit()));
    match ext {
        "rar" => stem.rsplit_once(".part").and_then(|(_, n)| number(n)).is_some_and(|n| n > 1),
        _ if ext.len() != 3 => false,
        _ if number(ext).is_some_and(|n| n > 1) => has_known_extension(stem),
        _ => ext.starts_with(['r', 'z']) && number(&ext[1..]).is_some(),
    }
}

type Progress<'a> = &'a mut dyn FnMut(f32) -> Result<()>;

/// Unpacks `file` into `dir`. `progress` gets 0 to 1 and stops the work with
/// an error, such as [`Error::Cancelled`]. A folder that was made for this is
/// gone again after an error.
pub fn extract(file: &Path, dir: &Path, password: Option<&str>, progress: Progress) -> Result<()> {
    let made = !dir.exists();
    fs::create_dir_all(dir).at(dir)?;
    let result = seven_zip().and_then(|tool| extract_with(&tool, file, dir, password, progress));
    if result.is_err() && made {
        let _ = fs::remove_dir_all(dir);
    }
    result
}

fn extract_with(tool: &Path, file: &Path, dir: &Path, password: Option<&str>, progress: Progress) -> Result<()> {
    // `a.tar.gz` unpacks to `a.tar` first.
    let single = SINGLE.contains(&&*fsx::ext_lower(file));
    let share = if single { 0.5 } else { 1.0 };
    unpack(tool, file, dir, password, &mut |p| progress(p * share))?;
    if single
        && let [inner] = &fsx::files(dir)[..]
        && fsx::ext_lower(inner) == "tar"
    {
        unpack(tool, inner, dir, None, &mut |p| progress(0.5 + p * 0.5))?;
        fs::remove_file(inner).at(inner)?;
    }
    drop_links(dir)?;
    progress(1.0)
}

fn unpack(tool: &Path, file: &Path, dir: &Path, password: Option<&str>, progress: Progress) -> Result<()> {
    let mut command = Command::new(tool);
    // Always with a password, if only an empty one, or it would ask for it.
    // No links: a mod has no use for them, and they could point anywhere.
    command.args(["x", "-y", "-snl-", "-snh-"]).arg(format!("-p{}", password.unwrap_or_default()));
    let mut out = OsString::from("-o");
    out.push(dir);
    command.arg(out).arg("--").arg(file);
    run(tool, command, &fsx::name_of(file), progress)
}

/// The copy of 7-Zip that comes with the program, or an installed one.
fn seven_zip() -> Result<PathBuf> {
    const EXE: &str = if cfg!(windows) { "7zz.exe" } else { "7zz" };
    let own = Paths::portable().assets().join("7zip").join(EXE);
    let mut places = vec![own.clone()];
    if cfg!(debug_assertions) {
        // For tests, which run somewhere below `target`.
        places.push(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Assets/7zip").join(EXE));
    }
    if cfg!(windows) {
        let installed = std::env::var_os("ProgramW6432").or_else(|| std::env::var_os("ProgramFiles"));
        places.extend(installed.map(|p| PathBuf::from(p).join("7-Zip").join("7z.exe")));
    } else {
        let path = std::env::var_os("PATH").unwrap_or_default();
        places.extend(std::env::split_paths(&path).flat_map(|d| [d.join("7zz"), d.join("7z")]));
    }
    let found = places.into_iter().find(|p| p.is_file());
    found.ok_or_else(|| Error::Archive(format!("7-Zip is missing: {}", own.display())))
}

/// The last number in what 7-Zip prints while it works, such as ` 42% 17 - a.ini`.
fn percent(text: &str) -> Option<f32> {
    let before = &text[..text.rfind('%')?];
    let digits = before.rsplit(|c: char| !c.is_ascii_digit()).next()?;
    digits.parse::<f32>().ok().map(|n| (n / 100.0).min(1.0))
}

/// Runs 7-Zip on the archive called `name`.
fn run(tool: &Path, command: Command, name: &str, progress: Progress) -> Result<()> {
    let remark = run_strict(tool, command, name, progress)?;
    if let Some(text) = remark {
        log::warn!("7-Zip, {name}: {text}");
    }
    Ok(())
}

/// The same. What 7-Zip had to remark, such as a file it left out, is returned.
fn run_strict(tool: &Path, mut command: Command, name: &str, progress: Progress) -> Result<Option<String>> {
    // Right behind the command, as they end at `--`.
    let args: Vec<OsString> = command.get_args().map(Into::into).collect();
    let mut all = Command::new(tool);
    if let Some(dir) = command.get_current_dir() {
        all.current_dir(dir);
    }
    all.arg(&args[0]).args(["-bso0", "-bsp1", "-bse2", "-sccUTF-8", "-scsUTF-8"]).args(&args[1..]);
    command = all;
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    crate::platform::hide_console(&mut command);
    let mut child = command.spawn().at(tool)?;
    let mut stderr = child.stderr.take().expect("piped");
    let errors = std::thread::spawn(move || {
        let mut text = Vec::new();
        let _ = stderr.read_to_end(&mut text);
        String::from_utf8_lossy(&text).trim().to_owned()
    });
    let mut stdout = child.stdout.take().expect("piped");
    let (mut part, mut done, mut stopped) = ([0u8; 4096], 0.0, Ok(()));
    while let Ok(n @ 1..) = stdout.read(&mut part) {
        done = percent(&String::from_utf8_lossy(&part[..n])).unwrap_or(done);
        stopped = progress(done);
        if stopped.is_err() {
            let _ = child.kill();
            break;
        }
    }
    let status = child.wait().at(tool)?;
    let errors = errors.join().unwrap_or_default();
    stopped?;
    match status.code() {
        Some(0) => Ok(None),
        Some(1) => Ok(Some(errors)),
        _ if errors.to_lowercase().contains("password") => Err(Error::Password(name.to_owned())),
        _ => Err(Error::Archive(format!("{name}: {errors}"))),
    }
}

/// 7-Zip was told to leave links out. This is for one that does not know how.
fn drop_links(dir: &Path) -> Result<()> {
    for e in walkdir::WalkDir::new(dir).into_iter().flatten().filter(|e| e.path_is_symlink()) {
        fs::remove_file(e.path()).or_else(|_| fs::remove_dir(e.path())).at(e.path())?;
    }
    Ok(())
}

/// Zips `files` as `(name in the archive, path)`.
pub fn create_zip(target: &Path, files: &[(String, PathBuf)]) -> Result<()> {
    create(target, &["-tzip"], files)
}

/// Packs `files` as `(name in the archive, path)`; `options` are those of
/// 7-Zip. An archive that could not be finished does not stay.
pub fn create(target: &Path, options: &[&str], files: &[(String, PathBuf)]) -> Result<()> {
    let tool = seven_zip()?;
    // 7-Zip takes names as they are on the disk, so others need a copy.
    let common = files.first().and_then(|(name, path)| base_of(path, name));
    let same = common.filter(|base| files.iter().all(|(name, path)| base_of(path, name).as_ref() == Some(base)));
    let work = fsx::TempDir::new(&std::env::temp_dir(), "pack")?;
    let base = match same {
        Some(base) => base,
        None => {
            let copy = work.0.join("files");
            for (name, path) in files {
                let to = copy.join(name);
                fs::create_dir_all(to.parent().unwrap_or(&copy)).at(&to)?;
                fs::copy(path, &to).at(path)?;
            }
            copy
        }
    };
    let list = work.0.join("list.txt");
    let names: Vec<&str> = files.iter().map(|(name, _)| name.as_str()).collect();
    fs::write(&list, names.join("\n")).at(&list)?;

    let target = std::path::absolute(target).at(target)?;
    let tmp = target.with_file_name(format!("{}.tmp-{}", fsx::name_of(&target), fsx::unique()));
    let mut command = Command::new(&tool);
    let mut from = OsString::from("-i@");
    from.push(&list);
    command.current_dir(&base).arg("a").args(options).arg(from).arg("--").arg(&tmp);
    run(&tool, command, &fsx::name_of(&target), &mut |_| Ok(()))
        .and_then(|()| fs::rename(&tmp, &target).at(&target))
        .inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })
}

/// Packs all that is in `dir`, with the file `first` by itself before the
/// rest, where [`read_one`] finds it at once. All or nothing.
pub fn pack_folder(target: &Path, options: &[&str], dir: &Path, first: &str, progress: Progress) -> Result<()> {
    let tool = seven_zip()?;
    let target = std::path::absolute(target).at(target)?;
    let name = fsx::name_of(&target);
    // 7-Zip leaves files of its own when it is stopped, so in a folder.
    let work = fsx::TempDir::new(target.parent().unwrap_or(&target), &format!("{name}.tmp"))?;
    let tmp = work.0.join("pack.7z");
    let entries = fs::read_dir(dir).at(dir)?.flatten().map(|e| e.file_name().to_string_lossy().into_owned());
    let rest: Vec<String> = entries.filter(|n| n != first).collect();
    let list = work.0.join("list.txt");
    for (names, options) in [(first, &["-t7z", "-mx0"][..]), (&rest.join("\n"), options)] {
        fs::write(&list, names).at(&list)?;
        let mut from = OsString::from("-i@");
        from.push(&list);
        let mut command = Command::new(&tool);
        command.current_dir(dir).arg("a").args(options).arg("-spd").arg(from).arg("--").arg(&tmp);
        if let Some(text) = run_strict(&tool, command, &name, progress)? {
            return Err(Error::Archive(format!("{name}: {text}")));
        }
    }
    fs::rename(&tmp, &target).at(&target)
}

/// The file `name` at the root of an archive, if it is there and not behind a
/// password. For small ones.
pub fn read_one(file: &Path, name: &str) -> Option<Vec<u8>> {
    const MOST: u64 = 4 << 20;
    let mut command = Command::new(seven_zip().ok()?);
    command.args(["x", "-so", "-y", "-p", "-bso0", "-bsp0", "-bse0", "-spd", "--"]).arg(file).arg(name);
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    crate::platform::hide_console(&mut command);
    let mut child = command.spawn().ok()?;
    let mut data = Vec::new();
    let read = child.stdout.take().expect("piped").take(MOST).read_to_end(&mut data);
    let _ = child.kill();
    let _ = child.wait();
    (read.is_ok() && !data.is_empty()).then_some(data)
}

/// The folder in which `path` is called `name`.
fn base_of(path: &Path, name: &str) -> Option<PathBuf> {
    let path = std::path::absolute(path).ok()?;
    let mut base = path.as_path();
    for part in Path::new(name).components().rev() {
        if base.file_name()? != part.as_os_str() {
            return None;
        }
        base = base.parent()?;
    }
    Some(base.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unpacked(file: &Path, dir: &Path, password: Option<&str>) -> Result<()> {
        extract(file, dir, password, &mut |_| Ok(()))
    }

    /// Names and content below `dir`, in order.
    fn content(dir: &Path) -> Vec<(String, Vec<u8>)> {
        let files = walkdir::WalkDir::new(dir).into_iter().flatten().filter(|e| !e.file_type().is_dir());
        let mut list: Vec<_> = files
            .map(|e| {
                let name = e.path().strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
                (name, if e.path_is_symlink() { b"a link".to_vec() } else { fs::read(e.path()).unwrap() })
            })
            .collect();
        list.sort();
        list
    }

    /// A folder with a few files to pack.
    fn source(dir: &Path) -> (PathBuf, Vec<(String, PathBuf)>) {
        let src = dir.join("src");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("sub/ż 雷.ini"), "x").unwrap();
        let noise: Vec<u8> = (0..50_000u32).flat_map(|i| (i.wrapping_mul(i) % 251).to_le_bytes()).collect();
        fs::write(src.join("a.dds"), noise).unwrap();
        fs::write(src.join("-b.buf"), vec![7; 90_000]).unwrap();
        let list = content(&src).into_iter().map(|(n, _)| (n.clone(), src.join(n))).collect();
        (src, list)
    }

    #[test]
    fn packs_and_unpacks() {
        let t = tempfile::tempdir().unwrap();
        let (src, files) = source(t.path());
        for (name, options) in [
            ("a.zip", &["-tzip"][..]),
            ("a.7z", &["-t7z"]),
            ("a.tar", &["-ttar"]),
            ("parts.7z", &["-t7z", "-v20k", "-mx0"]),
            ("secret.zip", &["-tzip", "-pkey 1", "-mem=AES256"]),
            ("secret.7z", &["-t7z", "-pżółw 1", "-mhe=on"]),
        ] {
            let mut file = t.path().join(name);
            if name.starts_with("parts") {
                // Parts cannot be renamed as one, so without `create`.
                let mut c = Command::new(seven_zip().unwrap());
                c.current_dir(&src).arg("a").args(options).arg(&file).arg(".");
                assert!(c.output().unwrap().status.success());
                file = t.path().join("parts.7z.001");
            } else {
                create(&file, options, &files).unwrap();
            }
            let out = t.path().join(format!("{name} out"));
            if name.starts_with("secret") {
                for wrong in [None, Some("other")] {
                    assert!(matches!(unpacked(&file, &out, wrong), Err(Error::Password(n)) if n == name), "{name}");
                    assert!(!out.exists());
                }
            }
            let mut last = 0.0;
            let password = options[1..].first().and_then(|o| o.strip_prefix("-p"));
            extract(&file, &out, password, &mut |p| { last = p; Ok(()) }).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!((content(&out), last), (content(&src), 1.0), "{name}");
        }
        // Under names they do not have on the disk.
        let zip = t.path().join("renamed.zip");
        create_zip(&zip, &[("in/one.ini".into(), src.join("sub/ż 雷.ini")), ("two".into(), src.join("a.dds"))]).unwrap();
        let out = t.path().join("renamed");
        unpacked(&zip, &out, None).unwrap();
        assert_eq!(content(&out).iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["in/one.ini", "two"]);
    }

    #[test]
    fn a_packed_tar_is_unpacked_twice() {
        let t = tempfile::tempdir().unwrap();
        let (src, files) = source(t.path());
        let tar = t.path().join("a.tar");
        create(&tar, &["-ttar"], &files).unwrap();
        for (ext, kind) in [("gz", "-tgzip"), ("bz2", "-tbzip2"), ("xz", "-txz")] {
            let file = t.path().join(format!("a.tar.{ext}"));
            create(&file, &[kind], &[("a.tar".into(), tar.clone())]).unwrap();
            let out = t.path().join(ext);
            unpacked(&file, &out, None).unwrap();
            assert_eq!(content(&out), content(&src), "{ext}");
        }
    }

    #[test]
    fn rar() {
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/archives");
        let t = tempfile::tempdir().unwrap();
        let get = |name: &str, password: Option<&str>| {
            let out = t.path().join(fsx::unique());
            unpacked(&samples.join(name), &out, password).map(|()| content(&out))
        };
        for name in ["rar3-solid.rar", "rar5-solid.rar"] {
            let files = get(name, None).unwrap();
            assert!(files.len() == 2 && files.iter().all(|(_, d)| d.len() == 2048), "{name}");
        }
        assert_eq!(get("rar5-symlink-unix.rar", None).unwrap().len(), 1, "links are left out");
        // 7-Zip for Windows misreads names an old RAR wrote on Unix.
        let names = get("unicode.rar", None).unwrap();
        assert!(names.len() == 2 && (cfg!(windows) || names.iter().any(|(n, _)| n == "уииоотивл.txt")));
        assert_eq!(get("rar5-hpsw.rar", Some("password")).unwrap().len(), 2);
        for wrong in [None, Some("other")] {
            assert!(matches!(get("rar5-hpsw.rar", wrong), Err(Error::Password(n)) if n == "rar5-hpsw.rar"));
        }
        let same = get("rar5-dups.rar", None).unwrap();
        assert!(same.len() == 9 && same.iter().all(|(_, d)| *d == same[0].1), "{same:?}");
    }

    #[test]
    fn a_cancelled_or_broken_archive_leaves_nothing() {
        let t = tempfile::tempdir().unwrap();
        let (zip, out) = (t.path().join("a.zip"), t.path().join("out"));
        create_zip(&zip, &source(t.path()).1).unwrap();
        let r = extract(&zip, &out, None, &mut |_| Err(Error::Cancelled));
        assert!(matches!(r, Err(Error::Cancelled)) && !out.exists());
        let half = fs::read(&zip).unwrap();
        fs::write(&zip, &half[..half.len() / 2]).unwrap();
        assert!(matches!(unpacked(&zip, &out, None), Err(Error::Archive(_))) && !out.exists());
    }

    #[test]
    fn knows_archives() {
        for yes in ["a.zip", "A.RAR", "a.7z.001", "a.tar.zst", "a.part1.rar", "a.part01.rar", "a.part.rar"] {
            assert!(is_archive(yes) && !is_later_part(yes), "{yes}");
        }
        for no in ["zip", "a.ini", "azip", "a.001", ".zip", "a.b.001"] {
            assert!(!is_archive(no) && !is_later_part(no), "{no}");
        }
        for later in ["a.part2.rar", "a.part10.RAR", "a.7z.002", "a.zip.010", "a.r00", "a.z01"] {
            assert!(!is_archive(later) && is_later_part(later), "{later}");
        }
    }

    #[test]
    fn reads_the_progress_of_7_zip() {
        assert_eq!(percent("  0%\u{8}\u{8}\u{8} 42% 17 - a.ini"), Some(0.42));
        assert_eq!(percent("100%"), Some(1.0));
        assert_eq!(percent("Everything is Ok"), None);
    }
}
