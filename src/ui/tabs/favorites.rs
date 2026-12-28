fn favorites_tab(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool, width: f32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if let Some(sub) = widgets::segmented(
            ui,
            theme,
            &[
                (i18n::t("favorites.reciters"), FavSub::Reciters),
                (i18n::t("favorites.surahs"), FavSub::Surahs),
            ],
            app.fav_sub,
            34.0,
            12.5,
            Some(276.0),
            reduced,
        ) {
            if app.fav_sub != sub {
                app.animate_content();
                app.trigger_filter_skeleton();
            }
            app.fav_sub = sub;
        }
    });
    ui.add_space(10.0);
    // Shared compact single-row filter & sort toolbar for Favorites.
    let sub_key = match app.fav_sub {
        FavSub::Reciters => "reciters",
        FavSub::Surahs => "surahs",
    };
    let riwayah_id = Id::unique(("fav-riwayah-chip", sub_key));
    let sort_id = Id::unique(("fav-sort-mode", sub_key));
    let mut riwayah_chip: u8 = ui.ctx().data(|d| d.get_temp(riwayah_id).unwrap_or(0));
    let mut sort_mode: u8 = ui.ctx().data(|d| d.get_temp(sort_id).unwrap_or(0));
    // 0 = Recent, 1 = Most Listened, 2 = Alphabetical
    let rtl = i18n::is_rtl();
    Frame::new()
        .fill(with_alpha(theme.panel, 175))
        .stroke(Stroke::new(1.0, theme.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_min_width(width - 22.0);
            ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
                // Start side: compact Riwayah filter pills
                ui.spacing_mut().item_spacing.x = 4.0;
                let riwayah_chips: [(&str, u8); 6] = [
                    (i18n::t("filter.all"), 0),
                    (i18n::t("riwayah.hafs"), 1),
                    (i18n::t("riwayah.warsh"), 2),
                    (i18n::t("riwayah.qalon"), 3),
                    (i18n::t("riwayah.shubah"), 4),
                    (i18n::t("riwayah.douri"), 5),
                ];
                for (label, value) in riwayah_chips {
                    let active = riwayah_chip == value;
                    let btn = widgets::Btn::label(label)
                        .height(26.0)
                        .font_size(11.5)
                        .kind(if active {
                            widgets::BtnKind::Accent
                        } else {
                            widgets::BtnKind::Ghost
                        });
                    if btn.show(ui, theme, reduced).clicked() && riwayah_chip != value {
                        riwayah_chip = value;
                        ui.ctx().data_mut(|d| d.insert_temp(riwayah_id, riwayah_chip));
                        app.trigger_filter_skeleton();
                    }
                }
                // End side: sleek compact sort segmented control
                let end_layout = if rtl {
                    Layout::left_to_right(Align::Center)
                } else {
                    Layout::right_to_left(Align::Center)
                };
                ui.with_layout(end_layout, |ui| {
                    let sort_items: [(&str, u8); 3] = if rtl {
                        [("الأحدث", 0), ("الأكثر", 1), ("أبجدي", 2)]
                    } else {
                        [("Recent", 0), ("Most", 1), ("A–Z", 2)]
                    };
                    if let Some(next_sort) = widgets::segmented(
                        ui,
                        theme,
                        &sort_items,
                        sort_mode,
                        26.0,
                        11.5,
                        Some(210.0),
                        reduced,
                    ) {
                        if sort_mode != next_sort {
                            sort_mode = next_sort;
                            ui.ctx().data_mut(|d| d.insert_temp(sort_id, sort_mode));
                            app.trigger_filter_skeleton();
                        }
                    }
                });
            });
        });
    ui.add_space(10.0);

    if app.filter_skeleton_active(ui.ctx()) {
        paint_filter_skeleton(ui, theme, width, 1, 4, 66.0);
        return;
    }

    let query = normalize(&app.search);
    match app.fav_sub {
        FavSub::Reciters => {
            let favs = app.settings.reciter_favorites.clone();
            let mut list: Vec<Reciter> = all_reciters(app)
                .into_iter()
                .filter(|reciter| favs.contains(&reciter.id))
                .filter(|reciter| riwayah_chip == 0 || riwayah_chip_matches(app, reciter, riwayah_chip))
                .filter(|reciter| {
                    if let Some(cat) = &app.cat_filter
                        && !app.reciter_matches_category(reciter, cat)
                    {
                        return false;
                    }
                    query.is_empty()
                        || reciter_matches_query(reciter, &query)
                        || reciter.surahs.iter().any(|&s| surah_matches(s, &query))
                })
                .collect();
            match sort_mode {
                0 => {
                    // Most recent played_at in history for each reciter.
                    list.sort_by(|a, b| {
                        let a_t = app
                            .settings
                            .history
                            .iter()
                            .filter(|h| h.reciter_id == a.id)
                            .map(|h| h.played_at)
                            .max()
                            .unwrap_or(0);
                        let b_t = app
                            .settings
                            .history
                            .iter()
                            .filter(|h| h.reciter_id == b.id)
                            .map(|h| h.played_at)
                            .max()
                            .unwrap_or(0);
                        b_t.cmp(&a_t).then_with(|| a.display_name().cmp(&b.display_name()))
                    });
                }
                1 => {
                    // Most listened count in history for each reciter.
                    list.sort_by(|a, b| {
                        let a_c = app
                            .settings
                            .history
                            .iter()
                            .filter(|h| h.reciter_id == a.id)
                            .count();
                        let b_c = app
                            .settings
                            .history
                            .iter()
                            .filter(|h| h.reciter_id == b.id)
                            .count();
                        b_c.cmp(&a_c).then_with(|| a.display_name().cmp(&b.display_name()))
                    });
                }
                _ => {
                    // Alphabetical by reciter name.
                    list.sort_by(|a, b| a.display_name().cmp(&b.display_name()));
                }
            }
            if list.is_empty() {
                empty_state(
                    ui,
                    theme,
                    "star",
                    i18n::t("favorites.no_reciters"),
                    i18n::t("favorites.no_reciters_hint"),
                );
                return;
            }
            for reciter in &list {
                reciter_card(app, ui, theme, reduced, reciter, width, None);
                ui.add_space(6.0);
            }
        }
        FavSub::Surahs => {
            let favs = app.settings.favorite_surahs.clone();
            let filter_id = Id::unique("fav-surahs-reciter-filter");
            let mut active_filter: Option<String> = ui
                .ctx()
                .data(|d| d.get_temp::<Option<String>>(filter_id).flatten());
            let mut reciters_seen: Vec<(String, String)> = Vec::new();
            for fav in &favs {
                if let Some(reciter) = app.reciter_by_id(&fav.reciter_id)
                    && (riwayah_chip == 0 || riwayah_chip_matches(app, &reciter, riwayah_chip))
                    && !reciters_seen.iter().any(|(id, _)| id == &reciter.id)
                {
                    reciters_seen.push((reciter.id.clone(), reciter.display_name()));
                    if reciters_seen.len() >= 12 {
                        break;
                    }
                }
            }
            if let Some(ref fid) = active_filter
                && !reciters_seen.iter().any(|(id, _)| id == fid)
            {
                active_filter = None;
            }
            if reciters_seen.len() > 1 {
                let f_rtl = i18n::is_rtl();
                let mut f_pills: Vec<(Option<String>, String)> =
                    Vec::with_capacity(reciters_seen.len() + 1);
                f_pills.push((None, i18n::t("filter.all").to_owned()));
                for (rid, rname) in &reciters_seen {
                    f_pills.push((Some(rid.clone()), rname.clone()));
                }
                if f_rtl {
                    f_pills.reverse();
                }
                let mut changed = false;
                ScrollArea::horizontal()
                    .id_salt(("fav-surahs-filter-scroll", f_rtl))
                    .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
                    .show(ui, |ui| {
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            for (rid_opt, label) in f_pills {
                                let is_active = active_filter == rid_opt;
                                if chip(ui, theme, &label, is_active, reduced).clicked() {
                                    active_filter = rid_opt;
                                    changed = true;
                                }
                            }
                        });
                    });
                if changed {
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(filter_id, active_filter.clone()));
                }
                ui.add_space(8.0);
            }
            let mut entries: Vec<(Reciter, u8)> = favs
                .iter()
                .filter_map(|fav| {
                    if let Some(ref fid) = active_filter
                        && &fav.reciter_id != fid
                    {
                        return None;
                    }
                    let reciter = app.reciter_by_id(&fav.reciter_id)?;
                    if riwayah_chip != 0 && !riwayah_chip_matches(app, &reciter, riwayah_chip) {
                        return None;
                    }
                    if !query.is_empty()
                        && !surah_matches(fav.surah, &query)
                        && !reciter_matches_query(&reciter, &query)
                    {
                        return None;
                    }
                    Some((reciter, fav.surah))
                })
                .collect();
            match sort_mode {
                0 => {
                    entries.sort_by(|(ar, a_s), (br, b_s)| {
                        let a_t = app
                            .settings
                            .history
                            .iter()
                            .filter(|h| h.reciter_id == ar.id && h.surah == *a_s)
                            .map(|h| h.played_at)
                            .max()
                            .unwrap_or(0);
                        let b_t = app
                            .settings
                            .history
                            .iter()
                            .filter(|h| h.reciter_id == br.id && h.surah == *b_s)
                            .map(|h| h.played_at)
                            .max()
                            .unwrap_or(0);
                        b_t.cmp(&a_t).then_with(|| a_s.cmp(b_s))
                    });
                }
                1 => {
                    entries.sort_by(|(ar, a_s), (br, b_s)| {
                        let a_c = app
                            .settings
                            .history
                            .iter()
                            .filter(|h| h.reciter_id == ar.id && h.surah == *a_s)
                            .count();
                        let b_c = app
                            .settings
                            .history
                            .iter()
                            .filter(|h| h.reciter_id == br.id && h.surah == *b_s)
                            .count();
                        b_c.cmp(&a_c).then_with(|| a_s.cmp(b_s))
                    });
                }
                _ => {
                    entries.sort_by(|(ar, a_s), (br, b_s)| {
                        surah_display_name(*a_s)
                            .cmp(&surah_display_name(*b_s))
                            .then_with(|| ar.display_name().cmp(&br.display_name()))
                    });
                }
            }
            if entries.is_empty() {
                empty_state(
                    ui,
                    theme,
                    "heart",
                    i18n::t("favorites.no_surahs"),
                    i18n::t("favorites.no_surahs_hint"),
                );
                return;
            }
            for (reciter, surah) in &entries {
                favorite_surah_row(app, ui, theme, reduced, reciter, *surah, width);
                ui.add_space(5.0);
            }
        }
    }
}

