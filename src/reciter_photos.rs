//! Local reciter portrait loader & matcher.
//!
//! Scans the portable `assets/reciters` folder first, then falls back to the
//! user's collected `prayer-time-windows` candidates directory:
//! `D:\Codes\prayer-time-windows-0.1.10 - Copy\reciter_image_collector\reciter_image_collector\output\candidates`
//!
//! Folder naming convention: `0001_إبراهيم_الأخضر` (leading numeric prefix +
//! Arabic name with underscores). Inside each folder, image candidates are
//! sorted alphabetically so `01_...png` is selected first.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use eframe::egui::{ColorImage, Context, TextureHandle, TextureOptions};

const FALLBACK_CANDIDATES_DIR: &str = r"D:\Codes\prayer-time-windows-0.1.10 - Copy\reciter_image_collector\reciter_image_collector\output\candidates";
const MAX_PORTRAIT_DIM: u32 = 192;

/// Normalize an Arabic reciter name for resilient matching between API names
/// and local folder names.
pub fn normalize_name(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len());
    let mut last_space = true;
    for ch in raw.chars() {
        let mapped = match ch {
            '\u{064B}'..='\u{065F}'
            | '\u{0670}'
            | '\u{06D6}'..='\u{06ED}'
            | '\u{0640}'
            | '\u{FEFF}' => continue,
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ة' => 'ه',
            'ى' => 'ي',
            'ؤ' => 'و',
            'ئ' => 'ي',
            '_' | '-' | '(' | ')' | '[' | ']' | '«' | '»' | '.' | ',' | '،' => ' ',
            c if c.is_whitespace() => ' ',
            c => c,
        };
        if mapped == ' ' {
            if !last_space {
                cleaned.push(' ');
                last_space = true;
            }
        } else {
            cleaned.push(mapped);
            last_space = false;
        }
    }
    let trimmed = cleaned.trim();
    // Strip common honorific prefixes so "الشيخ إبراهيم الأخضر" matches "إبراهيم الأخضر".
    for prefix in ["الشيخ ", "الدكتور ", "د ", "القارئ "] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return rest.trim().to_owned();
        }
    }
    trimmed.to_owned()
}

fn strip_numeric_prefix(folder_name: &str) -> &str {
    let bytes = folder_name.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i > 0 && i < bytes.len() && (bytes[i] == b'_' || bytes[i] == b'-' || bytes[i] == b' ') {
        &folder_name[i + 1..]
    } else {
        folder_name
    }
}

fn is_supported_image(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "png" | "jpg" | "jpeg" | "webp"
    )
}

fn first_image_in_dir(dir: &Path) -> Option<PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    let mut files: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_supported_image(p))
        .collect();
    files.sort();
    files.into_iter().next()
}

fn candidate_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        roots.push(dir.join("assets").join("reciters"));
    }
    roots.push(PathBuf::from("assets").join("reciters"));
    roots.push(PathBuf::from(FALLBACK_CANDIDATES_DIR));
    roots
}

fn build_index() -> HashMap<String, PathBuf> {
    let mut map = HashMap::new();
    for root in candidate_roots() {
        if !root.is_dir() {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&root) else {
            continue;
        };
        let mut entries: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).collect();
        entries.sort();
        for entry in entries {
            if entry.is_dir() {
                let Some(folder_name) = entry.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                let key = normalize_name(strip_numeric_prefix(folder_name));
                if key.is_empty() || map.contains_key(&key) {
                    continue;
                }
                if let Some(img_path) = first_image_in_dir(&entry) {
                    map.insert(key, img_path);
                }
            } else if entry.is_file() && is_supported_image(&entry) {
                let Some(stem) = entry.file_stem().and_then(|n| n.to_str()) else {
                    continue;
                };
                let key = normalize_name(strip_numeric_prefix(stem));
                if !key.is_empty() {
                    map.entry(key).or_insert(entry);
                }
            }
        }
        if !map.is_empty() {
            log::info!(
                "indexed {} reciter portraits from {}",
                map.len(),
                root.display()
            );
            break;
        }
    }
    map
}

fn index() -> &'static HashMap<String, PathBuf> {
    static INDEX: OnceLock<HashMap<String, PathBuf>> = OnceLock::new();
    INDEX.get_or_init(build_index)
}

/// Directory storing user-selected custom reciter portraits (`%APPDATA%\QuranStream\custom_reciters`).
pub fn custom_reciters_dir() -> PathBuf {
    crate::cache::app_data_dir().join("custom_reciters")
}

fn find_custom_photo(reciter_id: &str, reciter_name: &str) -> Option<PathBuf> {
    let dir = custom_reciters_dir();
    if !dir.is_dir() {
        return None;
    }
    let safe_id: String = reciter_id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let norm_name = normalize_name(reciter_name);
    for ext in ["png", "jpg", "jpeg", "webp"] {
        let p_id = dir.join(format!("{safe_id}.{ext}"));
        if p_id.is_file() {
            return Some(p_id);
        }
        if !norm_name.is_empty() {
            let p_name = dir.join(format!("{norm_name}.{ext}"));
            if p_name.is_file() {
                return Some(p_name);
            }
        }
    }
    None
}

fn texture_cache() -> &'static Mutex<HashMap<String, Option<TextureHandle>>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<TextureHandle>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Remove a reciter from the texture cache so a newly added photo reloads immediately.
pub fn invalidate_texture(reciter_id: &str) {
    if let Ok(mut guard) = texture_cache().lock() {
        guard.remove(reciter_id);
    }
}

