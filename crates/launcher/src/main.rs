#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    if let Err(e) = flairx_launcher::run() {
        tell(&format!(
            "FlairX could not be started: {e}\n\n\
             Download it again and unpack it over this folder. Your settings and mods stay."
        ));
        std::process::exit(1);
    }
}

#[cfg(windows)]
fn tell(text: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(window: *mut core::ffi::c_void, text: *const u16, title: *const u16, kind: u32) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    const ERROR: u32 = 0x10;
    // SAFETY: both texts end with a zero and live until it returns.
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("FlairX").as_ptr(), ERROR) };
}

#[cfg(not(windows))]
fn tell(text: &str) {
    eprintln!("{text}");
}
