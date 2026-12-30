//! Pages of the demo as pictures, without a window.

use flairx_core::Engine;
use flairx_core::queue::PasswordQuestion;
use flairx_core::library::View;
use rust_glass::headless::Headless;
use rust_glass::{App, Context, FrameInfo, Vec2, vec2};

use crate::browse::Browser;
use crate::design::Behind;
use crate::library_page::Layout;
use crate::overlay::Overlay;
use crate::settings_page::{TABS, Tab};
use crate::shell::{Page, Shell};
use crate::system::System;

const SIZE: (u32, u32) = (1440, 860);

struct Ready<A>(A, bool);

impl<A: App> App for Ready<A> {
    fn update(&mut self, ctx: &mut Context, info: &FrameInfo) {
        if !std::mem::replace(&mut self.1, true) {
            self.0.setup(ctx);
        }
        self.0.update(ctx, info);
    }
}

/// `page` is a name from docs/DEVELOPMENT.md, with `-light` behind it for the light
/// theme.
fn prepare(engine: Engine, page: &str) -> Shell {
    let page = page.strip_suffix("-light").map_or(page, |page| {
        engine.edit(|s| s.theme = "Light".into());
        page
    });
    engine.measure();
    let system = System::new(&engine);
    let mut s = Shell::new(engine, system);
    s.system.pretend = Some(Behind::Blurred);
    let page = page.strip_suffix("-light").inspect(|_| s.engine.edit(|s| s.theme = "Light".into())).unwrap_or(page);
    let first = s.library.mods.iter().find(|m| m.active).map(|m| m.path.clone());
    match page {
        "wide" => s.layout = Layout::Wide,
        "table" => s.layout = Layout::Table,
        "categories" => s.view = View::Categories,
        "category-rows" => (s.view, s.layout) = (View::Categories, Layout::Table),
        "selected" => s.selection.all(s.library.clone().mods.iter().step_by(3).map(|m| m.key())),
        "tags" => {
            if let Some(p) = first {
                s.ask_tags(&p);
            }
        }
        _ if page.starts_with("search-") => s.search = page[7..].into(),
        _ if page.starts_with("found-") => (s.layout, s.search) = (Layout::Table, page[6..].into()),
        "light" => s.engine.edit(|s| s.theme = "Light".into()),
        "welcome" => s.engine.set_game(None),
        "detail" | "detail-add" | "confirm" => {
            if let Some(p) = first {
                s.open_mod(&p, rust_glass::Rect::NOTHING);
            }
            if page == "confirm" {
                let m = s.library.mods[0].clone();
                s.delete_mod(&m);
            }
        }
        "presets" => {
            s.engine.report(s.engine.save_preset("Wieczór"));
            s.engine.report(s.engine.save_preset("Turniej"));
            s.page = Page::Presets;
        }
        "browse" => {
            s.page = Page::Browse;
            s.browser = Browser::default();
            s.browser.preload(serde_json::from_str(SAMPLE).expect("valid"), None);
            s.browser.preload_characters(["Amber", "Briar", "Celeste", "Corvin", "Dahlia", "Dorian", "Elowen", "Fenn"]);
        }
        "browse-detail" | "install" | "install-update" => {
            s.page = Page::Browse;
            let list: Vec<flairx_core::gamebanana::Entry> = serde_json::from_str(SAMPLE).expect("valid");
            let mut entry = list[0].clone();
            if page == "install-update" {
                // One the library has.
                entry.id = 900_013;
            }
            s.browser.preload(list, Some(entry));
            if page != "browse-detail" {
                s.install_dialog(false);
            }
        }
        "trail-Lcd" | "trail-Heat" | "trail-Wind" => s.engine.edit(|s| s.cursor_trail = page[6..].into()),
        "pad" => {
            s.page = Page::Settings;
            s.settings_page.tab = Tab::Overlay;
            let all = "XB LS+XB L↑+XB R←+XB ↑+XB →+XB Start+XB Back";
            s.engine.edit(|s| (s.gamepad_enabled, s.gamepad_toggle_overlay_combo) = (true, all.into()));
        }
        "about" => s.ask(crate::dialogs::Dialog::About),
        "import" => s.ask(crate::dialogs::Dialog::Import),
        "pack" => {
            let have = s.library.mods.iter().take(5).map(|m| m.name.clone()).collect();
            let found = flairx_core::engine::Found { game: flairx_core::Game::Wuthering, count: 8, have };
            s.ask_packs(vec![("pack.7z".into(), found)], s.engine.game());
        }
        "password" => {
            let question = PasswordQuestion { id: 1, file: "harbor_coat_v21.rar".into(), again: true };
            s.engine.queue().push("Harbor Coat", "t", move |ctx| ctx.ask_password(&question.file, question.again).map(drop));
        }
        _ if page.starts_with("in-settings-") => {
            s.page = Page::Settings;
            s.settings_page.search = page[12..].into();
        }
        "crop" => {
            // Little behind it, as every frame blurs that.
            s.page = Page::Presets;
            if let Some(p) = first {
                s.engine.remake_tiles(&p, false);
            }
        }
        _ => {
            if let Some(i) = page.strip_prefix("settings").and_then(|n| n.trim_start_matches('-').parse::<usize>().ok()) {
                s.page = Page::Settings;
                s.engine.edit(|s| s.gamepad_enabled = true);
                s.settings_page.tab = TABS[i.min(TABS.len() - 1)].0;
                let web = s.settings_page.tab == Tab::Web;
                s.engine.edit(|s| s.web_panel_enabled = web);
            }
        }
    }
    s
}

