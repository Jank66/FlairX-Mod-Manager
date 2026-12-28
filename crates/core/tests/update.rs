//! Updates from end to end, with real processes. This test is the program,
//! too: copies of it, with a version at their end, are installed, updated
//! from a server on this computer, and killed on the way.

use std::fs;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use flairx_core::instance::{Instance, Request};
use flairx_core::queue::{JobState, Queue};
use flairx_core::settings::Paths;
use flairx_core::{APP_VERSION, archive, fsx, update};

const MARK: &str = "\nversion of this copy: ";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match version_of(&std::env::current_exe().unwrap()) {
        Some(version) => program(&version, &args),
        // A launcher that was removed while it started.
        None if !std::env::current_exe().unwrap().exists() => {}
        // Cargo asks every test for a list.
        None if args.iter().any(|a| a == "--list") => {}
        None => {
            // Cargo sets it for `cargo run`. The copies are installed programs.
            unsafe { std::env::remove_var("FLAIRX_HOME") };
            println!("updates_while_the_overlay_runs");
            updates_while_the_overlay_runs();
            println!("refuses_what_is_not_right");
            refuses_what_is_not_right();
            println!("survives_being_killed");
            survives_being_killed();
            println!("replaces_version_4");
            replaces_version_4();
            println!("update: ok");
        }
    }
}

// The program.

fn version_of(exe: &Path) -> Option<String> {
    // The old launcher goes while somebody looks.
    let mut file = fs::File::open(exe).ok()?;
    file.seek(SeekFrom::End(-64)).unwrap();
    let mut end = vec![];
    file.read_to_end(&mut end).unwrap();
    let end = String::from_utf8_lossy(&end).into_owned();
    end.split_once(MARK).map(|(_, v)| v.to_owned())
}

fn program(version: &str, args: &[String]) {
    let paths = Paths::portable();
    match args.first().map(String::as_str) {
        Some("--version") => return println!("{version}"),
        // The overlay, which ends with the main window, and version 4.
        Some("--overlay") => return drop(std::io::stdin().read_line(&mut String::new())),
        Some("--sleep") => return std::thread::sleep(Duration::from_secs(1)),
        _ => {}
    }
    // The one that is in the place of the old launcher.
    if version == "leads" {
        return flairx_launcher::run().unwrap();
    }
    if let Some(result) = update::take_over(args, |e| println!("{e}")) {
        return result.unwrap();
    }
    let Some(_lock) = Instance::acquire(&paths, Request::Show, Duration::from_secs(10)).unwrap() else { return };
    update::move_in(&paths).unwrap();
    if update::resume(&paths) {
        return;
    }
    update::clean_up(&paths);
    let ran = paths.settings("ran");
    fs::write(&ran, format!("{}{version}\n", fs::read_to_string(&ran).unwrap_or_default())).unwrap();
    if let [_, url] = args {
        let mut overlay =
            Command::new(std::env::current_exe().unwrap()).arg("--overlay").stdin(Stdio::piped()).spawn().unwrap();
        prepare(url, &paths, &std::env::current_exe().unwrap()).unwrap();
        update::start_staged(&paths.base, &std::env::current_exe().unwrap()).unwrap();
        drop(overlay.stdin.take());
        overlay.wait().unwrap();
    }
    wait("version 4 to be gone", || !paths.base.join(update::V4_LAUNCHER).exists());
}

