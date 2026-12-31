//! Ayah numbering conversion between non-Hafs printed Mushaf counting systems
//! and Kufan (Hafs/Shubah) using the official `quran-ws/qiraat-ayah-map` JSON tables.
//!
//! Cached locally under `%APPDATA%\QuranStream\cache\svg\ayah_map\`:
//! - `madani-last-to-kufi.json`   (Warsh, Qalon -> Hafs/Kufan)
//! - `madani-first-to-kufi.json`  (Douri — King Fahd Complex edition -> Hafs/Kufan)
//! - `kufi-to-madani-last.json`   (optional forward table)
//! - `kufi-to-madani-first.json`  (optional forward table)
//!
//! On first use when the JSON files are missing locally, a single background
//! thread fetches them from `raw.githubusercontent.com/quran-ws/qiraat-ayah-map`
//! and hot-reloads the in-memory lookup table without blocking the UI.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

use crate::mushaf_data::MushafEdition;

type MappingTable = HashMap<(u8, u16), u16>;

static MADANI_LAST_TO_KUFI: OnceLock<RwLock<MappingTable>> = OnceLock::new();
static MADANI_FIRST_TO_KUFI: OnceLock<RwLock<MappingTable>> = OnceLock::new();
static DOWNLOAD_STARTED: AtomicBool = AtomicBool::new(false);

const RAW_BASE: &str = "https://raw.githubusercontent.com/quran-ws/qiraat-ayah-map/main";
const CANDIDATE_PREFIXES: &[&str] = &["mappings/", "dist/", "data/", ""];

fn map_dir() -> PathBuf {
    crate::cache::cache_dir().join("svg").join("ayah_map")
}

fn write_atomic(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("json.tmp");
    if std::fs::write(&tmp, bytes).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

fn parse_reverse_table(raw: &str) -> MappingTable {
    let mut table = MappingTable::new();
    let Ok(json) = serde_json::from_str::<serde_json::Value>(raw) else {
        return table;
    };
    let Some(surahs) = json.get("surahs").and_then(|v| v.as_object()) else {
        return table;
    };
    for (surah_key, surah_val) in surahs {
        let Ok(surah) = surah_key.parse::<u8>() else {
            continue;
        };
        let Some(ayahs) = surah_val.get("ayahs").and_then(|v| v.as_object()) else {
            continue;
        };
        for (ayah_key, entry) in ayahs {
            let Ok(native_ayah) = ayah_key.parse::<u16>() else {
                continue;
            };
            if let Some(hafs) = entry.get("hafs_ayah").and_then(|v| v.as_u64()) {
                table.insert((surah, native_ayah), hafs as u16);
            }
        }
    }
    table
}

fn parse_forward_table_inverted(raw: &str) -> MappingTable {
    let mut table = MappingTable::new();
    let Ok(json) = serde_json::from_str::<serde_json::Value>(raw) else {
        return table;
    };
    let Some(surahs) = json.get("surahs").and_then(|v| v.as_object()) else {
        return table;
    };
    for (surah_key, surah_val) in surahs {
        let Ok(surah) = surah_key.parse::<u8>() else {
            continue;
        };
        let Some(ayahs) = surah_val.get("ayahs").and_then(|v| v.as_object()) else {
            continue;
        };
        for (ayah_key, entry) in ayahs {
            let Ok(kufan_ayah) = ayah_key.parse::<u16>() else {
                continue;
            };
            if let Some(target) = entry.get("target_ayah").and_then(|v| v.as_u64()) {
                table.entry((surah, target as u16)).or_insert(kufan_ayah);
            }
        }
    }
    table
}

fn load_reverse_table(filename: &str, forward_fallback: &str) -> MappingTable {
    let rev_path = map_dir().join(filename);
    if let Ok(raw) = std::fs::read_to_string(&rev_path) {
        let t = parse_reverse_table(&raw);
        if !t.is_empty() {
            return t;
        }
    }
    let fwd_path = map_dir().join(forward_fallback);
    if let Ok(raw) = std::fs::read_to_string(&fwd_path) {
        let t = parse_forward_table_inverted(&raw);
        if !t.is_empty() {
            return t;
        }
    }
    MappingTable::new()
}

fn ensure_tables_downloaded() {
    if DOWNLOAD_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("ayah-map-fetch".to_owned())
        .spawn(|| {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async {
                let Ok(client) = reqwest::Client::builder()
                    .timeout(Duration::from_secs(15))
                    .user_agent("QuranStream")
                    .build()
                else {
                    return;
                };
                for (rev_file, fwd_file, slot) in [
                    (
                        "madani-last-to-kufi.json",
                        "kufi-to-madani-last.json",
                        &MADANI_LAST_TO_KUFI,
                    ),
                    (
                        "madani-first-to-kufi.json",
                        "kufi-to-madani-first.json",
                        &MADANI_FIRST_TO_KUFI,
                    ),
                ] {
                    let rev_path = map_dir().join(rev_file);
                    if rev_path.exists() {
                        continue;
                    }
                    let mut fetched = None;
                    for prefix in CANDIDATE_PREFIXES {
                        let url = format!("{RAW_BASE}/{prefix}{rev_file}");
                        if let Ok(resp) = client.get(&url).send().await
                            && resp.status().is_success()
                            && let Ok(bytes) = resp.bytes().await
                            && bytes.len() > 256
                        {
                            write_atomic(&rev_path, &bytes);
                            fetched = Some(rev_file);
                            break;
                        }
                    }
                    if fetched.is_some() {
                        let fresh = load_reverse_table(rev_file, fwd_file);
                        if !fresh.is_empty()
                            && let Some(lock) = slot.get()
                            && let Ok(mut guard) = lock.write()
                        {
                            *guard = fresh;
                            log::info!("ayah_map: downloaded and loaded {rev_file}");
                        }
                    }
                }
            });
        });
}

/// Convert a native Mushaf `(surah, ayah)` (e.g., Warsh `41:4`) to the corresponding
/// Kufan/Hafs ayah number (e.g., Hafs `41:5`) for looking up word meanings (السراج),
/// Tajweed, and the `حفص بالتلوين` toggle view.
pub fn edition_to_kufan(edition: MushafEdition, surah: u8, native_ayah: u16) -> u16 {
    let lock = match edition {
        MushafEdition::Hafs | MushafEdition::Shubah => return native_ayah,
        MushafEdition::Warsh | MushafEdition::Qalon => MADANI_LAST_TO_KUFI.get_or_init(|| {
            RwLock::new(load_reverse_table(
                "madani-last-to-kufi.json",
                "kufi-to-madani-last.json",
            ))
        }),
        MushafEdition::Douri => MADANI_FIRST_TO_KUFI.get_or_init(|| {
            RwLock::new(load_reverse_table(
                "madani-first-to-kufi.json",
                "kufi-to-madani-first.json",
            ))
        }),
    };
    if let Ok(table) = lock.read() {
        if table.is_empty() {
            ensure_tables_downloaded();
            return native_ayah;
        }
        return table
            .get(&(surah, native_ayah))
            .copied()
            .unwrap_or(native_ayah);
    }
    native_ayah
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hafs_and_shubah_are_identity() {
        assert_eq!(edition_to_kufan(MushafEdition::Hafs, 41, 4), 4);
        assert_eq!(edition_to_kufan(MushafEdition::Shubah, 41, 4), 4);
    }
}