/// With `@X,Y` behind the name of the page the pointer is there, and with
/// `@X,Y!` it opens a menu.
pub fn take(engine: Engine, page: &str, file: &str) -> Result<(), String> {
    let (page, at) = page.split_once('@').unwrap_or((page, ""));
    let (at, menu) = at.strip_suffix('!').map_or((at, false), |at| (at, true));
    let at = at.split_once(',').and_then(|(x, y)| Some(vec2(x.parse().ok()?, y.parse().ok()?)));
    let mut h = Headless::see_through(SIZE.0, SIZE.1, 1.0)?;
    if let Some(part) = page.strip_prefix("overlay") {
        let mut o = Overlay::new(engine);
        if part == "-presets" {
            o.pretend_presets();
        }
        if part == "-ask" {
            o.pretend_to_ask();
        }
        h.ctx.window.maximized = part == "-max";
        o.pretend = Some(Behind::Blurred);
        render(&mut h, &mut Ready(o, false), at, menu);
    } else {
        // "options-" before a page opens the menu in its bar.
        let (page, open) = page.strip_prefix("options-").map_or((page, false), |page| (page, true));
        let label = engine.lang().get("common.options").to_owned();
        let mut app = Ready(prepare(engine, page), false);
        render(&mut h, &mut app, at, menu);
        if page == "detail-add" {
            h.ctx.set(rust_glass::Id::new(crate::detail::ADD_PICTURES), true);
            h.settle(&mut app, 1.0);
        }
        if page == "start" {
            // The bubble a moment after the click.
            h.ctx.set_accessibility(true);
            h.step(&mut app, 1.0 / 60.0, &[]);
            let at = h.ctx.access_nodes().iter().find(|n| n.label == "XXMI").map(|n| n.rect.center());
            use rust_glass::input::Event as E;
            for e in at.into_iter().flat_map(|at| [E::PointerMoved(at), E::PointerDown, E::PointerUp]) {
                h.step(&mut app, 1.0 / 60.0, &[e]);
            }
            for _ in 0..11 {
                // Without the question that would cover it.
                app.0.engine.take_launch();
                h.step(&mut app, 1.0 / 60.0, &[]);
            }
        }
        if page == "down" {
            // The tab bar is out of the way then.
            for by in [-260.0, 0.0] {
                h.step(&mut app, 1.0 / 60.0, &[rust_glass::input::Event::Scroll(vec2(0.0, by))]);
            }
            h.settle(&mut app, 1.0);
        }
        if page.starts_with("trail-") {
            // Over tiles and their names, at the speed of a hand.
            for i in 0..45 {
                let t = i as f32 / 44.0;
                let at = vec2(420.0 + 700.0 * t, 390.0 + 150.0 * (t * 7.0).sin());
                h.step(&mut app, 1.0 / 60.0, &[rust_glass::input::Event::PointerMoved(at)]);
            }
        }
        if open {
            open_options(&mut h, &mut app, &label);
        }
    }
    let window = image::RgbaImage::from_raw(SIZE.0, SIZE.1, h.pixels()).ok_or("no pixels")?;
    let mut img = desktop();
    for (below, w) in img.pixels_mut().zip(window.pixels()) {
        let [r, g, b, a] = w.0.map(u32::from);
        let over = |c: u32, under: u8| (c + u32::from(under) * (255 - a) / 255).min(255) as u8;
        *below = image::Rgb([over(r, below[0]), over(g, below[1]), over(b, below[2])]);
    }
    img.save(file).map_err(|e| e.to_string())
}

