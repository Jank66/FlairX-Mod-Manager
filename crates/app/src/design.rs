//! The look, in one place. Change colors, radii and glass here; no page and
//! nothing in the engine depends on the values.
//!
//! The window is one sheet of glass over the desktop. Pages are written on
//! it; bars, drawers and dialogs are further panes above.

use flairx_core::Game;
use flairx_core::settings::Settings;
use rust_glass::prelude::*;

/// Corner radius of tiles, rows and panes.
pub const CORNER: f32 = 10.0;
/// Corner radius of buttons and fields. Drops and thumbs are round.
const CONTROL: f32 = 12.0;
/// Corners of the window. Windows 11 cuts them with the same radius.
pub const WINDOW_CORNER: f32 = 8.0;
pub const GAP: f32 = 12.0;
/// Puts the scroll bar of a page into the gap beside it, clear of the edge of
/// the window, which resizes it.
pub const BESIDE_PAGE: f32 = -7.0;
/// The column at the left: the least, the usual and the most width.
pub const RAIL: (i32, i32, i32) = (200, 252, 420);
/// Height of the tab bar that floats at the bottom.
pub const TABS: f32 = 62.0;
/// Room below a list, so the tab bar covers nothing at its end.
pub const UNDER: f32 = TABS + 2.0 * GAP + 8.0;
/// The floating bar that is the title bar.
pub const BAR: f32 = 50.0;
pub const PAD: f32 = 16.0;

pub const GOOD: Color = Color::hex(0x2E9E6B);
pub const WARN: Color = Color::hex(0xC98A1B);
pub const BAD: Color = Color::hex(0xC8463F);

/// Drops, by what they do.
pub const GET: Color = Color::hex(0x3DBE86);
pub const OPEN: Color = Color::hex(0xF0A040);
pub const NEW: Color = Color::hex(0xE85F8C);
pub const GO: Color = Color::hex(0x4A9BF0);

/// One muted color per game, for its button. Labels on it are white.
pub fn game_color(game: Game) -> Color {
    match game {
        Game::Genshin => Color::hex(0x2F8F9D),
        Game::Honkai3 => Color::hex(0x4C6FC4),
        Game::StarRail => Color::hex(0x7A5CC0),
        Game::Wuthering => Color::hex(0x9A7B4F),
        Game::Zzz => Color::hex(0xC4552D),
        Game::Endfield => Color::hex(0x8A8A2E),
    }
}

/// A flat pane with a crisp, bright edge. Bends light in a narrow bevel, like
/// cut glass, not like a drop.
const PANE: Material = Material {
    refraction: 30.0,
    depth: 11.0,
    outer_refraction: 0.0,
    dispersion: 0.30,
    blur: 9.0,
    light_range: (0.66, 0.98),
    dark_range: (0.05, 0.44),
    // Contrast is the same for dark and bright content.
    range_slope: (0.0, 0.0),
    saturation: 0.58,
    rim: 0.55,
    rim_width: 0.75,
    rim_base: 0.42,
    dark_edge: 0.30,
    light_spill: 0.16,
    inner_glow: 0.06,
    inner_shadow: 0.03,
    shadow: 0.26,
    shadow_radius: 20.0,
    shadow_y: 7.0,
    shadow_tint: 0.2,
    glass_tint_response: 0.6,
    liquidity: 0.25,
    ..Material::THICK
};

/// Buttons and fields.
const KEY: Material = Material {
    refraction: 14.0,
    depth: 6.0,
    blur: 5.0,
    light_range: (0.72, 1.0),
    dark_range: (0.11, 0.46),
    shadow: 0.13,
    shadow_radius: 8.0,
    shadow_y: 3.0,
    ..PANE
};

/// Strips over pictures, such as the name on a tile.
pub const STRIP: Material = Material {
    refraction: 24.0,
    depth: 9.0,
    blur: 6.0,
    dark_range: (0.05, 0.36),
    light_range: (0.68, 0.98),
    saturation: 0.55,
    shadow: 0.0,
    dispersion: 0.4,
    ..PANE
};

/// Groups of settings and other blocks on a page.
pub const BLOCK: Material = Material {
    refraction: 18.0,
    depth: 8.0,
    blur: 12.0,
    dark_range: (0.10, 0.78),
    saturation: 0.95,
    light_range: (0.60, 1.0),
    shadow: 0.12,
    shadow_radius: 14.0,
    shadow_y: 4.0,
    rim: 0.4,
    ..PANE
};

/// The columns at the side. Only the desktop is behind them, which is dim
/// already, so they let more of it through.
pub const SIDE: Material = Material { dark_range: (0.09, 0.82), light_range: (0.60, 1.0), saturation: 1.1, ..PANE };

/// The page of one mod, over the grid it came from.
pub const PAGE: Material = Material { blur: 30.0, dark_range: (0.045, 0.36), saturation: 0.5, shadow: 0.4, shadow_radius: 34.0, ..PANE };

/// Drops that part from a tile and round keys on pictures.
pub const DROP: Material = Material {
    refraction: 22.0,
    depth: 12.0,
    blur: 3.0,
    dark_range: (0.06, 0.55),
    light_range: (0.55, 1.0),
    saturation: 0.7,
    dispersion: 0.45,
    rim: 0.8,
    shadow: 0.22,
    shadow_radius: 9.0,
    shadow_y: 3.0,
    liquidity: 0.7,
    ..PANE
};

