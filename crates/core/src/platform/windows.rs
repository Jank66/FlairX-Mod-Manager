use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Security::Cryptography::{
    CERT_STORE_ADD_REPLACE_EXISTING, CERT_STORE_PROV_SYSTEM_W, CERT_SYSTEM_STORE_CURRENT_USER, CERT_SYSTEM_STORE_LOCAL_MACHINE,
    CertAddEncodedCertificateToStore, CertCloseStore, CertOpenStore, X509_ASN_ENCODING,
};
use windows_sys::Win32::Security::{
    DuplicateTokenEx, GetTokenInformation, SecurityImpersonation, TOKEN_ADJUST_DEFAULT, TOKEN_ADJUST_SESSIONID,
    TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation, TokenPrimary,
};
use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::{
    CreateProcessWithTokenW, GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, STARTUPINFOW, TerminateProcess,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC,
    MapVirtualKeyW, SendInput, VK_F10, VkKeyScanW,
};
use windows_sys::Win32::UI::Shell::{
    FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW,
    ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetShellWindow, GetWindowThreadProcessId, SW_SHOWNORMAL};

use crate::error::{Error, Result};
use crate::fsx;
use crate::game::Game;
use crate::chord::{Chord, Pressed};

pub fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

pub fn trash(path: &Path) -> Result<()> {
    // The shell wants a full path with backslashes and a second zero.
    let full = std::path::absolute(path).map_err(|source| Error::Io { path: path.into(), source })?;
    let mut from = wide(full);
    from.push(0);
    // Something may have the folder open for a moment, see `fsx::move_dir`.
    for attempt in 0..5 {
        let start = Instant::now();
        let (code, aborted) = delete(&from);
        if code == 0 && !path.exists() {
            return Ok(());
        }
        log::warn!("the recycle bin did not take {}: {code:#x}", path.display());
        // The user said no. A folder that is in use counts as aborted, too,
        // but nobody answers a question that fast.
        if aborted && start.elapsed() > Duration::from_millis(300) {
            break;
        }
        std::thread::sleep(Duration::from_millis(60 * (attempt + 1)));
    }
    Err(Error::Locked(fsx::name_of(path)))
}

/// `from` ends with two zeros. Returns the code and whether it was aborted.
fn delete(from: &[u16]) -> (i32, bool) {
    // SAFETY: zero is valid for every field; `from` outlives the call.
    unsafe {
        let mut op: SHFILEOPSTRUCTW = std::mem::zeroed();
        op.wFunc = FO_DELETE;
        op.pFrom = from.as_ptr();
        // Asks only where the bin cannot take the item, as on a USB stick.
        op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOF_WANTNUKEWARNING) as _;
        (SHFileOperationW(&mut op), op.fAnyOperationsAborted != 0)
    }
}

fn shell(target: &std::ffi::OsStr, args: &str, dir: Option<&Path>) -> Result<()> {
    let (verb, file, args) = (wide("open"), wide(target), wide(args));
    let dir = dir.map(wide);
    let dir_ptr = dir.as_ref().map_or(std::ptr::null(), |d| d.as_ptr());
    // SAFETY: all pointers are to zero terminated strings that outlive the call.
    let code = unsafe {
        ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), args.as_ptr(), dir_ptr, SW_SHOWNORMAL)
    };
    if code as usize > 32 { Ok(()) } else { Err(Error::msg(format!("cannot open {}", target.to_string_lossy()))) }
}

/// What an administrator starts has his rights, too, and a browser should not.
/// So this program runs once more as the user, to open it from there.
pub fn open(target: &str) -> Result<()> {
    if is_admin() && start_as_user(&[super::OPEN, target]) {
        return Ok(());
    }
    open_here(target)
}

pub fn open_here(target: &str) -> Result<()> {
    shell(target.as_ref(), "", None)
}

/// The token of a process, closed with this.
struct Token(HANDLE);

impl Token {
    fn of(process: HANDLE, access: u32) -> Option<Self> {
        let mut token = std::ptr::null_mut();
        // SAFETY: the pointer is valid for the call.
        (unsafe { OpenProcessToken(process, access, &mut token) } != 0).then_some(Self(token))
    }
}

