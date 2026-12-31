//! Caching layers:
//!
//! * In-memory reciter catalog cache with a one-hour TTL.
//! * Persistent catalog snapshots so the app opens instantly and survives an
//!   unavailable API (stored under `%APPDATA%\QuranStream\cache\catalog`).
//! * Optional, user-enabled audio cache with an LRU size cap (default 500 MB)
//!   stored under `%APPDATA%\QuranStream\cache\audio`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use directories::{BaseDirs, UserDirs};
use filetime::{FileTime, set_file_mtime};
use serde::{Deserialize, Serialize};

use crate::api::{Reciter, Source};

pub const CATALOG_TTL: Duration = Duration::from_secs(24 * 60 * 60);

/// Milliseconds since the Unix epoch, saturating at zero for broken clocks.
pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

static ANDROID_DATA_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Set by `android_main` so caches and settings live inside Android app storage.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub fn set_android_data_dir(path: PathBuf) {
    let _ = ANDROID_DATA_DIR.set(path);
}

/// `%APPDATA%\QuranStream` on Windows, internal app storage on Android.
pub fn app_data_dir() -> PathBuf {
    if let Some(android_dir) = ANDROID_DATA_DIR.get() {
        return android_dir.clone();
    }
    if let Some(base) = BaseDirs::new() {
        return base.config_dir().join("QuranStream");
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        return PathBuf::from(appdata).join("QuranStream");
    }
    PathBuf::from("QuranStream")
}

pub fn cache_dir() -> PathBuf {
    app_data_dir().join("cache")
}

pub fn audio_cache_dir() -> PathBuf {
    cache_dir().join("audio")
}

pub fn catalog_cache_dir() -> PathBuf {
    cache_dir().join("catalog")
}

/// User-facing downloads folder used when the storage-location preference is
/// set to "مجلد التنزيلات". Falls back to the app data folder.
pub fn download_dir() -> PathBuf {
    if let Some(dirs) = UserDirs::new()
        && let Some(downloads) = dirs.download_dir()
    {
        return downloads.join("QuranStream");
    }
    app_data_dir().join("downloads")
}

/// Audio storage root for the chosen storage-location preference.
pub fn storage_dir(use_downloads_folder: bool) -> PathBuf {
    if use_downloads_folder {
        download_dir()
    } else {
        audio_cache_dir()
    }
}

pub fn settings_path() -> PathBuf {
    app_data_dir().join("settings.json")
}

// ---------------------------------------------------------------------------
// In-memory catalog cache
// ---------------------------------------------------------------------------

#[allow(dead_code)]
struct MemoryEntry {
    inserted_at: Instant,
    reciters: Vec<Reciter>,
}

/// In-memory catalog cache keyed by [`Source`] with a one-hour TTL.
#[allow(dead_code)]
pub struct CatalogMemoryCache {
    ttl: Duration,
    entries: Mutex<HashMap<Source, MemoryEntry>>,
}

#[allow(dead_code)]
impl CatalogMemoryCache {
    pub fn new(ttl: Duration) -> Self {
        Self {
            ttl,
            entries: Mutex::new(HashMap::new()),
        }
    }

    /// Return a cached catalog if it is still fresh.
    pub fn get(&self, source: Source) -> Option<Vec<Reciter>> {
        let guard = self.entries.lock().ok()?;
        let entry = guard.get(&source)?;
        if entry.inserted_at.elapsed() < self.ttl {
            Some(entry.reciters.clone())
        } else {
            None
        }
    }

    pub fn insert(&self, source: Source, reciters: Vec<Reciter>) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.insert(
                source,
                MemoryEntry {
                    inserted_at: Instant::now(),
                    reciters,
                },
            );
        }
    }

    pub fn remove(&self, source: Source) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.remove(&source);
        }
    }

    pub fn clear(&self) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.clear();
        }
    }
}

impl Default for CatalogMemoryCache {
    fn default() -> Self {
        Self::new(CATALOG_TTL)
    }
}

// ---------------------------------------------------------------------------
// Persistent catalog snapshots
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CatalogRecord {
    pub saved_at: u64,
    pub reciters: Vec<Reciter>,
}

/// Disk-backed catalog snapshots, separate from the optional audio cache.
#[derive(Clone)]
pub struct CatalogStore {
    dir: PathBuf,
}

