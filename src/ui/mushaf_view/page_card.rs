fn normalized_rect(img_rect: Rect, rect: [f32; 4]) -> Rect {
    let [x0, y0, x1, y1] = rect;
    Rect::from_min_max(
        pos2(
            img_rect.left() + x0 * img_rect.width(),
            img_rect.top() + y0 * img_rect.height(),
        ),
        pos2(
            img_rect.left() + x1 * img_rect.width(),
            img_rect.top() + y1 * img_rect.height(),
        ),
    )
}

#[allow(clippy::too_many_arguments)]
fn page_card(
    app: &mut App,
    ui: &mut Ui,
    theme: &Theme,
    current_page: u16,
    page_surah: u8,
    page_juz: u8,
    card_w: f32,
    target_w: f32,
    target_h: f32,
    focus: bool,
    reduced: bool,
    actions: &mut Actions,
) {
    let palette = theme.mushaf_palette(app.mushaf_theme);
    let (page_bg, page_ink, page_border) = (palette.background, palette.ink, palette.border);
    let is_dark_page = app.mushaf_theme != 1;
    let tajweed_tex = if app.tajweed_enabled {
        app.tajweed.page_texture(current_page, page_ink, is_dark_page)
    } else {
        None
    };
    let tajweed_loading = app.tajweed_enabled && app.tajweed.is_page_loading(current_page);
    let using_tajweed = tajweed_tex.is_some();
    let page_tex = tajweed_tex.or_else(|| app.quran_svg.page_texture(current_page));
    if tajweed_loading {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(120));
    }
    let page_failed = app.quran_svg.has_page_failed(current_page);
    let page_err = app.quran_svg.page_error(current_page).map(str::to_owned);
    let selected_ayah = app.selected_tafsir_ayah;
    let playing_ayah = app
        .active
        .as_ref()
        .map(|active| (active.surah, active.queue.current()));
    let mut hover_card_target: Option<((u8, u16), Option<PageWord>, Rect)> = None;

    Frame::new()
        .fill(page_bg)
        .stroke(Stroke::new(1.0, page_border))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::symmetric(14, 14))
        .show(ui, |ui| {
            let inner_w = (card_w - 28.0).max(200.0);
            ui.set_width(inner_w);
            ui.vertical_centered(|ui| {
                if let Some(tex) = page_tex {
                    let (img_rect, resp) = ui
                        .allocate_exact_size(vec2(target_w.min(inner_w), target_h), Sense::click());
                    let hover_uv = resp.hover_pos().map(|pos| {
                        (
                            ((pos.x - img_rect.left()) / img_rect.width()).clamp(0.0, 1.0),
                            ((pos.y - img_rect.top()) / img_rect.height()).clamp(0.0, 1.0),
                        )
                    });
                    let hovered_word: Option<PageWord> = hover_uv.and_then(|(u, v)| {
                        app.quran_svg
                            .page_words(current_page)
                            .and_then(|words| words.word_at(u, v))
                            .cloned()
                    });
                    let hovered_ayah: Option<(u8, u16)> = hovered_word
                        .as_ref()
                        .map(|word| (word.surah, word.ayah))
                        .or_else(|| {
                            hover_uv.and_then(|(u, v)| {
                                app.quran_svg.ayah_at_normalized(current_page, u, v)
                            })
                        });

                    let clicked = resp.clicked();
                    let click_pos = resp.interact_pointer_pos();

                    if ui.is_rect_visible(img_rect) {
                        let painter = ui.painter();
                        let hitboxes = app.quran_svg.page_ayah_hitboxes(current_page);
                        // Paint smooth merged per-line pill highlights for hovered
                        // and selected ayahs (subtle accent tint). The active playing
                        // ayah is recolored directly on the glyph mask below (gold ink,
                        // with no background fill or border).
                        if let Some((hs, ha)) = hovered_ayah
                            && Some((hs, ha)) != playing_ayah
                            && Some((hs, ha)) != selected_ayah
                        {
                            for r in merged_ayah_line_rects(hitboxes, hs, ha, img_rect) {
                                painter.rect_filled(
                                    r,
                                    CornerRadius::same(7),
                                    with_alpha(theme.accent, 22),
                                );
                            }
                        }
                        if let Some((ss, sa)) = selected_ayah
                            && Some((ss, sa)) != playing_ayah
                        {
                            for r in merged_ayah_line_rects(hitboxes, ss, sa, img_rect) {
                                painter.rect_filled(
                                    r,
                                    CornerRadius::same(7),
                                    with_alpha(theme.accent, 36),
                                );
                            }
                        }
                        // Highlight the exact word under the pointer from the
                        // bundled by-page word boxes.
                        if let Some(word) = &hovered_word {
                            let rect = normalized_rect(img_rect, word.rect).expand2(vec2(2.5, 1.5));
                            painter.rect_filled(
                                rect,
                                CornerRadius::same(6),
                                with_alpha(theme.accent, 52),
                            );
                            painter.rect_stroke(
                                rect,
                                CornerRadius::same(6),
                                Stroke::new(1.0, with_alpha(theme.accent, 150)),
                                StrokeKind::Inside,
                            );
                        }
                        // Gather active playing ayah rects on this page (if any).
                        let mut active_rects: Vec<Rect> = Vec::new();
                        if let Some((ps, pa)) = playing_ayah {
                            let line_rects = merged_ayah_line_rects(hitboxes, ps, pa, img_rect);
                            if let (Some(first), Some(last)) = (line_rects.first(), line_rects.last()) {
                                let center_y = (first.top() + last.bottom()) * 0.5;
                                ui.ctx().data_mut(|d| {
                                    d.insert_temp(Id::unique("mushaf-active-ayah-y"), center_y);
                                });
                            }
                            if let Some(words) = app.quran_svg.page_words(current_page) {
                                for word in
                                    words.words.iter().filter(|w| w.surah == ps && w.ayah == pa)
                                {
                                    let r = normalized_rect(img_rect, word.rect)
                                        .expand2(vec2(1.0, 1.0))
                                        .intersect(img_rect);
                                    if r.is_positive() {
                                        active_rects.push(r);
                                    }
                                }
                            }
                            if active_rects.is_empty() {
                                active_rects = line_rects
                                    .into_iter()
                                    .map(|r| r.intersect(img_rect))
                                    .filter(|r| r.is_positive())
                                    .collect();
                            }
                        }

                        // In Tajweed mode, use Focus Dimming so Tajweed colors stay 100% pure
                        // instead of being multiplied by gold. Only dim when the playing ayah
                        // is actually visible on the current page.
                        let focus_dim = using_tajweed && !active_rects.is_empty();
                        let paint_tint = if using_tajweed {
                            if focus_dim {
                                with_alpha(Color32::WHITE, 108)
                            } else {
                                Color32::WHITE
                            }
                        } else {
                            page_ink
                        };
                        painter.image(tex, img_rect, full_uv(), paint_tint);

                        // Highlight active playing ayah:
                        // - Tajweed ON: erase the dimmed copy underneath & redraw at full pure color.
                        // - Tajweed OFF: keep classic gold glyph tint.
                        if !active_rects.is_empty() {
                            let iw = img_rect.width().max(1.0);
                            let ih = img_rect.height().max(1.0);
                            let active_tint = if focus_dim {
                                Color32::WHITE
                            } else {
                                theme.accent_text
                            };
                            if focus_dim {
                                for &r in &active_rects {
                                    painter.rect_filled(r, CornerRadius::ZERO, page_bg);
                                }
                            }
                            for r in active_rects {
                                let uv = Rect::from_min_max(
                                    pos2(
                                        (r.left() - img_rect.left()) / iw,
                                        (r.top() - img_rect.top()) / ih,
                                    ),
                                    pos2(
                                        (r.right() - img_rect.left()) / iw,
                                        (r.bottom() - img_rect.top()) / ih,
                                    ),
                                );
                                painter.image(tex, r, uv, active_tint);
                            }
                        }
                    }

                    if let Some((hs, ha)) = hovered_ayah {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        let anchor = if let Some(word) = &hovered_word {
                            normalized_rect(img_rect, word.rect)
                        } else if let Some(pos) = resp.hover_pos() {
                            Rect::from_center_size(pos, vec2(18.0, 18.0))
                        } else {
                            img_rect
                        };
                        hover_card_target = Some(((hs, ha), hovered_word.clone(), anchor));
                    }

                    if clicked {
                        if let Some(pos) = click_pos {
                            let u = ((pos.x - img_rect.left()) / img_rect.width()).clamp(0.0, 1.0);
                            let v = ((pos.y - img_rect.top()) / img_rect.height()).clamp(0.0, 1.0);
                            let word_hit = app
                                .quran_svg
                                .page_words(current_page)
                                .and_then(|words| words.word_at(u, v))
                                .map(|word| (word.surah, word.ayah));
                            if let Some(hit) = word_hit
                                .or_else(|| app.quran_svg.ayah_at_normalized(current_page, u, v))
                            {
                                actions.clicked_ayah = Some(hit);
                            } else if focus {
                                actions.page_tapped = true;
                            }
                        } else if focus {
                            actions.page_tapped = true;
                        }
                    }
                } else if page_failed {
                    ui.add_space(12.0);
                    let err_msg = page_err
                        .as_deref()
                        .unwrap_or_else(|| i18n::t("mushaf.page_load_failed"));
                    ui.label(
                        RichText::new(err_msg)
                            .font(theme::ui(12.0))
                            .color(theme.error),
                    );
                    ui.add_space(8.0);
                    if widgets::Btn::label(i18n::t("common.retry"))
                        .with_icon("refresh-cw")
                        .accent()
                        .height(30.0)
                        .show(ui, theme, reduced)
                        .clicked()
                    {
                        actions.retry_page = true;
                    }
                    ui.add_space(12.0);
                } else {
                    pending_art(
                        ui,
                        theme,
                        i18n::t("mushaf.page_preparing"),
                        reduced,
                        target_h.min(420.0),
                        inner_w,
                    );
                }

                // Mushaf page footer inside the frame.
                ui.add_space(8.0);
                let rtl = i18n::is_rtl();
                let footer_meta = surah_display_name(page_surah);
                let (foot_rect, _) = ui.allocate_exact_size(vec2(inner_w, 18.0), Sense::hover());
                if ui.is_rect_visible(foot_rect) {
                    let painter = ui.painter();
                    let muted_ink = with_alpha(page_ink, 150);
                    let surah_footer =
                        i18n::t_args("mushaf.footer_surah", &[("surah", &footer_meta)]);
                    painter.text(
                        pos2(from_start(foot_rect, rtl, 6.0), foot_rect.center().y),
                        start_align(rtl),
                        surah_footer,
                        theme::ui_medium(11.0),
                        muted_ink,
                    );
                    let page_footer = i18n::t_args(
                        "mushaf.footer_page",
                        &[
                            ("page", &num(current_page)),
                            ("total", &num(TOTAL_MUSHAF_PAGES)),
                        ],
                    );
                    painter.text(
                        foot_rect.center(),
                        Align2::CENTER_CENTER,
                        page_footer,
                        theme::mono(11.0),
                        muted_ink,
                    );
                    let juz_footer = i18n::t_args("common.juz_n", &[("n", &num(page_juz))]);
                    painter.text(
                        pos2(from_end(foot_rect, rtl, 6.0), foot_rect.center().y),
                        end_align(rtl),
                        juz_footer,
                        theme::ui(11.0),
                        muted_ink,
                    );
                }
            });
        });

    if let Some(((hs, ha), hovered_word, anchor)) = hover_card_target {
        maybe_fetch_hover_tafsir(app, ui.ctx(), hs, ha);
        let entry = app.ayah_tafsirs.get(&(hs, ha));
        word_hover_card(
            ui,
            theme,
            hs,
            ha,
            hovered_word.as_ref(),
            entry,
            anchor,
            focus,
        );
    }
}

// ---------------------------------------------------------------------------
// Word hover meaning card
// ---------------------------------------------------------------------------

