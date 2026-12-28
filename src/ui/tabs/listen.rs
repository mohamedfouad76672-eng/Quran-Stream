fn listen_tab(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool, width: f32) {
    let active_radio = app.active_radio.clone();
    let mut clicked_station: Option<(&'static str, &'static str)> = None;
    let mut stop_radio = false;
    let mut jump_to_mushaf = false;

    let resume_page = app
        .mushaf_page
        .clamp(1, crate::quran_svg::TOTAL_MUSHAF_PAGES);
    let resume_surah = app.quran_svg.surah_for_page(resume_page);
    let resume_juz = app.quran_svg.juz_for_page(resume_page);
    let resume_name = surah_display_name(resume_surah);
    let rtl = i18n::is_rtl();

    // Unified Row 2: [بالقارئ | بالسورة]  —  [متابعة الختمة (center fill)]  —  [بث مباشر]
    let total_w = width.max(240.0);
    if total_w >= 900.0 {
        let seg_w = 224.0_f32;
        let radio_w = if active_radio.is_some() { 320.0_f32 } else { 268.0_f32 };
        let gap = 10.0_f32;
        let center_w = (total_w - seg_w - radio_w - gap * 2.0).max(200.0);
        ui.allocate_ui_with_layout(
            vec2(total_w, 42.0),
            widgets::dir_row_layout(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = gap;
                // Start: Mode switch
                ui.allocate_ui_with_layout(
                    vec2(seg_w, 38.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        if let Some(sub) = widgets::segmented(
                            ui,
                            theme,
                            &[
                                (i18n::t("listen.by_reciter"), ListenSub::ByReciter),
                                (i18n::t("listen.by_surah"), ListenSub::BySurah),
                            ],
                            app.listen_sub,
                            36.0,
                            12.5,
                            Some(seg_w),
                            reduced,
                        ) {
                            if app.listen_sub != sub {
                                app.animate_content();
                                app.trigger_filter_skeleton();
                            }
                            app.listen_sub = sub;
                            app.reciter_detail = false;
                        }
                    },
                );
                // Center: Compact Continue Khatmah strip filling the middle cleanly
                compact_resume_strip(
                    ui,
                    theme,
                    reduced,
                    center_w,
                    &resume_name,
                    resume_page,
                    resume_juz,
                    rtl,
                    &mut jump_to_mushaf,
                );
                // End: Live Quran Radio pills
                ui.allocate_ui_with_layout(
                    vec2(radio_w, 38.0),
                    widgets::dir_row_layout(Align::Center),
                    |ui| {
                        live_radio_pills(
                            ui,
                            theme,
                            active_radio.as_deref(),
                            &mut clicked_station,
                            &mut stop_radio,
                        );
                    },
                );
            },
        );
    } else {
        ui.allocate_ui_with_layout(
            vec2(total_w, 38.0),
            widgets::dir_row_layout(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if let Some(sub) = widgets::segmented(
                    ui,
                    theme,
                    &[
                        (i18n::t("listen.by_reciter"), ListenSub::ByReciter),
                        (i18n::t("listen.by_surah"), ListenSub::BySurah),
                    ],
                    app.listen_sub,
                    34.0,
                    12.5,
                    Some(224.0),
                    reduced,
                ) {
                    if app.listen_sub != sub {
                        app.animate_content();
                        app.trigger_filter_skeleton();
                    }
                    app.listen_sub = sub;
                    app.reciter_detail = false;
                }
                if total_w >= 560.0 {
                    live_radio_pills(
                        ui,
                        theme,
                        active_radio.as_deref(),
                        &mut clicked_station,
                        &mut stop_radio,
                    );
                }
            },
        );
        if total_w < 560.0 {
            ui.add_space(6.0);
            ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
                live_radio_pills(
                    ui,
                    theme,
                    active_radio.as_deref(),
                    &mut clicked_station,
                    &mut stop_radio,
                );
            });
        }
        ui.add_space(6.0);
        compact_resume_strip(
            ui,
            theme,
            reduced,
            total_w,
            &resume_name,
            resume_page,
            resume_juz,
            rtl,
            &mut jump_to_mushaf,
        );
    }

    if jump_to_mushaf {
        app.mushaf_resume_open(resume_page);
    }
    if stop_radio {
        app.stop_playback();
    } else if let Some((key, url)) = clicked_station {
        app.play_radio(key, url);
    }

    ui.add_space(10.0);

    match app.listen_sub {
        ListenSub::ByReciter => {
            if app.reciter_detail {
                listen_reciter_surahs(app, ui, theme, reduced, width);
            } else {
                listen_by_reciter(app, ui, theme, reduced, width);
            }
        }
        ListenSub::BySurah => listen_by_surah(app, ui, theme, reduced, width),
    }
}

