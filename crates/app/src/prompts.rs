//! Keys, mouse buttons and the buttons of a controller as they look. Their
//! shapes are paths from "Input Prompts" by Kenney (kenney.nl, CC0), in the
//! icon set of rust-glass: filled at the size they have on the screen, so they
//! are always sharp. Color, glow, shadow and light are ours, and a key that is
//! not in the set is a blank one with its name.

use flairx_core::platform::pad;
use rust_glass::prelude::*;

/// Room between two buttons of a combination, with the plus in it.
const PLUS: f32 = 17.0;
/// The light color of the shapes without one of their own, and what shows
/// through their letters. The other way round on light glass.
const PALE: Color = Color::hex(0xE9EDF1);
const INK: Color = Color::hex(0x20242A);
/// Seconds a button that was pressed stays lit.
const FLASH: f32 = 0.45;
/// The longest name of a key that is still one.
const LONGEST: usize = 14;

/// What `text` names, if it is nothing else: `XB LB+XB ↑`, `CTRL+NUM +`.
pub fn parse(text: &str) -> Option<Vec<String>> {
    let mut all = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        // A plus may be the key itself.
        let from = if rest.starts_with('+') { 1 } else if rest.starts_with("NUM +") { 5 } else { 0 };
        let end = rest[from..].find('+').map_or(rest.len(), |i| i + from);
        let name = rest[..end].trim();
        if !is_key(name) {
            return None;
        }
        all.push(if name.starts_with("XB ") { pad::button(name) } else { name.to_owned() });
        rest = rest.get(end + 1..).unwrap_or_default();
    }
    (!all.is_empty()).then_some(all)
}

fn is_key(name: &str) -> bool {
    // Hints and other sentences are not written like this.
    let sign = |c: char| c.is_ascii_graphic() && !c.is_ascii_lowercase() || c == ' ';
    !name.is_empty() && (art(name).is_some() || name == "§" || name.len() <= LONGEST && name.chars().all(sign))
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Disc,
    /// A key, or one on the shoulders.
    Plate,
    Cross,
    Stick,
    /// Nothing shows through it but what is behind.
    Open,
}

/// How it is drawn: its shape, its color if it has one, and which part of a
/// square it takes, as width and height.
#[derive(Clone, Copy)]
struct Art {
    icon: Icon,
    kind: Kind,
    color: Option<Color>,
    size: Vec2,
}