/// The selection of the rail: clear glass that glides from row to row and
/// bends the labels it passes.
pub const GLIDER: Material = Material {
    refraction: 16.0,
    depth: 7.0,
    blur: 0.0,
    light_range: (0.0, 0.97),
    dark_range: (0.10, 1.0),
    saturation: 1.0,
    rim: 0.65,
    rim_base: 0.35,
    dark_edge: 0.12,
    shadow: 0.10,
    shadow_radius: 7.0,
    shadow_y: 2.0,
    dispersion: 0.5,
    glass_tint_response: 0.0,
    liquidity: 0.5,
    ..PANE
};

/// What is behind the window, as far as the glass has to know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Behind {
    /// The desktop, blurred by the system.
    Blurred,
    /// The desktop as it is. The glass has to be dense to be readable.
    Sharp,
    /// Nothing: the window is opaque.
    Nothing,
}

/// `theme` as the settings store it, for the window or the overlay.
pub fn is_dark(theme: &str, system_dark: bool) -> bool {
    match theme {
        "Light" => false,
        "Dark" => true,
        _ => system_dark,
    }
}

/// What the pointer leaves behind. Not in the overlay, which lies on a game.
pub fn trail(name: &str) -> rust_glass::Trail {
    use rust_glass::Trail;
    match name {
        "Lcd" => Trail::Lcd,
        "Heat" => Trail::Heat,
        "Wind" => Trail::Wind,
        _ => Trail::None,
    }
}

pub fn apply(ctx: &mut Context, s: &Settings, dark: bool) {
    let accent = crate::accent::color(ctx);
    let t = &mut ctx.theme;
    t.dark = dark;
    // White text sits on it, over bright pictures in the light theme.
    t.accent = if dark { accent } else { accent.lerp(Color::BLACK, 0.22) };
    t.max_corner = Some(CONTROL);
    t.adaptive = false;
    t.glass_tint = 0.5;
    t.reduce_motion = s.reduce_motion;
    t.hands = s.hand_cursor;
    t.increase_contrast = s.increase_contrast;
    t.regular = KEY;
    t.clear = KEY;
    t.thick = PANE;
    t.lens = Material { liquidity: 0.6, dispersion: 0.3, ..Material::LENS };
    t.blob = Material { liquidity: 0.6, ..Material::BLOB };
    t.toast_top = GAP + BAR + 8.0;
    t.control_height = 34.0;
    t.spacing = 8.0;
    t.body_size = 13.5;
    t.caption_size = 11.5;
    t.title_size = 21.0;
}

/// The pane the window is made of.
pub fn sheet(ctx: &mut Context, behind: Behind, clarity: i32) {
    let framed = !ctx.window.maximized;
    let glass = sheet_at(ctx, ctx.screen, behind, clarity, framed);
    ctx.background().glass(&glass);
}

/// The same as a part of the window. With nothing behind it that is painted
/// first.
pub fn sheet_at(ctx: &mut Context, screen: Rect, behind: Behind, clarity: i32, framed: bool) -> Glass {
    let (accent, dark) = (ctx.theme.accent, ctx.theme.dark);
    // How much of the light behind the window comes through.
    let mut clear = (clarity.clamp(0, 100) as f32 / 100.0) * 0.5 + 0.06;
    if ctx.theme.increase_contrast {
        clear *= 0.5;
    }
    match behind {
        Behind::Blurred => {}
        Behind::Sharp => clear = clear.min(0.12),
        Behind::Nothing => {
            let base = if dark { Color::hex(0x15181B) } else { Color::hex(0xE4E6E8) };
            let all = screen.expand(64.0);
            let mut p = ctx.background();
            p.fill(all, 0.0, base);
            p.gradient(all, 0.0, accent.lerp(base, 0.45), base, vec2(0.45, 0.9));
            clear = clear.max(0.3);
        }
    }
    let pane = Material {
        refraction: 0.0,
        dispersion: 0.0,
        blur: 0.0,
        dark_range: (0.045, 0.045 + clear),
        light_range: (0.97 - clear * 0.8, 0.97),
        saturation: 1.15 * clear,
        rim: if framed { 0.55 } else { 0.0 },
        dark_edge: if framed { 0.2 } else { 0.0 },
        light_spill: 0.0,
        shadow: 0.0,
        glass_tint_response: 0.0,
        ..PANE
    };
    let corner = Corner::Circular(if framed { WINDOW_CORNER } else { 0.0 });
    Glass::new(screen, corner, pane).darkness(f32::from(u8::from(dark)))
}

/// A line cut into the glass: its shadow and the light on its far edge.
pub fn groove(p: &mut rust_glass::Painter, from: Vec2, to: Vec2, dark: bool) {
    let side = if from.x == to.x { vec2(1.0, 0.0) } else { vec2(0.0, 1.0) };
    let (shade, light) = if dark { (0.34, 0.10) } else { (0.12, 0.55) };
    p.line(from, to, 1.0, Color::black(shade));
    p.line(from + side, to + side, 1.0, Color::white(light));
}

/// The part of a picture that fills `target` without distortion. `shift` is
/// -1 to 1 on each axis, `zoom` 1 or more.
pub fn cover(picture: Vec2, target: Vec2, shift: Vec2, zoom: f32) -> Rect {
    let (pa, ta) = (picture.x / picture.y.max(1.0), target.x / target.y.max(1.0));
    let (w, h) = if pa > ta { (ta / pa, 1.0) } else { (1.0, pa / ta) };
    let (w, h) = (w / zoom, h / zoom);
    let at = |size: f32, s: f32| (1.0 - size) * (0.5 + 0.5 * s.clamp(-1.0, 1.0));
    rect(at(w, shift.x), at(h, shift.y), w, h)
}