impl Drop for Token {
    fn drop(&mut self) {
        // SAFETY: it is open and closed once.
        unsafe { CloseHandle(self.0) };
    }
}

pub fn is_admin() -> bool {
    static IS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *IS.get_or_init(|| {
        // SAFETY: the function has no requirements.
        let Some(token) = Token::of(unsafe { GetCurrentProcess() }, TOKEN_QUERY) else { return false };
        let (mut is, mut size) = (TOKEN_ELEVATION { TokenIsElevated: 0 }, 0);
        // SAFETY: the size is the one of what the pointer is to.
        let ok = unsafe {
            let to = (&raw mut is).cast();
            GetTokenInformation(token.0, TokenElevation, to, size_of::<TOKEN_ELEVATION>() as u32, &mut size)
        };
        ok != 0 && is.TokenIsElevated != 0
    })
}

pub fn trust(der: &[u8]) -> Result<bool> {
    const CANCELLED: i32 = 1223;
    let place = if is_admin() { CERT_SYSTEM_STORE_LOCAL_MACHINE } else { CERT_SYSTEM_STORE_CURRENT_USER };
    let failed = || {
        let e = std::io::Error::last_os_error();
        if e.raw_os_error() == Some(CANCELLED) { Ok(false) } else { Err(Error::msg(e.to_string())) }
    };
    // SAFETY: the name ends with a zero, the length is the one of the data,
    // and the store is closed once.
    unsafe {
        let store = CertOpenStore(CERT_STORE_PROV_SYSTEM_W, 0, 0, place, wide("ROOT").as_ptr().cast());
        if store.is_null() {
            return failed();
        }
        let (kind, how) = (X509_ASN_ENCODING, CERT_STORE_ADD_REPLACE_EXISTING);
        let none = std::ptr::null_mut();
        let done = CertAddEncodedCertificateToStore(store, kind, der.as_ptr(), der.len() as u32, how, none) != 0;
        // Before another call changes the error.
        let result = if done { Ok(true) } else { failed() };
        CertCloseStore(store, 0);
        result
    }
}

pub fn start_as_admin(args: &str) -> Result<bool> {
    let exe = std::env::current_exe().map_err(|e| Error::msg(e.to_string()))?;
    let dir = exe.parent().map(wide).unwrap_or_else(|| wide(""));
    let (verb, file, args) = (wide("runas"), wide(&exe), wide(args));
    // SAFETY: all pointers are to zero terminated strings that outlive the call.
    let code = unsafe {
        ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), args.as_ptr(), dir.as_ptr(), SW_SHOWNORMAL)
    } as usize;
    match code {
        33.. => Ok(true),
        // The user said no, or may not.
        5 => Ok(false),
        code => Err(Error::msg(format!("Windows could not start FlairX as administrator ({code})"))),
    }
}

/// Starts this program with the rights the desktop has. False if that fails.
fn start_as_user(args: &[&str]) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let mut line = wide(command_line(&exe.to_string_lossy(), args));
    // SAFETY: the strings end with a zero and outlive the calls, what is asked
    // for has the stated sizes, and every handle is closed once.
    unsafe {
        let mut id = 0;
        GetWindowThreadProcessId(GetShellWindow(), &mut id);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if process.is_null() {
            return false;
        }
        let theirs = Token::of(process, TOKEN_DUPLICATE);
        CloseHandle(process);
        let Some(theirs) = theirs else { return false };
        let mut own = std::ptr::null_mut();
        let access = TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_DUPLICATE | TOKEN_ADJUST_DEFAULT | TOKEN_ADJUST_SESSIONID;
        if DuplicateTokenEx(theirs.0, access, std::ptr::null(), SecurityImpersonation, TokenPrimary, &mut own) == 0 {
            return false;
        }
        let own = Token(own);
        let mut start: STARTUPINFOW = std::mem::zeroed();
        start.cb = size_of::<STARTUPINFOW>() as u32;
        let mut started: PROCESS_INFORMATION = std::mem::zeroed();
        let none = std::ptr::null();
        let ok = CreateProcessWithTokenW(own.0, 0, none, line.as_mut_ptr(), 0, none.cast(), none, &start, &mut started);
        if ok == 0 {
            log::warn!("cannot open as the user: {}", std::io::Error::last_os_error());
            return false;
        }
        CloseHandle(started.hThread);
        CloseHandle(started.hProcess);
        true
    }
}

