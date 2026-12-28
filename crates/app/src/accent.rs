//! The accent color of the system. White labels sit on it, so one that is too
//! bright or too dark for them is moved closer to the middle.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use rust_glass::Waker;
use rust_glass::prelude::*;

/// For a system that has none to tell.
const FALLBACK: u32 = 0x3A7CA5;
/// How bright it may be.
const LUMA: (f32, f32) = (0.24, 0.52);

static COLOR: AtomicU32 = AtomicU32::new(FALLBACK);
static ASKED: Mutex<Option<Instant>> = Mutex::new(None);

/// Asks the system again now and then, so a new color shows as soon as the
/// user is back from choosing it.
pub fn color(ctx: &Context) -> Color {
    let mut asked = ASKED.lock();
    if asked.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
        *asked = Some(Instant::now());
        ask(ctx.waker());
    }
    legible(Color::hex(COLOR.load(Ordering::Relaxed)))
}

fn legible(c: Color) -> Color {
    let luma = c.luma();
    if luma > LUMA.1 {
        c.lerp(Color::BLACK, 1.0 - LUMA.1 / luma)
    } else if luma < LUMA.0 {
        c.lerp(Color::WHITE, (LUMA.0 - luma) / (1.0 - luma))
    } else {
        c
    }
}

/// A registry value, so quick enough to wait for.
#[cfg(windows)]
fn ask(_: Option<Waker>) {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    use windows_sys::w;
    let (mut value, mut size) = (0u32, 4u32);
    // SAFETY: the buffer is a DWORD and `size` says so.
    let error = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\DWM"),
            w!("AccentColor"),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    if error == 0 {
        // Stored as 0xAABBGGRR.
        let [r, g, b, _] = value.to_le_bytes();
        COLOR.store(u32::from_be_bytes([0, r, g, b]), Ordering::Relaxed);
    }
}

/// The settings portal of the desktop, which may take its time.
#[cfg(not(windows))]
fn ask(waker: Option<Waker>) {
    use std::sync::atomic::AtomicBool;
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(move || {
        match portal() {
            Ok(Some(new)) if COLOR.swap(new, Ordering::Relaxed) != new => {
                if let Some(w) = waker {
                    w.wake();
                }
            }
            Ok(_) => {}
            // Without a portal there is no use in asking again.
            Err(e) => {
                log::info!("no accent color from the desktop: {e}");
                return;
            }
        }
        BUSY.store(false, Ordering::Relaxed);
    });
}

#[cfg(not(windows))]
fn portal() -> zbus::Result<Option<u32>> {
    zbus::block_on(ask_portal())
}

#[cfg(not(windows))]
async fn ask_portal() -> zbus::Result<Option<u32>> {
    let bus = zbus::Connection::session().await?;
    let place = ("org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop");
    let what = ("org.freedesktop.appearance", "accent-color");
    let reply = bus.call_method(Some(place.0), place.1, Some("org.freedesktop.portal.Settings"), "ReadOne", &what).await?;
    let value: zbus::OwnedVariant = reply.body().deserialize()?;
    let (r, g, b) = <(f64, f64, f64)>::try_from(value)?;
    // Out of range means that none was chosen.
    let all = [r, g, b];
    if !all.iter().all(|v| (0.0..=1.0).contains(v)) {
        return Ok(None);
    }
    Ok(Some(all.iter().fold(0, |sum, v| (sum << 8) | (v * 255.0).round() as u32)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_can_be_read_on_every_accent() {
        for hex in [0xFFB900, 0xFFFFFF, 0x000000, 0x00B7C3, 0x0078D4, 0xE81123] {
            let l = legible(Color::hex(hex)).luma();
            assert!(l > LUMA.0 - 0.01 && l < LUMA.1 + 0.01, "{hex:06X}: {l}");
        }
        assert_eq!(legible(Color::hex(0x0078D4)).to_hex(), 0x0078D4);
    }
}