#[allow(clippy::too_many_arguments)]
fn compact_resume_strip(
    ui: &mut Ui,
    theme: &Theme,
    reduced: bool,
    width: f32,
    resume_name: &str,
    resume_page: u16,
    resume_juz: u8,
    rtl: bool,
    jump_to_mushaf: &mut bool,
) {
    let inner_w = (width - 20.0).max(120.0);
    Frame::new()
        .fill(theme.elevated)
        .stroke(Stroke::new(1.0, theme.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(
                vec2(inner_w, 28.0),
                widgets::dir_row_layout(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (ic_r, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
                    ui.painter()
                        .rect_filled(ic_r, CornerRadius::same(8), theme.accent_soft);
                    icons::paint(
                        ui.painter(),
                        ic_r.center(),
                        "book-open",
                        13.5,
                        theme.accent_text,
                    );
                    let btn_reserve = 104.0;
                    let text_w = (inner_w - 26.0 - btn_reserve - 16.0).max(60.0);
                    let (t_r, _) = ui.allocate_exact_size(vec2(text_w, 26.0), Sense::hover());
                    let title = i18n::t_args("resume.title", &[("surah", resume_name)]);
                    let meta = i18n::t_args(
                        "resume.subtitle",
                        &[
                            ("page", &num(resume_page)),
                            ("total", &num(604)),
                            ("juz", &num(resume_juz)),
                        ],
                    );
                    let line = format!("{title}  ·  {meta}");
                    ui.painter().text(
                        pos2(from_start(t_r, rtl, 0.0), t_r.center().y),
                        start_align(rtl),
                        line,
                        theme::ui_medium(11.8),
                        theme.text_secondary,
                    );
                    if widgets::Btn::label(i18n::t("resume.open_mushaf"))
                        .with_icon("chevron-left")
                        .accent()
                        .height(26.0)
                        .font_size(11.0)
                        .show(ui, theme, reduced)
                        .clicked()
                    {
                        *jump_to_mushaf = true;
                    }
                },
            );
        });
}

fn live_radio_pills(
    ui: &mut Ui,
    theme: &Theme,
    active_key: Option<&str>,
    clicked_station: &mut Option<(&'static str, &'static str)>,
    stop_radio: &mut bool,
) {
    Frame::new()
        .fill(theme.elevated)
        .stroke(Stroke::new(1.0, theme.border))
        .corner_radius(CornerRadius::same(99))
        .inner_margin(Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let dot_color = if active_key.is_some() {
                    theme.error
                } else {
                    theme.emerald
                };
                let (dot_rect, _) = ui.allocate_exact_size(vec2(8.0, 18.0), Sense::hover());
                ui.painter().circle_filled(dot_rect.center(), 3.6, dot_color);
                ui.label(
                    RichText::new(i18n::t("radio.title"))
                        .font(theme::ui_medium(11.2))
                        .color(theme.text_secondary),
                );
                for (key, url) in [
                    ("radio.egypt", crate::app::RADIO_EGYPT_URL),
                    ("radio.saudi", crate::app::RADIO_SAUDI_URL),
                ] {
                    let is_active = active_key == Some(key);
                    let btn = eframe::egui::Button::new(
                        RichText::new(i18n::t(key))
                            .font(theme::ui_medium(11.2))
                            .color(if is_active {
                                theme.accent_text
                            } else {
                                theme.text_secondary
                            }),
                    )
                    .fill(if is_active {
                        theme.accent_soft
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(Stroke::new(
                        1.0,
                        if is_active {
                            theme.accent
                        } else {
                            theme.border
                        },
                    ))
                    .corner_radius(CornerRadius::same(99))
                    .min_size(vec2(0.0, 24.0));
                    if ui.add(btn).clicked() {
                        *clicked_station = Some((key, url));
                    }
                }
                if active_key.is_some() {
                    let stop_btn = eframe::egui::Button::new(
                        RichText::new(i18n::t("radio.stop"))
                            .font(theme::ui_medium(11.2))
                            .color(theme.error),
                    )
                    .fill(theme.error_soft)
                    .stroke(Stroke::new(1.0, theme.error))
                    .corner_radius(CornerRadius::same(99))
                    .min_size(vec2(0.0, 24.0));
                    if ui.add(stop_btn).clicked() {
                        *stop_radio = true;
                    }
                }
            });
        });
}

#[derive(Clone)]
struct AyahSlideAnimState {
    cur_surah: u8,
    cur_ayah: u16,
    cur_edition: crate::mushaf_data::MushafEdition,
    cur_q_w: u32,
    cur_q_h: u32,
    cur_terms_sig: u64,
    cur_tex: Option<eframe::egui::TextureHandle>,
    cur_tajweed_tex: Option<eframe::egui::TextureHandle>,
    prev_tex: Option<eframe::egui::TextureHandle>,
    waiting_tajweed: bool,
    changed_at: f64,
    // Holds a newly queued sequential ayah briefly so visual fade aligns with audio buffer output.
    pending_target: Option<(u8, u16)>,
    pending_since: f64,
}


fn open_reciter(app: &mut App, reciter: &Reciter) {
    app.selected_reciter = Some(reciter.clone());
    app.settings.last_reciter = Some(reciter.id.clone());
    app.settings.save();
    app.reciter_detail = true;
    app.pending_scroll_restore = Some(0.0);
    app.animate_content();
}

fn paint_filter_skeleton(
    ui: &mut Ui,
    theme: &Theme,
    width: f32,
    cols: usize,
    rows: usize,
    card_h: f32,
) {
    let time = ui.input(|i| i.time) as f32;
    let pulse = (time * 4.5).sin() * 0.5 + 0.5;
    let base_alpha = (28.0 + pulse * 30.0) as u8;
    let bar_alpha = (42.0 + pulse * 44.0) as u8;
    let gap = 10.0;
    let c = cols.max(1);
    let card_w = ((width - gap * (c as f32 - 1.0)) / c as f32).max(120.0);
    let rtl = i18n::is_rtl();

    for r in 0..rows {
        ui.with_layout(widgets::dir_row_layout(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for _col in 0..c {
                let (rect, _) = ui.allocate_exact_size(vec2(card_w, card_h), Sense::hover());
                let p = ui.painter();
                p.rect(
                    rect,
                    CornerRadius::same(12),
                    with_alpha(theme.elevated, 180 + (pulse * 40.0) as u8),
                    Stroke::new(1.0, with_alpha(theme.border, 150)),
                    StrokeKind::Inside,
                );
                let av_center = pos2(from_start(rect, rtl, 32.0), rect.center().y);
                let av_rect = Rect::from_center_size(av_center, vec2(40.0, 40.0));
                p.rect_filled(av_rect, CornerRadius::same(8), with_alpha(theme.text_muted, base_alpha));

                let text_start = from_start(rect, rtl, 64.0);
                let w1 = (card_w * 0.42).clamp(60.0, 150.0);
                let w2 = (card_w * 0.28).clamp(44.0, 110.0);
                let r1 = if rtl {
                    Rect::from_min_max(pos2(text_start - w1, rect.center().y - 12.0), pos2(text_start, rect.center().y - 1.0))
                } else {
                    Rect::from_min_max(pos2(text_start, rect.center().y - 12.0), pos2(text_start + w1, rect.center().y - 1.0))
                };
                let r2 = if rtl {
                    Rect::from_min_max(pos2(text_start - w2, rect.center().y + 5.0), pos2(text_start, rect.center().y + 13.0))
                } else {
                    Rect::from_min_max(pos2(text_start, rect.center().y + 5.0), pos2(text_start + w2, rect.center().y + 13.0))
                };
                p.rect_filled(r1, CornerRadius::same(4), with_alpha(theme.text_muted, bar_alpha));
                p.rect_filled(r2, CornerRadius::same(4), with_alpha(theme.text_muted, base_alpha));
            }
        });
        if r + 1 < rows {
            ui.add_space(8.0);
        }
    }
}