/// A desktop as the system would blur it: a bright wallpaper with a white
/// and a dark window on it, which is what glass has to cope with.
fn desktop() -> image::RgbImage {
    const SMALL: u32 = 8;
    let (w, h) = (SIZE.0 / SMALL, SIZE.1 / SMALL);
    let img = image::RgbImage::from_fn(w, h, |x, y| {
        let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
        if (0.10..0.44).contains(&u) && (0.14..0.62).contains(&v) {
            return image::Rgb([244, 245, 246]);
        }
        if (0.62..0.94).contains(&u) && (0.40..0.90).contains(&v) {
            return image::Rgb([30, 32, 38]);
        }
        let wave = ((u * 3.0 + v * 2.0) * 3.0).sin() * 0.5 + 0.5;
        let mix = |a: f32, b: f32| (a + (b - a) * wave) as u8;
        image::Rgb([mix(28.0, 236.0), mix(92.0, 134.0), mix(168.0, 92.0)])
    });
    let soft = image::imageops::blur(&img, 34.0 / SMALL as f32);
    image::imageops::resize(&soft, SIZE.0, SIZE.1, image::imageops::FilterType::CatmullRom)
}

fn open_options(h: &mut Headless, app: &mut impl App, label: &str) {
    use rust_glass::input::Event;
    h.ctx.set_accessibility(true);
    h.step(app, 1.0 / 60.0, &[]);
    let nodes = h.ctx.access_nodes();
    let Some(at) = nodes.iter().find(|n| n.label == label).map(|n| n.rect.center()) else { return };
    for e in [Event::PointerMoved(at), Event::PointerDown, Event::PointerUp] {
        h.step(app, 1.0 / 60.0, &[e]);
    }
    h.settle(app, 1.5);
}

fn render(h: &mut Headless, app: &mut impl App, at: Option<Vec2>, menu: bool) {
    let moved: Vec<_> = at.map(rust_glass::input::Event::PointerMoved).into_iter().collect();
    for _ in 0..40 {
        h.step(app, 1.0 / 60.0, &moved);
        // Pictures arrive from threads.
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    if menu {
        h.step(app, 1.0 / 60.0, &[rust_glass::input::Event::SecondaryDown]);
    }
    h.settle(app, 1.0);
}

const SAMPLE: &str = r#"[
 {"_idRow":1001,"_sName":"Harbor Coat","_sProfileUrl":"https://gamebanana.com/mods/1001","_nLikeCount":812,"_nDownloadCount":24510,"_nPostCount":44,"_tsDateAdded":1760000000,"_tsDateUpdated":1765000000,"_sVersion":"2.1","_sText":"<p>A long coat with three colors.</p><ul><li>Toggle the hat</li><li>Wind physics</li></ul>","_aSubmitter":{"_idRow":7,"_sName":"lumen"},"_aCategory":{"_idRow":5,"_sName":"Amber"},"_aPreviewMedia":[{"_sType":"screenshot","_sBaseUrl":"","_sFile":"a.jpg"},{"_sType":"screenshot","_sBaseUrl":"","_sFile":"b.jpg"}],"_aFiles":[{"_idRow":1,"_sFile":"harbor_coat_v21.zip","_nFilesize":48210442,"_sDownloadUrl":"","_sDescription":"Main file","_nDownloadCount":18200,"_tsDateAdded":1765000000},{"_idRow":2,"_sFile":"harbor_coat_4k.7z","_nFilesize":188210442,"_sDownloadUrl":"","_sDescription":"4K textures","_nDownloadCount":930,"_tsDateAdded":1764000000}]},
 {"_idRow":1002,"_sName":"Garden Party Dress","_nLikeCount":455,"_nDownloadCount":9120,"_aSubmitter":{"_idRow":8,"_sName":"papercut"}},
 {"_idRow":1003,"_sName":"Night Courier | 3 color options, a matching bag and boots","_nLikeCount":1310,"_nDownloadCount":61200,"_aSubmitter":{"_idRow":9,"_sName":"oakline"}},
 {"_idRow":900013,"_sName":"Riding Habit","_nLikeCount":98,"_nDownloadCount":1850,"_aSubmitter":{"_idRow":7,"_sName":"lumen"}}
]"#;

