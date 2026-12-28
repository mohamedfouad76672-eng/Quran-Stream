fn format_playlist_meta(app: &App, playlist: &Playlist) -> String {
    let count = playlist.tracks.len();
    let total = app.playlist_total_ms(playlist);
    i18n::t_args(
        "playlist.meta",
        &[("n", &num(count)), ("time", &format_time(total))],
    )
}

fn playlists_tab(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool, width: f32) {
    let selected_id = app.selected_playlist;
    let selected =
        selected_id.and_then(|id| app.settings.playlists.iter().find(|p| p.id == id).cloned());
    if let Some(playlist) = selected {
        playlist_detail(app, ui, theme, reduced, &playlist, width);
        return;
    }
    if app.selected_playlist.is_some() {
        app.selected_playlist = None;
    }

    // Create playlist row.
    ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
        let create_clicked = widgets::Btn::label(i18n::t("playlist.create"))
            .with_icon("plus")
            .accent()
            .height(36.0)
            .font_size(12.5)
            .show(ui, theme, reduced)
            .clicked();
        let edit = ui.add(
            TextEdit::singleline(&mut app.new_playlist_name)
                .hint_text(i18n::t("playlist.new_hint"))
                .font(theme::ui(13.0))
                .desired_width(260.0)
                .align(if i18n::is_rtl() {
                    Align2::RIGHT_CENTER
                } else {
                    Align2::LEFT_CENTER
                })
                .margin(Margin::symmetric(10, 8)),
        );
        let submitted = edit.lost_focus() && ui.input(|i| i.key_pressed(eframe::egui::Key::Enter));
        if create_clicked || submitted {
            let name = app.new_playlist_name.trim().to_owned();
            if let Some(id) = app.create_playlist(&name) {
                app.new_playlist_name.clear();
                app.selected_playlist = Some(id);
            } else {
                app.push_toast(i18n::t("playlist.name_required"));
            }
        }
    });
    ui.add_space(14.0);

    let playlists = app.settings.playlists.clone();
    if playlists.is_empty() {
        empty_state(
            ui,
            theme,
            "list-music",
            i18n::t("playlist.empty"),
            i18n::t("playlist.empty_hint"),
        );
        return;
    }
    // Filter by search (playlist name or any track name).
    let query = normalize(&app.search);
    let visible: Vec<Playlist> = playlists
        .into_iter()
        .filter(|playlist| {
            query.is_empty()
                || normalize(&playlist.name).contains(&query)
                || playlist.tracks.iter().any(|t| {
                    surah_matches(t.surah, &query)
                        || app
                            .reciter_by_id(&t.reciter_id)
                            .is_some_and(|r| reciter_matches_query(&r, &query))
                })
        })
        .collect();
    if visible.is_empty() {
        empty_state(
            ui,
            theme,
            "list-music",
            i18n::t("playlist.no_matching"),
            i18n::t("playlist.no_matching_hint"),
        );
        return;
    }
    let rtl = i18n::is_rtl();
    let mut rename_target: Option<u64> = None;
    for playlist in &visible {
        let id = playlist.id;
        let is_renaming = app.rename_playlist == Some(id);
        let (rect, resp) = row_shell(ui, theme, width, 68.0, false, reduced);
        let meta_line = format_playlist_meta(app, playlist);
        {
            let p = ui.painter();
            // Rounded accent tile keeps the playlist rows visually aligned with
            // the rest of the library cards; text starts on a shared 56px grid.
            let tile_center = pos2(from_start(rect, rtl, 30.0), rect.center().y);
            p.circle_filled(tile_center, 17.0, theme.accent_soft);
            icons::paint(p, tile_center, "list-music", 19.0, theme.accent_text);
            let text_start = from_start(rect, rtl, 56.0);
            let title = widgets::elide(
                p,
                &playlist.name,
                theme::ui_medium(14.5),
                (rect.width() - 56.0 - if is_renaming { 230.0 } else { 130.0 }).max(60.0),
            );
            p.text(
                pos2(text_start, rect.center().y - 10.0),
                start_align(rtl),
                title,
                theme::ui_medium(14.5),
                theme.text,
            );
            p.text(
                pos2(text_start, rect.center().y + 11.0),
                start_align(rtl),
                meta_line,
                theme::ui(11.0),
                theme.text_muted,
            );
        }
        let open = resp.clicked() && !is_renaming;
        let mut play_seq = false;
        let mut play_shuf = false;
        let mut delete = false;
        let mut toggle_rename = false;
        left_tools(ui, rect, if is_renaming { 226.0 } else { 124.0 }, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if is_renaming {
                if widgets::Btn::icon("x")
                    .ghost()
                    .size(28.0, 32.0)
                    .tooltip(i18n::t("playlist.cancel_rename"))
                    .show(ui, theme, reduced)
                    .clicked()
                {
                    toggle_rename = true;
                }
                if widgets::Btn::label(i18n::t("common.save"))
                    .accent()
                    .height(28.0)
                    .font_size(11.5)
                    .show(ui, theme, reduced)
                    .clicked()
                {
                    app.rename_playlist(id, &app.rename_buf.clone());
                    app.rename_playlist = None;
                }
                let edit = ui.add(
                    TextEdit::singleline(&mut app.rename_buf)
                        .font(theme::ui(12.5))
                        .desired_width(128.0)
                        .margin(Margin::symmetric(8, 5)),
                );
                let submit =
                    edit.lost_focus() && ui.input(|i| i.key_pressed(eframe::egui::Key::Enter));
                if submit {
                    app.rename_playlist(id, &app.rename_buf.clone());
                    app.rename_playlist = None;
                }
                return;
            }
            if widgets::Btn::icon("play")
                .ghost()
                .size(30.0, 32.0)
                .tooltip(i18n::t("playlist.play_tip"))
                .show(ui, theme, reduced)
                .clicked()
            {
                play_seq = true;
            }
            if widgets::Btn::icon("shuffle")
                .ghost()
                .size(30.0, 32.0)
                .tooltip(i18n::t("playlist.shuffle_tip"))
                .show(ui, theme, reduced)
                .clicked()
            {
                play_shuf = true;
            }
            if widgets::Btn::icon("pencil")
                .ghost()
                .active(is_renaming)
                .size(30.0, 32.0)
                .tooltip(i18n::t("playlist.rename"))
                .show(ui, theme, reduced)
                .clicked()
            {
                toggle_rename = true;
            }
            if widgets::Btn::icon("trash-2")
                .ghost()
                .size(30.0, 32.0)
                .tooltip(i18n::t("playlist.delete"))
                .show(ui, theme, reduced)
                .clicked()
            {
                delete = true;
            }
        });
        if delete {
            app.delete_playlist(id);
            continue;
        }
        if toggle_rename {
            if is_renaming {
                app.rename_playlist = None;
            } else {
                app.rename_playlist = Some(id);
                app.rename_buf = playlist.name.clone();
            }
        }
        if play_seq || play_shuf {
            let _ = rename_target.take();
            app.play_collection(playlist.tracks.clone(), play_shuf);
            return;
        }
        if open {
            app.selected_playlist = Some(id);
            app.rename_playlist = None;
            return;
        }
        let _ = &mut rename_target;
        ui.add_space(6.0);
    }
}

