impl App {
    /// Change the audio storage location ("بيانات التطبيق" ↔ "مجلد التنزيلات"),
    /// moving cached/downloaded files so offline playback keeps working.
    pub fn set_storage_location(&mut self, use_downloads: bool) {
        let value = use_downloads.then(|| "downloads".to_owned());
        if self.settings.storage_location == value {
            return;
        }
        // Release any open cached file handles before moving files on Windows.
        if self.active.is_some() {
            self.stop_playback();
        }
        let new_root = crate::cache::storage_dir(use_downloads);
        match self.cache.move_root(new_root) {
            Ok(()) => {
                self.settings.storage_location = value;
                self.settings.save();
                self.recover_downloads();
                self.refresh_cache_status();
                self.push_toast(i18n::t("toast.storage_changed"));
            }
            Err(error) => {
                log::warn!("could not change storage location: {error}");
                self.push_toast(i18n::t("toast.storage_failed"));
            }
        }
    }

    pub fn storage_path_label(&self) -> String {
        crate::cache::storage_dir(self.settings.storage_location.is_some())
            .display()
            .to_string()
    }

    /// Sleep timer helpers. `label` is a locale-independent token
    /// (`minutes:<n>` or `end_of_track`), rendered by [`Self::sleep_label`]
    /// so an active timer follows live language switches.
    pub fn start_sleep_timer(&mut self, minutes: u32, label: String) {
        self.sleep_timer_end = Some(Instant::now() + Duration::from_secs(u64::from(minutes) * 60));
        self.sleep_timer_label = Some(label);
        self.push_toast(i18n::t("toast.sleep_started"));
    }

    /// Localized label for the active sleep timer, if any.
    pub fn sleep_label(&self) -> Option<String> {
        let raw = self.sleep_timer_label.as_deref()?;
        if raw == "end_of_track" {
            Some(i18n::t("sleep.end_of_track").to_owned())
        } else if let Some(minutes) = raw.strip_prefix("minutes:") {
            Some(i18n::t_args(
                "player.sleep_minutes",
                &[("n", &num(minutes))],
            ))
        } else {
            Some(raw.to_owned())
        }
    }

    pub fn start_sleep_end_of_track(&mut self) {
        let label = "end_of_track".to_owned();
        self.sleep_timer_label = Some(label.clone());
        if let Some(active) = self.active.as_ref() {
            let remaining_ms = self
                .full_duration_ms(active)
                .map(|total| total.saturating_sub(self.player.position().as_millis() as u64))
                .unwrap_or(0);
            let secs = (remaining_ms / 1000).max(1) as u32;
            self.start_sleep_timer((secs / 60).max(1), label);
        } else {
            self.start_sleep_timer(0, label);
        }
    }

    pub fn cancel_sleep_timer(&mut self) {
        self.sleep_timer_end = None;
        self.sleep_timer_label = None;
        self.push_toast(i18n::t("toast.sleep_cancelled"));
    }

    pub fn sleep_remaining(&self) -> Option<Duration> {
        let end = self.sleep_timer_end?;
        Some(end.saturating_duration_since(Instant::now()))
    }

    /// Seek relative to the current position (full-surah) or skip ayahs.
    #[allow(dead_code)]
    pub fn nudge_seek(&mut self, delta_ms: i64) {
        let Some(active) = self.active.clone() else {
            return;
        };
        if active.mode == PlaybackMode::FullSurah && self.can_seek() {
            let current = self.player.position().as_millis() as i64;
            let base = self.full.as_ref().map(|r| r.base_ms as i64).unwrap_or(0);
            let total = self.full_duration_ms(&active).unwrap_or(0) as i64;
            let target = (base + current + delta_ms).clamp(0, total.saturating_sub(1)) as u64;
            self.seek_full(target);
        } else if delta_ms > 0 && self.can_skip(true) {
            self.skip(true);
        } else if delta_ms < 0 && self.can_skip(false) {
            self.skip(false);
        }
    }

    /// Current absolute playback position in ms (for bookmarks).
    #[allow(dead_code)]
    pub fn current_position_ms(&self) -> u64 {
        let Some(active) = self.active.as_ref() else {
            return 0;
        };
        let base = self.full.as_ref().map(|r| r.base_ms).unwrap_or(0);
        let _ = active;
        base + self.player.position().as_millis() as u64
    }

    #[allow(dead_code)]
    pub fn toggle_bookmark(&mut self) {
        if self.bookmark_ms.is_some() {
            self.bookmark_ms = None;
            self.push_toast(i18n::t("toast.bookmark_removed"));
        } else {
            let pos = self.current_position_ms();
            if pos > 0 {
                self.bookmark_ms = Some(pos);
                self.push_toast(i18n::t("toast.position_saved"));
            } else {
                self.push_toast(i18n::t("toast.start_playback_first"));
            }
        }
    }

    #[allow(dead_code)]
    pub fn jump_to_bookmark(&mut self) {
        if let Some(ms) = self.bookmark_ms {
            self.seek_full(ms);
        }
    }

    pub fn submit_search(&mut self) {
        let query = self.pending_search.trim().to_owned();
        self.search = query.clone();
        self.rebuild_visible_reciters();
        if !query.is_empty() && query.chars().count() >= 2 {
            self.settings.recent_searches.retain(|q| q != &query);
            self.settings.recent_searches.insert(0, query);
            self.settings.recent_searches.truncate(8);
            self.settings.save();
        }
    }

    /// Categories derived from the live reciter catalog, as stable
    /// locale-independent keys (`style:<id>`, `riwayah:<raw>`,
    /// `mode:<key>`, `coverage:<complete|partial>`). Render them through
    /// [`category_label`] so switching locale re-labels live filters.
    pub fn categories(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for reciter in &self.reciters {
            if let Some(style) = reciter.style.as_deref().and_then(style_key) {
                let key = format!("style:{style}");
                if !out.contains(&key) {
                    out.push(key);
                }
            }
            if let Some(riwayah) = &reciter.riwayah
                && !riwayah.trim().is_empty()
                && riwayah
                    .chars()
                    .any(|c| ('\u{0600}'..='\u{06FF}').contains(&c))
            {
                let key = format!("riwayah:{riwayah}");
                if !out.contains(&key) {
                    out.push(key);
                }
            }
            let mode = format!("mode:{}", reciter.mode().key());
            if !out.contains(&mode) {
                out.push(mode);
            }
            let coverage = if reciter.is_complete() {
                "coverage:complete"
            } else {
                "coverage:partial"
            };
            let coverage = coverage.to_owned();
            if !out.contains(&coverage) {
                out.push(coverage);
            }
        }
        out
    }

    pub fn reciter_matches_category(&self, reciter: &Reciter, category: &str) -> bool {
        if let Some(key) = category.strip_prefix("style:") {
            return reciter.style.as_deref().and_then(style_key) == Some(key);
        }
        if let Some(riwayah_key) = category.strip_prefix("riwayah:") {
            return reciter.riwayah.as_deref() == Some(riwayah_key);
        }
        if let Some(mode) = category.strip_prefix("mode:") {
            return reciter.mode().key() == mode;
        }
        if category == "coverage:complete" {
            return reciter.is_complete();
        }
        if category == "coverage:partial" {
            return !reciter.is_complete();
        }
        false
    }

    #[allow(dead_code)]
    pub fn updated_visible(&self) -> Vec<Reciter> {
        self.reciters.clone()
    }

    /// Mark a content switch so the tab body fades/slides in.
    pub fn animate_content(&mut self) {
        self.content_anim = Some(Instant::now());
    }

    pub fn trigger_filter_skeleton(&mut self) {
        if !self.settings.reduced_motion {
            self.filter_skeleton_until = Some(Instant::now() + Duration::from_millis(240));
        }
    }

    pub fn filter_skeleton_active(&self, ctx: &eframe::egui::Context) -> bool {
        if self.settings.reduced_motion {
            return false;
        }
        if let Some(until) = self.filter_skeleton_until {
            if Instant::now() < until {
                ctx.request_repaint();
                return true;
            }
        }
        false
    }

    /// Reload catalog + resets search if needed (called by nav).
    pub fn set_tab(&mut self, tab: Tab) {
        if self.tab != tab {
            self.animate_content();
        }
        self.tab = tab;
        self.settings_open = false;
        self.reader_focus_mode = false;
        self.filters_scroll_reset = true;
        if tab == Tab::Listen {
            self.reciter_detail = false;
        }
        if tab == Tab::Mushaf {
            self.quran_svg.prefetch_page(self.mushaf_page);
        }
    }

    /// Disable recitation follow-mode after a manual navigation (with a notice).
    fn mushaf_note_manual_nav(&mut self) {
        if self.mushaf_sync && self.active.is_some() {
            self.mushaf_sync = false;
            self.push_toast(i18n::t("toast.sync_stopped"));
        }
    }

    /// Manual page navigation (slider, arrows, page input) in المصحف.
    pub fn mushaf_manual_goto_page(&mut self, page: u16) {
        let page = page.clamp(1, crate::quran_svg::TOTAL_MUSHAF_PAGES);
        if page == self.mushaf_page {
            return;
        }
        self.mushaf_page = page;
        self.selected_surah = self.quran_svg.surah_for_page(page);
        self.selected_tafsir_ayah = None;
        self.mushaf_note_manual_nav();
        self.quran_svg.prefetch_page(page);
    }