/// Every argument in quotes, as programs take a line apart: a backslash counts
/// as it is, except before a quote.
fn command_line(exe: &str, args: &[&str]) -> String {
    let mut line = format!("\"{exe}\"");
    for a in args {
        let a = a.replace('"', "%22");
        let end = a.len() - a.trim_end_matches('\\').len();
        line += &format!(" \"{a}{}\"", "\\".repeat(end));
    }
    line
}

pub fn launch(program: &Path, args: &[&str]) -> Result<()> {
    shell(program.as_os_str(), &args.join(" "), program.parent())
}

/// Puts a key down or lets it go, for whatever window is in front.
fn key(code: u16, down: bool) -> bool {
    // Those that share their place with the keys of the number pad: without
    // the flag, Shift with an arrow would let go of Shift.
    const EXTENDED: [u16; 14] = [0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2D, 0x2E, 0x6F, 0x90, 0xA3, 0xA5];
    let up = if down { 0 } else { KEYEVENTF_KEYUP };
    let flags = up | if EXTENDED.contains(&code) { KEYEVENTF_EXTENDEDKEY } else { 0 };
    // SAFETY: the function has no requirements.
    let scan = unsafe { MapVirtualKeyW(code.into(), MAPVK_VK_TO_VSC) } as u16;
    let ki = KEYBDINPUT { wVk: code, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 };
    let input = INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } };
    // SAFETY: one valid INPUT of the stated size.
    unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) == 1 }
}

/// Whether Windows took a key. It does not say when it keeps one from a
/// program with more rights.
fn is_down(code: u16) -> bool {
    // SAFETY: the function has no requirements.
    unsafe { GetAsyncKeyState(code.into()) < 0 }
}

fn pause(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

pub fn send_f10(_: &Path) -> Result<bool> {
    let (mut sent, mut arrived) = (false, false);
    // Games look at the keyboard once per frame, and a busy one misses it.
    for again in [true, true, false] {
        let down = key(VK_F10, true);
        pause(50);
        arrived |= is_down(VK_F10);
        sent |= key(VK_F10, false) && down;
        if again {
            pause(150);
        }
    }
    if !arrived && !is_admin() && Game::ALL.into_iter().any(game_runs) {
        return Err(Error::Shielded);
    }
    if sent { Ok(true) } else { Err(Error::msg("F10 could not be sent")) }
}

/// Windows gives keys to the window in front, so that has to be the game, or
/// FlairX, which leaves them alone meanwhile. The game listens to both.
pub fn press(_: &Path, game: Game, chord: &Chord) -> Result<Pressed> {
    let games: Vec<u32> = programs().into_iter().filter(|(_, name)| game.is_program(name)).map(|(id, _)| id).collect();
    if games.is_empty() {
        return Ok(Pressed::NoGame);
    }
    let front = in_front();
    if front != std::process::id() && !games.contains(&front) {
        return Ok(Pressed::NotInFront);
    }
    let codes = chord.codes();
    let mut sent = codes.iter().fold(true, |sent, c| key(*c, true) && sent);
    // Once, as each press is the next step of a mod, but long enough for a
    // game that is slow at the moment.
    pause(100);
    let arrived = codes.last().is_some_and(|c| is_down(*c));
    // Those like Ctrl last, or for a moment it would be another shortcut.
    for c in codes.iter().rev() {
        sent &= key(*c, false);
    }
    Ok(if sent && arrived { Pressed::Sent } else { Pressed::Shielded })
}

/// The process the window in front belongs to.
fn in_front() -> u32 {
    let mut id = 0;
    // SAFETY: no window is allowed, too, and the pointer is valid for the call.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut id) };
    id
}

pub fn game_runs(game: Game) -> bool {
    programs().iter().any(|(_, name)| game.is_program(name))
}

pub fn end_now() -> ! {
    // Not `exit`: that tells every library, and one of a driver may wait for
    // a thread that is gone.
    // SAFETY: the handle is the one for this process.
    unsafe { TerminateProcess(GetCurrentProcess(), 0) };
    std::process::abort()
}

/// Windows ends what is in a job with the last handle to it, which is ours,
/// also when this process crashes or is ended from outside.
pub fn tie(child: &std::process::Child) {
    use std::os::windows::io::AsRawHandle;
    static JOB: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    // SAFETY: the limits have the stated size, and the handles are valid. The
    // one of the job is kept until the end, as that is what it is for.
    unsafe {
        let job = *JOB.get_or_init(|| {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let size = size_of_val(&limits) as u32;
            SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size);
            job as usize
        });
        if AssignProcessToJobObject(job as _, child.as_raw_handle()) == 0 {
            log::warn!("the overlay is on its own");
        }
    }
}

