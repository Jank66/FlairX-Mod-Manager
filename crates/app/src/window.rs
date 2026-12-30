//! What the system does for our windows: the blur of the desktop behind the
//! glass, the frame, their place, who has the keyboard.

use flairx_core::settings::Settings;
use rust_glass::Vec2;
use rust_glass::winit::dpi::{PhysicalPosition, PhysicalSize};
use rust_glass::winit::monitor::MonitorHandle;
use rust_glass::winit::window::Window;

use crate::design::Behind;

/// What lies between the desktop and our glass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    /// The live desktop, softly blurred.
    Glass,
    /// The frosted glass of Windows, with its own tint.
    Acrylic,
    /// The wallpaper alone, which costs the system nothing while idle.
    Mica,
    Solid,
}

impl Material {
    pub const NAMES: [&str; 4] = ["Glass", "Acrylic", "Mica", "None"];

    pub fn of(s: &Settings) -> Self {
        match s.window_material.as_str() {
            "Acrylic" => Self::Acrylic,
            "Mica" => Self::Mica,
            "None" => Self::Solid,
            _ => Self::Glass,
        }
    }

    /// The materials this system has.
    pub fn available() -> &'static [&'static str] {
        if !cfg!(windows) {
            &["Glass", "None"]
        } else if sys::build() >= 22_621 {
            &Self::NAMES
        } else {
            &["Glass", "None"]
        }
    }
}

/// Asks the system for what is behind the glass, once per change.
#[derive(Default)]
pub struct Backdrop {
    pub handle: Option<Handle>,
    asked: Option<((Material, bool, bool), Behind)>,
}

impl Backdrop {
    /// What the glass gets to see. A change of the theme of the system asks
    /// again, because winit then sets the frame to that.
    pub fn get(&mut self, material: Material, dark: bool, system_dark: bool) -> Behind {
        // Looked at in every frame: whatever sets the style again, the buttons
        // do not stay.
        if let Some(h) = self.handle {
            sys::hide_system_buttons(h.0);
        }
        let ask = (material, dark, system_dark);
        if let Some((asked, got)) = self.asked
            && asked == ask
        {
            return got;
        }
        let got = Handle::request(self.handle, material, dark);
        log::info!("behind the glass: {material:?} gives {got:?}, system build {}", sys::build());
        self.asked = Some((ask, got));
        got
    }
}

/// Whether the system blurs all that is behind a window, by its own choice.
pub fn compositor_blurs() -> bool {
    sys::compositor_blurs()
}

/// Puts a window where it was, in pixels, or in the middle of the screen if
/// that place is on none.
pub fn place(w: &Window, at: Option<(i32, i32)>, size: Option<(u32, u32)>) {
    let on = |m: &MonitorHandle, (x, y): (i32, i32)| {
        let (p, s) = (m.position(), m.size());
        (p.x..p.x + s.width as i32).contains(&x) && (p.y..p.y + s.height as i32).contains(&y)
    };
    let width = size.map_or(w.outer_size().width, |s| s.0) as i32;
    // The middle of its title bar has to be in reach.
    let known = at.and_then(|(x, y)| w.available_monitors().find(|m| on(m, (x + width / 2, y + 20))));
    let Some(m) = known.clone().or_else(|| w.current_monitor()).or_else(|| w.primary_monitor()) else { return };
    let (corner, screen) = (m.position(), m.size());
    let (wide, high) = size.unwrap_or(w.outer_size().into());
    let size = PhysicalSize::new(wide.min(screen.width), high.min(screen.height));
    let middle = |start: i32, all: u32, own: u32| start + (all - own) as i32 / 2;
    let at = at.filter(|_| known.is_some()).unwrap_or_else(|| {
        (middle(corner.x, screen.width, size.width), middle(corner.y, screen.height, size.height))
    });
    w.set_outer_position(PhysicalPosition::new(at.0, at.1));
    let _ = w.request_inner_size(size);
}

/// The handle of a window, usable from any thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handle(#[cfg_attr(not(windows), allow(dead_code))] isize);