/// Frame times of the demo on a screen of 1920 x 1080, as laptops have it,
/// and what the renderer did for them. The last frame goes to `file`.
pub fn bench(engine: Engine, page: &str, scale: f32, file: Option<&str>) -> Result<(), String> {
    use rust_glass::input::Event as E;
    use std::time::{Duration, Instant};
    let ms = |t: Instant| t.elapsed().as_secs_f32() * 1000.0;
    let (w, h) = (1920, 1080);
    let mut hl = Headless::see_through(w, h, scale)?;
    let mut app = Ready(prepare(engine, page), false);
    println!("{}, median and slowest in ms", hl.describe());
    let middle = vec2(w as f32 * 0.6, h as f32 * 0.5) / scale;
    let wheel = |by: f32| move |_: &mut Shell, _| E::Scroll(vec2(0.0, by));
    let along = |_: &mut Shell, i: usize| E::PointerMoved(middle + vec2(i as f32 * 6.0, 0.0));
    let turn = |page: Page| move |s: &mut Shell, i| {
        if i == 0 {
            s.page = page;
        }
        E::PointerMoved(middle)
    };
    /// Name, frames, and what happens in each.
    type Run<'a> = (&'a str, usize, &'a dyn Fn(&mut Shell, usize) -> E);
    let runs: [Run; 8] = [
        ("load", 40, &|s, _| along(s, 0)),
        ("still", 10, &|s, _| along(s, 0)),
        ("to set.", 24, &turn(Page::Settings)),
        ("to pre.", 24, &turn(Page::Presets)),
        ("to lib.", 24, &turn(Page::Library)),
        ("point", 20, &along),
        ("scroll", 60, &wheel(-30.0)),
        ("fling", 40, &wheel(-600.0)),
    ];
    for (name, frames, event) in runs {
        let (mut ui, mut draw, mut all) = (Vec::new(), Vec::new(), Vec::new());
        let (mut passes, mut captured, mut redrawn) = (0, 0, 0);
        for i in 0..frames {
            // Time for the threads that decode, as on a screen.
            std::thread::sleep(Duration::from_millis(12));
            let t = Instant::now();
            let event = event(&mut app.0, i);
            hl.step(&mut app, 1.0 / 60.0, &[event]);
            all.push(ms(t));
            ui.push(hl.info.ui_ms);
            draw.push(hl.info.encode_ms);
            let gpu = &hl.info.gpu;
            passes = passes.max(gpu.passes);
            captured += gpu.captured_px / 1000;
            redrawn += gpu.redrawn_px / 1000;
        }
        let [ui, draw, all] = [ui, draw, all].map(|mut v| {
            v.sort_by(f32::total_cmp);
            format!("{:.1} {:.1}", v[v.len() / 2], v[v.len() - 1])
        });
        let (captured, redrawn) = (captured / frames as u64, redrawn / frames as u64);
        println!("{name:7} ui {ui}, draw {draw}, all {all}; {passes} passes, {redrawn} kpx drawn, {captured} kpx read");
    }
    let Some(file) = file else { return Ok(()) };
    image::RgbaImage::from_raw(w, h, hl.pixels()).ok_or("no pixels")?.save(file).map_err(|e| e.to_string())
}