fn art(name: &str) -> Option<Art> {
    let of = |icon, kind, w: f32, h: f32| Some(Art { icon, kind, color: None, size: vec2(w, h) });
    let hue = |icon, color| Some(Art { icon, kind: Kind::Disc, color: Some(Color::hex(color)), size: Vec2::splat(1.0) });
    let key = |icon| of(icon, Kind::Plate, 1.0, 1.0);
    if let Some(button) = name.strip_prefix("XB ") {
        return match button {
            "A" => hue(Icon::PadA, 0x5DBB46),
            "B" => hue(Icon::PadB, 0xE8434A),
            "X" => hue(Icon::PadX, 0x2F8CF0),
            "Y" => hue(Icon::PadY, 0xF2AE1C),
            "Start" => of(Icon::PadMenu, Kind::Disc, 1.0, 1.0),
            "Back" => of(Icon::PadView, Kind::Disc, 1.0, 1.0),
            "LB" => of(Icon::PadLb, Kind::Plate, 1.0, 0.67),
            "RB" => of(Icon::PadRb, Kind::Plate, 1.0, 0.67),
            "LT" => of(Icon::PadLt, Kind::Plate, 1.0, 0.92),
            "RT" => of(Icon::PadRt, Kind::Plate, 1.0, 0.92),
            "LS" | "L CLICK" => of(Icon::PadLs, Kind::Disc, 1.0, 1.0),
            "RS" | "R CLICK" => of(Icon::PadRs, Kind::Disc, 1.0, 1.0),
            "↑" => of(Icon::PadUp, Kind::Cross, 1.0, 1.0),
            "↓" => of(Icon::PadDown, Kind::Cross, 1.0, 1.0),
            "←" => of(Icon::PadLeft, Kind::Cross, 1.0, 1.0),
            "→" => of(Icon::PadRight, Kind::Cross, 1.0, 1.0),
            "L↑" => of(Icon::PadLUp, Kind::Stick, 0.89, 1.0),
            "L↓" => of(Icon::PadLDown, Kind::Stick, 1.0, 1.0),
            "L←" => of(Icon::PadLLeft, Kind::Stick, 1.0, 0.91),
            "L→" => of(Icon::PadLRight, Kind::Stick, 1.0, 0.91),
            "R↑" => of(Icon::PadRUp, Kind::Stick, 0.89, 1.0),
            "R↓" => of(Icon::PadRDown, Kind::Stick, 1.0, 1.0),
            "R←" => of(Icon::PadRLeft, Kind::Stick, 1.0, 0.91),
            "R→" => of(Icon::PadRRight, Kind::Stick, 1.0, 0.91),
            _ => None,
        };
    }
    if let [c @ (b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9')] = name.as_bytes() {
        return key(LETTERS[match c.to_ascii_uppercase() {
            d @ b'0'..=b'9' => d - b'0' + 26,
            l => l - b'A',
        } as usize]);
    }
    if let Some(n) = name.strip_prefix(['F', 'f']).and_then(|n| n.parse::<usize>().ok()) {
        return FUNCTION.get(n.wrapping_sub(1)).and_then(|i| key(*i));
    }
    match name.to_ascii_uppercase().as_str() {
        "↑" | "UP" => key(Icon::KeyUp),
        "↓" | "DOWN" => key(Icon::KeyDown),
        "←" | "LEFT" => key(Icon::KeyLeft),
        "→" | "RIGHT" => key(Icon::KeyRight),
        "CTRL" => of(Icon::KeyCtrl, Kind::Plate, 1.0, 0.75),
        "SHIFT" => of(Icon::KeyShift, Kind::Plate, 1.0, 0.67),
        "ALT" => of(Icon::KeyAlt, Kind::Plate, 1.0, 0.75),
        "TAB" => of(Icon::KeyTab, Kind::Plate, 1.0, 0.75),
        "SPACE" => of(Icon::KeySpace, Kind::Plate, 1.0, 0.58),
        "WIN" => key(Icon::KeyWin),
        "ESC" | "ESCAPE" => key(Icon::KeyEsc),
        "BACKSPACE" => key(Icon::KeyBackspace),
        "DEL" | "DELETE" => key(Icon::KeyDel),
        "INS" | "INSERT" => key(Icon::KeyIns),
        "HOME" => key(Icon::KeyHome),
        "END" => key(Icon::KeyEnd),
        "-" => key(Icon::KeyMinus),
        "+" => key(Icon::KeyPlus),
        "=" => key(Icon::KeyEquals),
        "," => key(Icon::KeyComma),
        "." => key(Icon::KeyPeriod),
        "/" => key(Icon::KeySlash),
        "\\" => key(Icon::KeyBackslash),
        ";" => key(Icon::KeySemicolon),
        "'" => key(Icon::KeyApostrophe),
        "[" => key(Icon::KeyOpen),
        "]" => key(Icon::KeyClose),
        "*" => key(Icon::KeyAsterisk),
        "LMB" => of(Icon::MouseLeft, Kind::Open, 0.82, 1.0),
        "RMB" => of(Icon::MouseRight, Kind::Open, 0.82, 1.0),
        "MMB" => of(Icon::MouseMiddle, Kind::Open, 0.82, 1.0),
        "X1" => of(Icon::MouseBack, Kind::Open, 1.0, 0.94),
        "X2" => of(Icon::MouseForward, Kind::Open, 1.0, 0.94),
        _ => None,
    }
}

#[rustfmt::skip]
const LETTERS: [Icon; 36] = [
    Icon::KeyA, Icon::KeyB, Icon::KeyC, Icon::KeyD, Icon::KeyE, Icon::KeyF, Icon::KeyG, Icon::KeyH, Icon::KeyI,
    Icon::KeyJ, Icon::KeyK, Icon::KeyL, Icon::KeyM, Icon::KeyN, Icon::KeyO, Icon::KeyP, Icon::KeyQ, Icon::KeyR,
    Icon::KeyS, Icon::KeyT, Icon::KeyU, Icon::KeyV, Icon::KeyW, Icon::KeyX, Icon::KeyY, Icon::KeyZ,
    Icon::Key0, Icon::Key1, Icon::Key2, Icon::Key3, Icon::Key4, Icon::Key5, Icon::Key6, Icon::Key7, Icon::Key8, Icon::Key9,
];
#[rustfmt::skip]
const FUNCTION: [Icon; 12] = [
    Icon::KeyF1, Icon::KeyF2, Icon::KeyF3, Icon::KeyF4, Icon::KeyF5, Icon::KeyF6,
    Icon::KeyF7, Icon::KeyF8, Icon::KeyF9, Icon::KeyF10, Icon::KeyF11, Icon::KeyF12,
];

fn name_style(h: f32) -> TextStyle {
    TextStyle::new(h * 0.46).weight(Weight::Bold)
}

/// How wide it is when it is `h` high.
pub fn width_of(ui: &mut Ui, name: &str, h: f32) -> f32 {
    match art(name) {
        // Flat ones: as high as the others would be too much next to them.
        Some(a) if name.starts_with("XB ") && a.size.y < 0.7 => h * 1.22,
        Some(a) if a.kind == Kind::Plate && !name.starts_with("XB ") => h / a.size.y.max(0.62),
        Some(a) if a.kind == Kind::Open => h * a.size.x,
        Some(_) => h,
        None => (ui.layout_text(name, &name_style(h)).size.x + h * 0.56).max(h),
    }
}

pub fn width(ui: &mut Ui, names: &[String], h: f32) -> f32 {
    names.iter().map(|n| width_of(ui, n, h)).sum::<f32>() + PLUS * names.len().saturating_sub(1) as f32
}

/// Lights a button wherever it is drawn: it was pressed on the controller.
pub fn flash(ctx: &mut Context, name: &str) {
    let now = ctx.time;
    ctx.set(Id::new(("prompt flash", name)), now);
}

fn flashes(ctx: &mut Context, name: &str) -> f32 {
    let Some(at) = ctx.try_get::<f64>(Id::new(("prompt flash", name))) else { return 0.0 };
    let left = 1.0 - (ctx.time - at) as f32 / FLASH;
    if left <= 0.0 {
        return 0.0;
    }
    ctx.request_repaint();
    left * left * (3.0 - 2.0 * left)
}

/// All of them from the left, with a plus between two. `lit` is 1 under the
/// pointer.
pub fn draw(ui: &mut Ui, r: Rect, names: &[String], lit: f32) {
    let mut x = r.min.x;
    for (i, name) in names.iter().enumerate() {
        if i > 0 {
            let (c, color) = (vec2(x + PLUS * 0.5, r.center().y), ui.surface.secondary_color());
            let mut p = ui.painter();
            p.line(c - vec2(3.5, 0.0), c + vec2(3.5, 0.0), 1.6, color);
            p.line(c - vec2(0.0, 3.5), c + vec2(0.0, 3.5), 1.6, color);
            x += PLUS;
        }
        let w = width_of(ui, name, r.height());
        draw_one(ui, rect(x, r.min.y, w, r.height()), name, lit);
        x += w;
    }
}

/// One of them in the middle of `r`: its shadow and glow, what shows through
/// its letters, the shape, and light on it.
pub fn draw_one(ui: &mut Ui, r: Rect, name: &str, lit: f32) {
    let lit = lit.max(flashes(ui.ctx, name));
    let dark = ui.ctx.theme.dark;
    let (shape, through) = if dark { (PALE.lerp(Color::WHITE, lit), INK) } else { (INK, PALE) };
    let accent = ui.ctx.theme.accent;
    let Some(art) = art(name) else {
        let body = r.shrink(r.height() * 0.03).translate(vec2(0.0, -r.height() * 0.03));
        let corner = Corner::Circular(r.height() * 0.165);
        let l = ui.layout_text(name, &name_style(r.height()));
        let mut p = ui.painter();
        under_key(&mut p, body, corner, r.height(), accent.alpha(0.6 * lit));
        p.fill(body.translate(vec2(0.0, r.height() * 0.07)), corner, shape.lerp(Color::BLACK, 0.42));
        p.fill(body, corner, shape);
        p.gradient(body, corner, Color::black(0.0), Color::black(0.16), vec2(0.0, 1.0));
        p.text_centered(body, &l, through, 1.0);
        return;
    };
    let (shape, through) = match art.color {
        Some(color) => (color.lerp(Color::WHITE, 0.10 * lit), Color::WHITE),
        None => (shape, through),
    };
    let glow = art.color.unwrap_or(accent);
    let plate = art.kind == Kind::Plate;
    // It comes a little nearer; a key has its side below it.
    let side = r.width().max(if art.kind == Kind::Open { r.height() } else { 0.0 });
    let side = side * if plate { 0.94 } else { 0.96 + 0.08 * lit };
    let c = r.center() - vec2(0.0, if plate { side * 0.03 } else { lit * 0.8 });
    let body = Rect::from_center_size(c, art.size * side);
    let corner = Corner::Circular(side * if art.kind == Kind::Disc { 0.5 } else { 0.165 });
    let mut p = ui.painter();
    let base = if matches!(art.kind, Kind::Stick | Kind::Cross) { body.shrink(side * 0.10) } else { body };
    let strength = if art.color.is_some() { 0.34 + 0.5 * lit } else { 0.6 * lit };
    under_key(&mut p, base, corner, side, glow.alpha(strength));
    // The icon has a little air around its shape.
    let icon = side * 24.0 / 23.6;
    if plate {
        p.icon(c + vec2(0.0, side * 0.07), icon, art.icon, shape.lerp(Color::BLACK, 0.42));
    }
    // Under the shape, and nowhere beside it.
    match art.kind {
        Kind::Cross => {
            for size in [vec2(0.34, 0.90), vec2(0.90, 0.34)] {
                p.fill(Rect::from_center_size(c, size * side), Corner::Circular(side * 0.05), through);
            }
        }
        Kind::Stick => p.fill(body.shrink(side * 0.24), Corner::Circular(side * 0.26), through),
        Kind::Disc => p.fill(body.shrink(side * 0.09), Corner::Circular(side * 0.41), through),
        Kind::Plate => p.fill(body.shrink(side * 0.05), corners(name, side), through),
        Kind::Open => {}
    }
    p.icon(c, icon, art.icon, shape);
    if !plate && art.kind != Kind::Disc {
        return;
    }
    // Light from above, and the shade of the lower half.
    let inner = body.shrink(side * 0.02);
    let edge = if plate { corners(name, side) } else { corner };
    let shade = if art.color.is_some() { 0.24 } else { 0.16 };
    p.gradient(inner, edge, Color::black(0.0), Color::black(shade), vec2(0.0, 1.0));
    if art.color.is_some() {
        let shine = Rect::from_center_size(c - vec2(0.0, side * 0.22), vec2(side * 0.70, side * 0.40));
        let light = Color::white(0.40 + 0.15 * lit);
        p.gradient(shine, Corner::Circular(side * 0.20), light, Color::white(0.02), vec2(0.0, 1.0));
        p.stroke(inner, edge, 1.0, Color::white(0.26 + 0.3 * lit));
    }
}

/// Its shadow, and the light it throws around.
fn under_key(p: &mut rust_glass::Painter, r: Rect, corner: Corner, side: f32, glow: Color) {
    p.shadow(r.translate(vec2(0.0, side * 0.07)), corner, side * 0.16, Color::black(0.42));
    if glow.a > 0.01 {
        p.shadow(r, corner, side * 0.30, glow);
    }
}

/// The corners of a key. The outer one of those on the shoulders is round.
fn corners(name: &str, side: f32) -> Corner {
    let (big, small) = (side * 0.30, side * 0.11);
    Corner::Each(match name {
        "XB LB" => [big, small, small, small],
        "XB RB" => [small, big, small, small],
        "XB LT" => [small, small, big, small],
        "XB RT" => [small, small, small, big],
        _ => return Corner::Circular(side * 0.165),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_buttons() {
        assert_eq!(parse("XB LS+XB RS").unwrap(), ["XB LS", "XB RS"]);
        assert_eq!(parse("XB L CLICK").unwrap(), ["XB LS"]);
        for all in pad::MOVES.iter().chain(&["XB A", "XB Start", "XB Back", "XB LT", "XB RB", "XB L←", "XB R↓"]) {
            assert!(art(&parse(all).unwrap()[0]).is_some(), "{all}");
        }
    }

    #[test]
    fn knows_the_keys() {
        assert_eq!(parse("CTRL+SHIFT+↑").unwrap(), ["CTRL", "SHIFT", "↑"]);
        // A plus is a key, too.
        assert_eq!(parse("+").unwrap(), ["+"]);
        assert_eq!(parse("CTRL++").unwrap(), ["CTRL", "+"]);
        assert_eq!(parse("ALT+NUM +").unwrap(), ["ALT", "NUM +"]);
        assert_eq!(parse("NUM ++A").unwrap(), ["NUM +", "A"]);
        for with in ["Ctrl", "z", "F12", "0", "LMB", "X2", "Escape"] {
            assert!(art(with).is_some(), "{with}");
        }
        for blank in ["NUM 5", "L-CTRL", "PAGE DOWN", "F13", "VK_PAUSE", "`", "§"] {
            assert!(parse(blank).is_some() && art(blank).is_none(), "{blank}");
        }
        for none in ["", "–", "Press keys", "Naciśnij", "按键", "△"] {
            assert!(parse(none).is_none(), "{none}");
        }
    }
}