fn listen_by_reciter(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool, width: f32) {
    // 1) Compact RTL-aligned Recently Played quick-jump strip (no reversed wrapping).
    let recent = app.recently_played(6);
    if !recent.is_empty() {
        let mut play_recent: Option<(String, u8)> = None;
        let strip_w = width.max(240.0);
        ScrollArea::horizontal()
            .id_salt(("listen-recent-strip-v2", i18n::is_rtl()))
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden)
            .auto_shrink([false, true])
            .max_width(strip_w)
            .show(ui, |ui| {
                ui.set_min_width(strip_w);
                ui.allocate_ui_with_layout(
                    vec2(strip_w, 30.0),
                    widgets::dir_row_layout(Align::Center),
                    |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let rec_label = i18n::t("listen.recently_played");
                    let rec_galley = ui.painter().layout_no_wrap(
                        rec_label.to_owned(),
                        theme::ui_medium(12.0),
                        theme.text_muted,
                    );
                    let lbl_w = rec_galley.size().x + 4.0;
                    let (lbl_r, _) = ui.allocate_exact_size(vec2(lbl_w, 28.0), Sense::hover());
                    ui.painter().galley(
                        pos2(lbl_r.center().x - rec_galley.size().x * 0.5, lbl_r.center().y - rec_galley.size().y * 0.5),
                        rec_galley,
                        theme.text_muted,
                    );
                    for entry in recent.iter().take(6) {
                        let label = format!(
                            "{} · {}",
                            surah_display_name(entry.surah),
                            entry.reciter_name
                        );
                        let btn = eframe::egui::Button::new(
                            RichText::new(label)
                                .font(theme::arabic(12.0))
                                .color(theme.text_secondary),
                        )
                        .fill(theme.elevated)
                        .stroke(Stroke::new(1.0, theme.border))
                        .corner_radius(CornerRadius::same(99))
                        .min_size(vec2(0.0, 28.0));
                        if ui.add(btn).clicked() {
                            play_recent = Some((entry.reciter_id.clone(), entry.surah));
                        }
                    }
                    },
                );
            });
        if let Some((reciter_id, surah)) = play_recent {
            app.play_track(&reciter_id, surah);
        }
        ui.add_space(12.0);
    }

    // 2) Single source of truth for filtering (uses the unified top filter row — no duplicate row).
    let query = normalize(&app.search);
    let list: Vec<Reciter> = all_reciters(app)
        .into_iter()
        .filter(|reciter| reciter_passes_filters(app, reciter, &query))
        .collect();

    // Clean RTL header row: title + count on start, shuffle button on end.
    let selected = app.selected_reciter.clone();
    let mut start_shuffle = false;
    let rtl = i18n::is_rtl();
    let (hdr_rect, _) = ui.allocate_exact_size(vec2(width.max(240.0), 30.0), Sense::hover());
    let btn_w = 166.0_f32.min(hdr_rect.width() * 0.45);
    let (title_rect, shuffle_rect) = if rtl {
        (
            Rect::from_min_max(pos2(hdr_rect.left() + btn_w, hdr_rect.top()), hdr_rect.max),
            Rect::from_min_max(hdr_rect.min, pos2(hdr_rect.left() + btn_w, hdr_rect.bottom())),
        )
    } else {
        (
            Rect::from_min_max(hdr_rect.min, pos2(hdr_rect.right() - btn_w, hdr_rect.bottom())),
            Rect::from_min_max(pos2(hdr_rect.right() - btn_w, hdr_rect.top()), hdr_rect.max),
        )
    };
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(title_rect)
            .layout(widgets::dir_row_layout(Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(
                RichText::new(i18n::t("listen.choose_reciter"))
                    .font(theme::ui_semibold(14.5))
                    .color(theme.text),
            );
            if !list.is_empty() {
                ui.label(
                    RichText::new(format!("({})", num_ltr(list.len())))
                        .font(theme::mono(11.5))
                        .color(theme.text_muted),
                );
            }
        },
    );
    if let Some(reciter) = &selected
        && reciter.is_complete()
    {
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(shuffle_rect)
                .layout(if rtl {
                    Layout::left_to_right(Align::Center)
                } else {
                    Layout::right_to_left(Align::Center)
                }),
            |ui| {
                if widgets::Btn::label(i18n::t("listen.shuffle_all_surahs"))
                    .with_icon("shuffle")
                    .surface()
                    .height(28.0)
                    .font_size(11.5)
                    .tooltip(i18n::t("listen.shuffle_all_tip"))
                    .show(ui, theme, reduced)
                    .clicked()
                {
                    start_shuffle = true;
                }
            },
        );
    }
    if start_shuffle {
        app.shuffle_reciter_catalog();
    }
    ui.add_space(10.0);

    if list.is_empty() {
        let (title, hint) = if app.reciters.is_empty() && app.search.is_empty() {
            (
                i18n::t("listen.loading_reciters"),
                i18n::t("listen.loading_hint"),
            )
        } else {
            (
                i18n::t("listen.no_matching_reciters"),
                i18n::t("listen.no_matching_hint"),
            )
        };
        empty_state(ui, theme, "user", title, hint);
        return;
    }

    // 3) Merge multiple riwayahs of the same reciter into ONE card, favorites first.
    let fav_set: std::collections::HashSet<&str> = app
        .settings
        .reciter_favorites
        .iter()
        .map(String::as_str)
        .collect();
    let mut group_map: std::collections::HashMap<String, Vec<usize>> =
        std::collections::HashMap::new();
    let mut group_keys: Vec<String> = Vec::new();
    for (i, reciter) in list.iter().enumerate() {
        let key = reciter_group_key(reciter);
        if let Some(bucket) = group_map.get_mut(&key) {
            bucket.push(i);
        } else {
            group_keys.push(key.clone());
            group_map.insert(key, vec![i]);
        }
    }
    let selected_id = app.selected_reciter.as_ref().map(|r| r.id.as_str());
    let mut fav_order: Vec<(usize, usize)> = Vec::new();
    let mut other_order: Vec<(usize, usize)> = Vec::new();
    for key in group_keys {
        if let Some(indices) = group_map.remove(&key) {
            let count = indices.len();
            let is_fav = indices
                .iter()
                .any(|&i| fav_set.contains(list[i].id.as_str()));
            let rep_idx = indices
                .iter()
                .copied()
                .find(|&i| selected_id.is_some_and(|sid| list[i].id == sid))
                .or_else(|| {
                    indices
                        .iter()
                        .copied()
                        .find(|&i| fav_set.contains(list[i].id.as_str()))
                })
                .or_else(|| {
                    indices.iter().copied().find(|&i| {
                        list[i]
                            .riwayah
                            .as_deref()
                            .is_some_and(|rw| rw.contains("حفص") || rw.to_lowercase().contains("hafs"))
                    })
                })
                .or_else(|| indices.iter().copied().max_by_key(|&i| list[i].surahs.len()))
                .unwrap_or(indices[0]);
            if is_fav {
                fav_order.push((rep_idx, count));
            } else {
                other_order.push((rep_idx, count));
            }
        }
    }
    fav_order.sort_by(|&(a, _), &(b, _)| list[a].display_name().cmp(&list[b].display_name()));
    other_order.sort_by(|&(a, _), &(b, _)| list[a].display_name().cmp(&list[b].display_name()));

    let visible = ui.clip_rect().expand(140.0);
    let cols = if width >= 1080.0 {
        3
    } else if width >= 760.0 {
        2
    } else {
        1
    };
    if app.filter_skeleton_active(ui.ctx()) {
        paint_filter_skeleton(ui, theme, width, cols, 4, 66.0);
        return;
    }
    let draw_group = |app: &mut App, ui: &mut Ui, indices: &[(usize, usize)]| {
        if cols == 1 {
            for &(idx, rw_count) in indices {
                let row_top = ui.cursor().top();
                if row_top + 66.0 < visible.top() || row_top > visible.bottom() {
                    ui.allocate_space(vec2(width, 66.0));
                } else {
                    reciter_card_with_count(
                        app,
                        ui,
                        theme,
                        reduced,
                        &list[idx],
                        width,
                        None,
                        if rw_count > 1 { Some(rw_count) } else { None },
                    );
                }
                ui.add_space(6.0);
            }
        } else {
            let gap = 10.0;
            let card_w = (width - gap * (cols as f32 - 1.0)) / cols as f32;
            for chunk in indices.chunks(cols) {
                let row_top = ui.cursor().top();
                if row_top + 66.0 < visible.top() || row_top > visible.bottom() {
                    ui.allocate_space(vec2(width, 66.0));
                } else {
                    ui.with_layout(widgets::dir_row_layout(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for &(idx, rw_count) in chunk {
                            reciter_card_with_count(
                                app,
                                ui,
                                theme,
                                reduced,
                                &list[idx],
                                card_w,
                                None,
                                if rw_count > 1 { Some(rw_count) } else { None },
                            );
                        }
                    });
                }
                ui.add_space(8.0);
            }
        }
    };

    if !fav_order.is_empty() {
        draw_group(app, ui, &fav_order);
        if !other_order.is_empty() {
            ui.add_space(6.0);
            let (sep_rect, _) = ui.allocate_exact_size(vec2(width, 12.0), Sense::hover());
            if ui.is_rect_visible(sep_rect) {
                ui.painter().line_segment(
                    [
                        pos2(sep_rect.left() + 8.0, sep_rect.center().y),
                        pos2(sep_rect.right() - 8.0, sep_rect.center().y),
                    ],
                    Stroke::new(1.0, theme.border_strong),
                );
            }
            ui.add_space(8.0);
        }
    }
    draw_group(app, ui, &other_order);
}

