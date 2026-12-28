//! Presentation layer: theme, widgets, and each region of the window.
pub mod arabic;
pub mod i18n;
pub mod icons;
pub mod logo;
pub mod mushaf_view;
pub mod nav;
pub mod player_bar;
pub mod settings;
pub mod sidebar;
pub mod surah_names;
pub mod tabs;
pub mod theme;
pub mod titlebar;
pub mod widgets;

use crate::app::Language;

const ARABIC_INDIC: [char; 10] = ['٠', '١', '٢', '٣', '٤', '٥', '٦', '٧', '٨', '٩'];

/// Keep standard Western numerals (0..9) in strings (search / parsing).
pub fn arabic_digits(input: &str) -> String {
    input
        .chars()
        .map(|ch| match ch {
            '٠'..='٩' => char::from_u32('0' as u32 + (ch as u32 - '٠' as u32)).unwrap_or(ch),
            '۰'..='۹' => char::from_u32('0' as u32 + (ch as u32 - '۰' as u32)).unwrap_or(ch),
            other => other,
        })
        .collect()
}

/// Convert Western digits to Arabic-Indic digits (٠١٢٣٤٥٦٧٨٩).
#[allow(dead_code)]
pub fn arabic_indic(input: &str) -> String {
    input
        .chars()
        .map(|ch| match ch {
            '0'..='9' => ARABIC_INDIC[(ch as u32 - '0' as u32) as usize],
            other => other,
        })
        .collect()
}

/// Localized digits in **logical** (left-to-right) order.
/// Uses Western digits (`0-9`) across both locales so numbers always read cleanly.
pub fn localize_digits_for(_lang: Language, input: &str) -> String {
    arabic_digits(input)
}

fn rtl_embed_order(logical: String, lang: Language) -> String {
    if lang.resolved() == Language::Arabic {
        // egui 0.38's harfrust paragraph shaping has no bidi pass: a single
        // right-to-left run reverses every embedded cluster. Pre-reversing a
        // numeric token restores the natural left-to-right reading order
        // *inside an Arabic sentence*. Standalone numeric widgets must use
        // `num_ltr` / `clock` instead (they are shaped as LTR runs).
        logical.chars().rev().collect()
    } else {
        logical
    }
}

/// Numeric token in localized digits, ordered for interpolation **inside a
/// sentence** of the active locale (`format!("سورة {}", num(2))`).
pub fn num_for(lang: Language, value: impl ToString) -> String {
    let logical = localize_digits_for(lang, &value.to_string());
    rtl_embed_order(logical, lang)
}

/// Numeric token in localized digits, ordered for standalone numeric widgets
/// (timers, badges, percentages, page counters). Always logical LTR order.
pub fn num_ltr_for(lang: Language, value: impl ToString) -> String {
    localize_digits_for(lang, &value.to_string())
}

/// Interpolate a number inside a localized sentence (see [`num_for`]).
pub fn num(value: impl ToString) -> String {
    num_for(i18n::current_language(), value)
}

/// Standalone numeric widget text in logical LTR order (see [`num_ltr_for`]).
pub fn num_ltr(value: impl ToString) -> String {
    num_ltr_for(i18n::current_language(), value)
}

/// Locale-appropriate display name for a surah (Arabic script in Arabic,
/// transliterated name in English so egui's non-bidi layout never reverses it).
pub fn surah_display_name(surah: u8) -> String {
    crate::data::surah_meta(surah)
        .map(|meta| {
            if i18n::is_rtl() {
                arabic::clean(meta.arabic)
            } else {
                meta.name.to_owned()
            }
        })
        .unwrap_or_else(|| i18n::t_args("common.surah_n", &[("n", &num(surah))]))
}

