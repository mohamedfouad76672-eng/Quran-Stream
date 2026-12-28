fn history_group(played_at: u64, now: u64) -> &'static str {
    let elapsed = now.saturating_sub(played_at);
    if elapsed < 86_400_000 {
        i18n::t("history.today")
    } else if elapsed < 604_800_000 {
        i18n::t("history.this_week")
    } else {
        i18n::t("history.older")
    }
}

fn history_tab(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool, width: f32) {
    let mut history = app.settings.history.clone();
    history.sort_by(|a, b| b.played_at.cmp(&a.played_at));
    let query = normalize(&app.search);
    let mut clear_all = false;
    ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.label(
            RichText::new(i18n::t("history.title"))
                .font(theme::ui_semibold(15.0))
                .color(theme.text),
        );
        if !history.is_empty() {
            let end_layout = if i18n::is_rtl() {
                Layout::left_to_right(Align::Center)
            } else {
                Layout::right_to_left(Align::Center)
            };
            ui.with_layout(end_layout, |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if app.history_confirm_clear {
                    if widgets::Btn::label(i18n::t("common.cancel"))
                        .ghost()
                        .height(28.0)
                        .font_size(11.5)
                        .show(ui, theme, reduced)
                        .clicked()
                    {
                        app.history_confirm_clear = false;
                    }
                    if widgets::Btn::label(i18n::t("history.confirm_yes"))
                        .danger()
                        .surface()
                        .height(28.0)
                        .font_size(11.5)
                        .show(ui, theme, reduced)
                        .clicked()
                    {
                        clear_all = true;
                    }
                    ui.label(
                        RichText::new(i18n::t("history.confirm_clear"))
                            .font(theme::ui(11.5))
                            .color(theme.error),
                    );
                } else if widgets::Btn::label(i18n::t("common.clear_all"))
                    .with_icon("trash-2")
                    .danger()
                    .surface()
                    .height(30.0)
                    .font_size(12.0)
                    .show(ui, theme, reduced)
                    .clicked()
                {
                    app.history_confirm_clear = true;
                }
            });
        }
    });
    if clear_all {
        app.history_confirm_clear = false;
        app.history_reciter_filter = None;
        app.clear_history();
        return;
    }
    ui.add_space(8.0);
    if history.is_empty() {
        empty_state(
            ui,
            theme,
            "clock",
            i18n::t("history.empty"),
            i18n::t("history.empty_hint"),
        );
        return;
    }
    // Reciter filter chips.
    let mut reciters_seen: Vec<(String, String)> = Vec::new();
    for entry in &history {
        if !reciters_seen.iter().any(|(id, _)| id == &entry.reciter_id) {
            reciters_seen.push((entry.reciter_id.clone(), entry.reciter_name.clone()));
            if reciters_seen.len() >= 12 {
                break;
            }
        }
    }
    if reciters_seen.len() > 1 {
        let mut next_filter = app.history_reciter_filter.clone();
        let mut filter_changed = false;
        let h_rtl = i18n::is_rtl();
        let mut h_pills: Vec<(Option<String>, String)> =
            Vec::with_capacity(reciters_seen.len() + 1);
        h_pills.push((None, i18n::t("filter.all").to_owned()));
        for (rid, rname) in &reciters_seen {
            h_pills.push((Some(rid.clone()), rname.clone()));
        }
        if h_rtl {
            h_pills.reverse();
        }
        ScrollArea::horizontal()
            .id_salt(("history-reciter-filter", h_rtl))
            .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
            .show(ui, |ui| {
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (rid_opt, label) in h_pills {
                        let active = match &rid_opt {
                            None => next_filter.is_none(),
                            Some(rid) => next_filter.as_deref() == Some(rid.as_str()),
                        };
                        if chip(ui, theme, &label, active, reduced).clicked() {
                            next_filter = rid_opt;
                            filter_changed = true;
                        }
                    }
                });
            });
        if filter_changed {
            app.history_reciter_filter = next_filter;
        }
        ui.add_space(8.0);
    }

    let now = unix_now();
    let rtl = i18n::is_rtl();
    let visible = ui.clip_rect().expand(120.0);
    let reciter_filter = app.history_reciter_filter.as_deref();
    let mut last_group = "";
    let mut shown = 0usize;
    let mut remove_index: Option<usize> = None;
    let mut play_index: Option<usize> = None;
    let mut add_key: Option<String> = None;
    for (index, entry) in history.iter().enumerate() {
        if let Some(rid) = reciter_filter
            && entry.reciter_id != rid
        {
            continue;
        }
        if !query.is_empty() {
            let reciter_match = app
                .reciter_by_id(&entry.reciter_id)
                .is_some_and(|r| reciter_matches_query(&r, &query));
            if !surah_matches(entry.surah, &query)
                && !reciter_match
                && !normalize(&entry.reciter_name).contains(&query)
            {
                continue;
            }
        }
        let group = history_group(entry.played_at, now);
        if group != last_group {
            if !last_group.is_empty() {
                ui.add_space(10.0);
            }
            last_group = group;
            ui.add_space(4.0);
            let (hdr_rect, _) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
            if ui.is_rect_visible(hdr_rect) {
                let p = ui.painter();
                let label_galley = p.layout_no_wrap(
                    group.to_owned(),
                    theme::ui_semibold(12.0),
                    theme.accent_text,
                );
                let lw = label_galley.size().x;
                p.galley(
                    pos2(
                        if rtl {
                            hdr_rect.right() - lw - 4.0
                        } else {
                            hdr_rect.left() + 4.0
                        },
                        hdr_rect.center().y - label_galley.size().y * 0.5,
                    ),
                    label_galley,
                    theme.accent_text,
                );
                let line_y = hdr_rect.center().y;
                let (lx1, lx2) = if rtl {
                    (hdr_rect.left() + 4.0, hdr_rect.right() - lw - 14.0)
                } else {
                    (hdr_rect.left() + lw + 14.0, hdr_rect.right() - 4.0)
                };
                if lx2 > lx1 {
                    p.line_segment(
                        [pos2(lx1, line_y), pos2(lx2, line_y)],
                        Stroke::new(1.0, theme.border),
                    );
                }
            }
            ui.add_space(6.0);
        }
        shown += 1;
        let height = 64.0;
        let active = app.active_matches(&entry.reciter_id, entry.surah);
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        if !visible.intersects(rect) {
            ui.add_space(6.0);
            continue;
        }
        let id = ui.make_persistent_id(("history-row", &entry.reciter_id, entry.surah, index));
        let resp = ui.interact(rect, id, Sense::click_and_drag());
        if resp.drag_stopped() && resp.drag_delta().x.abs() > 72.0 {
            remove_index = Some(index);
        }
        if ui.is_rect_visible(rect) {
            let p = ui.painter();
            let hovered = resp.hovered();
            if active {
                p.rect_filled(rect, CornerRadius::same(8), theme.accent_soft);
            } else if hovered {
                p.rect_filled(rect, CornerRadius::same(8), theme.hover_fill);
            }
            p.line_segment(
                [
                    pos2(rect.left() + 12.0, rect.bottom() - 0.5),
                    pos2(rect.right() - 12.0, rect.bottom() - 0.5),
                ],
                Stroke::new(1.0, theme.border),
            );
            // Start badge: surah number (or play icon on active/hover).
            let badge = pos2(from_start(rect, rtl, 32.0), rect.center().y);
            p.circle_filled(
                badge,
                18.0,
                if active || hovered {
                    theme.accent_soft
                } else {
                    theme.field
                },
            );
            if active || hovered {
                icons::paint(p, badge, "play", 14.0, theme.accent_text);
            } else {
                p.text(
                    badge,
                    Align2::CENTER_CENTER,
                    num_ltr(entry.surah),
                    theme::mono(12.0),
                    theme.text_secondary,
                );
            }

            // Text stack: surah name + optional ayah pill, clean subtitle below.
            let text_start = from_start(rect, rtl, 62.0);
            let title_text = surah_display_name(entry.surah);
            let title_galley = p.layout_no_wrap(title_text, theme::ui_semibold(14.0), theme.text);
            let title_w = title_galley.size().x;
            let title_y = rect.center().y - 10.0 - title_galley.size().y * 0.5;
            p.galley(
                pos2(
                    if rtl {
                        text_start - title_w
                    } else {
                        text_start
                    },
                    title_y,
                ),
                title_galley,
                theme.text,
            );
            if entry.ayah > 1 {
                let ayah_txt = i18n::t_args("history.ayah_n", &[("n", &num(entry.ayah))]);
                let pill_g = p.layout_no_wrap(ayah_txt, theme::ui_medium(10.5), theme.accent_text);
                let pw = pill_g.size().x + 12.0;
                let ph = 18.0;
                let px = if rtl {
                    text_start - title_w - 8.0 - pw
                } else {
                    text_start + title_w + 8.0
                };
                let pill_rect = Rect::from_min_size(pos2(px, rect.center().y - 19.0), vec2(pw, ph));
                p.rect_filled(pill_rect, CornerRadius::same(8), theme.accent_soft);
                p.galley(
                    pos2(
                        pill_rect.center().x - pill_g.size().x * 0.5,
                        pill_rect.center().y - pill_g.size().y * 0.5,
                    ),
                    pill_g,
                    theme.accent_text,
                );
            }

            // Fixed-offset subtitle columns so reciter, relative age, and duration
            // align vertically across every history row.
            let sub_y = rect.center().y + 11.0;
            let tools_reserve = 128.0_f32;
            let avail_sub_w = (rect.width() - 62.0 - tools_reserve).max(160.0);
            let col_reciter_w = (avail_sub_w * 0.44).clamp(110.0, 185.0);
            let col_age_offset = col_reciter_w + 18.0;
            let col_age_w = (avail_sub_w * 0.30).clamp(78.0, 118.0);
            let col_dur_offset = col_age_offset + col_age_w + 18.0;
            let sep_color = with_alpha(theme.text_muted, 110);

            // Column 1: Reciter name (clipped to fixed column width)
            let reciter_rect = if rtl {
                Rect::from_min_max(
                    pos2(text_start - col_reciter_w, sub_y - 10.0),
                    pos2(text_start, sub_y + 10.0),
                )
            } else {
                Rect::from_min_max(
                    pos2(text_start, sub_y - 10.0),
                    pos2(text_start + col_reciter_w, sub_y + 10.0),
                )
            };
            p.with_clip_rect(reciter_rect).text(
                pos2(text_start, sub_y),
                start_align(rtl),
                &entry.reciter_name,
                theme::ui(11.5),
                theme.text_muted,
            );

            // Separator 1
            let sep1_x = if rtl {
                text_start - col_reciter_w - 9.0
            } else {
                text_start + col_reciter_w + 9.0
            };
            p.circle_filled(pos2(sep1_x, sub_y), 1.4, sep_color);

            // Column 2: Relative age
            let age = crate::app::relative_age(entry.played_at);
            let age_x = if rtl {
                text_start - col_age_offset
            } else {
                text_start + col_age_offset
            };
            let age_rect = if rtl {
                Rect::from_min_max(
                    pos2(age_x - col_age_w, sub_y - 10.0),
                    pos2(age_x, sub_y + 10.0),
                )
            } else {
                Rect::from_min_max(
                    pos2(age_x, sub_y - 10.0),
                    pos2(age_x + col_age_w, sub_y + 10.0),
                )
            };
            p.with_clip_rect(age_rect).text(
                pos2(age_x, sub_y),
                start_align(rtl),
                age,
                theme::ui(11.5),
                theme.text_muted,
            );

            // Column 3: Duration (tabular monospace digits)
            if entry.duration_ms > 0 {
                let sep2_x = if rtl {
                    text_start - col_age_offset - col_age_w - 9.0
                } else {
                    text_start + col_age_offset + col_age_w + 9.0
                };
                p.circle_filled(pos2(sep2_x, sub_y), 1.4, sep_color);
                let dur_x = if rtl {
                    text_start - col_dur_offset
                } else {
                    text_start + col_dur_offset
                };
                p.text(
                    pos2(dur_x, sub_y),
                    start_align(rtl),
                    crate::ui::clock_for(i18n::current_language(), entry.duration_ms),
                    theme::mono(11.0),
                    theme.text_muted,
                );
            }
        }
        if resp.clicked() {
            play_index = Some(index);
        }
        left_tools(ui, rect, 118.0, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if widgets::Btn::icon("play")
                .accent()
                .round(true)
                .size(30.0, 30.0)
                .tooltip(i18n::t("common.play"))
                .show(ui, theme, reduced)
                .clicked()
            {
                play_index = Some(index);
            }
            if widgets::Btn::icon("list-plus")
                .ghost()
                .size(32.0, 32.0)
                .tooltip(i18n::t("common.add_to_playlist"))
                .show(ui, theme, reduced)
                .clicked()
            {
                add_key = Some(format!("{}:{}", entry.reciter_id, entry.surah));
            }
            if widgets::Btn::icon("x")
                .ghost()
                .size(32.0, 32.0)
                .tooltip(i18n::t("history.remove"))
                .show(ui, theme, reduced)
                .clicked()
            {
                remove_index = Some(index);
            }
        });
    }
    if shown == 0 && (!query.is_empty() || app.history_reciter_filter.is_some()) {
        empty_state(
            ui,
            theme,
            "search",
            i18n::t("history.no_results"),
            i18n::t("history.no_results_hint"),
        );
    }
    if let Some(key) = add_key {
        app.add_to_playlist_key = Some(key);
    }
    if let Some(index) = remove_index {
        app.remove_history_at(index);
        return;
    }
    if let Some(index) = play_index
        && let Some(entry) = history.get(index)
    {
        app.resume_history_entry(entry);
    }
}

// ---------------------------------------------------------------------------
// Downloads tab
// ---------------------------------------------------------------------------