fn reciter_group_key(reciter: &Reciter) -> String {
    let raw = reciter.display_name();
    let stripped = match (raw.find('('), raw.rfind(')')) {
        (Some(start), Some(end)) if end > start => raw[..start].trim(),
        _ => raw.trim(),
    };
    let norm = crate::reciter_photos::normalize_name(stripped);
    if norm.is_empty() {
        reciter.id.clone()
    } else {
        norm
    }
}

fn reciter_card(
    app: &mut App,
    ui: &mut Ui,
    theme: &Theme,
    reduced: bool,
    reciter: &Reciter,
    width: f32,
    play_surah: Option<u8>,
) {
    reciter_card_with_count(app, ui, theme, reduced, reciter, width, play_surah, None);
}

fn reciter_card_with_count(
    app: &mut App,
    ui: &mut Ui,
    theme: &Theme,
    reduced: bool,
    reciter: &Reciter,
    width: f32,
    play_surah: Option<u8>,
    riwayah_count: Option<usize>,
) {
    let height = 66.0;
    let is_selected = app
        .selected_reciter
        .as_ref()
        .is_some_and(|selected| selected.id == reciter.id);
    let active = is_selected && play_surah.is_none();
    let (rect, resp) = row_shell(ui, theme, width, height, active, reduced);
    let rtl = i18n::is_rtl();
    let fav = app.is_reciter_favorite(reciter);
    {
        let mono_center = pos2(from_start(rect, rtl, 34.0), rect.center().y);
        let palette: [Color32; 6] = theme::AVATAR_TINTS;
        let hash = reciter.id.bytes().fold(0usize, |acc, b| {
            acc.wrapping_mul(31).wrapping_add(b as usize)
        });
        let tint = palette[hash % palette.len()];
        let reciter_photo = crate::reciter_photos::get_texture(
            ui.ctx(),
            &reciter.id,
            &reciter.display_name(),
        );
        if let Some(tex) = reciter_photo {
            let av_rect = Rect::from_center_size(mono_center, vec2(42.0, 42.0));
            ui.put(
                av_rect,
                eframe::egui::Image::new(&tex)
                    .fit_to_exact_size(av_rect.size())
                    .corner_radius(CornerRadius::same(8)),
            );
            ui.painter().rect_stroke(
                av_rect,
                CornerRadius::same(8),
                Stroke::new(
                    1.2,
                    if active {
                        theme.accent
                    } else {
                        theme.border_strong
                    },
                ),
                StrokeKind::Inside,
            );
        } else {
            let p = ui.painter();
            // Crisp vector avatar badge with subtle ring + initials
            p.circle_filled(
                mono_center,
                21.0,
                if active {
                    theme.accent_soft
                } else {
                    with_alpha(tint, 56)
                },
            );
            p.circle_stroke(
                mono_center,
                21.0,
                Stroke::new(
                    1.2,
                    if active {
                        theme.accent
                    } else {
                        with_alpha(tint, 130)
                    },
                ),
            );
            let mono = reciter.monogram();
            if mono.trim().is_empty() {
                icons::paint(
                    p,
                    mono_center,
                    "user",
                    17.0,
                    if active {
                        theme.accent_text
                    } else {
                        theme.text_secondary
                    },
                );
            } else {
                p.text(
                    mono_center,
                    Align2::CENTER_CENTER,
                    mono,
                    theme::semibold(13.0),
                    if active {
                        theme.accent_text
                    } else {
                        theme.text
                    },
                );
            }
        }
        let p = ui.painter();
        let text_start = from_start(rect, rtl, 64.0);
        let text_far = from_end(rect, rtl, 92.0);
        let text_max_w = (text_far - text_start).abs().max(60.0);
        let name = widgets::elide(
            p,
            &reciter.display_name(),
            theme::ui_medium(14.0),
            text_max_w,
        );
        p.text(
            pos2(text_start, rect.center().y - 9.0),
            start_align(rtl),
            &name,
            theme::ui_medium(14.0),
            theme.text,
        );
        let style_str = reciter.pretty_style().unwrap_or_default();
        let riwayah_str = if let Some(n) = riwayah_count.filter(|&n| n > 1) {
            if rtl {
                format!("{} روايات", num(n))
            } else {
                format!("{} riwayahs", num(n))
            }
        } else {
            reciter
                .riwayah
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("")
                .to_owned()
        };
        let mode_str = reciter.mode().label().to_owned();
        let count_str = if reciter.is_complete() {
            i18n::t("tag.complete").to_owned()
        } else {
            i18n::t_args("common.surahs_count", &[("n", &num(reciter.surahs.len()))])
        };

        if app.tab == Tab::Favorites {
            // Fixed-offset aligned metadata columns inside Favorites.
            let sub_y = rect.center().y + 11.0;
            let sep_color = with_alpha(theme.text_muted, 105);
            let col_gap = 14.0_f32;
            let cols: [(String, f32); 4] = [
                (style_str, (text_max_w * 0.16).clamp(44.0, 68.0)),
                (riwayah_str, (text_max_w * 0.34).clamp(96.0, 148.0)),
                (mode_str, (text_max_w * 0.24).clamp(66.0, 100.0)),
                (count_str, (text_max_w * 0.20).clamp(52.0, 90.0)),
            ];
            let mut cursor = 0.0_f32;
            for (i, (label, col_w)) in cols.iter().enumerate() {
                if cursor + 16.0 >= text_max_w {
                    break;
                }
                let x = if rtl {
                    text_start - cursor
                } else {
                    text_start + cursor
                };
                if i > 0 {
                    let sep_x = if rtl {
                        x + col_gap * 0.5
                    } else {
                        x - col_gap * 0.5
                    };
                    p.circle_filled(pos2(sep_x, sub_y), 1.3, sep_color);
                }
                if !label.is_empty() {
                    let clipped_w = (*col_w).min((text_max_w - cursor).max(0.0));
                    let col_rect = if rtl {
                        Rect::from_min_max(pos2(x - clipped_w, sub_y - 9.0), pos2(x, sub_y + 9.0))
                    } else {
                        Rect::from_min_max(pos2(x, sub_y - 9.0), pos2(x + clipped_w, sub_y + 9.0))
                    };
                    let shown = widgets::elide(p, label, theme::ui(11.0), clipped_w);
                    p.with_clip_rect(col_rect).text(
                        pos2(x, sub_y),
                        start_align(rtl),
                        shown,
                        theme::ui(11.0),
                        theme.text_muted,
                    );
                }
                cursor += col_w + col_gap;
            }
        } else {
            // Single compact inline metadata line in Listen and other tabs.
            let mut tags: Vec<String> = Vec::new();
            if !style_str.is_empty() {
                tags.push(style_str);
            }
            if !riwayah_str.is_empty() {
                tags.push(riwayah_str);
            }
            tags.push(mode_str);
            tags.push(count_str);
            let tag_line = widgets::elide(p, &tags.join("  ·  "), theme::ui(11.0), text_max_w);
            p.text(
                pos2(text_start, rect.center().y + 11.0),
                start_align(rtl),
                tag_line,
                theme::ui(11.0),
                theme.text_muted,
            );
        }
    }
    let mut open = resp.clicked();
    left_tools(ui, rect, 88.0, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if let Some(surah) = play_surah {
            if widgets::Btn::icon("play")
                .ghost()
                .size(34.0, 36.0)
                .tooltip(i18n::t("common.play"))
                .show(ui, theme, reduced)
                .clicked()
            {
                open = true;
            }
            if widgets::Btn::icon("heart")
                .ghost()
                .active(app.is_favorite_surah(&reciter.id, surah))
                .size(34.0, 36.0)
                .tooltip(i18n::t("common.favorite"))
                .show(ui, theme, reduced)
                .clicked()
            {
                app.toggle_favorite_surah(reciter, surah);
            }
        } else {
            if widgets::Btn::icon("chevron-left")
                .ghost()
                .size(34.0, 36.0)
                .tooltip(i18n::t("reciter.view_surahs"))
                .show(ui, theme, reduced)
                .clicked()
            {
                open = true;
            }
            if widgets::Btn::icon(if fav { "star" } else { "user" })
                .ghost()
                .active(fav)
                .size(34.0, 36.0)
                .tooltip(if fav {
                    i18n::t("common.remove_from_favorites")
                } else {
                    i18n::t("common.add_to_favorites")
                })
                .show(ui, theme, reduced)
                .clicked()
            {
                app.toggle_favorite_reciter(reciter);
            }
        }
    });
    if open {
        if let Some(surah) = play_surah {
            app.play_track(&reciter.id, surah);
        } else {
            open_reciter(app, reciter);
        }
    }
}