/// Open a native Windows image picker on a background thread, save the chosen image
/// permanently for `reciter_id`, and refresh the UI texture.
pub fn pick_and_save_custom_photo_async(ctx: Context, reciter_id: String, reciter_name: String) {
    std::thread::spawn(move || {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let script = concat!(
                "Add-Type -AssemblyName System.Windows.Forms; ",
                "$d = New-Object System.Windows.Forms.OpenFileDialog; ",
                "$d.Title = 'Select Reciter Photo'; ",
                "$d.Filter = 'Images|*.png;*.jpg;*.jpeg;*.webp'; ",
                "if ($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) { ",
                "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; ",
                "Write-Output $d.FileName }"
            );
            let output = std::process::Command::new("powershell")
                .args(["-NoProfile", "-Sta", "-Command", script])
                .creation_flags(CREATE_NO_WINDOW)
                .output();
            let Ok(out) = output else {
                return;
            };
            if !out.status.success() {
                return;
            }
            let picked = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if picked.is_empty() {
                return;
            }
            let src = PathBuf::from(&picked);
            if !src.is_file() || !is_supported_image(&src) {
                return;
            }
            let ext = src
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_else(|| "png".to_owned());
            let dir = custom_reciters_dir();
            if std::fs::create_dir_all(&dir).is_err() {
                return;
            }
            let safe_id: String = reciter_id
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            // Remove older custom photos for the same reciter ID
            for old_ext in ["png", "jpg", "jpeg", "webp"] {
                let old_p = dir.join(format!("{safe_id}.{old_ext}"));
                let _ = std::fs::remove_file(old_p);
            }
            let dst = dir.join(format!("{safe_id}.{ext}"));
            if std::fs::copy(&src, &dst).is_ok() {
                let _ = reciter_name;
                invalidate_texture(&reciter_id);
                ctx.request_repaint();
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (ctx, reciter_id, reciter_name);
        }
    });
}

/// Find the best local portrait path for a reciter display name.
pub fn find_photo_path(reciter_name: &str) -> Option<PathBuf> {
    let idx = index();
    if idx.is_empty() {
        return None;
    }
    // Strip parenthetical riwayah notes like "إبراهيم الأخضر (حفص)".
    let base = reciter_name
        .split('(')
        .next()
        .unwrap_or(reciter_name)
        .trim();
    let norm = normalize_name(base);
    if norm.is_empty() {
        return None;
    }
    if let Some(exact) = idx.get(&norm) {
        return Some(exact.clone());
    }
    let query_tokens: Vec<&str> = norm.split_whitespace().collect();
    if query_tokens.len() < 2 {
        return None;
    }
    let mut best: Option<(usize, &PathBuf)> = None;
    for (k, path) in idx {
        let k_tokens: Vec<&str> = k.split_whitespace().collect();
        if k_tokens.len() < 2 {
            continue;
        }
        let q_in_k = query_tokens.iter().all(|qt| k_tokens.contains(qt));
        let k_in_q = k_tokens.iter().all(|kt| query_tokens.contains(kt));
        if q_in_k || k_in_q {
            let diff = k_tokens.len().abs_diff(query_tokens.len());
            if best.is_none_or(|(bdiff, _)| diff < bdiff) {
                best = Some((diff, path));
            }
        }
    }
    best.map(|(_, p)| p.clone())
}

fn load_square_portrait(path: &Path) -> Option<ColorImage> {
    let img = image::open(path).ok()?;
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return None;
    }
    // Center-crop slightly favoring the upper portion so faces stay well-framed.
    let side = w.min(h);
    let x = (w - side) / 2;
    let y = ((h - side) as f32 * 0.10) as u32;
    let cropped = img.crop_imm(x, y, side, side);
    let resized = if side > MAX_PORTRAIT_DIM {
        cropped.resize_exact(
            MAX_PORTRAIT_DIM,
            MAX_PORTRAIT_DIM,
            image::imageops::FilterType::Triangle,
        )
    } else {
        cropped
    };
    let rgba = resized.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

/// Return a cached GPU texture for a reciter's portrait if available on disk.
/// Both hits and misses are cached so disk I/O runs at most once per reciter.
pub fn get_texture(ctx: &Context, reciter_id: &str, reciter_name: &str) -> Option<TextureHandle> {
    let cache = texture_cache();
    if let Ok(guard) = cache.lock()
        && let Some(entry) = guard.get(reciter_id)
    {
        return entry.clone();
    }
    let loaded = find_custom_photo(reciter_id, reciter_name)
        .or_else(|| find_photo_path(reciter_name))
        .and_then(|path| load_square_portrait(&path))
        .map(|color_img| {
            ctx.load_texture(
                format!("reciter-photo-{reciter_id}"),
                color_img,
                TextureOptions::LINEAR,
            )
        });
    if let Ok(mut guard) = cache.lock() {
        guard.insert(reciter_id.to_owned(), loaded.clone());
    }
    loaded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_folder_and_honorifics() {
        assert_eq!(strip_numeric_prefix("0001_إبراهيم_الأخضر"), "إبراهيم_الأخضر");
        assert_eq!(normalize_name("إبراهيم_الأخضر"), "ابراهيم الاخضر");
        assert_eq!(normalize_name("الشيخ إبراهيم الأخضر"), "ابراهيم الاخضر");
    }
}
