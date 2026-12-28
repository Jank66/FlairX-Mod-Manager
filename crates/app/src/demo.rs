//! A made-up library, to work on the look without a game or mods:
//! `FlairX-Mod-Manager --demo`. It lives in a temporary folder.

use std::path::{Path, PathBuf};

use flairx_core::modjson::ModJson;
use image::{Rgb, RgbImage};

const CAST: [(&str, &[&str]); 9] = [
    ("Amber", &["Harbor Coat", "Summer Linen", "Recolor Pack"]),
    ("Briar", &["Formal Evening", "Workshop Apron"]),
    ("Corvin", &["Night Courier", "Plain Uniform", "Festival"]),
    ("Dahlia", &["Garden Party", "Rain Cape", "Winter Wool", "Studio"]),
    ("Elowen", &["Academy", "Moonlit"]),
    ("Fenn", &["Field Jacket"]),
    ("Isolde", &["Opera", "Riding Habit", "Casual Friday"]),
    ("Other", &["Interface Tweaks", "Menu Music"]),
    ("Soren", &["Captain", "Off Duty | 3 color options, a matching bag and boots", "Snowfield"]),
];

/// Overlapping bands of color, different for every seed.
fn picture(path: &Path, seed: u32, w: u32, h: u32) {
    let hue = |n: u32| (seed.wrapping_mul(2_654_435_761).rotate_left(n * 7) % 360) as f32;
    let color = |h: f32, s: f32, v: f32| {
        let f = |n: f32| {
            let k = (n + h / 60.0) % 6.0;
            ((v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)) * 255.0) as u8
        };
        [f(5.0), f(3.0), f(1.0)]
    };
    let (a, b, c) = (color(hue(0), 0.45, 0.72), color(hue(1), 0.55, 0.34), color(hue(2), 0.35, 0.92));
    let slope = 0.4 + (seed % 7) as f32 * 0.14;
    let img = RgbImage::from_fn(w, h, |x, y| {
        let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
        let band = ((u * slope + v) * 5.0 + (seed % 5) as f32).sin() * 0.5 + 0.5;
        let spot = 1.0 - ((u - 0.5).hypot((v - 0.42) * h as f32 / w as f32) / 0.34).min(1.0);
        let mix = |i: usize| {
            let base = f32::from(a[i]) * band + f32::from(b[i]) * (1.0 - band);
            (base * (1.0 - spot.sqrt() * 0.8) + f32::from(c[i]) * spot.sqrt() * 0.8) as u8
        };
        Rgb([mix(0), mix(1), mix(2)])
    });
    let _ = img.save(path);
}

pub fn build(language: &str) -> std::io::Result<PathBuf> {
    let base = std::env::temp_dir().join("flairx-demo");
    let _ = std::fs::remove_dir_all(&base);
    let mods = base.join("XXMI").join("GIMI").join("Mods");
    let mut seed = 11;
    for (category, names) in CAST {
        let dir = mods.join(category);
        std::fs::create_dir_all(&dir)?;
        seed += 1;
        picture(&dir.join("catmini.jpg"), seed, 300, 361);
        picture(&dir.join("catmini-wide.jpg"), seed, 480, 270);
        for (i, name) in names.iter().enumerate() {
            seed += 1;
            let m = dir.join(if i == 0 { (*name).to_owned() } else { format!("DISABLED_{name}") });
            std::fs::create_dir_all(&m)?;
            let mut j = ModJson::new_default();
            j.set("author", ["lumen", "papercut", "oakline"][seed as usize % 3]);
            j.set("url", format!("https://gamebanana.com/mods/{}", 900_000 + seed));
            j.set("version", "1.2");
            j.set("dateUpdated", "2026-11-02");
            if seed % 6 == 0 {
                j.set("gbChangeDate", "2026-12-01");
            }
            if seed % 4 == 0 {
                j.set("tags", vec![["zimowe", "wieczorowe", "do testów"][seed as usize / 4 % 3]]);
                j.set("note", "Działa tylko z domyślną fryzurą.");
            }
            j.set("modBroken", seed % 13 == 0);
            let _ = j.save(&m);
            picture(&m.join("minitile.jpg"), seed, 300, 361);
            picture(&m.join("minitile-wide.jpg"), seed, 480, 270);
            for (n, (w, h)) in [(640, 770), (960, 540), (700, 700)].into_iter().enumerate() {
                let file = if n == 0 { "preview.jpg".into() } else { format!("preview-{n:02}.jpg") };
                picture(&m.join(file), seed + 100 * n as u32, w, h);
            }
            std::fs::write(m.join("mod.ini"), "[KeyHat]\nkey = ctrl VK_UP\n[KeySwapColor]\nkey = y\nback = h\n")?;
            let _ = flairx_core::hotkeys::detect(&m);
        }
    }
    let settings = format!(
        r#"{{"SelectedGameIndex":1,"LanguageFile":"{language}.json","Theme":"Dark","StarterPackDismissedGames":"GIMI","SendF10OnModChange":false,"LogLevel":"Detailed"}}"#
    );
    flairx_core::fsx::write_atomic(&base.join("Settings/Settings.json"), settings).map_err(std::io::Error::other)?;
    Ok(base)
}