fn listen_reciter_surahs(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool, width: f32) {
    let Some(reciter) = app.selected_reciter.clone() else {
        app.reciter_detail = false;
        return;
    };
    let mut go_back = false;
    let mut shuffle = false;
    let fav = app.is_reciter_favorite(&reciter);
    let mut toggle_fav = false;
    let mut tags: Vec<String> = Vec::new();
    if let Some(style) = reciter.pretty_style() {
        tags.push(style);
    }
    if let Some(riwayah) = &reciter.riwayah
        && !riwayah.trim().is_empty()
    {
        tags.push(riwayah.clone());
    }
    tags.push(reciter.mode().label().to_owned());
    tags.push(if reciter.is_complete() {
        i18n::t_args("listen.full_mushaf_count", &[("n", &num(114))])
    } else {
        i18n::t_args("common.surahs_count", &[("n", &num(reciter.surahs.len()))])
    });

    Frame::new()
        .fill(theme.elevated)
        .stroke(Stroke::new(1.0, theme.border))
        .corner_radius(CornerRadius::same(CARD_RADIUS))
        .inner_margin(Margin::symmetric(16, 14))
        .show(ui, |ui| {
            let iw = (width - 32.0).max(180.0);
            ui.set_width(iw);
            ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if widgets::Btn::label(i18n::t("listen.all_reciters"))
                    .with_icon("chevron-right")
                    .surface()
                    .height(30.0)
                    .font_size(11.5)
                    .show(ui, theme, reduced)
                    .clicked()
                {
                    go_back = true;
                }
                if widgets::Btn::label(i18n::t("listen.shuffle"))
                    .with_icon("shuffle")
                    .accent()
                    .height(30.0)
                    .font_size(11.5)
                    .show(ui, theme, reduced)
                    .clicked()
                {
                    shuffle = true;
                }
                if widgets::Btn::icon(if fav { "star" } else { "user" })
                    .surface()
                    .active(fav)
                    .size(30.0, 30.0)
                    .tooltip(if fav {
                        i18n::t("common.remove_from_favorites")
                    } else {
                        i18n::t("common.add_to_favorites")
                    })
                    .show(ui, theme, reduced)
                    .clicked()
                {
                    toggle_fav = true;
                }
            });
            ui.add_space(10.0);
            ui.label(
                RichText::new(reciter.display_name())
                    .font(theme::ui_semibold(22.0))
                    .color(theme.text),
            );
            ui.add_space(3.0);
            ui.label(
                RichText::new(tags.join("  ·  "))
                    .font(theme::ui(12.0))
                    .color(theme.text_muted),
            );
            let group_key = reciter_group_key(&reciter);
            let mut seen_ids = std::collections::HashSet::new();
            let mut variants: Vec<Reciter> = all_reciters(app)
                .into_iter()
                .filter(|r| reciter_group_key(r) == group_key && seen_ids.insert(r.id.clone()))
                .collect();
            if variants.len() > 1 {
                variants.sort_by(|a, b| {
                    let a_hafs = a.riwayah.as_deref().is_some_and(|rw| rw.contains("حفص"));
                    let b_hafs = b.riwayah.as_deref().is_some_and(|rw| rw.contains("حفص"));
                    b_hafs
                        .cmp(&a_hafs)
                        .then_with(|| b.surahs.len().cmp(&a.surahs.len()))
                        .then_with(|| a.riwayah.cmp(&b.riwayah))
                });
                ui.add_space(10.0);
                let rtl = i18n::is_rtl();
                ui.label(
                    RichText::new(if rtl {
                        format!("اختر الرواية ({})", num(variants.len()))
                    } else {
                        format!("Choose riwayah ({})", num(variants.len()))
                    })
                    .font(theme::ui_medium(11.5))
                    .color(theme.text_secondary),
                );
                ui.add_space(4.0);
                let mut switch_to: Option<Reciter> = None;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for v in &variants {
                        let rw_label = v
                            .riwayah
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .or_else(|| v.pretty_style())
                            .unwrap_or_else(|| v.display_name());
                        let is_cur = v.id == reciter.id;
                        let chip = widgets::Btn::label(&rw_label)
                            .height(26.0)
                            .font_size(11.0);
                        let chip = if is_cur { chip.accent() } else { chip.surface() };
                        if chip.show(ui, theme, reduced).clicked() && !is_cur {
                            switch_to = Some(v.clone());
                        }
                    }
                });
                if let Some(target) = switch_to {
                    open_reciter(app, &target);
                    app.trigger_filter_skeleton();
                }
            }
        });
    ui.add_space(12.0);
    if toggle_fav {
        app.toggle_favorite_reciter(&reciter);
    }
    if go_back {
        app.reciter_detail = false;
        return;
    }
    if shuffle {
        app.shuffle_reciter_catalog();
        return;
    }

    if app.filter_skeleton_active(ui.ctx()) {
        paint_filter_skeleton(ui, theme, width, 1, 5, 54.0);
        return;
    }

    let query = normalize(&app.search);
    let mut surahs = reciter.surahs.clone();
    if !query.is_empty() {
        surahs.retain(|&s| surah_matches(s, &query) || reciter_matches_query(&reciter, &query));
    }
    if app.filter_favorite {
        surahs.retain(|&s| app.is_favorite_surah(&reciter.id, s));
    }
    if app.filter_downloaded {
        surahs.retain(|&s| {
            app.download_entry(&reciter.id, s)
                .is_some_and(|d| d.status == DownloadStatus::Completed)
        });
    }
    let dur_filter = app.filter_duration;
    surahs.retain(|&s| duration_matches(app, &reciter.id, s, dur_filter));

    if surahs.is_empty() {
        empty_state(
            ui,
            theme,
            "audio-lines",
            i18n::t("listen.no_matching_surahs"),
            i18n::t("listen.no_matching_surahs_hint"),
        );
        return;
    }
    for surah in surahs {
        surah_row_card(app, ui, theme, reduced, &reciter, surah, width);
    }
}