#[derive(Clone, Copy)]
enum PlaylistAction {
    Play(usize),
    Move(usize, i32),
    Remove(usize),
}

fn playlist_detail(
    app: &mut App,
    ui: &mut Ui,
    theme: &Theme,
    reduced: bool,
    playlist: &Playlist,
    width: f32,
) {
    let id = playlist.id;
    let mut back = false;
    let mut rename = false;
    let mut delete = false;
    ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
        if widgets::Btn::label(i18n::t("playlist.back"))
            .with_icon("chevron-right")
            .ghost()
            .height(30.0)
            .font_size(12.0)
            .show(ui, theme, reduced)
            .clicked()
        {
            back = true;
        }
        if widgets::Btn::icon("trash-2")
            .ghost()
            .size(32.0, 32.0)
            .tooltip(i18n::t("playlist.delete"))
            .show(ui, theme, reduced)
            .clicked()
        {
            delete = true;
        }
        if widgets::Btn::label(i18n::t("playlist.rename"))
            .with_icon("pencil")
            .ghost()
            .height(30.0)
            .font_size(12.0)
            .show(ui, theme, reduced)
            .clicked()
        {
            rename = !rename;
        }
    });
    if back {
        app.selected_playlist = None;
        app.rename_playlist = None;
        return;
    }
    if delete {
        app.delete_playlist(id);
        return;
    }
    ui.add_space(8.0);
    ui.label(
        RichText::new(&playlist.name)
            .font(theme::ui_semibold(24.0))
            .color(theme.text),
    );
    ui.add_space(2.0);
    ui.label(
        RichText::new(format_playlist_meta(app, playlist))
            .font(theme::ui(12.0))
            .color(theme.text_muted),
    );
    if app.rename_playlist == Some(id) || rename {
        app.rename_playlist = Some(id);
        ui.add_space(8.0);
        ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
            if widgets::Btn::label(i18n::t("playlist.save_name"))
                .accent()
                .height(32.0)
                .font_size(12.0)
                .show(ui, theme, reduced)
                .clicked()
            {
                app.rename_playlist(id, &app.rename_buf.clone());
                app.rename_playlist = None;
            }
            ui.add(
                TextEdit::singleline(&mut app.rename_buf)
                    .font(theme::ui(13.0))
                    .desired_width(240.0)
                    .margin(Margin::symmetric(10, 7)),
            );
        });
    }
    ui.add_space(10.0);

    let mut play_seq = false;
    let mut play_shuf = false;
    ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
        if widgets::Btn::label(i18n::t("common.play"))
            .with_icon("play")
            .accent()
            .height(34.0)
            .font_size(12.5)
            .show(ui, theme, reduced)
            .clicked()
        {
            play_seq = true;
        }
        if widgets::Btn::label(i18n::t("common.shuffle"))
            .with_icon("shuffle")
            .surface()
            .height(34.0)
            .font_size(12.5)
            .show(ui, theme, reduced)
            .clicked()
        {
            play_shuf = true;
        }
    });
    ui.add_space(12.0);

    if playlist.tracks.is_empty() {
        empty_state(
            ui,
            theme,
            "list-plus",
            i18n::t("playlist.detail_empty"),
            i18n::t("playlist.detail_empty_hint"),
        );
        return;
    }
    if play_seq || play_shuf {
        app.play_collection(playlist.tracks.clone(), play_shuf);
        return;
    }

    let rtl = i18n::is_rtl();
    let mut actions: Vec<PlaylistAction> = Vec::new();
    for (index, track) in playlist.tracks.iter().enumerate() {
        let Some(reciter) = app.reciter_by_id(&track.reciter_id) else {
            continue;
        };
        let height = 58.0;
        let active = app.active_matches(&track.reciter_id, track.surah);
        let (rect, resp) = row_shell(ui, theme, width, height, active, reduced);
        let duration = app.track_duration_ms(&track.reciter_id, track.surah);
        {
            let p = ui.painter();
            let badge = pos2(from_start(rect, rtl, 24.0), rect.center().y);
            p.circle_filled(badge, 13.0, if active { theme.accent } else { theme.field });
            p.text(
                badge,
                Align2::CENTER_CENTER,
                num_ltr(index + 1),
                theme::ui_medium(11.0),
                if active {
                    theme.icon_on_accent
                } else {
                    theme.text_secondary
                },
            );
            let text_start = from_start(rect, rtl, 48.0);
            p.text(
                pos2(text_start, rect.center().y - 9.0),
                start_align(rtl),
                surah_display_name(track.surah),
                theme::ui_medium(14.0),
                theme.text,
            );
            p.text(
                pos2(text_start, rect.center().y + 10.0),
                start_align(rtl),
                format!("{} · {}", reciter.display_name(), format_time(duration)),
                theme::ui(11.0),
                theme.text_muted,
            );
        }
        if resp.clicked() {
            actions.push(PlaylistAction::Play(index));
        }
        left_tools(ui, rect, 122.0, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if widgets::Btn::icon("play")
                .ghost()
                .size(28.0, 32.0)
                .tooltip(i18n::t("playlist.play_from_here"))
                .show(ui, theme, reduced)
                .clicked()
            {
                actions.push(PlaylistAction::Play(index));
            }
            if widgets::Btn::icon("chevron-down")
                .ghost()
                .size(28.0, 32.0)
                .tooltip(i18n::t("playlist.move_down"))
                .show(ui, theme, reduced)
                .clicked()
            {
                actions.push(PlaylistAction::Move(index, 1));
            }
            if widgets::Btn::icon("chevron-up")
                .ghost()
                .size(28.0, 32.0)
                .tooltip(i18n::t("playlist.move_up"))
                .show(ui, theme, reduced)
                .clicked()
            {
                actions.push(PlaylistAction::Move(index, -1));
            }
            if widgets::Btn::icon("x")
                .ghost()
                .size(28.0, 32.0)
                .tooltip(i18n::t("playlist.remove_track"))
                .show(ui, theme, reduced)
                .clicked()
            {
                actions.push(PlaylistAction::Remove(index));
            }
        });
        ui.add_space(5.0);
    }
    for action in actions {
        match action {
            PlaylistAction::Play(index) => {
                let mut rest: Vec<TrackRef> = playlist.tracks.iter().skip(index).cloned().collect();
                if rest.is_empty() {
                    continue;
                }
                let first = rest.remove(0);
                app.play_track_with_queue(&first.reciter_id, first.surah, rest);
                return;
            }
            PlaylistAction::Move(index, delta) => app.move_playlist_track(id, index, delta),
            PlaylistAction::Remove(index) => app.remove_from_playlist(id, index),
        }
    }
}

// ---------------------------------------------------------------------------
// History tab
// ---------------------------------------------------------------------------