fn favorite_surah_row(
    app: &mut App,
    ui: &mut Ui,
    theme: &Theme,
    reduced: bool,
    reciter: &Reciter,
    surah: u8,
    width: f32,
) {
    let height = 58.0;
    let active = app.active_matches(&reciter.id, surah);
    let (rect, resp) = row_shell(ui, theme, width, height, active, reduced);
    let rtl = i18n::is_rtl();
    {
        let p = ui.painter();
        let text_x = from_start(rect, rtl, 14.0);
        p.text(
            pos2(text_x, rect.center().y - 9.0),
            start_align(rtl),
            surah_display_name(surah),
            theme::ui_medium(14.5),
            theme.text,
        );
        p.text(
            pos2(text_x, rect.center().y + 11.0),
            start_align(rtl),
            reciter.display_name(),
            theme::ui(11.5),
            theme.text_muted,
        );
        icons::paint(
            p,
            pos2(from_end(rect, rtl, 24.0), rect.center().y),
            if active && app.play_state.is_playing() {
                "audio-lines"
            } else {
                "play"
            },
            15.0,
            theme.accent_text,
        );
    }
    let play_now = resp.clicked();
    let mut remove = false;
    let mut add_to_playlist = false;
    {
        let inner_x = if rtl {
            rect.left() + 46.0
        } else {
            rect.right() - 122.0
        };
        let inner = Rect::from_min_size(
            pos2(inner_x, rect.top() + 6.0),
            vec2(76.0, rect.height() - 12.0),
        );
        ui.scope_builder(
            UiBuilder::new().max_rect(inner).layout(authored_row()),
            |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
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
                    .active(true)
                    .size(32.0, 36.0)
                    .tooltip(i18n::t("common.remove_from_favorites"))
                    .show(ui, theme, reduced)
                    .clicked()
                {
                    remove = true;
                }
            },
        );
    }
    if add_to_playlist {
        app.add_to_playlist_key = Some(format!("{}:{}", reciter.id, surah));
        return;
    }
    if remove {
        app.toggle_favorite_surah(reciter, surah);
    }
    if play_now {
        app.play_track(&reciter.id, surah);
    }
}

// ---------------------------------------------------------------------------
// Playlists tab
// ---------------------------------------------------------------------------

