fn downloads_tab(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool, width: f32) {
    let completed = app
        .settings
        .downloads
        .iter()
        .filter(|d| d.status == DownloadStatus::Completed)
        .count();
    let active_count = app
        .settings
        .downloads
        .iter()
        .filter(|d| {
            matches!(
                d.status,
                DownloadStatus::InProgress | DownloadStatus::Queued
            )
        })
        .count();
    let failed_count = app
        .settings
        .downloads
        .iter()
        .filter(|d| d.status == DownloadStatus::Failed)
        .count();
    let total_size: u64 = app
        .settings
        .downloads
        .iter()
        .filter(|d| d.status == DownloadStatus::Completed)
        .map(|d| d.size_bytes)
        .sum();

    // Top summary & offline control card.
    let rtl = i18n::is_rtl();
    let mut offline = app.settings.offline;
    let mut clear_completed = false;
    let mut retry_all_failed = false;
    Frame::new()
        .fill(theme.elevated)
        .stroke(Stroke::new(1.0, theme.border))
        .corner_radius(CornerRadius::same(CARD_RADIUS))
        .inner_margin(Margin::symmetric(16, 14))
        .show(ui, |ui| {
            let inner_w = (width - 32.0).max(180.0);
            ui.set_width(inner_w);
            ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (ic_r, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
                ui.painter()
                    .rect_filled(ic_r, CornerRadius::same(8), theme.accent_soft);
                icons::paint(
                    ui.painter(),
                    ic_r.center(),
                    "hard-drive-download",
                    17.0,
                    theme.accent_text,
                );
                let txt_w = (inner_w - 220.0).max(120.0);
                let (t_r, _) = ui.allocate_exact_size(vec2(txt_w, 36.0), Sense::hover());
                let p = ui.painter();
                p.text(
                    pos2(from_start(t_r, rtl, 0.0), t_r.center().y - 8.0),
                    start_align(rtl),
                    i18n::t("downloads.manage_title"),
                    theme::ui_semibold(13.5),
                    theme.text,
                );
                let mut parts = vec![
                    i18n::t_args("downloads.completed_count", &[("n", &num(completed))]),
                    format_bytes(total_size),
                ];
                if active_count > 0 {
                    parts.push(i18n::t_args(
                        "downloads.active_count",
                        &[("n", &num(active_count))],
                    ));
                }
                if failed_count > 0 {
                    parts.push(i18n::t_args(
                        "downloads.failed_count",
                        &[("n", &num(failed_count))],
                    ));
                }
                p.text(
                    pos2(from_start(t_r, rtl, 0.0), t_r.center().y + 9.0),
                    start_align(rtl),
                    parts.join("  ·  "),
                    theme::ui(11.0),
                    theme.text_muted,
                );
                if widgets::toggle(
                    ui,
                    theme,
                    &mut offline,
                    i18n::t("downloads.offline_only"),
                    reduced,
                ) {
                    app.set_offline(offline);
                }
                ui.label(
                    RichText::new(i18n::t("downloads.offline_mode"))
                        .font(theme::ui(11.5))
                        .color(theme.text_secondary),
                );
            });
            if completed > 0 || failed_count > 0 {
                ui.add_space(10.0);
                widgets::hairline(ui, theme, inner_w);
                ui.add_space(10.0);
                ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let retry_label =
                        i18n::t_args("downloads.retry_failed", &[("n", &num(failed_count))]);
                    if failed_count > 0
                        && widgets::Btn::label(&retry_label)
                            .with_icon("refresh-cw")
                            .accent()
                            .height(28.0)
                            .font_size(11.5)
                            .show(ui, theme, reduced)
                            .clicked()
                    {
                        retry_all_failed = true;
                    }
                    if completed > 0
                        && widgets::Btn::label(i18n::t("downloads.clear_completed"))
                            .with_icon("trash-2")
                            .surface()
                            .height(28.0)
                            .font_size(11.5)
                            .show(ui, theme, reduced)
                            .clicked()
                    {
                        clear_completed = true;
                    }
                });
            }
        });

    if retry_all_failed {
        let failed_keys: Vec<String> = app
            .settings
            .downloads
            .iter()
            .filter(|d| d.status == DownloadStatus::Failed)
            .map(|d| d.key.clone())
            .collect();
        for key in failed_keys {
            app.retry_download(&key);
        }
        app.push_toast(i18n::t("toast.downloads_retry_started"));
        return;
    }
    if clear_completed {
        app.clear_downloads_completed();
        app.push_toast(i18n::t("toast.downloads_cleared"));
        return;
    }
    ui.add_space(10.0);

    // Complete Offline Pack card (one-click bulk download for the selected reciter).
    if let Some(sel) = app.selected_reciter.clone() {
        let supported_total = (1u8..=114u8).filter(|&s| sel.supports_surah(s)).count();
        let reciter_done = app
            .settings
            .downloads
            .iter()
            .filter(|d| d.reciter_id == sel.id && d.status == DownloadStatus::Completed)
            .count();
        let ratio = if supported_total > 0 {
            (reciter_done as f32 / supported_total as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let tajweed_ready = crate::tajweed::TajweedManager::offline_ready();
        let mut pack_range: Option<(u8, u8)> = None;

        Frame::new()
            .fill(theme.panel)
            .stroke(Stroke::new(1.0, theme.border))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::symmetric(14, 12))
            .show(ui, |ui| {
                let inner_w = (width - 28.0).max(160.0);
                ui.set_width(inner_w);
                ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.label(
                        RichText::new("التحميل الكامل أوفلاين")
                            .font(theme::ui_semibold(13.0))
                            .color(theme.text),
                    );
                    ui.label(
                        RichText::new(format!("• {}", sel.display_name()))
                            .font(theme::ui(11.5))
                            .color(theme.accent),
                    );
                    ui.label(
                        RichText::new(format!("• {reciter_done} / {supported_total}"))
                            .font(theme::ui_semibold(11.5))
                            .color(theme.text_muted),
                    );
                });
                ui.add_space(6.0);
                let (bar_rect, _) = ui.allocate_exact_size(vec2(inner_w, 5.0), Sense::hover());
                ui.painter().rect_filled(bar_rect, CornerRadius::same(3), theme.border);
                if ratio > 0.0 {
                    let fill_rect = Rect::from_min_size(
                        bar_rect.left_top(),
                        vec2(bar_rect.width() * ratio, bar_rect.height()),
                    );
                    ui.painter().rect_filled(fill_rect, CornerRadius::same(3), theme.accent);
                }
                ui.add_space(9.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    let full_label = format!("المصحف كاملاً ({})", num(114));
                    if widgets::Btn::label(&full_label)
                        .with_icon("hard-drive-download")
                        .accent()
                        .height(28.0)
                        .font_size(11.5)
                        .show(ui, theme, reduced)
                        .clicked()
                    {
                        pack_range = Some((1, 114));
                    }
                    let amma_label = format!("جزء عمّ ({})", num("78-114"));
                    if widgets::Btn::label(&amma_label)
                        .with_icon("download")
                        .surface()
                        .height(28.0)
                        .font_size(11.5)
                        .show(ui, theme, reduced)
                        .clicked()
                    {
                        pack_range = Some((78, 114));
                    }
                    let short_label = format!("السور القصيرة ({})", num("93-114"));
                    if widgets::Btn::label(&short_label)
                        .with_icon("download")
                        .surface()
                        .height(28.0)
                        .font_size(11.5)
                        .show(ui, theme, reduced)
                        .clicked()
                    {
                        pack_range = Some((93, 114));
                    }
                    let tj_label = if tajweed_ready {
                        "التجويد جاهز أوفلاين"
                    } else {
                        "التجويد غير محمّل بالكامل"
                    };
                    let tj_color = if tajweed_ready {
                        theme.accent
                    } else {
                        theme.text_muted
                    };
                    ui.label(
                        RichText::new(format!("• {tj_label}"))
                            .font(theme::ui(11.0))
                            .color(tj_color),
                    );
                });
            });

        if let Some((lo, hi)) = pack_range {
            app.download_reciter_range(&sel.id, lo, hi);
        }
        ui.add_space(12.0);
    }

    // Filter chips in one horizontal scrollable row (first chip at start edge).
    let filters: [(&str, &str); 4] = [
        (i18n::t("downloads.filter_all"), "library"),
        (i18n::t("downloads.filter_reciter"), "user"),
        (i18n::t("downloads.filter_surah"), "bookmark"),
        (i18n::t("downloads.filter_date"), "clock"),
    ];
    let dl_rtl = i18n::is_rtl();
    let mut dl_order: Vec<(usize, &str, &str)> = filters
        .iter()
        .enumerate()
        .map(|(i, (label, icon))| (i, *label, *icon))
        .collect();
    if dl_rtl {
        dl_order.reverse();
    }
    ScrollArea::horizontal()
        .id_salt(("downloads-filters", dl_rtl))
        .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (i, label, icon) in dl_order {
                    let active = app.downloads_filter == i as u8;
                    if chip_styled(ui, theme, label, Some(icon), active, reduced).clicked() {
                        app.downloads_filter = i as u8;
                        app.animate_content();
                        app.trigger_filter_skeleton();
                    }
                }
            });
        });
    ui.add_space(10.0);

    let query = normalize(&app.search);
    let mut entries = app.settings.downloads.clone();
    if !query.is_empty() {
        entries.retain(|d| {
            surah_matches(d.surah, &query)
                || normalize(&d.reciter_name).contains(&query)
                || normalize(&d.surah_name).contains(&query)
        });
    }
    if app.filter_skeleton_active(ui.ctx()) {
        paint_filter_skeleton(ui, theme, width, 1, 4, 62.0);
        return;
    }
    match app.downloads_filter {
        0 => {}
        1 => entries.sort_by(|a, b| a.reciter_name.cmp(&b.reciter_name)),
        2 => entries.sort_by_key(|d| d.surah),
        _ => entries.sort_by_key(|d| std::cmp::Reverse(d.created_at)),
    }

    if entries.is_empty() {
        let (title, hint) = if app.settings.downloads.is_empty() {
            (i18n::t("downloads.empty"), i18n::t("downloads.empty_hint"))
        } else {
            (
                i18n::t("downloads.no_matching"),
                i18n::t("downloads.no_matching_hint"),
            )
        };
        empty_state(ui, theme, "hard-drive-download", title, hint);
        return;
    }

    let mut last_group = String::new();
    let mut remove_key: Option<String> = None;
    let mut play_key: Option<String> = None;
    let mut retry_key: Option<String> = None;
    let mut add_key: Option<String> = None;
    for entry in &entries {
        let group = match app.downloads_filter {
            1 => entry.reciter_name.clone(),
            2 => entry.surah_name.clone(),
            3 => {
                let elapsed = unix_now().saturating_sub(entry.created_at);
                if elapsed < 86_400_000 {
                    i18n::t("history.today").to_owned()
                } else if elapsed < 172_800_000 {
                    i18n::t("history.yesterday").to_owned()
                } else {
                    i18n::t_args("history.days_ago", &[("n", &num(elapsed / 86_400_000))])
                }
            }
            _ => String::new(),
        };
        if !group.is_empty() && group != last_group {
            last_group = group.clone();
            ui.add_space(6.0);
            ui.label(
                RichText::new(group)
                    .font(theme::ui_medium(12.0))
                    .color(theme.accent_text),
            );
            ui.add_space(4.0);
        }
        let failed = entry.status == DownloadStatus::Failed;
        let height = if failed { 82.0 } else { 68.0 };
        let active = app.active_matches(&entry.reciter_id, entry.surah);
        let (rect, resp) = row_shell(ui, theme, width, height, active, reduced);
        let (status_icon, status_text, status_color): (&str, String, Color32) = match entry.status {
            DownloadStatus::Completed => (
                "circle-check",
                i18n::t("downloads.status_completed").to_owned(),
                theme.accent_text,
            ),
            DownloadStatus::Queued => (
                "clock",
                i18n::t("downloads.status_queued").to_owned(),
                theme.text_muted,
            ),
            DownloadStatus::InProgress => (
                "loader",
                i18n::t_args(
                    "downloads.status_downloading",
                    &[("percent", &num(entry.progress))],
                ),
                theme.accent_text,
            ),
            DownloadStatus::Failed => (
                "rotate-ccw",
                i18n::t("downloads.status_failed").to_owned(),
                theme.error,
            ),
        };
        {
            let p = ui.painter();
            let badge_center = pos2(
                from_start(rect, rtl, 30.0),
                rect.center().y - if failed { 6.0 } else { 0.0 },
            );
            p.circle_filled(badge_center, 17.0, with_alpha(status_color, 28));
            if entry.status == DownloadStatus::InProgress {
                widgets::spinner(ui, badge_center, 7.0, status_color, reduced);
            } else {
                icons::paint(p, badge_center, status_icon, 16.0, status_color);
            }

            let text_start = from_start(rect, rtl, 58.0);
            let text_max_w = (rect.width() - 208.0).max(80.0);
            let title = widgets::elide(
                p,
                &surah_display_name(entry.surah),
                theme::ui_medium(14.5),
                text_max_w,
            );
            p.text(
                pos2(text_start, rect.center().y - 14.0),
                start_align(rtl),
                title,
                theme::ui_medium(14.5),
                theme.text,
            );
            let size_label = if entry.size_bytes > 0 {
                format_bytes(entry.size_bytes)
            } else {
                "—".to_owned()
            };
            let meta = widgets::elide(
                p,
                &format!(
                    "{} · {} · {}",
                    entry.reciter_name,
                    format_time(entry.duration_ms),
                    size_label
                ),
                theme::ui(11.0),
                text_max_w,
            );
            p.text(
                pos2(text_start, rect.center().y + 4.0),
                start_align(rtl),
                meta,
                theme::ui(11.0),
                theme.text_muted,
            );
            p.text(
                pos2(text_start, rect.center().y + 20.0),
                start_align(rtl),
                status_text,
                theme::ui(10.5),
                status_color,
            );
            if let Some(reason) = &entry.error
                && failed
            {
                let reason = widgets::elide(p, reason, theme::ui(10.5), text_max_w);
                p.text(
                    pos2(text_start, rect.center().y + 34.0),
                    start_align(rtl),
                    reason,
                    theme::ui(10.5),
                    theme.text_muted,
                );
            }
            // Progress bar along the bottom for active entries.
            if matches!(
                entry.status,
                DownloadStatus::InProgress | DownloadStatus::Queued
            ) {
                let track = Rect::from_min_max(
                    pos2(rect.left() + 14.0, rect.bottom() - 6.0),
                    pos2(rect.right() - 14.0, rect.bottom() - 3.0),
                );
                p.rect_filled(track, CornerRadius::same(2), theme.track);
                let frac = if entry.status == DownloadStatus::Queued {
                    0.04
                } else {
                    (entry.progress as f32 / 100.0).clamp(0.03, 1.0)
                };
                let fill = if rtl {
                    Rect::from_min_max(
                        pos2(
                            rect.right() - 14.0 - track.width() * frac,
                            rect.bottom() - 6.0,
                        ),
                        pos2(rect.right() - 14.0, rect.bottom() - 3.0),
                    )
                } else {
                    Rect::from_min_max(
                        pos2(rect.left() + 14.0, rect.bottom() - 6.0),
                        pos2(
                            rect.left() + 14.0 + track.width() * frac,
                            rect.bottom() - 3.0,
                        ),
                    )
                };
                p.rect_filled(fill, CornerRadius::same(2), theme.accent_text);
            }
        }
        if resp.clicked() {
            match entry.status {
                DownloadStatus::Completed => play_key = Some(entry.key.clone()),
                DownloadStatus::Failed => retry_key = Some(entry.key.clone()),
                _ => {}
            }
        }
        let tool_width = if failed { 72.0 } else { 142.0 };
        left_tools(ui, rect, tool_width, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if failed {
                if widgets::Btn::icon("refresh-cw")
                    .surface()
                    .size(32.0, 32.0)
                    .active(app.download_in_flight.as_deref() == Some(entry.key.as_str()))
                    .tooltip(i18n::t("downloads.retry"))
                    .show(ui, theme, reduced)
                    .clicked()
                {
                    retry_key = Some(entry.key.clone());
                }
            } else {
                if widgets::Btn::icon("play")
                    .surface()
                    .size(32.0, 32.0)
                    .enabled(entry.status == DownloadStatus::Completed)
                    .tooltip(i18n::t("common.play"))
                    .show(ui, theme, reduced)
                    .clicked()
                {
                    play_key = Some(entry.key.clone());
                }
                if entry.status == DownloadStatus::Completed
                    && widgets::Btn::icon("download")
                        .ghost()
                        .size(32.0, 32.0)
                        .active(true)
                        .tooltip(i18n::t("downloads.redownload"))
                        .show(ui, theme, reduced)
                        .clicked()
                {
                    retry_key = Some(entry.key.clone());
                }
            }
            if entry.status == DownloadStatus::Completed
                && widgets::Btn::icon("list-plus")
                    .ghost()
                    .size(32.0, 32.0)
                    .tooltip(i18n::t("common.add_to_playlist"))
                    .show(ui, theme, reduced)
                    .clicked()
            {
                add_key = Some(entry.track_key());
            }
            if widgets::Btn::icon("trash-2")
                .ghost()
                .danger()
                .size(32.0, 32.0)
                .tooltip(i18n::t("downloads.delete"))
                .show(ui, theme, reduced)
                .clicked()
            {
                remove_key = Some(entry.key.clone());
            }
        });
        ui.add_space(6.0);
    }
    if let Some(key) = add_key {
        app.add_to_playlist_key = Some(key);
    }
    if let Some(key) = remove_key {
        app.remove_download(&key);
        app.push_toast(i18n::t("toast.download_removed"));
        return;
    }
    if let Some(key) = retry_key {
        app.retry_download(&key);
    }
    if let Some(key) = play_key
        && let Some(entry) = app.settings.downloads.iter().find(|d| d.key == key)
    {
        let (rid, surah) = (entry.reciter_id.clone(), entry.surah);
        app.play_track(&rid, surah);
    }
}

// ---------------------------------------------------------------------------
// Overlays: toast + add-to-playlist sheet
// ---------------------------------------------------------------------------