fn surah_row_card(
    app: &mut App,
    ui: &mut Ui,
    theme: &Theme,
    reduced: bool,
    reciter: &Reciter,
    surah: u8,
    width: f32,
) {
    let height = 54.0;
    let active = app.active_matches(&reciter.id, surah);
    let (rect, resp) = row_shell(ui, theme, width, height, active, reduced);
    let rtl = i18n::is_rtl();
    let meta = surah_meta(surah);
    {
        let p = ui.painter();
        let badge = pos2(from_start(rect, rtl, 28.0), rect.center().y);
        p.circle_filled(badge, 14.0, if active { theme.accent } else { theme.field });
        p.text(
            badge,
            Align2::CENTER_CENTER,
            num_ltr(surah),
            theme::ui_medium(11.0),
            if active {
                theme.icon_on_accent
            } else {
                theme.text_secondary
            },
        );
        let text_start = from_start(rect, rtl, 52.0);
        p.text(
            pos2(text_start, rect.center().y - 8.0),
            start_align(rtl),
            surah_display_name(surah),
            theme::arabic(15.0),
            theme.text,
        );
        let sub = match meta {
            Some(m) => {
                let revelation = revelation_label(m.revelation == "makki");
                i18n::t_args(
                    "common.ayahs_with_rev",
                    &[("n", &num(m.ayah_count)), ("rev", revelation)],
                )
            }
            None => String::new(),
        };
        p.text(
            pos2(text_start, rect.center().y + 10.0),
            start_align(rtl),
            sub,
            theme::ui(11.0),
            theme.text_muted,
        );
    }
    let mut play_now = resp.clicked();
    let fav = app.is_favorite_surah(&reciter.id, surah);
    let downloaded = app
        .download_entry(&reciter.id, surah)
        .is_some_and(|d| d.status == DownloadStatus::Completed);
    let mut remove_fav = false;
    let mut add_to_playlist = false;
    let mut do_play_next = false;
    let mut do_add_queue = false;
    left_tools(ui, rect, 176.0, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
                if widgets::Btn::icon(if downloaded { "check" } else { "play" })
                    .ghost()
                    .active(downloaded)
                    .size(32.0, 36.0)
                    .tooltip(if downloaded {
                        i18n::t("common.downloaded")
                    } else {
                        i18n::t("common.play")
                    })
                    .show(ui, theme, reduced)
                    .clicked()
                {
                    play_now = true;
                }
                if widgets::Btn::icon("list-restart")
                    .ghost()
                    .size(32.0, 36.0)
                    .tooltip(i18n::t("common.play_next"))
                    .show(ui, theme, reduced)
                    .clicked()
                {
                    do_play_next = true;
                }
                if widgets::Btn::icon("list-music")
                    .ghost()
                    .size(32.0, 36.0)
                    .tooltip(i18n::t("common.add_to_queue"))
                    .show(ui, theme, reduced)
                    .clicked()
                {
                    do_add_queue = true;
                }
                if widgets::Btn::icon("list-plus")
                    .ghost()
                    .size(32.0, 36.0)
                    .tooltip(i18n::t("common.add_to_playlist"))
                    .show(ui, theme, reduced)
                    .clicked()
                {
                    add_to_playlist = true;
                }
                if widgets::Btn::icon("heart")
                    .ghost()
                    .active(fav)
                    .size(32.0, 36.0)
                    .tooltip(i18n::t("common.favorite"))
                    .show(ui, theme, reduced)
                    .clicked()
                {
                    remove_fav = true;
                }
    });
    if do_play_next {
        app.play_next(&reciter.id, surah);
    }
    if do_add_queue {
        app.add_to_queue(&reciter.id, surah);
    }
    if add_to_playlist {
        app.add_to_playlist_key = Some(format!("{}:{}", reciter.id, surah));
    }
    if remove_fav {
        app.toggle_favorite_surah(reciter, surah);
    }
    if play_now {
        app.play_track(&reciter.id, surah);
    }
}