impl CatalogStore {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    fn path_for(&self, source: Source) -> PathBuf {
        self.dir.join(format!("{}.json", source.key()))
    }

    pub fn load(&self, source: Source) -> Option<CatalogRecord> {
        let path = self.path_for(source);
        let data = fs::read(&path).ok()?;
        let record: CatalogRecord = serde_json::from_slice(&data).ok()?;
        if record.reciters.is_empty() {
            return None;
        }
        Some(record)
    }

    pub fn save(&self, source: Source, reciters: &[Reciter], saved_at: u64) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let record = CatalogRecord {
            saved_at,
            reciters: reciters.to_vec(),
        };
        let bytes = serde_json::to_vec(&record).map_err(io::Error::other)?;
        let final_path = self.path_for(source);
        let tmp_path = self.dir.join(format!("{}.json.tmp", source.key()));
        fs::write(&tmp_path, bytes)?;
        if final_path.exists() {
            let _ = fs::remove_file(&final_path);
        }
        fs::rename(&tmp_path, &final_path)?;
        Ok(())
    }
}

/// Turn an arbitrary reciter id into a Windows-safe folder name.
pub fn reciter_slug(reciter_id: &str) -> String {
    let slug: String = reciter_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    if slug.is_empty() {
        "reciter".to_owned()
    } else {
        slug
    }
}

/// Key for an ayah file: `{reciter_slug}/{surah:03}/{ayah:03}.mp3`.
pub fn ayah_cache_key(reciter_id: &str, surah: u8, ayah: u16) -> String {
    format!("{}/{surah:03}/{ayah:03}.mp3", reciter_slug(reciter_id))
}

/// Key for a full-surah file: `{reciter_slug}/{surah:03}.mp3`.
pub fn full_surah_cache_key(reciter_id: &str, surah: u8) -> String {
    format!("{}/{surah:03}.mp3", reciter_slug(reciter_id))
}

// ---------------------------------------------------------------------------
// Optional disk audio cache
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct CacheEntry {
    size: u64,
    modified: SystemTime,
}

struct CacheInner {
    root: PathBuf,
    entries: BTreeMap<String, CacheEntry>,
    /// Keys belonging to saved downloads; never evicted by the LRU cap.
    protected: HashSet<String>,
    enabled: bool,
    offline: bool,
    max_bytes: u64,
}

impl CacheInner {
    fn used_bytes(&self) -> u64 {
        self.entries.values().map(|entry| entry.size).sum()
    }

    fn path_for_key(&self, key: &str) -> PathBuf {
        let mut path = self.root.clone();
        for part in key.split('/') {
            path.push(part);
        }
        path
    }

    /// Remove least-recently-used entries until within the size cap.
    fn evict(&mut self) {
        loop {
            if self.used_bytes() <= self.max_bytes {
                break;
            }
            let Some(oldest_key) = self
                .entries
                .iter()
                .filter(|(key, _)| !self.protected.contains(*key))
                .min_by(|(key_a, a), (key_b, b)| {
                    a.modified.cmp(&b.modified).then_with(|| key_a.cmp(key_b))
                })
                .map(|(key, _)| key.clone())
            else {
                // Everything left is a pinned download: allow exceeding the cap.
                break;
            };
            let path = self.path_for_key(&oldest_key);
            let _ = fs::remove_file(&path);
            if let Some(parent) = path.parent() {
                remove_empty_dirs(parent, &self.root);
            }
            self.entries.remove(&oldest_key);
        }
    }
}

fn remove_empty_dirs(start: &Path, stop_at: &Path) {
    let mut current = start.to_path_buf();
    while current != stop_at && current.starts_with(stop_at) {
        if fs::remove_dir(&current).is_err() {
            break;
        }
        match current.parent() {
            Some(parent) => current = parent.to_path_buf(),
            None => break,
        }
    }
}

fn is_mp3_key(key: &str) -> bool {
    key.to_ascii_lowercase().ends_with(".mp3")
}

