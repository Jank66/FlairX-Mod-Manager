//! How the calendar writes dates in the language of the program.

use pure_rust_locales as locales;
use rust_glass::prelude::*;

/// The names for a file in `Language`, such as `pl` or `pt-BR`.
pub fn style(code: &str) -> DateStyle {
    macro_rules! pick {
        ($($code:literal $locale:ident),+ $(,)?) => {
            match code {
                $($code => {
                    use locales::$locale::LC_TIME as t;
                    // Some languages have another form for the name alone.
                    build(t::ALT_MON.unwrap_or(t::MON), t::ABMON, t::ABDAY, t::FIRST_WEEKDAY.unwrap_or(1) as u32)
                })+
                _ => DateStyle::DEFAULT,
            }
        };
    }
    // English keeps weeks from Monday, as most who use it are not in the US.
    let mut style = pick! {
        "ar" ar_EG, "bg" bg_BG, "bn" bn_BD, "cs" cs_CZ, "da" da_DK, "de" de_DE, "el" el_GR, "es" es_ES,
        "fa" fa_IR, "fi" fi_FI, "fr" fr_FR, "he" he_IL, "hi" hi_IN, "hr" hr_HR, "hu" hu_HU, "id" id_ID,
        "it" it_IT, "ja" ja_JP, "ko" ko_KR, "ms" ms_MY, "nl" nl_NL, "no" nb_NO, "pl" pl_PL, "pt-BR" pt_BR,
        "pt" pt_PT, "ro" ro_RO, "ru" ru_RU, "sk" sk_SK, "sr" sr_RS, "sv" sv_SE, "szl" szl_PL, "ta" ta_IN,
        "th" th_TH, "tl" tl_PH, "tr" tr_TR, "uk" uk_UA, "ur" ur_PK, "vi" vi_VN, "zh-CN" zh_CN, "zh-TW" zh_TW,
    };
    if code == "pl" {
        // The system has "nie" for Sunday, which is "no".
        style.weekdays = ["pn", "wt", "śr", "cz", "pt", "sb", "nd"];
    }
    style
}

/// The lists start with January and Sunday, `first` is 1 for Sunday.
fn build(
    months: &[&'static str],
    short_months: &[&'static str],
    days: &[&'static str],
    first: u32,
) -> DateStyle {
    DateStyle {
        months: std::array::from_fn(|i| months[i]),
        short_months: std::array::from_fn(|i| short_months[i]),
        weekdays: std::array::from_fn(|i| days[(i + 1) % 7]),
        first_weekday: (first + 5) % 7,
        ..DateStyle::DEFAULT
    }
}

#[test]
fn every_language_has_its_names() {
    let pl = style("pl");
    assert_eq!((pl.months[11], pl.weekdays[6], pl.first_weekday), ("grudzień", "nd", 0));
    assert_eq!((style("de").weekdays[0], style("ja").first_weekday, style("ar").first_weekday), ("Mo", 6, 5));
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Language");
    for (file, _) in flairx_core::lang::Lang::available(&dir) {
        let code = file.trim_end_matches(".json");
        assert!(code == "en" || style(code) != DateStyle::DEFAULT, "{code}");
    }
}
