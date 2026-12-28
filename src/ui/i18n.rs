//! Bilingual (Arabic / English) UI string lookup backed by `locales/*.json`.
//!
//! The JSON files are compiled into the binary at build time (`include_str!`)
//! so locale loading never depends on the working directory. The active locale
//! is stored in a process-wide atomic: switching it from the settings screen
//! updates every label on the next frame (live, without a restart).
//!
//! `Language::System` resolves once per call to the operating-system UI locale
//! (Arabic → `ar`, everything else → `en`).

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering};

use crate::app::Language;

static CURRENT: AtomicU8 = AtomicU8::new(0);

struct Tables {
    ar: HashMap<String, String>,
    en: HashMap<String, String>,
}

fn parse(source: &str, file: &str) -> HashMap<String, String> {
    let value: serde_json::Value = serde_json::from_str(source)
        .unwrap_or_else(|error| panic!("invalid locale file {file}: {error}"));
    let object = value
        .as_object()
        .unwrap_or_else(|| panic!("locale file {file} must contain a JSON object"));
    object
        .iter()
        .map(|(key, value)| {
            let text = value
                .as_str()
                .unwrap_or_else(|| panic!("locale {file}: key {key:?} must be a string"));
            (key.clone(), text.to_owned())
        })
        .collect()
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| Tables {
        ar: parse(include_str!("../../locales/ar.json"), "ar.json"),
        en: parse(include_str!("../../locales/en.json"), "en.json"),
    })
}

/// Detect the operating-system UI locale as a concrete [`Language`].
pub fn system_language() -> Language {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetUserDefaultUILanguage() -> u16;
        }
        // SAFETY: `GetUserDefaultUILanguage` takes no arguments and always
        // returns a valid LANGID. Primary language id 0x01 is Arabic.
        let lang_id = unsafe { GetUserDefaultUILanguage() };
        if (lang_id & 0x03FF) == 0x01 {
            Language::Arabic
        } else {
            Language::English
        }
    }
    #[cfg(not(windows))]
    {
        let locale = std::env::var("LC_ALL")
            .or_else(|_| std::env::var("LC_MESSAGES"))
            .or_else(|_| std::env::var("LANG"))
            .unwrap_or_default()
            .to_ascii_lowercase();
        if locale.starts_with("ar") {
            Language::Arabic
        } else {
            Language::English
        }
    }
}

/// Make `language` the active UI locale (live for the rest of the process).
pub fn set_language(language: Language) {
    let index = match language.resolved() {
        Language::English => 1,
        _ => 0,
    };
    CURRENT.store(index, Ordering::Relaxed);
}

/// The active UI locale (never `Language::System`).
pub fn current_language() -> Language {
    if CURRENT.load(Ordering::Relaxed) == 1 {
        Language::English
    } else {
        Language::Arabic
    }
}

/// The active UI reading direction: Arabic → RTL, English → LTR.
pub fn is_rtl() -> bool {
    current_language() == Language::Arabic
}

fn lookup(language: Language, key: &'static str) -> &'static str {
    let tables = tables();
    let map = match language.resolved() {
        Language::English => &tables.en,
        _ => &tables.ar,
    };
    match map.get(key) {
        Some(text) => text.as_str(),
        None => {
            debug_assert!(false, "missing i18n key {key:?}");
            key
        }
    }
}

/// Look up `key` in the active locale. All call sites pass string literals.
pub fn t(key: &'static str) -> &'static str {
    lookup(current_language(), key)
}

/// Look up `key` in an explicit locale (deterministic for tests/export).
pub fn tr(language: Language, key: &'static str) -> &'static str {
    lookup(language, key)
}

/// Look up `key` in an explicit locale and substitute `{name}` placeholders.
pub fn t_args_for(lang: Language, key: &'static str, args: &[(&str, &str)]) -> String {
    let mut text = tr(lang, key).to_owned();
    for (name, value) in args {
        let needle = format!("{{{name}}}");
        if text.contains(&needle) {
            text = text.replace(&needle, value);
        }
    }
    text
}

/// Look up `key` and substitute `{name}` placeholders from `args`.
pub fn t_args(key: &'static str, args: &[(&str, &str)]) -> String {
    t_args_for(current_language(), key, args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_files_have_identical_keys() {
        let tables = tables();
        let mut ar: Vec<&String> = tables.ar.keys().collect();
        let mut en: Vec<&String> = tables.en.keys().collect();
        ar.sort();
        en.sort();
        let missing_in_en: Vec<&String> = ar
            .iter()
            .copied()
            .filter(|k| !tables.en.contains_key(*k))
            .collect();
        let missing_in_ar: Vec<&String> = en
            .iter()
            .copied()
            .filter(|k| !tables.ar.contains_key(*k))
            .collect();
        assert!(
            missing_in_en.is_empty(),
            "missing in en.json: {missing_in_en:?}"
        );
        assert!(
            missing_in_ar.is_empty(),
            "missing in ar.json: {missing_in_ar:?}"
        );
    }

    #[test]
    fn resolves_both_languages_and_placeholders() {
        assert_eq!(tr(Language::Arabic, "nav.settings"), "الإعدادات");
        assert_eq!(tr(Language::English, "nav.settings"), "Settings");
        set_language(Language::English);
        assert_eq!(t("nav.settings"), "Settings");
        assert_eq!(
            t_args("aria.page_of", &[("page", "12"), ("total", "604")]),
            "Page 12 of 604"
        );
        set_language(Language::Arabic);
        assert_eq!(t("nav.settings"), "الإعدادات");
        assert!(is_rtl());
        set_language(Language::English);
        assert!(!is_rtl());
        set_language(Language::Arabic);
    }
}
