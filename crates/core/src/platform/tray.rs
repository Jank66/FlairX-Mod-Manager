//! The icon in the notification area.

use std::cell::RefCell;
use std::path::PathBuf;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use super::windows::wide;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayEvent {
    Show,
    Quit,
}

const CALLBACK: u32 = WM_APP + 1;
const QUIT: u32 = WM_APP + 2;

struct State {
    event: Box<dyn Fn(TrayEvent)>,
    labels: [Vec<u16>; 2],
    data: NOTIFYICONDATAW,
    taskbar_created: u32,
}

thread_local!(static STATE: RefCell<Option<State>> = const { RefCell::new(None) });

/// Removes the icon when dropped.
pub struct Tray {
    window: isize,
}

impl Tray {
    /// `labels` are the menu texts for showing the window and for quitting.
    pub fn new(icon: PathBuf, tip: &str, labels: [&str; 2], event: impl Fn(TrayEvent) + Send + 'static) -> Option<Self> {
        let (tip, labels) = (wide(tip), labels.map(wide));
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("tray".into())
            .spawn(move || {
                // SAFETY: the window, its class and the state live on this thread.
                unsafe { run(icon, &tip, labels, Box::new(event), &tx) }
            })
            .ok()?;
        rx.recv().ok().flatten().map(|window| Self { window })
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: posting to a window that is gone only fails.
        unsafe { PostMessageW(self.window as HWND, QUIT, 0, 0) };
    }
}

unsafe fn run(
    icon: PathBuf,
    tip: &[u16],
    labels: [Vec<u16>; 2],
    event: Box<dyn Fn(TrayEvent)>,
    ready: &std::sync::mpsc::Sender<Option<isize>>,
) {
    // SAFETY: plain Win32 calls with valid, zero terminated strings.
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let class = wide("FlairXTray");
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.lpfnWndProc = Some(procedure);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        RegisterClassW(&wc);
        // A hidden top level window: message-only ones miss `TaskbarCreated`.
        let window = CreateWindowExW(
            0, class.as_ptr(), class.as_ptr(), WS_OVERLAPPED, 0, 0, 0, 0,
            std::ptr::null_mut(), std::ptr::null_mut(), instance, std::ptr::null(),
        );
        let icon = LoadImageW(std::ptr::null_mut(), wide(icon).as_ptr(), IMAGE_ICON, 0, 0, LR_LOADFROMFILE | LR_DEFAULTSIZE);
        let mut data: NOTIFYICONDATAW = std::mem::zeroed();
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = window;
        data.uID = 1;
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = CALLBACK;
        data.hIcon = icon;
        for (to, from) in data.szTip.iter_mut().take(127).zip(tip) {
            *to = *from;
        }
        let shown = !window.is_null() && Shell_NotifyIconW(NIM_ADD, &data) != 0;
        let taskbar_created = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
        STATE.set(Some(State { event, labels, data, taskbar_created }));
        let _ = ready.send(shown.then_some(window as isize));
        if !shown {
            return;
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn procedure(window: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let send = |e: TrayEvent| STATE.with_borrow(|s| s.iter().for_each(|s| (s.event)(e)));
    // SAFETY: called by Windows on the thread that owns the window.
    unsafe {
        match msg {
            CALLBACK => {
                match l as u32 {
                    WM_LBUTTONUP | WM_LBUTTONDBLCLK => send(TrayEvent::Show),
                    WM_RBUTTONUP => match menu(window) {
                        1 => send(TrayEvent::Show),
                        2 => send(TrayEvent::Quit),
                        _ => {}
                    },
                    _ => {}
                }
                0
            }
            QUIT => {
                STATE.with_borrow(|s| s.iter().for_each(|s| { Shell_NotifyIconW(NIM_DELETE, &s.data); }));
                DestroyWindow(window);
                PostQuitMessage(0);
                0
            }
            _ => {
                // Explorer restarted and forgot the icon.
                let again = STATE.with_borrow(|s| s.as_ref().filter(|s| s.taskbar_created == msg).map(|s| s.data));
                if let Some(data) = again {
                    Shell_NotifyIconW(NIM_ADD, &data);
                }
                DefWindowProcW(window, msg, w, l)
            }
        }
    }
}

unsafe fn menu(window: HWND) -> i32 {
    let Some([show, quit]) = STATE.with_borrow(|s| s.as_ref().map(|s| s.labels.clone())) else { return 0 };
    // SAFETY: the strings outlive the menu, which is destroyed here.
    unsafe {
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, 1, show.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(menu, MF_STRING, 2, quit.as_ptr());
        let mut p: POINT = std::mem::zeroed();
        GetCursorPos(&mut p);
        // Without this the menu stays open on a click elsewhere.
        SetForegroundWindow(window);
        let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY, p.x, p.y, 0, window, std::ptr::null());
        DestroyMenu(menu);
        picked
    }
}
