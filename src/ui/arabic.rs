//! Arabic text helpers for egui 0.38+.
//!
//! `epaint` 0.38 shapes text through `harfrust` (HarfBuzz) with automatic
//! script/direction detection (`buffer.guess_segment_properties()`). Passing
//! manually reversed Presentation Forms-B strings causes double-reversal and
//! strips harakat/ligatures from Amiri's OpenType GSUB/GPOS tables.
//!
//! Therefore, pure Arabic strings should be passed in their **logical Unicode
//! order** directly to `harfrust`, stripping only invisible BOM/directional
//! override characters that could interfere with rendering.

/// Remove UTF-8 BOM and invisible bidi control characters while preserving
/// all Arabic letters, harakat, Quranic annotation marks, and tatweel so
/// `harfrust` + Amiri render authentic Uthmani calligraphy natively.
pub fn clean(input: &str) -> String {
    input
        .chars()
        .filter(|ch| {
            !matches!(
                *ch,
                '\u{FEFF}'
                    | '\u{200B}'..='\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2066}'..='\u{2069}'
            )
        })
        .collect()
}

/// Prepare logical Arabic text for egui 0.38 (`harfrust`) rendering.
///
/// Do NOT reverse or convert to Presentation Forms-B here: `harfrust` handles
/// contextual joining, lam-alef/Allah ligatures, harakat placement, and RTL
/// shaping natively via Amiri's OpenType tables.
#[allow(dead_code)]
pub fn shape(input: &str) -> String {
    clean(input)
}

/// Returns true if the string contains any Arabic script characters.
#[allow(dead_code)]
pub fn has_arabic(input: &str) -> bool {
    input.chars().any(|ch| {
        matches!(
            ch as u32,
            0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_logical_arabic_and_harakat() {
        assert_eq!(shape("الفاتحة"), "الفاتحة");
        assert_eq!(shape("مُشَارِي"), "مُشَارِي");
        assert_eq!(shape("بِسْمِ ٱللَّهِ ٱلرَّحْمَـٰنِ ٱلرَّحِيمِ"), "بِسْمِ ٱللَّهِ ٱلرَّحْمَـٰنِ ٱلرَّحِيمِ");
    }

    #[test]
    fn strips_bom_and_invisible_controls() {
        assert_eq!(shape("\u{FEFF}بِسْمِ"), "بِسْمِ");
        assert_eq!(shape("\u{200F}طه\u{200E}"), "طه");
        assert_eq!(shape("\u{202B}يس\u{202C}"), "يس");
    }

    #[test]
    fn passes_through_latin() {
        assert_eq!(shape("Mishary"), "Mishary");
    }

    #[test]
    fn detects_arabic() {
        assert!(has_arabic("الفاتحة"));
        assert!(!has_arabic("Al-Fatihah"));
    }
}