fn raw_clock(ms: u64) -> String {
    let total_seconds = ms / 1000;
    let seconds = total_seconds % 60;
    let minutes = (total_seconds / 60) % 60;
    let hours = total_seconds / 3600;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

/// Clock text (`mm:ss` / `h:mm:ss`) with localized digits in logical LTR
/// order, for standalone timer widgets.
pub fn clock_for(lang: Language, ms: u64) -> String {
    localize_digits_for(lang, &raw_clock(ms))
}

/// Clock text ready to interpolate inside a localized sentence.
pub fn format_time_for(lang: Language, ms: u64) -> String {
    rtl_embed_order(clock_for(lang, ms), lang)
}

/// Standalone timer text in logical order (`00:45`, `٠٠:٤٥`).
pub fn clock(ms: u64) -> String {
    clock_for(i18n::current_language(), ms)
}

/// Duration text for interpolation inside a sentence of the active locale.
pub fn format_time(ms: u64) -> String {
    format_time_for(i18n::current_language(), ms)
}

fn grouped_count(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + 2);
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Thousands-separated count for interpolation inside a sentence.
#[allow(dead_code)]
pub fn format_count(n: usize) -> String {
    let logical = localize_digits_for(i18n::current_language(), &grouped_count(n));
    rtl_embed_order(logical, i18n::current_language())
}

/// Standalone ayah end marker (۝ + localized digits), e.g. `۝١٢٣`. Render it
/// with [`theme::quran`] in an LTR run so the Arabic-Indic glyphs are never
/// mirrored or reversed.
#[allow(dead_code)]
pub fn ayah_marker_for(lang: Language, ayah: impl ToString) -> String {
    format!("۝{}", num_ltr_for(lang, ayah))
}

#[allow(dead_code)]
pub fn ayah_marker(ayah: impl ToString) -> String {
    ayah_marker_for(i18n::current_language(), ayah)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_digits_both_ways() {
        assert_eq!(arabic_digits("٠١٢٣٤٥٦٧٨٩"), "0123456789");
        assert_eq!(arabic_digits("۰۱۲۳"), "0123");
        assert_eq!(arabic_indic("0123456789"), "٠١٢٣٤٥٦٧٨٩");
        assert_eq!(arabic_indic("2024"), "٢٠٢٤");
    }

    #[test]
    fn arabic_numbers_are_western_and_order_safe() {
        // Inside Arabic sentences tokens are stored in RTL shaper order.
        assert_eq!(num_for(Language::Arabic, 123), "321");
        assert_eq!(num_for(Language::Arabic, 2), "2");
        assert_eq!(num_for(Language::Arabic, 255), "552");
        // Standalone widgets keep logical LTR order.
        assert_eq!(num_ltr_for(Language::Arabic, 123), "123");
        assert_eq!(num_ltr_for(Language::Arabic, 2024), "2024");
        assert_eq!(num_ltr_for(Language::Arabic, 381), "381");
        assert_eq!(num_ltr_for(Language::Arabic, 604), "604");
        assert_eq!(clock_for(Language::Arabic, 45_000), "00:45");
        assert_eq!(clock_for(Language::Arabic, 3_725_000), "1:02:05");
        assert_eq!(format_time_for(Language::Arabic, 65_000), "50:10");
        assert_eq!(num_ltr_for(Language::Arabic, 1.25), "1.25");
        assert_eq!(ayah_marker_for(Language::Arabic, 123), "۝123");
    }

    #[test]
    fn english_numbers_are_western_and_logical() {
        assert_eq!(num_for(Language::English, 123), "123");
        assert_eq!(num_ltr_for(Language::English, 123), "123");
        assert_eq!(num_ltr_for(Language::English, 2024), "2024");
        assert_eq!(clock_for(Language::English, 45_000), "00:45");
        assert_eq!(clock_for(Language::English, 3_725_000), "1:02:05");
        assert_eq!(format_time_for(Language::English, 65_000), "01:05");
        assert_eq!(ayah_marker_for(Language::English, 123), "۝123");
        // Mixed text example: numbers stay in natural order in both locales.
        let ar = format!(
            "سورة {} آية {}",
            num_for(Language::Arabic, 2),
            num_for(Language::Arabic, 255)
        );
        assert_eq!(ar, "سورة 2 آية 552");
        let en = format!(
            "Surah {} Ayah {}",
            num_for(Language::English, 2),
            num_for(Language::English, 255)
        );
        assert_eq!(en, "Surah 2 Ayah 255");
    }
}