impl Handle {
    pub fn of(w: &Window) -> Option<Self> {
        use rust_glass::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        match w.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(h) => Some(Self(h.hwnd.get())),
            _ => None,
        }
    }

    /// Files that are dropped on a window of an administrator, from programs
    /// that are none. Only on the thread of the window.
    #[cfg(windows)]
    pub fn take_drops(self, on: impl Fn(Vec<std::path::PathBuf>) + 'static) {
        sys::take_drops(self.0, on);
    }

    fn request(this: Option<Self>, material: Material, dark: bool) -> Behind {
        if material == Material::Solid {
            if let Some(h) = this {
                sys::set_material(h.0, material, dark);
            }
            return Behind::Nothing;
        }
        match this {
            Some(h) if sys::set_material(h.0, material, dark) => Behind::Blurred,
            Some(_) => Behind::Sharp,
            // Wayland: the window asked for blur when it was made, and only
            // the compositor of KDE has it.
            None if sys::compositor_blurs() => Behind::Blurred,
            None => Behind::Sharp,
        }
    }

    /// The window in front, of whatever program.
    pub fn in_front() -> Option<Self> {
        sys::in_front().map(Self)
    }
    /// Gives a window the keyboard, even if Windows would rather only let it
    /// blink on the task bar.
    pub fn focus(self) {
        sys::focus(self.0);
    }
    /// Left, top, right and bottom on the screen, in pixels.
    #[cfg(windows)]
    pub fn rect(self) -> Option<(i32, i32, i32, i32)> {
        sys::rect(self.0)
    }
    /// The same of the part of its screen that is free for windows.
    #[cfg(windows)]
    pub fn screen(self) -> Option<(i32, i32, i32, i32)> {
        sys::screen(self.0)
    }
    /// Pixels per point.
    #[cfg(windows)]
    pub fn scale(self) -> Option<f32> {
        sys::scale(self.0)
    }
    /// Shows a window right behind `front`, at x, y, width and height, without
    /// giving it the keyboard.
    #[cfg(windows)]
    pub fn put_behind(self, front: Handle, at: (i32, i32, i32, i32)) {
        sys::put_behind(self.0, front.0, at);
    }
    #[cfg(windows)]
    pub fn conceal(self) {
        sys::conceal(self.0);
    }
    /// Takes a window from the screen, or gives it back. Unlike a hidden one
    /// it keeps the keyboard, so neither that nor a controller is for the game.
    #[cfg(windows)]
    pub fn cloak(self, on: bool) {
        sys::cloak(self.0, on);
    }
    /// The window never gets the keyboard, not even with a click.
    #[cfg(windows)]
    pub fn never_active(self) {
        sys::never_active(self.0);
    }
    /// Where the pointer is inside the window, also while files are dragged
    /// over it, when no pointer events arrive.
    pub fn pointer(self, pixels_per_point: f32) -> Option<Vec2> {
        sys::pointer(self.0).map(|(x, y)| Vec2 { x: x as f32 / pixels_per_point, y: y as f32 / pixels_per_point })
    }
}

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;
    use std::ffi::OsString;
    use std::mem::{size_of, transmute};
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;
    use std::sync::LazyLock;

    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
    };
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, ScreenToClient,
    };
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
    use windows_sys::Win32::UI::Controls::MARGINS;
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{INPUT, SendInput};
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows_sys::Win32::System::Ole::RevokeDragDrop;
    use windows_sys::Win32::UI::Shell::{
        DefSubclassProc, DragAcceptFiles, DragFinish, DragQueryFileW, HDROP, SetWindowSubclass,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, ChangeWindowMessageFilterEx, GWL_STYLE, MSGFLT_ALLOW, WM_COPYDATA, WM_DROPFILES, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, GetWindowThreadProcessId,
        STYLESTRUCT, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow,
        SetWindowLongPtrW, SetWindowPos, WM_STYLECHANGING, WS_SYSMENU,
        GWL_EXSTYLE, GetWindowRect, SWP_HIDEWINDOW, SWP_NOOWNERZORDER, SWP_SHOWWINDOW, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW,
    };
    use windows_sys::{s, w};

    use super::Material;

    /// `ACCENT_POLICY` of user32, which has no header. It is what blurs the
    /// live desktop also while the window is not in front.
    #[repr(C)]
    struct Accent {
        state: u32,
        flags: u32,
        /// Alpha, blue, green, red.
        tint: u32,
        animation: u32,
    }

    #[repr(C)]
    struct Composition {
        attribute: u32,
        data: *mut c_void,
        size: usize,
    }

    const WCA_ACCENT_POLICY: u32 = 19;
    const ACCENT_DISABLED: u32 = 0;
    const ACCENT_BLUR_BEHIND: u32 = 3;
    const ACCENT_ACRYLIC: u32 = 4;

    type SetComposition = unsafe extern "system" fn(HWND, *mut Composition) -> i32;

    /// The build number of Windows: 22000 is the first of Windows 11.
    pub fn build() -> u32 {
        static BUILD: LazyLock<u32> = LazyLock::new(|| {
            type GetVersion = unsafe extern "system" fn(*mut OSVERSIONINFOW) -> i32;
            // SAFETY: the function exists since Windows 2000 and has this
            // signature; it fills in a structure of the size it is told.
            unsafe {
                let Some(f) = GetProcAddress(GetModuleHandleW(w!("ntdll.dll")), s!("RtlGetVersion")) else { return 0 };
                let mut v: OSVERSIONINFOW = std::mem::zeroed();
                v.dwOSVersionInfoSize = size_of::<OSVERSIONINFOW>() as u32;
                transmute::<unsafe extern "system" fn() -> isize, GetVersion>(f)(&mut v);
                v.dwBuildNumber
            }
        });
        *BUILD
    }

    fn set_accent(h: isize, state: u32, tint: u32) -> bool {
        // SAFETY: undocumented, but unchanged since Windows 10 and looked up
        // by name, so a system without it only says no.
        unsafe {
            let Some(f) = GetProcAddress(GetModuleHandleW(w!("user32.dll")), s!("SetWindowCompositionAttribute")) else {
                return false;
            };
            let mut accent = Accent { state, flags: 0, tint, animation: 0 };
            let mut data = Composition {
                attribute: WCA_ACCENT_POLICY,
                data: (&raw mut accent).cast(),
                size: size_of::<Accent>(),
            };
            transmute::<unsafe extern "system" fn() -> isize, SetComposition>(f)(h as _, &mut data) != 0
        }
    }

    fn set_attribute(h: isize, attribute: i32, value: i32) -> bool {
        // SAFETY: both attributes take a 32 bit value.
        unsafe { DwmSetWindowAttribute(h as _, attribute as u32, (&raw const value).cast(), 4) >= 0 }
    }

    /// Takes the style from the window that makes Windows draw buttons of its
    /// own into the frame. The frame is below our glass, so they show through.
    /// Only for the thread of the window.
    pub fn hide_system_buttons(h: isize) {
        const OURS: usize = 1;
        let h = h as HWND;
        // SAFETY: our own window, on its thread, and a function that stays.
        // To set the same function again changes nothing.
        unsafe {
            let kept = SetWindowSubclass(h, Some(without_buttons), OURS, 0) != 0;
            let style = GetWindowLongPtrW(h, GWL_STYLE);
            if style & WS_SYSMENU as isize != 0 {
                log::info!("the window had the buttons of Windows, style {style:x}, kept away: {kept}");
                SetWindowLongPtrW(h, GWL_STYLE, style & !(WS_SYSMENU as isize));
                let keep = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
                SetWindowPos(h, std::ptr::null_mut(), 0, 0, 0, 0, keep | SWP_FRAMECHANGED);
            }
        }
    }

    /// winit sets all styles again whenever the window is maximized or hidden.
    unsafe extern "system" fn without_buttons(
        h: HWND,
        message: u32,
        w: WPARAM,
        l: LPARAM,
        _: usize,
        _: usize,
    ) -> LRESULT {
        // SAFETY: Windows passes a valid structure with this message, and
        // everything goes on to the function of the window.
        unsafe {
            if message == WM_STYLECHANGING && w as i32 == GWL_STYLE {
                (*(l as *mut STYLESTRUCT)).styleNew &= !WS_SYSMENU;
            }
            DefSubclassProc(h, message, w, l)
        }
    }

    pub fn set_material(h: isize, m: Material, dark: bool) -> bool {
        const NONE: i32 = 1;
        let kind = match m {
            Material::Acrylic => 3,
            Material::Mica => 2,
            _ => NONE,
        };
        set_attribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, i32::from(dark));
        // A frame of one pixel keeps the shadow of a window without a title
        // bar. The materials of Windows 11 fill the frame, so there the
        // frame is the whole window.
        let edge = if kind == NONE { 0 } else { -1 };
        let margins = MARGINS {
            cxLeftWidth: edge,
            cxRightWidth: edge,
            cyTopHeight: if edge < 0 { -1 } else { 1 },
            cyBottomHeight: edge,
        };
        // SAFETY: our own window and a valid structure.
        unsafe { DwmExtendFrameIntoClientArea(h as _, &margins) };
        let set = set_attribute(h, DWMWA_SYSTEMBACKDROP_TYPE, kind);
        match m {
            // A tint of nearly nothing: with none at all there is no blur.
            // Acrylic makes windows of Windows 10 lag behind the pointer.
            Material::Glass => {
                set_accent(h, if build() >= 22_000 { ACCENT_ACRYLIC } else { ACCENT_BLUR_BEHIND }, 0x0100_0000)
            }
            Material::Acrylic | Material::Mica => {
                set_accent(h, ACCENT_DISABLED, 0);
                set
            }
            Material::Solid => {
                set_accent(h, ACCENT_DISABLED, 0);
                false
            }
        }
    }

    type Drops = Box<dyn Fn(Vec<PathBuf>)>;

    /// Programs with fewer rights cannot reach what winit takes files with.
    /// The older way can be opened for them.
    pub fn take_drops(h: isize, on: impl Fn(Vec<PathBuf>) + 'static) {
        const OURS: usize = 2;
        /// The files themselves come with this one, which has no name.
        const WM_COPYGLOBALDATA: u32 = 0x49;
        let h = h as HWND;
        let on: Box<Drops> = Box::new(Box::new(on));
        // SAFETY: our own window, on its thread. The function stays, and what
        // it gets is never freed.
        unsafe {
            RevokeDragDrop(h);
            for message in [WM_DROPFILES, WM_COPYDATA, WM_COPYGLOBALDATA] {
                ChangeWindowMessageFilterEx(h, message, MSGFLT_ALLOW, std::ptr::null_mut());
            }
            SetWindowSubclass(h, Some(with_drops), OURS, Box::into_raw(on) as usize);
            DragAcceptFiles(h, 1);
        }
    }

    unsafe extern "system" fn with_drops(h: HWND, message: u32, w: WPARAM, l: LPARAM, _: usize, on: usize) -> LRESULT {
        // SAFETY: `on` is from `take_drops`, and Windows passes a list of files
        // with this message, which is ours to free.
        unsafe {
            if message != WM_DROPFILES {
                return DefSubclassProc(h, message, w, l);
            }
            let list = w as HDROP;
            let count = DragQueryFileW(list, u32::MAX, std::ptr::null_mut(), 0);
            let name = |i| {
                let length = DragQueryFileW(list, i, std::ptr::null_mut(), 0);
                let mut buf = vec![0; length as usize + 1];
                let length = DragQueryFileW(list, i, buf.as_mut_ptr(), buf.len() as u32);
                PathBuf::from(OsString::from_wide(&buf[..length as usize]))
            };
            let files = (0..count).map(name).collect();
            DragFinish(list);
            (*(on as *const Drops))(files);
            0
        }
    }

    pub fn in_front() -> Option<isize> {
        // SAFETY: the function has no requirements.
        let h = unsafe { GetForegroundWindow() };
        (!h.is_null()).then_some(h as isize)
    }

    pub fn focus(h: isize) {
        let h = h as HWND;
        // SAFETY: a stale handle only makes the calls fail.
        unsafe {
            SetForegroundWindow(h);
            if GetForegroundWindow() == h {
                return;
            }
            // Windows only lets the program choose that had the last input. A
            // controller is none, so we make one: a mouse that does not move.
            let nothing: INPUT = std::mem::zeroed();
            SendInput(1, &nothing, size_of::<INPUT>() as i32);
            SetForegroundWindow(h);
            let front = GetForegroundWindow();
            if front == h {
                return;
            }
            // Who shares its input with the window in front may choose the
            // next one.
            let (own, other) = (GetCurrentThreadId(), GetWindowThreadProcessId(front, std::ptr::null_mut()));
            let joined = other != 0 && other != own && AttachThreadInput(own, other, 1) != 0;
            BringWindowToTop(h);
            SetForegroundWindow(h);
            if joined {
                AttachThreadInput(own, other, 0);
            }
        }
    }

    pub fn pointer(h: isize) -> Option<(i32, i32)> {
        let mut p = POINT { x: 0, y: 0 };
        // SAFETY: writes to a local.
        (unsafe { GetCursorPos(&mut p) != 0 && ScreenToClient(h as _, &mut p) != 0 }).then_some((p.x, p.y))
    }

    pub fn compositor_blurs() -> bool {
        false
    }

    type Sides = (i32, i32, i32, i32);

    pub fn rect(h: isize) -> Option<Sides> {
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        // SAFETY: writes to a local.
        (unsafe { GetWindowRect(h as _, &mut r) } != 0).then_some((r.left, r.top, r.right, r.bottom))
    }

    pub fn screen(h: isize) -> Option<Sides> {
        // SAFETY: a structure that says how large it is.
        unsafe {
            let mut i: MONITORINFO = std::mem::zeroed();
            i.cbSize = size_of::<MONITORINFO>() as u32;
            let ok = GetMonitorInfoW(MonitorFromWindow(h as _, MONITOR_DEFAULTTONEAREST), &mut i) != 0;
            let r = i.rcMonitor;
            ok.then_some((r.left, r.top, r.right, r.bottom))
        }
    }

    pub fn scale(h: isize) -> Option<f32> {
        // SAFETY: a stale handle gives 0.
        let dpi = unsafe { GetDpiForWindow(h as _) };
        (dpi > 0).then_some(dpi as f32 / 96.0)
    }

    pub fn put_behind(h: isize, front: isize, (x, y, w, high): Sides) {
        let how = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW;
        // SAFETY: our own windows.
        unsafe { SetWindowPos(h as _, front as _, x, y, w, high, how) };
    }

    pub fn conceal(h: isize) {
        let how = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_HIDEWINDOW;
        // SAFETY: our own window.
        unsafe { SetWindowPos(h as _, std::ptr::null_mut(), 0, 0, 0, 0, how) };
    }

    pub fn cloak(h: isize, on: bool) {
        const DWMWA_CLOAK: i32 = 13;
        if !set_attribute(h, DWMWA_CLOAK, i32::from(on)) {
            log::warn!("a window could not be cloaked");
        }
    }

    pub fn never_active(h: isize) {
        // SAFETY: our own window, on its thread.
        unsafe {
            let style = GetWindowLongPtrW(h as _, GWL_EXSTYLE);
            SetWindowLongPtrW(h as _, GWL_EXSTYLE, style | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) as isize);
        }
    }
}

#[cfg(not(windows))]
mod sys {
    use super::Material;

    pub fn build() -> u32 {
        0
    }
    pub fn hide_system_buttons(_: isize) {}
    pub fn set_material(_: isize, _: Material, _: bool) -> bool {
        false
    }
    pub fn in_front() -> Option<isize> {
        None
    }
    pub fn focus(_: isize) {}
    pub fn pointer(_: isize) -> Option<(i32, i32)> {
        None
    }
    pub fn compositor_blurs() -> bool {
        let has = |name: &str, what: &str| std::env::var(name).is_ok_and(|v| v.to_uppercase().contains(what));
        has("XDG_CURRENT_DESKTOP", "KDE") && std::env::var_os("WAYLAND_DISPLAY").is_some()
    }
}
