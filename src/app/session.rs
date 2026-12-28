/// Persisted snapshot of the last listening/reading session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionState {
    pub surah_id: u8,
    pub ayah_number: u16,
    pub audio_position_ms: u64,
    pub reciter_id: Option<String>,
    pub speed: f32,
    pub tab_index: u8,
    pub scroll_offset: f32,
    pub timestamp: u64,
}

fn session_path() -> std::path::PathBuf {
    settings_path().with_file_name("session.json")
}

impl SessionState {
    pub fn load() -> Option<Self> {
        let data = std::fs::read(session_path()).ok()?;
        match serde_json::from_slice::<Self>(&data) {
            Ok(state) => Some(state.sanitized()),
            Err(error) => {
                log::warn!("session file could not be parsed, ignoring: {error}");
                None
            }
        }
    }

    /// Normalize corrupted/out-of-range fields; invalid surah resets to Al-Fatiha.
    pub fn sanitized(mut self) -> Self {
        match ayah_count(self.surah_id) {
            Some(max_ayah) => {
                self.ayah_number = self.ayah_number.clamp(1, max_ayah.max(1));
            }
            None => {
                self.surah_id = 1;
                self.ayah_number = 1;
                self.audio_position_ms = 0;
            }
        }
        self.speed = if self.speed.is_finite() {
            self.speed.clamp(0.5, 2.0)
        } else {
            1.0
        };
        self.tab_index = self.tab_index.min(5);
        self.scroll_offset = if self.scroll_offset.is_finite() {
            self.scroll_offset.max(0.0)
        } else {
            0.0
        };
        self
    }

    pub fn is_expired(&self, now_secs: u64) -> bool {
        now_secs.saturating_sub(self.timestamp) > SESSION_MAX_AGE_SECS
    }

    /// Persist asynchronously (non-blocking UI) via atomic temp-file rename.
    pub fn save_async(&self) {
        let Ok(bytes) = serde_json::to_vec(self) else {
            return;
        };
        let path = session_path();
        std::thread::spawn(move || {
            let Some(parent) = path.parent() else {
                return;
            };
            if std::fs::create_dir_all(parent).is_err() {
                return;
            }
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, &bytes).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
        });
    }

    pub fn clear_async() {
        let path = session_path();
        std::thread::spawn(move || {
            let _ = std::fs::remove_file(path);
        });
    }
}