fn listen_by_surah(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool, width: f32) {
    if app.filter_skeleton_active(ui.ctx()) {
        paint_filter_skeleton(ui, theme, width, 1, 5, 62.0);
        return;
    }
    let query = normalize(&app.search);
    let selected = app.selected_surah.clamp(1, 114);
    let picker_id = eframe::egui::Id::unique("surah-picker-open");
    let mut picker_open: bool = ui.ctx().data(|d| d.get_temp(picker_id).unwrap_or(false));
    let searching = !query.is_empty();

    // Clean selected-surah header card with prev/next arrows + collapsible picker toggle.
    let rtl = i18n::is_rtl();
    let sel_meta = crate::data::surah_meta(selected);
    let sel_rev = sel_meta
        .map(|m| revelation_label(m.revelation == "makki"))
        .unwrap_or("");
    let sel_ayahs = sel_meta.map(|m| m.ayah_count).unwrap_or(0);

    Frame::new()
        .fill(theme.elevated)
        .stroke(Stroke::new(1.0, theme.border))
        .corner_radius(CornerRadius::same(CARD_RADIUS))
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            let inner_w = (width - 28.0).max(180.0);
            let (row_rect, _) = ui.allocate_exact_size(vec2(inner_w, 46.0), Sense::hover());
            let seg_w = 196.0_f32.min(inner_w * 0.46);
            let (info_rect, ctrl_rect) = if rtl {
                (
                    Rect::from_min_max(
                        pos2(row_rect.left() + seg_w + 10.0, row_rect.top()),
                        row_rect.max,
                    ),
                    Rect::from_min_max(
                        row_rect.min,
                        pos2(row_rect.left() + seg_w, row_rect.bottom()),
                    ),
                )
            } else {
                (
                    Rect::from_min_max(
                        row_rect.min,
                        pos2(row_rect.right() - seg_w - 10.0, row_rect.bottom()),
                    ),
                    Rect::from_min_max(
                        pos2(row_rect.right() - seg_w, row_rect.top()),
                        row_rect.max,
                    ),
                )
            };

            // Start side: surah number badge + calligraphic name + clean subtitle.
            ui.scope_builder(
                eframe::egui::UiBuilder::new()
                    .max_rect(info_rect)
                    .layout(widgets::dir_row_layout(Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    let (badge_rect, _) = ui.allocate_exact_size(vec2(38.0, 38.0), Sense::hover());
                    let bp = ui.painter();
                    bp.rect(
                        badge_rect,
                        CornerRadius::same(8),
                        theme.accent_soft,
                        Stroke::new(1.0, with_alpha(theme.accent, 140)),
                        StrokeKind::Inside,
                    );
                    bp.text(
                        badge_rect.center(),
                        Align2::CENTER_CENTER,
                        num_ltr(selected),
                        theme::ui_semibold(14.0),
                        theme.accent_text,
                    );

                    let info_w = (info_rect.width() - 56.0).max(60.0);
                    let (txt_rect, _) = ui.allocate_exact_size(vec2(info_w, 40.0), Sense::hover());
                    let ip = ui.painter();
                    let title = i18n::t_args(
                        "listen.surah_title",
                        &[("surah", &surah_display_name(selected))],
                    );
                    ip.text(
                        pos2(from_start(txt_rect, rtl, 0.0), txt_rect.center().y - 9.0),
                        start_align(rtl),
                        title,
                        theme::ui_semibold(16.0),
                        theme.text,
                    );
                    let sub_text = i18n::t_args(
                        "listen.surah_subtitle",
                        &[("rev", sel_rev), ("n", &num(sel_ayahs))],
                    );
                    ip.text(
                        pos2(from_start(txt_rect, rtl, 0.0), txt_rect.center().y + 10.0),
                        start_align(rtl),
                        sub_text,
                        theme::ui(11.5),
                        theme.text_muted,
                    );
                },
            );

            // End side: prev/next surah buttons + change-surah toggle.
            ui.scope_builder(
                eframe::egui::UiBuilder::new()
                    .max_rect(ctrl_rect)
                    .layout(authored_row()),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if widgets::Btn::label(if picker_open {
                        i18n::t("listen.hide_list")
                    } else {
                        i18n::t("listen.change_surah")
                    })
                    .with_icon(if picker_open {
                        "chevron-up"
                    } else {
                        "list-music"
                    })
                    .kind(if picker_open {
                        widgets::BtnKind::Accent
                    } else {
                        widgets::BtnKind::Surface
                    })
                    .height(32.0)
                    .font_size(12.0)
                    .show(ui, theme, reduced)
                    .clicked()
                    {
                        picker_open = !picker_open;
                        ui.ctx().data_mut(|d| d.insert_temp(picker_id, picker_open));
                    }
                    if widgets::Btn::icon("chevron-left")
                        .surface()
                        .size(32.0, 32.0)
                        .enabled(selected < 114)
                        .tooltip(i18n::t("listen.next_surah"))
                        .show(ui, theme, reduced)
                        .clicked()
                    {
                        app.selected_surah = (selected + 1).min(114);
                        app.animate_content();
                    }
                    if widgets::Btn::icon("chevron-right")
                        .surface()
                        .size(32.0, 32.0)
                        .enabled(selected > 1)
                        .tooltip(i18n::t("listen.prev_surah"))
                        .show(ui, theme, reduced)
                        .clicked()
                    {
                        app.selected_surah = selected.saturating_sub(1).max(1);
                        app.animate_content();
                    }
                },
            );
        });

    // Uniform aligned surah grid (shown when user opens "Change surah" or while searching).
    if picker_open || searching {
        ui.add_space(10.0);
        let matching: Vec<u8> = (1..=SURAH_COUNT as u8)
            .filter(|&surah| {
                if !searching {
                    return true;
                }
                if surah_matches(surah, &query) {
                    return true;
                }
                false
            })
            .collect();

        Frame::new()
            .fill(theme.panel)
            .stroke(Stroke::new(1.0, theme.border))
            .corner_radius(CornerRadius::same(CARD_RADIUS))
            .inner_margin(Margin::symmetric(12, 12))
            .show(ui, |ui| {
                let grid_w = (width - 24.0).max(180.0);
                if matching.is_empty() {
                    ui.label(
                        RichText::new(i18n::t("listen.no_matching_surahs_search"))
                            .font(theme::ui(12.0))
                            .color(theme.text_muted),
                    );
                } else {
                    // Render full open grid directly on the page scroll (no trapped inner scrollbox!).
                    let gap = 8.0_f32;
                    let tile_h = 46.0_f32;
                    let min_tile_w = 152.0_f32;
                    let cols = (((grid_w + gap) / (min_tile_w + gap)).floor() as usize).clamp(2, 5);
                    let tile_w = (grid_w - gap * (cols.saturating_sub(1) as f32)) / cols as f32;
                    let rows = matching.len().div_ceil(cols);
                    let mut picked: Option<u8> = None;

                    ui.spacing_mut().item_spacing = vec2(0.0, gap);
                    for r in 0..rows {
                        let (row_rect, _) =
                            ui.allocate_exact_size(vec2(grid_w, tile_h), Sense::hover());
                        if !ui.is_rect_visible(row_rect) {
                            continue;
                        }
                        for c in 0..cols {
                            let idx = r * cols + c;
                            if idx >= matching.len() {
                                break;
                            }
                            let surah = matching[idx];
                            let is_sel = surah == selected;
                            let smeta = crate::data::surah_meta(surah);
                            // Col 0 sits at the start edge (right in RTL, left in LTR).
                            let x = if rtl {
                                row_rect.right() - (c as f32 + 1.0) * tile_w - c as f32 * gap
                            } else {
                                row_rect.left() + c as f32 * (tile_w + gap)
                            };
                            let rect =
                                Rect::from_min_size(pos2(x, row_rect.top()), vec2(tile_w, tile_h));
                            let resp = ui.interact(
                                rect,
                                ui.scope_id().with(("sp-tile", surah)),
                                Sense::click(),
                            );
                            let hovered = resp.hovered();
                            let p = ui.painter();
                            p.rect(
                                rect,
                                CornerRadius::same(8),
                                if is_sel {
                                    theme.accent
                                } else if hovered {
                                    theme.hover_fill
                                } else {
                                    theme.elevated
                                },
                                Stroke::new(
                                    1.0,
                                    if is_sel {
                                        theme.accent
                                    } else if hovered {
                                        theme.border_strong
                                    } else {
                                        theme.border
                                    },
                                ),
                                StrokeKind::Inside,
                            );
                            let num_rect = Rect::from_min_size(
                                pos2(from_start(rect, rtl, 36.0), rect.center().y - 12.0),
                                vec2(28.0, 24.0),
                            );
                            p.rect_filled(
                                num_rect,
                                CornerRadius::same(8),
                                if is_sel {
                                    with_alpha(theme.icon_on_accent, 44)
                                } else {
                                    theme.field
                                },
                            );
                            p.text(
                                num_rect.center(),
                                Align2::CENTER_CENTER,
                                num_ltr(surah),
                                theme::mono(11.0),
                                if is_sel {
                                    theme.icon_on_accent
                                } else {
                                    theme.text_secondary
                                },
                            );
                            let sname = widgets::elide(
                                p,
                                &surah_display_name(surah),
                                theme::ui_semibold(13.0),
                                (tile_w - 50.0).max(40.0),
                            );
                            p.text(
                                pos2(from_start(rect, rtl, 42.0), rect.center().y - 7.5),
                                start_align(rtl),
                                sname,
                                theme::ui_semibold(13.0),
                                if is_sel {
                                    theme.icon_on_accent
                                } else {
                                    theme.text
                                },
                            );
                            if let Some(m) = smeta {
                                let rev = if m.revelation == "makki" {
                                    i18n::t("revelation.makki")
                                } else {
                                    i18n::t("revelation.madani")
                                };
                                let sub = i18n::t_args(
                                    "listen.surah_tile_sub",
                                    &[("rev", rev), ("n", &num(m.ayah_count))],
                                );
                                p.text(
                                    pos2(from_start(rect, rtl, 42.0), rect.center().y + 9.0),
                                    start_align(rtl),
                                    sub,
                                    theme::ui(10.0),
                                    if is_sel {
                                        with_alpha(theme.icon_on_accent, 215)
                                    } else {
                                        theme.text_muted
                                    },
                                );
                            }
                            if resp.clicked() {
                                picked = Some(surah);
                            }
                        }
                    }
                    if let Some(surah) = picked {
                        app.selected_surah = surah;
                        app.animate_content();
                        ui.ctx().data_mut(|d| d.insert_temp(picker_id, false));
                    }
                }
            });
    }
    ui.add_space(16.0);
    let chip = listen_riwayah_filter_bar(ui, theme, reduced);
    ui.add_space(10.0);
    let list: Vec<Reciter> = all_reciters(app)
        .into_iter()
        .filter(|reciter| reciter.supports_surah(selected))
        .filter(|reciter| riwayah_chip_matches(app, reciter, chip))
        .filter(|reciter| {
            if app.filter_favorite && !app.is_reciter_favorite(reciter) {
                return false;
            }
            if let Some(cat) = &app.cat_filter
                && !app.reciter_matches_category(reciter, cat)
            {
                return false;
            }
            if app.filter_downloaded
                && !app
                    .download_entry(&reciter.id, selected)
                    .is_some_and(|d| d.status == DownloadStatus::Completed)
            {
                return false;
            }
            if !query.is_empty()
                && !reciter_matches_query(reciter, &query)
                && !surah_matches(selected, &query)
            {
                return false;
            }
            duration_matches(app, &reciter.id, selected, app.filter_duration)
        })
        .collect();
    ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let title = i18n::t_args(
            "listen.reciters_of_surah",
            &[("surah", &surah_display_name(selected))],
        );
        ui.label(
            RichText::new(title)
                .font(theme::ui_semibold(15.0))
                .color(theme.text),
        );
        if !list.is_empty() {
            ui.label(
                RichText::new(format!("({})", num_ltr(list.len())))
                    .font(theme::mono(11.5))
                    .color(theme.text_muted),
            );
        }
    });
    ui.add_space(10.0);
    if list.is_empty() {
        empty_state(
            ui,
            theme,
            "user",
            i18n::t("listen.no_reciters_for_surah"),
            i18n::t("listen.no_reciters_for_surah_hint"),
        );
        return;
    }
    let visible = ui.clip_rect().expand(140.0);
    let cols = if width >= 1080.0 {
        3
    } else if width >= 760.0 {
        2
    } else {
        1
    };
    if cols == 1 {
        for reciter in &list {
            let row_top = ui.cursor().top();
            if row_top + 66.0 < visible.top() || row_top > visible.bottom() {
                ui.allocate_space(vec2(width, 66.0));
            } else {
                reciter_card(app, ui, theme, reduced, reciter, width, Some(selected));
            }
            ui.add_space(6.0);
        }
    } else {
        let gap = 10.0;
        let card_w = (width - gap * (cols as f32 - 1.0)) / cols as f32;
        for chunk in list.chunks(cols) {
            let row_top = ui.cursor().top();
            if row_top + 66.0 < visible.top() || row_top > visible.bottom() {
                ui.allocate_space(vec2(width, 66.0));
            } else {
                ui.with_layout(widgets::dir_row_layout(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for reciter in chunk {
                        reciter_card(app, ui, theme, reduced, reciter, card_w, Some(selected));
                    }
                });
            }
            ui.add_space(8.0);
        }
    }
}

// ---------------------------------------------------------------------------
// Favorites tab
// ---------------------------------------------------------------------------