/// Runs in the queue, as in the program.
fn prepare(url: &str, paths: &Paths, exe: &Path) -> Result<(), String> {
    let release = update::check_at(url).map_err(|e| e.to_string())?.ok_or("no release")?;
    let queue = Queue::new(Arc::new(|| {}));
    let (paths, exe) = (paths.clone(), exe.to_owned());
    queue.push("update", "", move |ctx| update::prepare(&release, &paths, &exe, ctx));
    loop {
        match &queue.jobs()[0].state {
            JobState::Done => return Ok(()),
            JobState::Failed(e) => return Err(e.clone()),
            _ => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

// What the tests need.

#[track_caller]
fn wait(what: &str, done: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(60);
    while !done() {
        assert!(Instant::now() < until, "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn write(root: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        fsx::write_atomic(&root.join(name), text).unwrap();
    }
}

fn read(path: PathBuf) -> String {
    fs::read_to_string(&path).unwrap_or_else(|e| format!("{}: {e}", path.display()))
}

/// This test as the program `version`.
fn make_program(at: &Path, version: &str) {
    fs::create_dir_all(at.parent().unwrap()).unwrap();
    fs::copy(std::env::current_exe().unwrap(), at).unwrap();
    let mut file = fs::OpenOptions::new().append(true).open(at).unwrap();
    write!(file, "{MARK}{version}").unwrap();
}

const NEW: [(&str, &str); 5] = [
    ("LICENSE", "new"),
    ("Assets/new", "new"),
    ("Assets/both", "new"),
    ("Language/en.json", "{}"),
    (update::MANIFEST, "Assets/both\nAssets/files.txt\nAssets/new\nLICENSE\nLanguage/en.json"),
];

/// A folder with version 5.3 that the user has worked with.
fn install(root: &Path) -> PathBuf {
    let exe = root.join(if cfg!(windows) { "My FlairX.exe" } else { "my flairx" });
    make_program(&exe, APP_VERSION);
    write(root, &[
        ("Assets/both", "old"),
        ("Assets/old/gone", "old"),
        ("Assets/mine", "mine"),
        (update::MANIFEST, "Assets/both\nAssets/files.txt\nAssets/old/gone\nLanguage/en.json"),
        ("Language/en.json", "old"),
        ("Language/mine.json", "mine"),
        ("Settings/Settings.json", "{\"Mine\":1}"),
        ("XXMI/mod.ini", "mine"),
    ]);
    exe
}

fn check_updated(root: &Path, exe: &Path) {
    assert_eq!(version_of(exe).as_deref(), Some("99.0"));
    for (name, text) in NEW.iter().chain(&[("Assets/mine", "mine"), ("Language/mine.json", "mine")]) {
        assert_eq!(read(root.join(name)), *text, "{name}");
    }
    assert_eq!(read(root.join("Settings/Settings.json")), "{\"Mine\":1}");
    assert_eq!(read(root.join("XXMI/mod.ini")), "mine");
    assert!(!root.join("Assets/old").exists() && !root.join(".fxmm-update").exists());
}

/// All files of a folder, as they are named in an archive.
fn entries(dir: &Path, top: &str) -> Vec<(String, PathBuf)> {
    let files = walkdir::WalkDir::new(dir).into_iter().flatten().filter(|e| e.file_type().is_file());
    files.map(|e| (format!("{top}{}", e.path().strip_prefix(dir).unwrap().display()), e.into_path())).collect()
}

/// A release on a server that breaks off in the middle of a file at first.
struct Server {
    url: String,
    _files: tempfile::TempDir,
}

fn release(version: &str, program: &str, spoil: impl Fn(&Path)) -> Server {
    let files = tempfile::tempdir().unwrap();
    let (root, package) = (files.path().to_owned(), files.path().join("p"));
    make_program(&package.join(update::EXE), program);
    write(&package, &NEW);
    let name = if cfg!(windows) { update::WINDOWS_PACKAGE } else { update::LINUX_PACKAGE };
    let archive = root.join(name);
    let list = entries(&package, "FlairX-Mod-Manager/");
    if cfg!(windows) {
        archive::create_zip(&archive, &list).unwrap();
    } else {
        let tar = root.join("p.tar");
        archive::create(&tar, &["-ttar"], &list).unwrap();
        archive::create(&archive, &["-tgzip"], &[("p.tar".into(), tar.clone())]).unwrap();
    }
    write(&root, &[(update::CHECKSUMS, &format!("{}  {name}\n", update::sha256_of(&archive).unwrap()))]);
    spoil(&archive);

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let link = |n: &str| format!(r#"{{"name":"{n}","url":"{url}/{n}"}}"#);
    let releases = format!(
        r#"[{{"tag_name":"v{version}","description":"text","assets":{{"links":[{},{}]}}}}]"#,
        link(update::CHECKSUMS),
        link(name)
    );
    write(&root, &[("releases", &releases)]);
    let asked = Arc::new(AtomicUsize::new(0));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (root, asked) = (root.clone(), asked.clone());
            std::thread::spawn(move || answer(stream, &root, &asked));
        }
    });
    Server { url: format!("{url}/releases"), _files: files }
}

fn answer(mut stream: TcpStream, root: &Path, asked: &AtomicUsize) -> Option<()> {
    let head: Vec<String> =
        BufReader::new(stream.try_clone().ok()?).lines().map_while(|l| l.ok().filter(|l| !l.is_empty())).collect();
    let name = head.first()?.split(' ').nth(1)?.trim_start_matches('/').to_owned();
    let data = fs::read(root.join(&name)).ok()?;
    let range = head.iter().find_map(|l| l.to_lowercase().strip_prefix("range: bytes=").map(str::to_owned));
    let (from, to) = match &range {
        Some(r) => r.split_once('-').map(|(a, b)| (a.parse().unwrap_or(0), b.parse().unwrap_or(data.len() - 1)))?,
        None => (0, data.len() - 1),
    };
    let status = if range.is_some() { "206 Partial Content" } else { "200 OK" };
    let mut part = &data[from..=to];
    write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\n", part.len()).ok()?;
    write!(stream, "Content-Range: bytes {from}-{to}/{}\r\nConnection: close\r\n\r\n", data.len()).ok()?;
    if part.len() > 1000 && asked.fetch_add(1, Ordering::Relaxed) < 2 {
        part = &part[..part.len() / 2];
    }
    stream.write_all(part).ok()
}

// The tests.

fn updates_while_the_overlay_runs() {
    let (server, t) = (release("99.0", "99.0", |_| {}), tempfile::tempdir().unwrap());
    let exe = install(t.path());
    assert!(Command::new(&exe).args(["--update", &server.url]).status().unwrap().success());
    wait("the new version", || read(t.path().join("Settings/ran")).ends_with("99.0\n"));
    assert_eq!(read(t.path().join("Settings/ran")), format!("{APP_VERSION}\n99.0\n"));
    check_updated(t.path(), &exe);
}

fn refuses_what_is_not_right() {
    let t = tempfile::tempdir().unwrap();
    let (exe, paths) = (install(t.path()), Paths { base: t.path().into() });
    let add_a_byte = |f: &Path| fs::OpenOptions::new().append(true).open(f).unwrap().write_all(b"x").unwrap();
    let e = prepare(&release("99.0", "99.0", add_a_byte).url, &paths, &exe).unwrap_err();
    assert!(e.contains("checksum"), "{e}");
    let e = prepare(&release("99.0", "98.0", |_| {}).url, &paths, &exe).unwrap_err();
    assert!(e.contains("98.0"), "{e}");
    assert_eq!(prepare(&release(APP_VERSION, "", |_| {}).url, &paths, &exe).unwrap_err(), "no release");
    assert!(!t.path().join(".fxmm-update").exists() && read(t.path().join("Assets/both")) == "old");
    // Nobody may write here, not even root.
    #[cfg(target_os = "linux")]
    {
        let e = prepare(&release("99.0", "99.0", |_| {}).url, &Paths { base: "/sys".into() }, &exe).unwrap_err();
        assert_eq!(e, flairx_core::Error::NoAccess("/sys".into()).to_string());
    }
}

/// A quick copy: the programs are big.
fn link_tree(from: &Path, to: &Path) {
    for (name, path) in entries(from, "").into_iter().filter(|(n, _)| !n.contains("/work-")) {
        let to = to.join(name);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::hard_link(path, to).unwrap();
    }
}

fn kill_after(mut child: Child, delay: Duration) {
    std::thread::sleep(delay);
    let _ = child.kill();
    child.wait().unwrap();
}

fn survives_being_killed() {
    let (server, prepared) = (release("99.0", "99.0", |_| {}), tempfile::tempdir().unwrap());
    let exe = install(prepared.path());
    prepare(&server.url, &Paths { base: prepared.path().into() }, &exe).unwrap();
    for i in 0..60 {
        let t = tempfile::tempdir().unwrap();
        link_tree(prepared.path(), t.path());
        let exe = t.path().join(exe.file_name().unwrap());
        let staged = t.path().join(".fxmm-update/ready").join(update::EXE);
        let staged = Command::new(staged).arg("--finish-update").args([t.path(), &exe]).spawn().unwrap();
        kill_after(staged, Duration::from_micros(i * 500));
        // The user starts it again, whichever version that is now.
        assert!(Command::new(&exe).arg("--wait").status().unwrap().success());
        wait("the new version", || read(t.path().join("Settings/ran")).ends_with("99.0\n"));
        check_updated(t.path(), &exe);
    }
}

/// Does with the archive for version 4 what version 4.3.0.1 does:
/// `UpdateChecker.DownloadAndInstallUpdateAsync` up to the start of the
/// updater. That only starts the program of the package, so to kill that one
/// on the way it is started here itself with `direct`.
fn start_like_version_4(archive: &Path, root: &Path, more: &[&str], direct: bool) -> Child {
    let work = root.join(".fxmm-update");
    let _ = fs::remove_dir_all(&work);
    let mut source = work.join("extracted");
    archive::extract(archive, &source, None, &mut |_| Ok(())).unwrap();
    source = fsx::content_root(&source);
    let launcher = source.join(update::V4_LAUNCHER);
    assert!(source.join("app").join(update::V4_PROGRAM).is_file() && launcher.is_file());
    let updater = work.join("FlairX Mod Manager Updater.exe");
    fs::copy(launcher, &updater).unwrap();
    for exe in [&updater, &source.join(update::EXE), &source.join("app").join(update::V4_PROGRAM)] {
        make_program_run(exe);
    }
    let mut command = Command::new(if direct { source.join(update::EXE) } else { updater });
    command.arg("--apply-update").arg("--source").arg(source).arg("--target").arg(root);
    command.args(["--wait-pid", "4"]).args(more).current_dir(work).spawn().unwrap()
}

fn replaces_version_4() {
    let files = tempfile::tempdir().unwrap();
    let (package, archive) = (files.path().join("p"), files.path().join(update::V4_PACKAGE));
    make_program(&package.join(update::EXE), APP_VERSION);
    make_program(&package.join(update::V4_LAUNCHER), "leads");
    make_program(&package.join("app").join(update::V4_PROGRAM), "leads");
    write(&package, &NEW);
    archive::create_zip(&archive, &entries(&package, "")).unwrap();

    // To the end, without the old settings, unpacked by hand and started in
    // three ways, then with the updater killed on the way.
    enum Way {
        Updater(&'static [&'static str]),
        ByHand(&'static str),
        Killed(Duration),
    }
    let by_hand = [update::V4_LAUNCHER, update::EXE, "app/FlairX Mod Manager.exe"];
    let ways = [Way::Updater(&[]), Way::Updater(&["--clear-settings"])].into_iter().chain(by_hand.map(Way::ByHand));
    for way in ways.chain((0..20).map(|i| Way::Killed(Duration::from_millis(i * 25)))) {
        let t = tempfile::tempdir().unwrap();
        let (root, app) = (t.path(), t.path().join("app"));
        let (launcher, program) = (root.join(update::V4_LAUNCHER), app.join(update::V4_PROGRAM));
        make_program(&launcher, "launcher");
        make_program(&program, "4.3.0.1");
        write(&app, &[
            ("FlairX Mod Manager.dll", ""),
            ("FlairX Mod Manager.deps.json", ""),
            ("pl-PL/Microsoft.ui.xaml.dll.mui", ""),
            ("Assets/both", "old"),
            ("Assets/KenneyFonts/a.ttf", ""),
            ("Language/en.json", "old"),
            ("Settings/Settings.json", r#"{"Mine":1,"GameXXMIRootPaths":{"ZZMI":"..\\Mine"}}"#),
            ("Settings/Presets/ZZ/a.json", "mine"),
            ("Settings/Favorites.json", "{}"),
            ("Settings/launcher.log", ""),
            ("Settings/ZZMI-ActiveMods.json", ""),
            ("Settings/Settings.json.tmp-1", ""),
            ("Settings/Functions/a.json", ""),
            ("Settings/Temp/a/b", ""),
            ("XXMI/ZZMI/Mods/a.dll", "mine"),
            ("My folder/x.txt", "mine"),
        ]);
        let clear = matches!(way, Way::Updater([_, ..]));
        match way {
            Way::Updater(more) => {
                let mut running = Command::new(&program).arg("--sleep").spawn().unwrap();
                assert!(start_like_version_4(&archive, root, more, false).wait().unwrap().success());
                running.wait().unwrap();
            }
            Way::ByHand(name) => {
                archive::extract(&archive, root, None, &mut |_| Ok(())).unwrap();
                for exe in by_hand {
                    make_program_run(&root.join(exe));
                }
                assert!(Command::new(root.join(name)).status().unwrap().success());
            }
            Way::Killed(delay) => {
                kill_after(start_like_version_4(&archive, root, &[], true), delay);
                // The launcher of version 4 finds its program, or one that
                // leads to the new version.
                if version_of(&launcher).as_deref() == Some("launcher") {
                    if version_of(&program).as_deref() == Some("4.3.0.1") {
                        assert!(app.join("FlairX Mod Manager.dll").is_file() && app.join("Settings").is_dir());
                        // It offers the update again.
                        assert!(start_like_version_4(&archive, root, &[], false).wait().unwrap().success());
                    } else {
                        assert!(Command::new(&program).status().unwrap().success());
                    }
                } else if launcher.exists() {
                    // It may be on its way out already.
                    let _ = Command::new(&launcher).status();
                }
            }
        }
        wait("the new version", || read(root.join("Settings/ran")).ends_with(&format!("{APP_VERSION}\n")));
        wait("version 4 to be gone", || !launcher.exists() && !program.exists());
        assert_eq!(version_of(&root.join(update::EXE)).as_deref(), Some(APP_VERSION));
        for (name, text) in NEW.iter().chain(&[("XXMI/ZZMI/Mods/a.dll", "mine"), ("app/My folder/x.txt", "mine")]) {
            assert_eq!(read(root.join(name)), *text, "{name}");
        }
        assert_eq!(root.join("Settings/Presets/ZZ/a.json").exists(), !clear);
        assert_eq!(read(root.join("Settings/Settings.json")).contains(r#"".\\Mine""#), !clear);
        let names = |dir: &Path| {
            let mut names: Vec<_> = fs::read_dir(dir).unwrap().flatten().map(|e| fsx::name_of(&e.path())).collect();
            names.sort();
            names
        };
        // Only what somebody put there.
        assert_eq!(names(&app), ["My folder"]);
        let left = names(root);
        let mut settings = names(&root.join("Settings"));
        settings.retain(|n| !["instance.lock", "Application.log", "ran"].contains(&&**n));
        assert_eq!(settings, if clear { vec![] } else { vec!["Favorites.json", "Presets", "Settings.json"] });
        let mut wanted = [update::EXE, "Assets", "LICENSE", "Language", "Settings", "XXMI", "app"];
        wanted.sort();
        assert_eq!(left, wanted);
    }
}

/// Archives for Windows do not say what is a program.
fn make_program_run(_file: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(_file, fs::Permissions::from_mode(0o755)).unwrap();
    }
}