    /// Manual surah jump from the المصحف picker (goes to the surah's first page).
    pub fn mushaf_manual_open_surah(&mut self, surah: u8) {
        if !(1..=114).contains(&surah) {
            return;
        }
        let page = self.quran_svg.surah_start_page(surah);
        let changed = page != self.mushaf_page
            || self.selected_surah != surah
            || self.selected_tafsir_ayah.is_some();
        self.selected_surah = surah;
        self.mushaf_page = page;
        self.selected_tafsir_ayah = None;
        if changed {
            self.mushaf_note_manual_nav();
        }
        self.quran_svg.prefetch_page(page);
    }

    /// Open the Mushaf tab at the saved reading page from the Listen resume card.
    /// This is an explicit navigation, so it opts out of recitation sync.
    pub fn mushaf_resume_open(&mut self, page: u16) {
        let page = page.clamp(1, crate::quran_svg::TOTAL_MUSHAF_PAGES);
        self.mushaf_page = page;
        self.selected_surah = self.quran_svg.surah_for_page(page);
        self.selected_tafsir_ayah = None;
        self.mushaf_note_manual_nav();
        self.set_tab(Tab::Mushaf);
    }

    /// Start (or restart) recitation of the surah currently shown in المصحف.
    /// Works even when no reciter has been chosen yet — shows a helpful notice.
    pub fn mushaf_play_surah(&mut self, surah: u8) {
        if !(1..=114).contains(&surah) {
            return;
        }
        let Some(reciter) = self.selected_reciter.clone() else {
            self.push_toast(i18n::t("toast.select_reciter_listen"));
            return;
        };
        if !reciter.supports_surah(surah) {
            self.push_toast(i18n::t("toast.surah_unavailable"));
            return;
        }
        self.selected_surah = surah;
        self.begin_surah_playback(surah, None);
    }

    fn sync_offline_statuses(&mut self) {
        for source in Source::ALL {
            let idx = source_index(source);
            let saved_at = self.catalogs[idx].saved_at;
            if self.settings.offline {
                self.catalogs[idx].status = SourceStatus::Offline { saved_at };
            } else if matches!(self.catalogs[idx].status, SourceStatus::Offline { .. }) {
                let fresh = saved_at.is_some_and(|saved_at| {
                    unix_now().saturating_sub(saved_at) < CATALOG_TTL.as_millis() as u64
                });
                if self.catalogs[idx].reciters.is_empty() {
                    self.catalogs[idx].status = SourceStatus::Loading;
                    self.refresh_catalog(source);
                } else if fresh {
                    self.catalogs[idx].status = SourceStatus::Live {
                        saved_at: saved_at.unwrap_or(0),
                    };
                } else {
                    self.catalogs[idx].status = SourceStatus::Cached {
                        saved_at: saved_at.unwrap_or(0),
                        reason: None,
                    };
                    self.refresh_catalog(source);
                }
            }
        }
    }

    pub fn clear_cache(&mut self) {
        // Drop in-memory ayah bytes only when they are not needed for the
        // current playback; cached playback files are closed first.
        let had_active_cached = self.active.is_some();
        if had_active_cached {
            // Windows refuses to delete files that are still open. Stop playback
            // so the cache can be cleared reliably.
            self.stop_playback();
        }
        // Clearing the audio folder also removes downloaded files, so drop the
        // matching entries and pending queue to keep state consistent.
        self.download_queue.clear();
        if !self.settings.downloads.is_empty() {
            self.settings.downloads.clear();
            self.settings.save();
        }
        self.sync_download_protection();
        match self.cache.clear() {
            Ok(freed) => {
                self.ayah_cache.clear();
                self.cache_note = Some(i18n::t_args(
                    "cache.cleared",
                    &[("freed", &format_bytes(freed))],
                ));
            }
            Err(error) => {
                log::warn!("could not clear cache: {error}");
                self.cache_note = Some(i18n::t("cache.clear_failed").to_owned());
            }
        }
        self.refresh_cache_status();
    }

    fn refresh_cache_status(&mut self) {
        self.cache_used = self.cache.used_bytes();
    }

    pub fn refresh_output_devices(&mut self) {
        self.output_devices = output_devices();
    }

    pub fn set_output_device(&mut self, device: Option<String>) {
        if self.settings.output_device == device {
            return;
        }
        self.stop_playback();
        self.settings.output_device = device;
        self.player
            .reconnect(self.settings.output_device.as_deref());
        self.player.set_volume(self.settings.effective_volume());
        self.settings.save();
        self.refresh_output_devices();
    }

    pub fn toggle_sidebar(&mut self) {
        self.settings.sidebar_collapsed = !self.settings.sidebar_collapsed;
        self.settings.save();
    }

    // -----------------------------------------------------------------------
    // Periodically called from `logic`
    // -----------------------------------------------------------------------

    pub fn poll_cache_status(&mut self) {
        if self.last_cache_poll.elapsed() >= Duration::from_millis(700) {
            self.last_cache_poll = Instant::now();
            self.refresh_cache_status();
        }
    }

    fn poll_catalog_ttl(&mut self) {
        if self.last_catalog_poll.elapsed() < Duration::from_secs(30) {
            return;
        }
        self.last_catalog_poll = Instant::now();
        if self.settings.offline {
            return;
        }
        for source in Source::ALL {
            let idx = source_index(source);
            let stale = self.catalogs[idx].saved_at.is_none_or(|saved_at| {
                unix_now().saturating_sub(saved_at) >= CATALOG_TTL.as_millis() as u64
            });
            let unavailable = matches!(self.catalogs[idx].status, SourceStatus::Unavailable { .. });
            if (stale || unavailable) && !self.catalog_refreshing[idx] {
                let live = matches!(self.catalogs[idx].status, SourceStatus::Live { .. });
                if live && stale {
                    self.catalogs[idx].status = SourceStatus::Cached {
                        saved_at: self.catalogs[idx].saved_at.unwrap_or(0),
                        reason: None,
                    };
                }
                self.refresh_catalog(source);
            }
        }
    }

    // -----------------------------------------------------------------------
    // Timings
    // -----------------------------------------------------------------------

