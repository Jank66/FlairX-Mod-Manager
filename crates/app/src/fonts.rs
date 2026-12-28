//! All letters come from the Noto fonts in `Assets/Fonts`, on every system.
//! The large ones are read once a letter shows up that needs them.

use flairx_core::settings::Paths;
use rust_glass::Context;
use rust_glass::text::FontFile;

type Has = fn(char) -> bool;

const JAPANESE: (&str, &str, Has) = ("Noto Sans JP", "NotoSansJP", |c| is_han(c) || matches!(c, '\u{3040}'..='\u{30ff}'));
const KOREAN: (&str, &str, Has) = ("Noto Sans KR", "NotoSansKR", |c| {
    is_han(c) || matches!(c, '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{a960}'..='\u{a97f}' | '\u{ac00}'..='\u{d7ff}')
});
const SIMPLIFIED: (&str, &str, Has) = ("Noto Sans SC", "NotoSansSC", |c| is_han(c) || matches!(c, '\u{3040}'..='\u{30ff}'));
const TRADITIONAL: (&str, &str, Has) = ("Noto Sans TC", "NotoSansTC", |c| is_han(c) || matches!(c, '\u{3100}'..='\u{312f}'));

/// Signs that Chinese, Japanese and Korean share.
fn is_han(c: char) -> bool {
    matches!(c, '\u{2e80}'..='\u{303f}' | '\u{31c0}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{fe30}'..='\u{fe4f}'
        | '\u{ff00}'..='\u{ffef}' | '\u{20000}'..='\u{3ffff}')
}

/// The same sign is written a little differently in each of these languages,
/// so the font of the chosen one comes first.
fn eastern(language: &str) -> [(&'static str, &'static str, Has); 4] {
    match language {
        "ja" => [JAPANESE, SIMPLIFIED, TRADITIONAL, KOREAN],
        "ko" => [KOREAN, SIMPLIFIED, TRADITIONAL, JAPANESE],
        "zh-TW" => [TRADITIONAL, SIMPLIFIED, JAPANESE, KOREAN],
        _ => [SIMPLIFIED, TRADITIONAL, JAPANESE, KOREAN],
    }
}

pub fn load(ctx: &mut Context, paths: &Paths, language: &str) {
    let dir = paths.assets().join("Fonts");
    let first: [(&str, &str, Has); 8] = [
        ("Noto Sans", "NotoSans", |_| false),
        ("Noto Sans Mono", "NotoSansMono", |c| matches!(c, '\u{2190}'..='\u{25ff}')),
        ("Noto Sans Arabic", "NotoSansArabic", |c| {
            matches!(c, '\u{600}'..='\u{6ff}' | '\u{750}'..='\u{77f}' | '\u{8a0}'..='\u{8ff}' | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{fefe}')
        }),
        ("Noto Sans Hebrew", "NotoSansHebrew", |c| matches!(c, '\u{590}'..='\u{5ff}' | '\u{fb1d}'..='\u{fb4f}')),
        ("Noto Sans Devanagari", "NotoSansDevanagari", |c| matches!(c, '\u{900}'..='\u{97f}' | '\u{a8e0}'..='\u{a8ff}')),
        ("Noto Sans Bengali", "NotoSansBengali", |c| matches!(c, '\u{980}'..='\u{9ff}')),
        ("Noto Sans Tamil", "NotoSansTamil", |c| matches!(c, '\u{b80}'..='\u{bff}')),
        ("Noto Sans Thai", "NotoSansThai", |c| matches!(c, '\u{e00}'..='\u{e7f}')),
    ];
    // Names of mods have hearts, stars and letters of mathematics in them.
    let signs: [(&str, &str, Has); 4] = [
        ("Noto Color Emoji", "NotoColorEmoji", |c| matches!(c, '\u{2600}'..='\u{27bf}' | '\u{2b00}'..='\u{2bff}' | '\u{1f000}'..='\u{1faff}')),
        ("Noto Sans Symbols 2", "NotoSansSymbols2", is_sign),
        ("Noto Sans Symbols", "NotoSansSymbols", is_sign),
        ("Noto Sans Math", "NotoSansMath", is_sign),
    ];
    let files = first.into_iter().chain(eastern(language)).chain(signs);
    let files = files.map(|(family, file, has)| FontFile { family, path: dir.join(format!("{file}.ttf")), has });
    ctx.text.use_fonts("Noto Sans", "Noto Sans Mono", files.collect());
}

fn is_sign(c: char) -> bool {
    matches!(c, '\u{2000}'..='\u{2bff}' | '\u{1d400}'..='\u{1d7ff}' | '\u{1ee00}'..='\u{1eeff}' | '\u{1f000}'..='\u{1fbff}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use flairx_core::lang::Lang;
    use rust_glass::text::{TextStyle, Weight};

    /// No letter of any language is an empty box, nor one of a name.
    #[test]
    fn noto_has_every_letter() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let paths = Paths { base: root.clone() };
        let mut lacking = Vec::new();
        for (code, _) in Lang::available(&root.join("Language")) {
            let mut ctx = Context::new();
            load(&mut ctx, &paths, &code);
            let texts = std::fs::read_to_string(root.join(format!("Language/{code}.json"))).unwrap();
            for style in [TextStyle::new(14.0), TextStyle::new(14.0).weight(Weight::Semibold)] {
                lacking.extend(texts.lines().filter(|l| ctx.text.layout(l, &style).missing() > 0).map(|l| format!("{code}: {l}")));
            }
        }
        let mut ctx = Context::new();
        load(&mut ctx, &paths, "pl");
        for name in ["原神 雷电将军", "初音ミク", "한국어", "繁體中文", "★ ☆ ♥ ❤️ ✦ → ⚔️ 😀 👩‍💻", "𝓜𝓸𝓭 𝕏", "├── a", "Мод ế ß"] {
            for style in [TextStyle::new(14.0).weight(Weight::Semibold), TextStyle::new(12.0).mono()] {
                if ctx.text.layout(name, &style).missing() > 0 {
                    lacking.push(name.into());
                }
            }
        }
        assert!(lacking.is_empty(), "{lacking:#?}");
    }
}