pub fn user_dir() -> Option<PathBuf> {
    Some(std::env::temp_dir())
}

/// All that runs, with the names of the files. This needs no rights, unlike
/// asking the processes, which some games do not allow.
fn programs() -> Vec<(u32, String)> {
    let mut out = Vec::new();
    // SAFETY: the entry says its size, and the handle is closed once.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut p: PROCESSENTRY32W = std::mem::zeroed();
        p.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(list, &mut p);
        while more != 0 {
            let end = p.szExeFile.iter().position(|c| *c == 0).unwrap_or(p.szExeFile.len());
            out.push((p.th32ProcessID, String::from_utf16_lossy(&p.szExeFile[..end])));
            more = Process32NextW(list, &mut p);
        }
        CloseHandle(list);
    }
    out
}

/// The language Windows itself is in, which need not be that of its formats.
pub fn locale() -> String {
    let (mut count, mut buf, mut len) = (0, [0u16; 256], 256);
    // SAFETY: the length matches the buffer.
    let ok = unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, buf.as_mut_ptr(), &mut len) };
    // A list; the first one counts.
    let end = buf.iter().position(|c| *c == 0).unwrap_or(0);
    if ok != 0 && end > 0 { String::from_utf16_lossy(&buf[..end]) } else { "en".into() }
}

pub fn key_of(c: char) -> Option<u16> {
    // SAFETY: the function has no requirements.
    let key = unsafe { VkKeyScanW(u16::try_from(c).ok()?) };
    (key != -1).then_some(key as u16 & 0xFF)
}

pub fn screenshots_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Pictures").join("Screenshots")
}

pub fn hide_console(command: &mut Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

pub fn disk(dir: &Path) -> Option<(u64, u64)> {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let (mut free, mut all) = (0, 0);
    // SAFETY: the text ends with a zero, and the pointers are valid for the call.
    let ok = unsafe { GetDiskFreeSpaceExW(wide(dir).as_ptr(), &mut free, &mut all, std::ptr::null_mut()) };
    (ok != 0).then_some((free, all))
}

/// Where that does not work, on FAT for one, it is only slower.
pub fn allow_holes(file: &std::fs::File) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::IO::DeviceIoControl;
    const FSCTL_SET_SPARSE: u32 = 0x000900C4;
    let mut size = 0;
    let (none, handle) = (std::ptr::null_mut(), file.as_raw_handle());
    // SAFETY: the handle is open, and the call takes and gives no data.
    unsafe { DeviceIoControl(handle, FSCTL_SET_SPARSE, std::ptr::null(), 0, none, 0, &mut size, std::ptr::null_mut()) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_arrive_as_they_were() {
        let line = command_line(r"C:\Mod s\a.exe", &["--open", r"D:\My mods\", r"https://a.example/?q=1&b=2"]);
        assert_eq!(line, r#""C:\Mod s\a.exe" "--open" "D:\My mods\\" "https://a.example/?q=1&b=2""#);
        assert_eq!(command_line("a", &[r#"x" "y"#]), r#""a" "x%22 %22y""#);
    }

    /// Needs a program called like Genshin with its window in front, or with
    /// another one in front to see that nothing is pressed.
    #[test]
    #[ignore = "presses keys"]
    fn presses_for_the_game() {
        for value in ["ctrl shift VK_UP", "h"] {
            println!("{value}: {:?}", press(Path::new(""), Game::Genshin, &Chord::parse(value).unwrap()));
        }
    }
}