fn visit_cache_dir(
    dir: &Path,
    root: &Path,
    entries: &mut BTreeMap<String, CacheEntry>,
) -> io::Result<()> {
    let read_dir = match fs::read_dir(dir) {
        Ok(read_dir) => read_dir,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for item in read_dir.flatten() {
        let path = item.path();
        let Ok(metadata) = item.metadata() else {
            continue;
        };
        if metadata.is_dir() {
            visit_cache_dir(&path, root, entries)?;
        } else if metadata.is_file() {
            let Ok(relative) = path.strip_prefix(root) else {
                continue;
            };
            let key = relative
                .components()
                .map(|component| component.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            if is_mp3_key(&key) {
                entries.insert(
                    key,
                    CacheEntry {
                        size: metadata.len(),
                        modified: metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    },
                );
            }
        }
    }
    Ok(())
}

/// Shared, thread-safe handle to the optional audio cache.
#[derive(Clone)]
pub struct DiskCache {
    inner: Arc<Mutex<CacheInner>>,
}

impl DiskCache {
    pub fn new(root: PathBuf, enabled: bool, offline: bool, max_bytes: u64) -> Self {
        let _ = fs::create_dir_all(&root);
        let mut entries = BTreeMap::new();
        let _ = visit_cache_dir(&root, &root, &mut entries);
        // Drop stale partial downloads left by an earlier interrupted session.
        remove_partial_files(&root);
        let cache = Self {
            inner: Arc::new(Mutex::new(CacheInner {
                root,
                entries,
                protected: HashSet::new(),
                enabled,
                offline: offline && enabled,
                max_bytes: max_bytes.max(1),
            })),
        };
        cache.enforce_limit();
        cache
    }

    #[allow(dead_code)]
    pub fn root(&self) -> PathBuf {
        self.inner
            .lock()
            .map(|inner| inner.root.clone())
            .unwrap_or_default()
    }

    pub fn enabled(&self) -> bool {
        self.inner
            .lock()
            .map(|inner| inner.enabled)
            .unwrap_or(false)
    }

    /// Enable or disable reading/writing the disk cache. Disabling also turns
    /// off offline mode, since offline playback depends on cached files.
    pub fn set_enabled(&self, enabled: bool) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.enabled = enabled;
            if !enabled {
                inner.offline = false;
            }
        }
    }

    #[allow(dead_code)]
    pub fn offline(&self) -> bool {
        self.inner
            .lock()
            .map(|inner| inner.offline)
            .unwrap_or(false)
    }

    pub fn set_offline(&self, offline: bool) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.offline = offline && inner.enabled;
        }
    }

    #[allow(dead_code)]
    pub fn max_bytes(&self) -> u64 {
        self.inner.lock().map(|inner| inner.max_bytes).unwrap_or(0)
    }

    pub fn set_max_bytes(&self, max_bytes: u64) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.max_bytes = max_bytes.max(1);
            inner.evict();
        }
    }

    pub fn used_bytes(&self) -> u64 {
        self.inner
            .lock()
            .map(|inner| inner.used_bytes())
            .unwrap_or(0)
    }

    #[allow(dead_code)]
    pub fn entry_count(&self) -> usize {
        self.inner
            .lock()
            .map(|inner| inner.entries.len())
            .unwrap_or(0)
    }

    /// Path of a cached file, if the cache is enabled and the entry exists.
    pub fn cached_path(&self, key: &str) -> Option<PathBuf> {
        let inner = self.inner.lock().ok()?;
        if !inner.enabled {
            return None;
        }
        if !inner.entries.contains_key(key) {
            return None;
        }
        let path = inner.path_for_key(key);
        path.is_file().then_some(path)
    }

    pub fn has_key(&self, key: &str) -> bool {
        self.cached_path(key).is_some()
    }

    #[allow(dead_code)]
    pub fn has_ayah(&self, reciter_id: &str, surah: u8, ayah: u16) -> bool {
        self.has_key(&ayah_cache_key(reciter_id, surah, ayah))
    }

    pub fn has_full_surah(&self, reciter_id: &str, surah: u8) -> bool {
        self.has_key(&full_surah_cache_key(reciter_id, surah))
    }

    /// True when at least one ayah of a surah is cached for a reciter.
    #[allow(dead_code)]
    pub fn has_any_ayah_in_surah(&self, reciter_id: &str, surah: u8) -> bool {
        let prefix = format!("{}/{surah:03}/", reciter_slug(reciter_id));
        let Ok(inner) = self.inner.lock() else {
            return false;
        };
        if !inner.enabled {
            return false;
        }
        inner
            .entries
            .range(prefix.clone()..)
            .take_while(|(key, _)| key.starts_with(&prefix))
            .any(|(key, _)| inner.path_for_key(key).is_file())
    }

    /// Path used while a full-surah MP3 is still downloading. `None` when the
    /// cache is disabled.
    pub fn part_path(&self, key: &str, token: u64) -> Option<PathBuf> {
        let inner = self.inner.lock().ok()?;
        if !inner.enabled {
            return None;
        }
        let final_path = inner.path_for_key(key);
        let file_name = final_path.file_name()?.to_string_lossy().into_owned();
        Some(final_path.with_file_name(format!("{file_name}.{token}.part")))
    }

    /// Move a completed partial download into place and index it.
    pub fn finish_download(&self, key: &str, part_path: &Path) -> Result<u64, String> {
        let Ok(mut inner) = self.inner.lock() else {
            let _ = fs::remove_file(part_path);
            return Err(crate::ui::i18n::t("cache.storage_unavailable").to_owned());
        };
        let size = fs::metadata(part_path).map(|meta| meta.len()).unwrap_or(0);
        if size == 0 {
            let _ = fs::remove_file(part_path);
            return Err(crate::ui::i18n::t("cache.download_empty").to_owned());
        }
        let final_path = inner.path_for_key(key);
        if let Some(parent) = final_path.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                crate::ui::i18n::t_args("error.create_dir", &[("error", &error.to_string())])
            })?;
        }
        let _ = fs::remove_file(&final_path);
        if let Err(error) = fs::rename(part_path, &final_path) {
            // Cross-device moves fail with a plain rename: fall back to copy.
            if let Err(copy_error) = fs::copy(part_path, &final_path) {
                let _ = fs::remove_file(part_path);
                return Err(crate::ui::i18n::t_args(
                    "cache.save_failed",
                    &[
                        ("error", &error.to_string()),
                        ("copy_error", &copy_error.to_string()),
                    ],
                ));
            }
            let _ = fs::remove_file(part_path);
        }
        let _ = set_file_mtime(&final_path, FileTime::now());
        inner.entries.insert(
            key.to_owned(),
            CacheEntry {
                size,
                modified: SystemTime::now(),
            },
        );
        inner.evict();
        Ok(size)
    }

    /// Remove one keyed file from the cache and its LRU index.
    pub fn remove_key(&self, key: &str) -> bool {
        let Ok(mut inner) = self.inner.lock() else {
            return false;
        };
        let path = inner.path_for_key(key);
        let removed_entry = inner.entries.remove(key).is_some();
        let removed_file = fs::remove_file(&path).is_ok();
        if let Some(parent) = path.parent() {
            remove_empty_dirs(parent, &inner.root);
        }
        removed_entry || removed_file
    }

    /// Mark keys that belong to saved downloads so LRU eviction keeps them.
    pub fn set_protected(&self, keys: Vec<String>) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.protected = keys.into_iter().collect();
        }
    }

    /// Point the cache at another root folder, moving existing cached files
    /// across so saved downloads and offline playback keep working.
    pub fn move_root(&self, new_root: PathBuf) -> Result<(), String> {
        let old_root = {
            let Ok(mut inner) = self.inner.lock() else {
                return Err(crate::ui::i18n::t("cache.memory_unavailable").to_owned());
            };
            if inner.root == new_root {
                return Ok(());
            }
            let old_root = inner.root.clone();
            if old_root.is_dir() {
                fs::create_dir_all(&new_root).map_err(|error| {
                    crate::ui::i18n::t_args(
                        "cache.create_storage_failed",
                        &[("error", &error.to_string())],
                    )
                })?;
                for key in inner.entries.keys() {
                    let src = inner.path_for_key(key);
                    let mut dst = new_root.clone();
                    for part in key.split('/') {
                        dst.push(part);
                    }
                    let Some(parent) = dst.parent() else {
                        continue;
                    };
                    if fs::create_dir_all(parent).is_err() {
                        continue;
                    }
                    if fs::rename(&src, &dst).is_err() && fs::copy(&src, &dst).is_err() {
                        let _ = fs::remove_file(&dst);
                    }
                }
            }
            inner.root = new_root;
            inner
        };
        drop(old_root);
        let rescan = {
            let Ok(inner) = self.inner.lock() else {
                return Ok(());
            };
            let _ = fs::create_dir_all(&inner.root);
            let mut entries = BTreeMap::new();
            let _ = visit_cache_dir(&inner.root, &inner.root, &mut entries);
            entries
        };
        if let Ok(mut inner) = self.inner.lock() {
            inner.entries = rescan;
            inner.evict();
        }
        Ok(())
    }

    /// Read one cached ayah and refresh its LRU timestamp.
    pub async fn get_ayah(&self, key: &str) -> Option<Vec<u8>> {
        let path = self.cached_path(key)?;
        let key_owned = key.to_owned();
        let read_result = tokio::task::spawn_blocking(move || {
            let data = fs::read(&path)?;
            let _ = set_file_mtime(&path, FileTime::now());
            Ok::<Vec<u8>, io::Error>(data)
        })
        .await;

        match read_result {
            Ok(Ok(data)) => {
                if let Ok(mut inner) = self.inner.lock()
                    && let Some(entry) = inner.entries.get_mut(&key_owned)
                {
                    entry.modified = SystemTime::now();
                }
                Some(data)
            }
            _ => {
                if let Ok(mut inner) = self.inner.lock() {
                    inner.entries.remove(&key_owned);
                }
                None
            }
        }
    }

    /// Write one ayah to the disk cache, then enforce the LRU cap.
    pub async fn put_ayah(&self, key: &str, bytes: Vec<u8>) {
        let (path, root) = {
            let Ok(inner) = self.inner.lock() else {
                return;
            };
            if !inner.enabled || bytes.is_empty() {
                return;
            }
            (inner.path_for_key(key), inner.root.clone())
        };
        let key_owned = key.to_owned();
        let len = bytes.len() as u64;
        let cache = self.clone();
        let write_result = tokio::task::spawn_blocking(move || -> io::Result<()> {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let tmp = path.with_extension(format!("mp3.{}.tmp", std::process::id()));
            fs::write(&tmp, &bytes)?;
            if path.exists() {
                let _ = fs::remove_file(&path);
            }
            fs::rename(&tmp, &path)?;
            let _ = set_file_mtime(&path, FileTime::now());
            let _ = root;
            Ok(())
        })
        .await;

        if matches!(write_result, Ok(Ok(())))
            && let Ok(mut inner) = cache.inner.lock()
        {
            inner.entries.insert(
                key_owned,
                CacheEntry {
                    size: len,
                    modified: SystemTime::now(),
                },
            );
            inner.evict();
        }
    }

    pub fn clear(&self) -> Result<u64, String> {
        let mut inner = self
            .inner
            .lock()
            .map_err(|_| "cache lock was poisoned".to_owned())?;
        let freed = inner.used_bytes();
        let root = inner.root.clone();
        if root.exists() {
            for item in fs::read_dir(&root)
                .map_err(|error| format!("could not read cache directory: {error}"))?
                .flatten()
            {
                let path = item.path();
                let result = if path.is_dir() {
                    fs::remove_dir_all(&path)
                } else {
                    fs::remove_file(&path)
                };
                if let Err(error) = result
                    && error.kind() != io::ErrorKind::NotFound
                {
                    return Err(format!("could not clear cache: {error}"));
                }
            }
        }
        inner.entries.clear();
        let _ = fs::create_dir_all(&root);
        Ok(freed)
    }

    fn enforce_limit(&self) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.evict();
        }
    }
}

