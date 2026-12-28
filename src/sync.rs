//! Account profile & portable sync bundle (export / import / merge).
//!
//! Designed to work immediately with zero cloud credentials by persisting a
//! versioned JSON bundle to a user-chosen file (defaulting to the OneDrive
//! folder on Windows when present, or `%APPDATA%/QuranStream/sync-backup.json`).
//! Any future cloud/OAuth backend can plug directly into [`SyncBundle`].

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::app::{FavoriteSurah, Playlist, Settings};
use crate::cache::unix_now;

pub const SYNC_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncBundle {
    pub schema_version: u32,
    pub exported_at: u64,
    pub account_name: Option<String>,
    pub account_email: Option<String>,
    pub reciter_favorites: Vec<String>,
    pub favorite_surahs: Vec<FavoriteSurah>,
    pub mushaf_bookmarks: Vec<u16>,
    pub playlists: Vec<Playlist>,
    pub mushaf_page: u16,
    pub mushaf_theme: u8,
    pub mushaf_zoom: f32,
    pub tajweed_enabled: bool,
}

impl Default for SyncBundle {
    fn default() -> Self {
        Self {
            schema_version: SYNC_SCHEMA_VERSION,
            exported_at: 0,
            account_name: None,
            account_email: None,
            reciter_favorites: Vec::new(),
            favorite_surahs: Vec::new(),
            mushaf_bookmarks: Vec::new(),
            playlists: Vec::new(),
            mushaf_page: 1,
            mushaf_theme: 0,
            mushaf_zoom: 1.0,
            tajweed_enabled: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MergeSummary {
    pub added_reciters: usize,
    pub added_surahs: usize,
    pub added_bookmarks: usize,
    pub added_playlists: usize,
}

impl MergeSummary {
    pub fn total_added(&self) -> usize {
        self.added_reciters + self.added_surahs + self.added_bookmarks + self.added_playlists
    }
}

/// Default sync bundle path. Uses the user's OneDrive folder when available on
/// Windows so data syncs automatically across PCs, falling back to app data.
pub fn default_sync_path() -> PathBuf {
    #[cfg(target_os = "windows")]
    if let Some(onedrive) = std::env::var_os("OneDrive") {
        let dir = PathBuf::from(onedrive);
        if dir.is_dir() {
            return dir.join("QuranStream-Sync.json");
        }
    }
    crate::cache::app_data_dir().join("sync-backup.json")
}

/// Effective sync file path taking the user's override (if any) into account.
pub fn resolve_sync_path(settings: &Settings) -> PathBuf {
    if let Some(custom) = settings.sync_file_path.as_deref() {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    default_sync_path()
}

/// Build a [`SyncBundle`] snapshot from the current [`Settings`].
pub fn build_bundle(settings: &Settings) -> SyncBundle {
    SyncBundle {
        schema_version: SYNC_SCHEMA_VERSION,
        exported_at: unix_now(),
        account_name: settings.account_name.clone(),
        account_email: settings.account_email.clone(),
        reciter_favorites: settings.reciter_favorites.clone(),
        favorite_surahs: settings.favorite_surahs.clone(),
        mushaf_bookmarks: settings.mushaf_bookmarks.clone(),
        playlists: settings.playlists.clone(),
        mushaf_page: settings.mushaf_page,
        mushaf_theme: settings.mushaf_theme,
        mushaf_zoom: settings.mushaf_zoom,
        tajweed_enabled: settings.tajweed_enabled,
    }
}

/// Atomically write a [`SyncBundle`] to `path` via a sibling `.tmp` file.
pub fn export_bundle(path: &Path, bundle: &SyncBundle) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| format!("create dir failed: {e}"))?;
    }
    let json =
        serde_json::to_string_pretty(bundle).map_err(|e| format!("serialize failed: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| format!("write temp failed: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("rename failed: {e}"))?;
    Ok(())
}

/// Read and parse a [`SyncBundle`] from `path`.
pub fn import_bundle(path: &Path) -> Result<SyncBundle, String> {
    let raw = std::fs::read_to_string(path).map_err(|e| format!("read failed: {e}"))?;
    serde_json::from_str::<SyncBundle>(&raw).map_err(|e| format!("invalid sync file: {e}"))
}

/// Non-destructively merge an imported bundle into `settings`, preserving all
/// existing local items and deduplicating favorites, bookmarks, and playlists.
pub fn merge_into_settings(settings: &mut Settings, bundle: &SyncBundle) -> MergeSummary {
    let mut summary = MergeSummary::default();

    if settings.account_name.is_none() && bundle.account_name.is_some() {
        settings.account_name = bundle.account_name.clone();
    }
    if settings.account_email.is_none() && bundle.account_email.is_some() {
        settings.account_email = bundle.account_email.clone();
    }

    for id in &bundle.reciter_favorites {
        if !settings.reciter_favorites.contains(id) {
            settings.reciter_favorites.push(id.clone());
            summary.added_reciters += 1;
        }
    }

    for fav in &bundle.favorite_surahs {
        if !settings.favorite_surahs.contains(fav) {
            settings.favorite_surahs.push(fav.clone());
            summary.added_surahs += 1;
        }
    }

    for page in &bundle.mushaf_bookmarks {
        if !settings.mushaf_bookmarks.contains(page) {
            settings.mushaf_bookmarks.push(*page);
            summary.added_bookmarks += 1;
        }
    }
    settings.mushaf_bookmarks.sort_unstable();

    for incoming in &bundle.playlists {
        if let Some(existing) = settings
            .playlists
            .iter_mut()
            .find(|p| p.name.trim().eq_ignore_ascii_case(incoming.name.trim()))
        {
            for track in &incoming.tracks {
                if !existing.tracks.contains(track) {
                    existing.tracks.push(track.clone());
                }
            }
        } else {
            let new_id = settings.next_id.max(1);
            settings.next_id = new_id + 1;
            let mut cloned = incoming.clone();
            cloned.id = new_id;
            settings.playlists.push(cloned);
            summary.added_playlists += 1;
        }
    }

    settings.last_sync_at = Some(unix_now());
    summary
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::TrackRef;

    #[test]
    fn merge_deduplicates_and_preserves_local() {
        let mut settings = Settings::default();
        settings.reciter_favorites = vec!["r1".into()];
        settings.favorite_surahs = vec![FavoriteSurah {
            reciter_id: "r1".into(),
            surah: 1,
        }];
        settings.mushaf_bookmarks = vec![10];
        settings.playlists = vec![Playlist {
            id: 1,
            name: "Morning".into(),
            tracks: vec![TrackRef {
                reciter_id: "r1".into(),
                surah: 18,
            }],
        }];
        settings.next_id = 2;

        let bundle = SyncBundle {
            reciter_favorites: vec!["r1".into(), "r2".into()],
            favorite_surahs: vec![
                FavoriteSurah {
                    reciter_id: "r1".into(),
                    surah: 1,
                },
                FavoriteSurah {
                    reciter_id: "r2".into(),
                    surah: 36,
                },
            ],
            mushaf_bookmarks: vec![10, 2],
            playlists: vec![
                Playlist {
                    id: 99,
                    name: "morning".into(),
                    tracks: vec![
                        TrackRef {
                            reciter_id: "r1".into(),
                            surah: 18,
                        },
                        TrackRef {
                            reciter_id: "r2".into(),
                            surah: 67,
                        },
                    ],
                },
                Playlist {
                    id: 100,
                    name: "Evening".into(),
                    tracks: vec![],
                },
            ],
            ..Default::default()
        };

        let summary = merge_into_settings(&mut settings, &bundle);
        assert_eq!(summary.added_reciters, 1);
        assert_eq!(summary.added_surahs, 1);
        assert_eq!(summary.added_bookmarks, 1);
        assert_eq!(summary.added_playlists, 1);
        assert_eq!(settings.mushaf_bookmarks, vec![2, 10]);
        assert_eq!(settings.playlists.len(), 2);
        assert_eq!(settings.playlists[0].tracks.len(), 2);
        assert_eq!(settings.playlists[1].id, 2);
    }

    #[test]
    fn export_and_import_roundtrip() {
        let dir = std::env::temp_dir().join(format!("qs-sync-test-{}", std::process::id()));
        let path = dir.join("sync.json");
        let mut settings = Settings::default();
        settings.account_name = Some("Mohamed".into());
        settings.reciter_favorites = vec!["yasser".into()];

        let bundle = build_bundle(&settings);
        export_bundle(&path, &bundle).expect("export");
        let loaded = import_bundle(&path).expect("import");
        assert_eq!(loaded.account_name.as_deref(), Some("Mohamed"));
        assert_eq!(loaded.reciter_favorites, vec!["yasser"]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