    pub fn ensure_timings(&mut self, reciter: &Reciter, surah: u8) {
        let key = (reciter.id.clone(), surah);
        if self.timings.contains_key(&key) || self.timings_requested.contains(&key) {
            return;
        }
        if !reciter.has_ayah_timings {
            return;
        }
        self.timings_requested.insert(key.clone());
        self.timings.insert(key, TimingsEntry::Loading);
        let api = self.api.clone();
        let reciter = reciter.clone();
        let reciter_id = reciter.id.clone();
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = api
                .fetch_timings(&reciter, surah)
                .await
                .map_err(|error| error.user_message());
            let _ = tx.send(AppEvent::Timings {
                reciter_id,
                surah,
                result,
            });
            ctx.request_repaint();
        });
    }

    pub fn ready_timings(&self, reciter_id: &str, surah: u8) -> Option<&[AyahTiming]> {
        match self.timings.get(&(reciter_id.to_owned(), surah)) {
            Some(TimingsEntry::Ready(list)) => Some(list.as_slice()),
            _ => None,
        }
    }

    pub fn timings_loading(&self, reciter_id: &str, surah: u8) -> bool {
        matches!(
            self.timings.get(&(reciter_id.to_owned(), surah)),
            Some(TimingsEntry::Loading)
        )
    }

    fn handle_timings_event(
        &mut self,
        reciter_id: String,
        surah: u8,
        result: Result<Vec<AyahTiming>, String>,
    ) {
        let key = (reciter_id.clone(), surah);
        let entry = match result {
            Ok(list) if !list.is_empty() => TimingsEntry::Ready(list),
            _ => TimingsEntry::Failed,
        };
        let failed = matches!(entry, TimingsEntry::Failed);
        self.timings.insert(key, entry);

        let pending = self.pending_full_start.take();
        let Some(target_ayah) = pending else {
            return;
        };
        let matches_active = self.active.as_ref().is_some_and(|active| {
            active.reciter.id == reciter_id
                && active.surah == surah
                && active.mode == PlaybackMode::FullSurah
        });
        if !matches_active {
            return;
        }
        let Some(active) = self.active.clone() else {
            return;
        };

        if let Some(list) = self.ready_timings(&reciter_id, surah) {
            let start_ms = timing_for_ayah(list, target_ayah).map(|timing| timing.start_ms);
            if let Some(start_ms) = start_ms {
                if let Some(active_mut) = self.active.as_mut() {
                    active_mut.queue.follow_timeline(target_ayah);
                }
                self.start_full_playback(&active.reciter, surah, start_ms, None, false);
                return;
            }
        }
        if failed {
            self.start_full_playback(&active.reciter, surah, 0, None, false);
        }
    }

    // -----------------------------------------------------------------------
    // Ayah-by-ayah playback
    // -----------------------------------------------------------------------

    fn spawn_ayah_load(&mut self, reciter: Reciter, surah: u8, ayah: u16) {
        self.play_seq = self.play_seq.wrapping_add(1);
        let seq = self.play_seq;
        let key: AyahKey = (reciter.id.clone(), surah, ayah);
        let disk_key = ayah_cache_key(&reciter.id, surah, ayah);
        let query = AudioQuery::ayah(&reciter, surah, ayah);
        let url = match resolve_audio_url(&reciter, &query) {
            Ok(url) => url,
            Err(error) => {
                self.fail_playback(error.user_message(), RetryAction::Ayah { ayah });
                return;
            }
        };
        self.play_state = PlayState::Loading {
            label: i18n::t_args("loading.ayah_n", &[("ayah", &num(ayah))]),
        };
        let api = self.api.clone();
        let cache = self.cache.clone();
        let offline = self.settings.offline;
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = async {
                if cache.enabled()
                    && let Some(bytes) = cache.get_ayah(&disk_key).await
                {
                    return Ok(bytes);
                }
                if offline {
                    return Err(i18n::t("error.offline_ayah_not_saved").to_owned());
                }
                let bytes = api
                    .fetch_ayah_audio(&url)
                    .await
                    .map_err(|error| error.user_message())?;
                if cache.enabled() {
                    cache.put_ayah(&disk_key, bytes.clone()).await;
                }
                Ok(bytes)
            }
            .await;
            let _ = tx.send(AppEvent::AyahLoaded {
                seq,
                key,
                ayah,
                result,
            });
            ctx.request_repaint();
        });
        self.refresh_cache_status();
    }

    fn request_current_ayah(&mut self) {
        let Some(active) = self.active.clone() else {
            return;
        };
        if active.mode != PlaybackMode::AyahByAyah {
            return;
        }
        let ayah = active.queue.current();
        let key: AyahKey = (active.reciter.id.clone(), active.surah, ayah);
        self.retry_action = None;
        if let Some(bytes) = self.ayah_cache.get(&key).cloned() {
            self.play_seq = self.play_seq.wrapping_add(1);
            self.play_loaded_ayah(&active.reciter, active.surah, ayah, bytes);
            return;
        }
        self.spawn_ayah_load(active.reciter, active.surah, ayah);
    }

    fn play_loaded_ayah(&mut self, reciter: &Reciter, surah: u8, ayah: u16, bytes: Arc<Vec<u8>>) {
        let key: AyahKey = (reciter.id.clone(), surah, ayah);
        self.remember_ayah(key, bytes.clone());
        match self.player.play_bytes(bytes.as_ref().clone()) {
            Ok(_) => {
                if let Some(runtime) = self.active.as_mut() {
                    runtime.queue.follow_timeline(ayah);
                }
                self.full = None;
                self.retry_action = None;
                if self.pending_pause {
                    self.player.pause();
                    self.play_state = PlayState::Paused;
                    self.pending_pause = false;
                } else {
                    self.play_state = PlayState::Playing;
                }
                self.prefetch_next_ayah();
            }
            Err(message) => {
                self.fail_playback(
                    i18n::t_args("error.play_ayah", &[("error", &message)]),
                    RetryAction::Ayah { ayah },
                );
            }
        }
        self.refresh_cache_status();
    }

    fn remember_ayah(&mut self, key: AyahKey, bytes: Arc<Vec<u8>>) {
        self.ayah_cache.insert(key, bytes);
        if self.ayah_cache.len() <= AYAH_MEMORY_CAP {
            return;
        }
        let mut protected: Vec<AyahKey> = Vec::new();
        if let Some(active) = &self.active
            && active.mode == PlaybackMode::AyahByAyah
        {
            let current = active.queue.current();
            protected.push((active.reciter.id.clone(), active.surah, current));
            if let Some(peek) = active.queue.peek_next() {
                protected.push((active.reciter.id.clone(), active.surah, peek.ayah));
            }
        }
        let removable: Vec<AyahKey> = self
            .ayah_cache
            .keys()
            .filter(|key| !protected.contains(key))
            .cloned()
            .collect();
        let overflow = self.ayah_cache.len().saturating_sub(AYAH_MEMORY_CAP);
        for key in removable.into_iter().take(overflow) {
            self.ayah_cache.remove(&key);
        }
    }

    fn prefetch_next_ayah(&mut self) {
        let Some(active) = self.active.clone() else {
            return;
        };
        if active.mode != PlaybackMode::AyahByAyah {
            return;
        }
        let Some(peek) = active.queue.peek_next() else {
            return;
        };
        if peek.replay {
            return;
        }
        let ayah = peek.ayah;
        let key: AyahKey = (active.reciter.id.clone(), active.surah, ayah);
        if self.ayah_cache.contains_key(&key) || self.ayah_fetching.contains(&key) {
            return;
        }
        let query = AudioQuery::ayah(&active.reciter, active.surah, ayah);
        let Ok(url) = resolve_audio_url(&active.reciter, &query) else {
            return;
        };
        self.ayah_fetching.insert(key.clone());
        let disk_key = ayah_cache_key(&active.reciter.id, active.surah, ayah);
        let api = self.api.clone();
        let cache = self.cache.clone();
        let offline = self.settings.offline;
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let result = async {
                if cache.enabled()
                    && let Some(bytes) = cache.get_ayah(&disk_key).await
                {
                    return Ok(bytes);
                }
                if offline {
                    return Err("offline".to_owned());
                }
                let bytes = api
                    .fetch_ayah_audio(&url)
                    .await
                    .map_err(|error| error.user_message())?;
                if cache.enabled() {
                    cache.put_ayah(&disk_key, bytes.clone()).await;
                }
                Ok(bytes)
            }
            .await;
            let _ = tx.send(AppEvent::AyahPrefetched { key, result });
            ctx.request_repaint();
        });
    }

    fn handle_ayah_loaded(
        &mut self,
        seq: u64,
        key: AyahKey,
        ayah: u16,
        result: Result<Vec<u8>, String>,
    ) {
        if seq != self.play_seq {
            return;
        }
        let Some(active) = self.active.clone() else {
            return;
        };
        if active.mode != PlaybackMode::AyahByAyah
            || active.reciter.id != key.0
            || active.surah != key.1
            || active.queue.current() != ayah
        {
            return;
        }
        match result {
            Ok(bytes) => {
                let bytes = Arc::new(bytes);
                self.play_loaded_ayah(&active.reciter, active.surah, ayah, bytes);
            }
            Err(message) => {
                self.fail_playback(message, RetryAction::Ayah { ayah });
            }
        }
    }

    fn handle_ayah_prefetched(&mut self, key: AyahKey, result: Result<Vec<u8>, String>) {
        self.ayah_fetching.remove(&key);
        if let Ok(bytes) = result {
            self.remember_ayah(key, Arc::new(bytes));
        }
    }

    // -----------------------------------------------------------------------
    // Full-surah playback
    // -----------------------------------------------------------------------

    fn invalidate_requests(&mut self) {
        self.play_seq = self.play_seq.wrapping_add(1);
        self.full_seq = self.full_seq.wrapping_add(1);
    }

    /// Start (or toggle off) a live Quran Radio station.
    pub fn play_radio(&mut self, station_key: &'static str, url: &'static str) {
        if self.active_radio.as_deref() == Some(station_key) {
            self.stop_playback();
            return;
        }
        self.stop_playback();
        self.full_seq = self.full_seq.wrapping_add(1);
        let seq = self.full_seq;
        let cancel = Arc::new(AtomicBool::new(false));
        self.pump_cancels.push(cancel.clone());
        let label = i18n::t(station_key).to_owned();
        self.active_radio = Some(station_key.to_owned());
        self.play_state = PlayState::Loading {
            label: label.clone(),
        };
        let request = StreamRequest {
            url: url.to_owned(),
            start_ms: 0,
            duration_ms: None,
            known_total_bytes: None,
            cache: None,
            cancel,
        };
        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn_blocking(move || {
            let result = open_stream(request);
            let _ = tx.send(AppEvent::RadioOpened { label, seq, result });
            ctx.request_repaint();
        });
    }

    /// Stop everything and clear the active track.
    pub fn stop_playback(&mut self) {
        self.invalidate_requests();
        for cancel in self.pump_cancels.drain(..) {
            cancel.store(true, Ordering::Relaxed);
        }
        self.player.stop();
        self.play_state = PlayState::Stopped;
        self.active = None;
        self.active_radio = None;
        self.full = None;
        self.retry_action = None;
        self.pending_pause = false;
        self.pending_full_start = None;
        self.scrub = None;
        self.repeat_popover = false;
        self.queue_popover = false;
    }

    fn fail_playback(&mut self, message: String, retry: RetryAction) {
        self.player.stop();
        self.active_radio = None;
        self.play_state = PlayState::Error { message };
        self.retry_action = Some(retry);
        self.pending_pause = false;
        self.scrub = None;
    }

    fn finish_playback(&mut self) {
        self.player.stop();
        self.play_state = PlayState::Stopped;
        self.active = None;
        self.active_radio = None;
        self.full = None;
        self.retry_action = None;
        self.pending_pause = false;
        self.scrub = None;
        self.repeat_popover = false;
        self.queue_popover = false;
    }

    fn surah_duration_ms(&self, reciter_id: &str, surah: u8) -> Option<u64> {
        self.ready_timings(reciter_id, surah)
            .and_then(timings_total_duration_ms)
    }

    fn ayah_clip(&self, reciter_id: &str, surah: u8, ayah: u16) -> Option<(u64, u64)> {
        let list = self.ready_timings(reciter_id, surah)?;
        let timing = timing_for_ayah(list, ayah)?;
        let limit = timing.duration_ms().max(1);
        Some((timing.start_ms, limit))
    }

    fn range_clip(&self, reciter_id: &str, surah: u8, start: u16, end: u16) -> Option<(u64, u64)> {
        let list = self.ready_timings(reciter_id, surah)?;
        let first = timing_for_ayah(list, start)?;
        let last = timing_for_ayah(list, end)?;
        let limit = last.end_ms.saturating_sub(first.start_ms).max(1);
        Some((first.start_ms, limit))
    }

    /// Start (or restart) full-surah audio at `base_ms`, optionally limited to
    /// `limit_ms` (repeat clip). Uses the disk cache when the surah is saved,
    /// otherwise opens a ranged HTTP stream.
    fn start_full_playback(
        &mut self,
        reciter: &Reciter,
        surah: u8,
        base_ms: u64,
        limit_ms: Option<u64>,
        pause_after: bool,
    ) {
        let query = AudioQuery::full_surah(reciter, surah);
        let url = match resolve_audio_url(reciter, &query) {
            Ok(url) => url,
            Err(error) => {
                self.fail_playback(
                    error.user_message(),
                    RetryAction::Full { base_ms, limit_ms },
                );
                return;
            }
        };

        self.full_seq = self.full_seq.wrapping_add(1);
        let seq = self.full_seq;
        self.retry_action = None;
        self.scrub = None;
        self.pending_pause = pause_after;

        // Prefer a completed cached file when available.
        let cache_key = full_surah_cache_key(&reciter.id, surah);
        if let Some(path) = self.cache.cached_path(&cache_key) {
            match self.player.play_cached_file(&path, base_ms, limit_ms) {
                Ok(_) => {
                    self.full = Some(FullRuntime {
                        url,
                        stream_seq: seq,
                        base_ms,
                        limit_ms,
                        total_bytes: None,
                        error_slot: None,
                    });
                    if pause_after {
                        self.player.pause();
                        self.play_state = PlayState::Paused;
                        self.pending_pause = false;
                    } else {
                        self.play_state = PlayState::Playing;
                    }
                    self.refresh_cache_status();
                    return;
                }
                Err(error) => {
                    log::warn!("cached surah could not be played, streaming instead: {error}");
                }
            }
        }

        let known_total = self
            .full
            .as_ref()
            .filter(|runtime| runtime.url == url)
            .and_then(|runtime| runtime.total_bytes);
        let duration_ms = self.surah_duration_ms(&reciter.id, surah);
        let cancel = Arc::new(AtomicBool::new(false));
        self.pump_cancels.push(cancel.clone());
        let cache_sink =
            (base_ms == 0 && limit_ms.is_none() && self.cache.enabled()).then(|| CacheSink {
                cache: self.cache.clone(),
                key: cache_key,
                token: seq,
            });
        let request = StreamRequest {
            url: url.clone(),
            start_ms: base_ms,
            duration_ms,
            known_total_bytes: known_total,
            cache: cache_sink,
            cancel,
        };
        self.full = Some(FullRuntime {
            url,
            stream_seq: seq,
            base_ms,
            limit_ms,
            total_bytes: known_total,
            error_slot: None,
        });
        self.play_state = PlayState::Loading {
            label: if limit_ms.is_some() {
                i18n::t("loading.preparing_repeat").to_owned()
            } else {
                i18n::t("loading.preparing_surah").to_owned()
            },
        };

        let tx = self.events_tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn_blocking(move || {
            let result = open_stream(request);
            let _ = tx.send(AppEvent::FullOpened { seq, result });
            ctx.request_repaint();
        });
    }

    fn handle_full_opened(&mut self, seq: u64, result: Result<OpenedStream, String>) {
        let current = self
            .full
            .as_ref()
            .is_some_and(|runtime| runtime.stream_seq == seq);
        if !current {
            // Stale request: abort its pump so the download does not linger.
            if let Ok(opened) = result {
                drop(opened);
            }
            return;
        }
        match result {
            Ok(opened) => {
                let limit_ms = self.full.as_ref().and_then(|runtime| runtime.limit_ms);
                if let Some(runtime) = self.full.as_mut() {
                    runtime.total_bytes = opened.total_bytes;
                    runtime.error_slot = Some(opened.error_slot);
                }
                let play_result = match limit_ms {
                    Some(limit) => self.player.play_source(
                        opened
                            .source
                            .take_duration(Duration::from_millis(limit.max(1))),
                    ),
                    None => self.player.play_source(opened.source),
                };
                match play_result {
                    Ok(_) => {
                        self.retry_action = None;
                        if self.pending_pause {
                            self.player.pause();
                            self.play_state = PlayState::Paused;
                            self.pending_pause = false;
                        } else {
                            self.play_state = PlayState::Playing;
                        }
                        self.sync_full_timeline();
                    }
                    Err(message) => {
                        let base_ms = self
                            .full
                            .as_ref()
                            .map(|runtime| runtime.base_ms)
                            .unwrap_or(0);
                        self.fail_playback(
                            i18n::t_args("error.play_surah", &[("error", &message)]),
                            RetryAction::Full { base_ms, limit_ms },
                        );
                    }
                }
            }
            Err(message) => {
                let (base_ms, limit_ms) = self
                    .full
                    .as_ref()
                    .map(|runtime| (runtime.base_ms, runtime.limit_ms))
                    .unwrap_or((0, None));
                self.fail_playback(message, RetryAction::Full { base_ms, limit_ms });
            }
        }
    }

    /// Begin playing a surah from the start, optionally at a specific ayah.
    pub fn begin_surah_playback(&mut self, surah: u8, start_ayah: Option<u16>) {
        let Some(reciter) = self.selected_reciter.clone() else {
            return;
        };
        if !reciter.supports_surah(surah) {
            return;
        }
        let Some(count) = ayah_count(surah) else {
            return;
        };
        // Invalidate in-flight requests from the previous track without
        // cancelling the pump that is still feeding the currently audible audio.
        self.invalidate_requests();
        self.retry_action = None;
        self.pending_pause = false;
        self.pending_full_start = None;
        self.scrub = None;
        self.repeat_popover = false;
        self.queue_popover = false;

        let mut queue = PlaybackQueue::new(count);
        if let Some(ayah) = start_ayah {
            queue.jump_to(ayah);
        }
        let mode = reciter.mode();
        self.active = Some(ActiveTrack {
            reciter: reciter.clone(),
            surah,
            mode,
            queue,
        });
        self.full = None;
        self.record_history(&reciter, surah);

        match mode {
            PlaybackMode::FullSurah => {
                self.ensure_timings(&reciter, surah);
                let target = start_ayah.unwrap_or(1);
                if target > 1 {
                    let start_ms = self
                        .ready_timings(&reciter.id, surah)
                        .and_then(|list| timing_for_ayah(list, target))
                        .map(|timing| timing.start_ms);
                    if let Some(start_ms) = start_ms {
                        if let Some(active) = self.active.as_mut() {
                            active.queue.follow_timeline(target);
                        }
                        self.start_full_playback(&reciter, surah, start_ms, None, false);
                        return;
                    }
                    if self.timings_loading(&reciter.id, surah) {
                        if let Some(active) = self.active.as_mut() {
                            active.queue.follow_timeline(target);
                        }
                        self.pending_full_start = Some(target);
                        self.play_state = PlayState::Loading {
                            label: i18n::t("loading.preparing_ayah").to_owned(),
                        };
                        return;
                    }
                    // No timings (unsupported or failed): start from the beginning.
                }
                self.start_full_playback(&reciter, surah, 0, None, false);
            }
            PlaybackMode::AyahByAyah => {
                let ayah = start_ayah.unwrap_or(1).clamp(1, count);
                if let Some(active) = self.active.as_mut() {
                    active.queue.jump_to(ayah);
                }
                self.request_current_ayah();
            }
        }
    }

    #[allow(dead_code)]
    pub fn dismiss_error(&mut self) {
        self.stop_playback();
    }

    pub fn active_matches(&self, reciter_id: &str, surah: u8) -> bool {
        self.active
            .as_ref()
            .is_some_and(|active| active.reciter.id == reciter_id && active.surah == surah)
    }

    pub fn apply_session_state(&mut self, session: SessionState) {
        let session = session.sanitized();
        self.tab = Tab::from_index(session.tab_index);
        self.selected_surah = session.surah_id;
        self.settings.playback_speed = session.speed;
        self.player.set_speed(session.speed);
        if let Some(reciter_id) = session.reciter_id.clone() {
            self.settings.last_reciter = Some(reciter_id);
        }
        if session.scroll_offset > 0.0 {
            self.pending_scroll_restore = Some(session.scroll_offset);
            self.session_scroll_offset = session.scroll_offset;
        }
        self.last_saved_ayah = Some((session.surah_id, session.ayah_number));
        self.pending_session_restore = Some(session);
    }

    pub fn resume_expired_session(&mut self) {
        if let Some(session) = self.pending_session_prompt.take() {
            self.apply_session_state(session);
            self.persist_session_async();
        }
    }

    pub fn discard_expired_session(&mut self) {
        self.pending_session_prompt = None;
        self.pending_session_restore = None;
        self.selected_surah = 1;
        SessionState::clear_async();
    }

    pub fn capture_session_state(&self) -> SessionState {
        let (surah_id, ayah_number, audio_position_ms, reciter_id) =
            if let Some(active) = self.active.as_ref() {
                (
                    active.surah,
                    active.queue.current(),
                    self.current_position_ms(),
                    Some(active.reciter.id.clone()),
                )
            } else if let Some(pending) = self.pending_session_restore.as_ref() {
                (
                    pending.surah_id,
                    pending.ayah_number,
                    pending.audio_position_ms,
                    pending
                        .reciter_id
                        .clone()
                        .or_else(|| self.settings.last_reciter.clone()),
                )
            } else {
                (
                    self.selected_surah.clamp(1, 114),
                    1,
                    0,
                    self.selected_reciter
                        .as_ref()
                        .map(|r| r.id.clone())
                        .or_else(|| self.settings.last_reciter.clone()),
                )
            };
        SessionState {
            surah_id,
            ayah_number,
            audio_position_ms,
            reciter_id,
            speed: self.settings.playback_speed,
            tab_index: self.tab.index(),
            scroll_offset: self.session_scroll_offset,
            timestamp: unix_now(),
        }
        .sanitized()
    }

    pub fn persist_session_async(&mut self) {
        let state = self.capture_session_state();
        self.last_saved_ayah = Some((state.surah_id, state.ayah_number));
        self.last_session_save = Instant::now();
        state.save_async();
    }

    /// Primary play/pause action for the active track.
    pub fn primary_toggle(&mut self) {
        match &self.play_state {
            PlayState::Playing => {
                self.player.pause();
                self.play_state = PlayState::Paused;
                self.persist_session_async();
            }
            PlayState::Paused => {
                // If the underlying HTTP stream errored or ended while paused,
                // seamlessly re-open from the exact paused timestamp instead of
                // playing silence/failing and restarting from 0:00.
                let paused_err = self.take_stream_error();
                let stream_dead = paused_err.is_some()
                    || (self.full.is_some() && self.player.is_finished());
                if stream_dead {
                    if let (Some(active), Some(runtime)) =
                        (self.active.clone(), self.full.clone())
                    {
                        let elapsed_ms = self.player.position().as_millis() as u64;
                        let resume_ms = runtime.base_ms.saturating_add(elapsed_ms);
                        let remaining_limit = runtime
                            .limit_ms
                            .map(|lim| lim.saturating_sub(elapsed_ms).max(1));
                        self.start_full_playback(
                            &active.reciter,
                            active.surah,
                            resume_ms,
                            remaining_limit,
                            false,
                        );
                        return;
                    }
                }
                self.player.resume();
                self.play_state = PlayState::Playing;
            }
            PlayState::Error { .. } => self.retry_last(),
            PlayState::Stopped => {
                if let Some(session) = self.pending_session_restore.take() {
                    let target_surah = session.surah_id;
                    let target_ayah = session.ayah_number;
                    let target_ms = session.audio_position_ms;
                    if let Some(reciter) = self.selected_reciter.clone()
                        && reciter.supports_surah(target_surah)
                    {
                        self.begin_surah_playback(target_surah, Some(target_ayah));
                        if reciter.mode() == PlaybackMode::FullSurah && target_ms > 0 {
                            self.start_full_playback(
                                &reciter,
                                target_surah,
                                target_ms,
                                None,
                                false,
                            );
                        }
                        return;
                    }
                }
                if let Some(reciter) = self.selected_reciter.clone()
                    && reciter.supports_surah(self.selected_surah)
                {
                    self.begin_surah_playback(self.selected_surah, None);
                }
            }
            PlayState::Loading { .. } => {}
        }
    }

    pub fn retry_last(&mut self) {
        let Some(action) = self.retry_action.clone() else {
            return;
        };
        match action {
            RetryAction::Ayah { ayah } => {
                if self.active.is_none() {
                    return;
                }
                self.retry_action = None;
                if let Some(active_mut) = self.active.as_mut() {
                    active_mut.queue.jump_to(ayah);
                }
                self.request_current_ayah();
            }
            RetryAction::Full { base_ms, limit_ms } => {
                let Some(active) = self.active.clone() else {
                    return;
                };
                self.retry_action = None;
                self.start_full_playback(
                    &active.reciter,
                    active.surah,
                    base_ms,
                    limit_ms,
                    limit_ms.is_some(),
                );
            }
        }
    }

    #[allow(dead_code)]
    fn jump_full_to_ayah(&mut self, ayah: u16) {
        let Some(active) = self.active.clone() else {
            return;
        };
        if let Some(list) = self.ready_timings(&active.reciter.id, active.surah) {
            let start_ms = timing_for_ayah(list, ayah).map(|timing| timing.start_ms);
            match start_ms {
                Some(start_ms) => {
                    if let Some(active_mut) = self.active.as_mut() {
                        active_mut.queue.set_repeat(RepeatMode::Off);
                        active_mut.queue.jump_to(ayah);
                    }
                    self.pending_pause = false;
                    self.start_full_playback(&active.reciter, active.surah, start_ms, None, false);
                }
                None => {
                    // Timing entry missing for this ayah; fall back to the start.
                    if let Some(active_mut) = self.active.as_mut() {
                        active_mut.queue.set_repeat(RepeatMode::Off);
                        active_mut.queue.jump_to(1);
                    }
                    self.start_full_playback(&active.reciter, active.surah, 0, None, false);
                }
            }
            return;
        }
        if self.timings_loading(&active.reciter.id, active.surah) {
            if let Some(active_mut) = self.active.as_mut() {
                active_mut.queue.set_repeat(RepeatMode::Off);
                active_mut.queue.follow_timeline(ayah);
            }
            self.pending_full_start = Some(ayah);
            self.pending_pause = false;
            self.play_state = PlayState::Loading {
                label: i18n::t("loading.preparing_ayah").to_owned(),
            };
            return;
        }
        if active.reciter.has_ayah_timings {
            // Timings were never requested for this surah; request them now.
            self.ensure_timings(&active.reciter, active.surah);
            if let Some(active_mut) = self.active.as_mut() {
                active_mut.queue.set_repeat(RepeatMode::Off);
                active_mut.queue.follow_timeline(ayah);
            }
            self.pending_full_start = Some(ayah);
            self.pending_pause = false;
            self.play_state = PlayState::Loading {
                label: i18n::t("loading.preparing_ayah").to_owned(),
            };
            return;
        }
        // Timings are unavailable: restart from the beginning.
        if let Some(active_mut) = self.active.as_mut() {
            active_mut.queue.set_repeat(RepeatMode::Off);
            active_mut.queue.jump_to(1);
        }
        self.pending_pause = false;
        self.start_full_playback(&active.reciter, active.surah, 0, None, false);
    }

    // -----------------------------------------------------------------------
    // Seeking, skipping, repeat
    // -----------------------------------------------------------------------

    pub fn can_seek(&self) -> bool {
        let Some(active) = &self.active else {
            return false;
        };
        active.mode == PlaybackMode::FullSurah
            && self.full.is_some()
            && self.play_state.is_active_playback()
    }

    pub fn can_skip(&self, forward: bool) -> bool {
        let Some(active) = &self.active else {
            return false;
        };
        if !matches!(self.play_state, PlayState::Playing | PlayState::Paused) {
            return false;
        }
        let has_neighbour = if forward {
            active.queue.next_ayah().is_some()
                || self.auto_queue.iter().any(|track| {
                    self.reciter_by_id(&track.reciter_id)
                        .is_some_and(|reciter| reciter.supports_surah(track.surah))
                })
        } else {
            active.queue.previous_ayah().is_some()
        };
        if !has_neighbour {
            return false;
        }
        match active.mode {
            PlaybackMode::AyahByAyah => true,
            PlaybackMode::FullSurah => self
                .ready_timings(&active.reciter.id, active.surah)
                .is_some(),
        }
    }

    pub fn skip(&mut self, forward: bool) {
        // At the end of a surah, "next" advances to the next queued track.
        if forward
            && self
                .active
                .as_ref()
                .is_some_and(|active| active.queue.next_ayah().is_none())
        {
            if self.can_skip(true) {
                self.try_auto_next();
            }
            return;
        }
        if !self.can_skip(forward) {
            return;
        }
        let Some(active) = self.active.clone() else {
            return;
        };
        let pause_after = self.play_state.is_paused();
        match active.mode {
            PlaybackMode::AyahByAyah => {
                let moved = if let Some(active_mut) = self.active.as_mut() {
                    if forward {
                        active_mut.queue.skip_next()
                    } else {
                        active_mut.queue.skip_previous()
                    }
                } else {
                    None
                };
                if moved.is_some() {
                    self.pending_pause = false;
                    self.request_current_ayah();
                }
            }
            PlaybackMode::FullSurah => {
                let moved = if let Some(active_mut) = self.active.as_mut() {
                    let target = if forward {
                        active_mut.queue.skip_next()
                    } else {
                        active_mut.queue.skip_previous()
                    };
                    if target.is_some() {
                        active_mut.queue.set_repeat(RepeatMode::Off);
                    }
                    target
                } else {
                    None
                };
                let Some(ayah) = moved else {
                    return;
                };
                let Some(list) = self.ready_timings(&active.reciter.id, active.surah) else {
                    return;
                };
                let start_ms = timing_for_ayah(list, ayah)
                    .map(|timing| timing.start_ms)
                    .unwrap_or(0);
                self.start_full_playback(
                    &active.reciter,
                    active.surah,
                    start_ms,
                    None,
                    pause_after,
                );
            }
        }
    }

    pub fn seek_full(&mut self, target_ms: u64) {
        if !self.can_seek() {
            return;
        }
        let Some(active) = self.active.clone() else {
            return;
        };
        let total = self.full_duration_ms(&active).unwrap_or(target_ms);
        let target = target_ms.min(total.saturating_sub(1));
        let pause_after = self.play_state.is_paused();
        let ayah_for_target = self
            .ready_timings(&active.reciter.id, active.surah)
            .and_then(|list| ayah_at_ms(list, target));
        if let Some(active_mut) = self.active.as_mut() {
            active_mut.queue.set_repeat(RepeatMode::Off);
            if let Some(ayah) = ayah_for_target {
                active_mut.queue.follow_timeline(ayah);
            }
        }
        self.start_full_playback(&active.reciter, active.surah, target, None, pause_after);
    }

    /// Full surah duration from timings, when available.
    pub fn full_duration_ms(&self, active: &ActiveTrack) -> Option<u64> {
        self.surah_duration_ms(&active.reciter.id, active.surah)
    }

    pub fn current_full_ayah(&self) -> Option<u16> {
        let active = self.active.as_ref()?;
        if active.mode != PlaybackMode::FullSurah {
            return None;
        }
        let list = self.ready_timings(&active.reciter.id, active.surah)?;
        let runtime = self.full.as_ref()?;
        let position = runtime.base_ms + self.player.position().as_millis() as u64;
        ayah_at_ms(list, position)
    }

    pub fn sync_repeat_draft(&mut self) {
        let count = self
            .active
            .as_ref()
            .map(|active| active.queue.ayah_count())
            .unwrap_or(1);
        let repeat = self
            .active
            .as_ref()
            .map(|active| active.queue.repeat().clone())
            .unwrap_or(RepeatMode::Off);
        let current = self
            .active
            .as_ref()
            .map(|active| active.queue.current())
            .unwrap_or(1);
        self.repeat_draft = match repeat {
            RepeatMode::Off => RepeatDraft {
                mode: RepeatDraftMode::Off,
                times: 3,
                infinite: false,
                start: current.clamp(1, count),
                end: current.clamp(1, count),
            },
            RepeatMode::Ayah { times } => RepeatDraft {
                mode: RepeatDraftMode::Ayah,
                times: match times {
                    RepeatTimes::Finite(times) => times.clamp(1, 10),
                    RepeatTimes::Infinite => 3,
                },
                infinite: times.is_infinite(),
                start: current.clamp(1, count),
                end: current.clamp(1, count),
            },
            RepeatMode::Range { start, end } => RepeatDraft {
                mode: RepeatDraftMode::Range,
                times: 3,
                infinite: false,
                start: start.clamp(1, count),
                end: end.clamp(1, count),
            },
        };
    }

    /// True when repeat editing is possible for the current track.
    pub fn repeat_supported(&self) -> bool {
        let Some(active) = &self.active else {
            return false;
        };
        match active.mode {
            PlaybackMode::AyahByAyah => true,
            PlaybackMode::FullSurah => self
                .ready_timings(&active.reciter.id, active.surah)
                .is_some(),
        }
    }

    pub fn repeat_timings_pending(&self) -> bool {
        let Some(active) = &self.active else {
            return false;
        };
        active.mode == PlaybackMode::FullSurah
            && active.reciter.has_ayah_timings
            && self
                .ready_timings(&active.reciter.id, active.surah)
                .is_none()
            && !matches!(
                self.timings.get(&(active.reciter.id.clone(), active.surah)),
                Some(TimingsEntry::Failed)
            )
    }

    pub fn apply_repeat_draft(&mut self) {
        let Some(active) = self.active.clone() else {
            return;
        };
        if !self.repeat_supported() {
            return;
        }
        let mode = match self.repeat_draft.mode {
            RepeatDraftMode::Off => RepeatMode::Off,
            RepeatDraftMode::Ayah => RepeatMode::Ayah {
                times: if self.repeat_draft.infinite {
                    RepeatTimes::Infinite
                } else {
                    RepeatTimes::finite(self.repeat_draft.times)
                },
            },
            RepeatDraftMode::Range => RepeatMode::range(
                self.repeat_draft.start,
                self.repeat_draft.end,
                active.queue.ayah_count(),
            ),
        };
        let pause_after = self.play_state.is_paused();
        let normalized = self.canonical_repeat(&mode, active.queue.ayah_count());

        match active.mode {
            PlaybackMode::AyahByAyah => {
                if let Some(active_mut) = self.active.as_mut() {
                    active_mut.queue.set_repeat(normalized);
                }
                self.sync_repeat_draft();
            }
            PlaybackMode::FullSurah => self.apply_full_repeat(&active, normalized, pause_after),
        }
    }

    fn canonical_repeat(&self, mode: &RepeatMode, count: u16) -> RepeatMode {
        match mode {
            RepeatMode::Off => RepeatMode::Off,
            RepeatMode::Ayah { times } => RepeatMode::Ayah {
                times: match times {
                    RepeatTimes::Finite(times) => RepeatTimes::finite(*times),
                    RepeatTimes::Infinite => RepeatTimes::Infinite,
                },
            },
            RepeatMode::Range { start, end } => RepeatMode::range(*start, *end, count),
        }
    }

    fn apply_full_repeat(&mut self, active: &ActiveTrack, mode: RepeatMode, pause_after: bool) {
        let Some(list) = self.ready_timings(&active.reciter.id, active.surah) else {
            return;
        };
        let _ = list;
        let runtime = self.full.clone();
        match mode {
            RepeatMode::Off => {
                let clipped = runtime
                    .as_ref()
                    .is_some_and(|runtime| runtime.limit_ms.is_some());
                if clipped {
                    let current = runtime.as_ref().map(|runtime| runtime.base_ms).unwrap_or(0)
                        + self.player.position().as_millis() as u64;
                    let total = self.full_duration_ms(active).unwrap_or(current);
                    let target = current.min(total.saturating_sub(1));
                    if let Some(active_mut) = self.active.as_mut() {
                        active_mut.queue.set_repeat(RepeatMode::Off);
                    }
                    self.start_full_playback(
                        &active.reciter,
                        active.surah,
                        target,
                        None,
                        pause_after,
                    );
                } else if let Some(active_mut) = self.active.as_mut() {
                    active_mut.queue.set_repeat(RepeatMode::Off);
                }
            }
            RepeatMode::Ayah { .. } => {
                let ayah = self
                    .current_full_ayah()
                    .or_else(|| self.current_ayah_from_base(active))
                    .unwrap_or_else(|| active.queue.current());
                let Some((base, limit)) = self.ayah_clip(&active.reciter.id, active.surah, ayah)
                else {
                    return;
                };
                if let Some(active_mut) = self.active.as_mut() {
                    active_mut.queue.jump_to(ayah);
                    active_mut.queue.set_repeat(mode);
                }
                self.start_full_playback(
                    &active.reciter,
                    active.surah,
                    base,
                    Some(limit),
                    pause_after,
                );
            }
            RepeatMode::Range { start, end } => {
                let Some((base, limit)) =
                    self.range_clip(&active.reciter.id, active.surah, start, end)
                else {
                    return;
                };
                if let Some(active_mut) = self.active.as_mut() {
                    active_mut.queue.jump_to(start);
                    active_mut
                        .queue
                        .set_repeat(RepeatMode::Range { start, end });
                }
                self.start_full_playback(
                    &active.reciter,
                    active.surah,
                    base,
                    Some(limit),
                    pause_after,
                );
            }
        }
    }

    fn current_ayah_from_base(&self, active: &ActiveTrack) -> Option<u16> {
        let list = self.ready_timings(&active.reciter.id, active.surah)?;
        let runtime = self.full.as_ref()?;
        ayah_at_ms(list, runtime.base_ms)
    }

    // -----------------------------------------------------------------------
    // Completion and stream errors
    // -----------------------------------------------------------------------

    fn handle_completion(&mut self) {
        if self.play_state != PlayState::Playing {
            return;
        }
        if !self.player.is_finished() {
            return;
        }
        let Some(active) = self.active.clone() else {
            self.finish_playback();
            return;
        };
        match active.mode {
            PlaybackMode::AyahByAyah => {
                let action = match self.active.as_mut() {
                    Some(active_mut) => active_mut.queue.on_finished(),
                    None => QueueAction::Finished,
                };
                match action {
                    QueueAction::Play { ayah, .. } => {
                        if let Some(active_mut) = self.active.as_mut() {
                            active_mut.queue.follow_timeline(ayah);
                        }
                        self.request_current_ayah();
                    }
                    QueueAction::Finished => {
                        if !self.try_auto_next() {
                            self.finish_playback();
                        }
                    }
                }
            }
            PlaybackMode::FullSurah => {
                let Some(runtime) = self.full.clone() else {
                    if !self.try_auto_next() {
                        self.finish_playback();
                    }
                    return;
                };
                if runtime.limit_ms.is_none() {
                    // A free full-surah run reached the end of the file.
                    if !self.try_auto_next() {
                        self.finish_playback();
                    }
                    return;
                }
                let action = match self.active.as_mut() {
                    Some(active_mut) => active_mut.queue.on_finished(),
                    None => QueueAction::Finished,
                };
                match action {
                    QueueAction::Finished => {
                        if !self.try_auto_next() {
                            self.finish_playback();
                        }
                    }
                    QueueAction::Play { ayah, .. } => {
                        let repeat = self
                            .active
                            .as_ref()
                            .map(|active| active.queue.repeat().clone())
                            .unwrap_or(RepeatMode::Off);
                        match repeat {
                            RepeatMode::Off => self.start_full_free_at_ayah(&active, ayah),
                            RepeatMode::Ayah { .. } => {
                                let current = self
                                    .active
                                    .as_ref()
                                    .map(|active| active.queue.current())
                                    .unwrap_or(ayah);
                                match self.ayah_clip(&active.reciter.id, active.surah, current) {
                                    Some((base, limit)) => self.start_full_playback(
                                        &active.reciter,
                                        active.surah,
                                        base,
                                        Some(limit),
                                        false,
                                    ),
                                    None => self.start_full_free_at_ayah(&active, ayah),
                                }
                            }
                            RepeatMode::Range { start, end } => {
                                match self.range_clip(&active.reciter.id, active.surah, start, end)
                                {
                                    Some((base, limit)) => self.start_full_playback(
                                        &active.reciter,
                                        active.surah,
                                        base,
                                        Some(limit),
                                        false,
                                    ),
                                    None => self.start_full_free_at_ayah(&active, ayah),
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn start_full_free_at_ayah(&mut self, active: &ActiveTrack, ayah: u16) {
        let start_ms = self
            .ready_timings(&active.reciter.id, active.surah)
            .and_then(|list| timing_for_ayah(list, ayah))
            .map(|timing| timing.start_ms)
            .unwrap_or(0);
        if let Some(active_mut) = self.active.as_mut() {
            active_mut.queue.follow_timeline(ayah);
        }
        self.start_full_playback(&active.reciter, active.surah, start_ms, None, false);
    }

    fn take_stream_error(&mut self) -> Option<String> {
        let slot = self.full.as_ref()?.error_slot.as_ref()?;
        let message = slot.lock().ok()?.take()?;
        Some(message)
    }

    fn sync_full_timeline(&mut self) {
        if !self.play_state.is_active_playback() {
            return;
        }
        let (Some(runtime), Some(active)) = (self.full.as_ref(), self.active.as_ref()) else {
            return;
        };
        if active.mode != PlaybackMode::FullSurah {
            return;
        }
        let reciter_id = active.reciter.id.clone();
        let surah = active.surah;
        let position = runtime.base_ms + self.player.position().as_millis() as u64;
        let ayah = self
            .ready_timings(&reciter_id, surah)
            .and_then(|list| ayah_at_ms(list, position));
        if let (Some(ayah), Some(active_mut)) = (ayah, self.active.as_mut()) {
            active_mut.queue.follow_timeline(ayah);
        }
    }

    // -----------------------------------------------------------------------
    // Event pump (called from `logic`)
    // -----------------------------------------------------------------------

    pub fn pump_events(&mut self) {
        loop {
            match self.events_rx.try_recv() {
                Ok(event) => self.handle_event(event),
                Err(tokio::sync::mpsc::error::TryRecvError::Empty) => break,
                Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => break,
            }
        }
    }

    fn handle_event(&mut self, event: AppEvent) {
        match event {
            AppEvent::PreviewAyahReady { bytes, label } => {
                if let Err(err) = self.player.play_bytes(bytes) {
                    self.push_toast(err.to_string());
                } else {
                    self.push_toast(label);
                }
            }
            AppEvent::PreviewAyahFailed { message } => {
                self.push_toast(message);
            }
            AppEvent::Catalog { source, result } => self.handle_catalog_event(source, result),
            AppEvent::Timings {
                reciter_id,
                surah,
                result,
            } => self.handle_timings_event(reciter_id, surah, result),
            AppEvent::FullOpened { seq, result } => self.handle_full_opened(seq, result),
            AppEvent::RadioOpened { label, seq, result } => {
                if seq != self.full_seq || self.active_radio.is_none() {
                    if let Ok(opened) = result {
                        drop(opened);
                    }
                    return;
                }
                match result {
                    Ok(opened) => match self.player.play_source(opened.source) {
                        Ok(_) => {
                            self.retry_action = None;
                            self.play_state = PlayState::Playing;
                            self.push_toast(label);
                        }
                        Err(err) => {
                            self.active_radio = None;
                            self.play_state = PlayState::Error { message: err };
                        }
                    },
                    Err(err) => {
                        self.active_radio = None;
                        self.play_state = PlayState::Error { message: err };
                    }
                }
            }
            AppEvent::AyahLoaded {
                seq,
                key,
                ayah,
                result,
            } => self.handle_ayah_loaded(seq, key, ayah, result),
            AppEvent::AyahPrefetched { key, result } => self.handle_ayah_prefetched(key, result),
            AppEvent::SurahText { surah, result } => match result {
                Ok(text) => {
                    self.surah_texts.insert(surah, SurahTextEntry::Ready(text));
                }
                Err(err) => {
                    log::warn!("failed to load Uthmani text for surah {surah}: {err}");
                    self.surah_texts.insert(surah, SurahTextEntry::Failed);
                    self.surah_text_requested.remove(&surah);
                }
            },
            AppEvent::AyahTafsir {
                surah,
                ayah,
                book,
                result,
            } => {
                if book != self.selected_tafsir_book {
                    return;
                }
                let key = (surah, ayah);
                match result {
                    Ok(bundle) => {
                        self.ayah_tafsirs
                            .insert(key, AyahTafsirEntry::Ready(bundle));
                    }
                    Err(err) => {
                        log::warn!("failed to load tafsir for {surah}:{ayah}: {err}");
                        self.ayah_tafsirs.insert(key, AyahTafsirEntry::Failed(err));
                        self.ayah_tafsir_requested.remove(&key);
                    }
                }
            }
            AppEvent::DownloadProgress { key, progress } => {
                if let Some(entry) = self.settings.downloads.iter_mut().find(|d| d.key == key)
                    && entry.status != DownloadStatus::Completed
                {
                    entry.status = DownloadStatus::InProgress;
                    entry.progress = progress;
                    entry.error = None;
                }
            }
            AppEvent::DownloadDone {
                key,
                size_bytes,
                duration_ms,
                error,
            } => {
                let mut failed = false;
                let mut present = false;
                if let Some(entry) = self.settings.downloads.iter_mut().find(|d| d.key == key) {
                    present = true;
                    match error {
                        None => {
                            entry.status = DownloadStatus::Completed;
                            entry.progress = 100;
                            entry.size_bytes = size_bytes;
                            entry.error = None;
                            if duration_ms > 0 {
                                entry.duration_ms = duration_ms;
                            }
                        }
                        Some(message) => {
                            log::warn!("download failed for {key}: {message}");
                            entry.status = DownloadStatus::Failed;
                            entry.progress = 0;
                            entry.error = Some(message.clone());
                            failed = true;
                        }
                    }
                }
                if self.download_in_flight.as_deref() == Some(key.as_str()) {
                    self.download_in_flight = None;
                }
                if present {
                    self.settings.save();
                    self.sync_download_protection();
                }
                self.refresh_cache_status();
                if failed {
                    self.push_toast(i18n::t("toast.download_failed"));
                } else if present {
                    self.push_toast(i18n::t("toast.download_complete"));
                }
                self.pump_download_queue();
            }
        }
    }

    // -----------------------------------------------------------------------
    // Account / Sync (Item 22), Taskbar/Media Controls (Item 25), Updater (Item 26)
    // -----------------------------------------------------------------------

    pub fn save_account_profile(&mut self) {
        let name = self.account_name_buf.trim().to_owned();
        let email = self.account_email_buf.trim().to_owned();
        self.settings.account_name = if name.is_empty() { None } else { Some(name) };
        self.settings.account_email = if email.is_empty() { None } else { Some(email) };
        self.settings.save();
        self.sync_status = Some("تم حفظ بيانات الملف الشخصي".to_owned());
        self.push_toast("تم حفظ الحساب");
    }

    pub fn disconnect_account_profile(&mut self) {
        self.settings.account_name = None;
        self.settings.account_email = None;
        self.account_name_buf.clear();
        self.account_email_buf.clear();
        self.settings.save();
        self.sync_status = Some("تم فصل الحساب المحلي".to_owned());
    }

    pub fn export_sync_bundle(&mut self) {
        self.settings.mushaf_bookmarks = self.mushaf_bookmarks.clone();
        self.settings.mushaf_page = self.mushaf_page;
        self.settings.mushaf_theme = self.mushaf_theme;
        self.settings.mushaf_zoom = self.mushaf_zoom;
        self.settings.tajweed_enabled = self.tajweed_enabled;
        let path = crate::sync::resolve_sync_path(&self.settings);
        let bundle = crate::sync::build_bundle(&self.settings);
        match crate::sync::export_bundle(&path, &bundle) {
            Ok(()) => {
                self.settings.last_sync_at = Some(bundle.exported_at);
                self.settings.save();
                self.sync_status = Some(format!("تم تصدير المزامنة إلى: {}", path.display()));
                self.push_toast("تم تصدير نسخة المزامنة");
            }
            Err(err) => {
                self.sync_status = Some(format!("تعذّر التصدير: {err}"));
            }
        }
    }

    pub fn import_sync_bundle(&mut self) {
        let path = crate::sync::resolve_sync_path(&self.settings);
        match crate::sync::import_bundle(&path) {
            Ok(bundle) => {
                let summary = crate::sync::merge_into_settings(&mut self.settings, &bundle);
                self.mushaf_bookmarks = self.settings.mushaf_bookmarks.clone();
                if let Some(n) = &self.settings.account_name {
                    self.account_name_buf = n.clone();
                }
                if let Some(e) = &self.settings.account_email {
                    self.account_email_buf = e.clone();
                }
                self.settings.save();
                self.sync_status = Some(format!(
                    "تم الدمج بنجاح (عناصر جديدة: {})",
                    summary.total_added()
                ));
                self.push_toast("تم استيراد ودمج المزامنة");
            }
            Err(err) => {
                self.sync_status = Some(format!("تعذّر الاستيراد: {err}"));
            }
        }
    }

    pub fn check_for_updates(&mut self) {
        let repo = self
            .settings
            .update_repo
            .as_deref()
            .unwrap_or(crate::updater::DEFAULT_UPDATE_REPO)
            .to_owned();
        self.updater.check_now(self.rt.handle(), &repo, &self.ctx);
    }

    fn tick_media_controls(&mut self) {
        for ev in self.media_controls.poll_events() {
            match ev {
                crate::media_controls::MediaEvent::Play => {
                    if !self.play_state.is_playing() {
                        self.primary_toggle();
                    }
                }
                crate::media_controls::MediaEvent::Pause => {
                    if self.play_state.is_playing() {
                        self.primary_toggle();
                    }
                }
                crate::media_controls::MediaEvent::Toggle => self.primary_toggle(),
                crate::media_controls::MediaEvent::Next => self.skip(true),
                crate::media_controls::MediaEvent::Prev => self.skip(false),
                crate::media_controls::MediaEvent::Stop => self.stop_playback(),
            }
        }
        let status = if self.play_state.is_playing() {
            crate::media_controls::MediaPlaybackStatus::Playing
        } else if self.play_state.is_paused() {
            crate::media_controls::MediaPlaybackStatus::Paused
        } else {
            crate::media_controls::MediaPlaybackStatus::Stopped
        };
        let (surah_name, reciter_name) = if let Some(active) = &self.active {
            let s = crate::data::surah_meta(active.surah).map(|m| m.arabic);
            let r = Some(active.reciter.display_name());
            (s, r)
        } else {
            (None, None)
        };
        self.media_controls.sync_now_playing(
            &self.ctx,
            i18n::t("app.name"),
            status,
            surah_name,
            reciter_name.as_deref(),
        );
    }

    pub fn tick(&mut self) {
        self.pump_events();
        self.quran_svg.tick();
        self.tajweed.tick();
        self.updater.tick();
        self.tick_media_controls();
        self.poll_cache_status();
        self.poll_catalog_ttl();

        // Debounced search (instant-feel, 250 ms).
        if let Some(at) = self.search_debounce
            && at.elapsed() >= Duration::from_millis(250)
        {
            self.search_debounce = None;
            self.submit_search();
        }
        // Toast auto-dismiss.
        if let Some((_, at)) = &self.toast
            && at.elapsed() >= Duration::from_millis(2600)
        {
            self.toast = None;
        }
        // Sleep timer.
        if let Some(remaining) = self.sleep_remaining()
            && remaining.is_zero()
        {
            self.sleep_timer_end = None;
            self.sleep_timer_label = None;
            if self.play_state == PlayState::Playing {
                self.player.pause();
                self.play_state = PlayState::Paused;
            }
            self.push_toast(i18n::t("toast.sleep_finished"));
        }

        if self.play_state == PlayState::Playing {
            if let Some(message) = self.take_stream_error() {
                let elapsed_ms = self.player.position().as_millis() as u64;
                let (base_ms, limit_ms) = self
                    .full
                    .as_ref()
                    .map(|runtime| {
                        let resume_ms = runtime.base_ms.saturating_add(elapsed_ms);
                        let remaining_limit = runtime
                            .limit_ms
                            .map(|lim| lim.saturating_sub(elapsed_ms).max(1));
                        (resume_ms, remaining_limit)
                    })
                    .unwrap_or((0, None));
                self.fail_playback(message, RetryAction::Full { base_ms, limit_ms });
            }
        } else if self.play_state != PlayState::Paused {
            let _ = self.take_stream_error();
        }
        self.handle_completion();
        self.sync_full_timeline();
        // Persist session on ayah change or every 5s of active playback.
        if let Some(active) = self.active.as_ref() {
            let current = (active.surah, active.queue.current());
            let ayah_changed = self.last_saved_ayah != Some(current);
            let interval_elapsed = self.play_state.is_playing()
                && self.last_session_save.elapsed() >= SESSION_SAVE_INTERVAL;
            if ayah_changed || interval_elapsed {
                self.persist_session_async();
            }
        }
    }

    fn handle_shortcuts(&mut self, ctx: &Context) {
        let search_id = Id::unique(SEARCH_FIELD_ID);
        let focused = ctx.memory(|memory| memory.focused());
        let text_focused = focused.is_some_and(|id| {
            // Treat the search field as text input; other focused widgets are buttons.
            id == search_id
        });
        let any_focus = focused.is_some();

        // Ctrl+F focuses the reciter search.
        let find_shortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::F);
        if ctx.input_mut(|input| input.consume_shortcut(&find_shortcut)) {
            if self.settings.sidebar_collapsed {
                self.settings.sidebar_collapsed = false;
                self.settings.save();
            }
            ctx.memory_mut(|memory| memory.request_focus(search_id));
        }

        // Space toggles play/pause when typing is not in progress and no
        // control has keyboard focus (so Space still activates focused buttons).
        if !text_focused
            && !any_focus
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Space))
        {
            self.primary_toggle();
        }

        // Escape: close the topmost layer, then leave the surah view, then clear search.
        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            if self.player_expanded {
                self.player_expanded = false;
                return;
            }
            if self.settings_open {
                self.settings_open = false;
                self.settings_device_open = false;
            } else if self.add_to_playlist_key.is_some() || self.rename_playlist.is_some() {
                self.add_to_playlist_key = None;
                self.rename_playlist = None;
            } else if self.repeat_popover || self.queue_popover {
                self.repeat_popover = false;
                self.queue_popover = false;
            } else if self.tab == Tab::Mushaf && self.reader_focus_mode {
                self.reader_focus_mode = false;
            } else if self.tab == Tab::Mushaf && self.selected_tafsir_ayah.is_some() {
                self.selected_tafsir_ayah = None;
            } else if self.tab == Tab::Mushaf {
                self.set_tab(Tab::Listen);
            } else if !self.search.is_empty() {
                self.search.clear();
                self.pending_search.clear();
                self.rebuild_visible_reciters();
            }
        }
    }

    fn close_popovers_on_click(&mut self, ctx: &Context) {
        let pressed = ctx.input(|input| {
            input
                .pointer
                .any_pressed()
                .then(|| input.pointer.interact_pos())
                .flatten()
        });
        let Some(pos) = pressed else {
            return;
        };
        if self.repeat_popover {
            let inside_popover = self
                .repeat_popover_rect
                .is_some_and(|rect| rect.contains(pos));
            let inside_anchor = self.repeat_anchor.is_some_and(|rect| rect.contains(pos));
            if !inside_popover && !inside_anchor {
                self.repeat_popover = false;
            }
        }
        if self.queue_popover {
            let inside_popover = self
                .queue_popover_rect
                .is_some_and(|rect| rect.contains(pos));
            let inside_anchor = self.queue_anchor.is_some_and(|rect| rect.contains(pos));
            if !inside_popover && !inside_anchor {
                self.queue_popover = false;
            }
        }
    }

    fn show_popovers(&mut self, ctx: &Context) {
        if self.repeat_popover {
            player_bar::show_repeat_popover(self, ctx);
        } else {
            self.repeat_popover_rect = None;
        }
        if self.queue_popover {
            player_bar::show_queue_popover(self, ctx);
        } else {
            self.queue_popover_rect = None;
        }
    }
}