fn remove_partial_files(root: &Path) {
    let Ok(read_dir) = fs::read_dir(root) else {
        return;
    };
    for item in read_dir.flatten() {
        let path = item.path();
        match item.file_type() {
            Ok(file_type) if file_type.is_dir() => remove_partial_files(&path),
            Ok(file_type)
                if file_type.is_file()
                    && path
                        .file_name()
                        .is_some_and(|name| name.to_string_lossy().ends_with(".part")) =>
            {
                let _ = fs::remove_file(&path);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "quran-stream-test-{tag}-{}-{nanos}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn everyayah_sample() -> Reciter {
        Reciter {
            id: "everyayah:15".into(),
            name: "Alafasy".into(),
            arabic_name: None,
            source: Source::EveryAyah,
            style: Some("murattal".into()),
            bitrate: Some("128kbps".into()),
            riwayah: None,
            surahs: (1..=114).collect(),
            has_ayah_timings: false,
            locator: crate::api::AudioLocator::AyahFiles {
                base_url: "https://everyayah.com/data".into(),
                subfolder: "Alafasy_128kbps".into(),
            },
        }
    }

    #[test]
    fn keys_are_windows_safe() {
        assert_eq!(reciter_slug("mp3quran:118"), "mp3quran-118");
        assert_eq!(reciter_slug("everyayah:64"), "everyayah-64");
        assert_eq!(
            ayah_cache_key("everyayah:15", 2, 255),
            "everyayah-15/002/255.mp3"
        );
        assert_eq!(
            full_surah_cache_key("mp3quran:118", 2),
            "mp3quran-118/002.mp3"
        );
    }

    #[test]
    fn memory_cache_and_catalog_store_round_trip() {
        let dir = temp_root("catalog");
        let store = CatalogStore::new(dir.clone());
        let items = vec![everyayah_sample()];
        assert!(store.load(Source::EveryAyah).is_none());
        store.save(Source::EveryAyah, &items, 123).unwrap();
        let record = store.load(Source::EveryAyah).unwrap();
        assert_eq!(record.saved_at, 123);
        assert_eq!(record.reciters.len(), 1);
        assert_eq!(record.reciters[0].name, "Alafasy");

        let cache = CatalogMemoryCache::new(Duration::from_millis(25));
        cache.insert(Source::EveryAyah, items);
        assert!(cache.get(Source::EveryAyah).is_some());
        std::thread::sleep(Duration::from_millis(35));
        assert!(cache.get(Source::EveryAyah).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn disk_cache_round_trip_and_disable() {
        let dir = temp_root("cache-basic");
        let cache = DiskCache::new(dir.clone(), true, false, 1024 * 1024);
        let key = ayah_cache_key("everyayah:15", 1, 1);
        cache.put_ayah(&key, vec![1, 2, 3, 4, 5]).await;
        assert!(cache.has_ayah("everyayah:15", 1, 1));
        assert!(cache.has_any_ayah_in_surah("everyayah:15", 1));
        assert_eq!(cache.get_ayah(&key).await, Some(vec![1, 2, 3, 4, 5]));
        assert_eq!(cache.used_bytes(), 5);

        cache.set_enabled(false);
        assert!(cache.get_ayah(&key).await.is_none());
        assert!(!cache.has_ayah("everyayah:15", 1, 1));
        assert!(!cache.has_any_ayah_in_surah("everyayah:15", 1));

        cache.set_enabled(true);
        assert!(cache.has_ayah("everyayah:15", 1, 1));
        let freed = cache.clear().unwrap();
        assert_eq!(freed, 5);
        assert!(!cache.has_ayah("everyayah:15", 1, 1));
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn disk_cache_evicts_least_recently_used_files() {
        let dir = temp_root("cache-lru");
        let cache = DiskCache::new(dir.clone(), true, false, 10);
        let key_a = ayah_cache_key("everyayah:1", 1, 1);
        let key_b = ayah_cache_key("everyayah:1", 1, 2);
        let key_c = ayah_cache_key("everyayah:1", 1, 3);
        cache.put_ayah(&key_a, vec![0; 5]).await;
        std::thread::sleep(Duration::from_millis(20));
        cache.put_ayah(&key_b, vec![0; 5]).await;
        std::thread::sleep(Duration::from_millis(20));
        // Touch key_a so key_b becomes the least recently used entry.
        assert_eq!(cache.get_ayah(&key_a).await, Some(vec![0; 5]));
        std::thread::sleep(Duration::from_millis(20));
        // 5 + 5 + 4 = 14 > 10, so the untouched key_b is evicted and both
        // key_a (touched) and key_c (new) survive within the cap.
        cache.put_ayah(&key_c, vec![0; 4]).await;
        assert!(!cache.has_ayah("everyayah:1", 1, 2));
        assert!(cache.has_ayah("everyayah:1", 1, 1));
        assert!(cache.has_ayah("everyayah:1", 1, 3));
        assert!(cache.used_bytes() <= 10);
        let _ = fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn disk_cache_rescans_existing_files_on_start() {
        let dir = temp_root("cache-rescan");
        let key = full_surah_cache_key("mp3quran:118", 1);
        let path = dir.join("mp3quran-118").join("001.mp3");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, vec![9u8; 12]).unwrap();
        fs::write(dir.join("junk.part"), b"partial").unwrap();

        let cache = DiskCache::new(dir.clone(), true, false, 1024);
        assert!(cache.has_full_surah("mp3quran:118", 1));
        assert_eq!(cache.used_bytes(), 12);
        assert!(cache.cached_path(&key).is_some());
        let _ = fs::remove_dir_all(&dir);
    }
}
