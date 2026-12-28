fn fnv1a_terms_sig(terms: &[String], is_dark: bool) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for term in terms {
        for b in term.bytes() {
            hash ^= b as u64;
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        hash ^= 0xFF;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash ^ u64::from(is_dark)
}

fn paint_tex_centered(
    painter: &eframe::egui::Painter,
    tex: &eframe::egui::TextureHandle,
    area: Rect,
    alpha: u8,
) {
    if alpha == 0 {
        return;
    }
    let tex_size = tex.resolution_vec2();
    if tex_size.x <= 0.0 || tex_size.y <= 0.0 {
        return;
    }
    let fit = (area.width() / tex_size.x).min(area.height() / tex_size.y);
    let draw_w = (tex_size.x * fit).clamp(80.0, area.width());
    let draw_h = (tex_size.y * fit).clamp(32.0, area.height());
    let rect = Rect::from_center_size(area.center(), vec2(draw_w, draw_h));
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    painter.image(tex.id(), rect, uv, Color32::from_white_alpha(alpha));
}

pub fn show_active_ayah_slide_sized(
    app: &mut App,
    ui: &mut Ui,
    theme: &Theme,
    reduced: bool,
    width: f32,
    override_slide_h: Option<f32>,
    override_meanings_h: Option<f32>,
) {
    let Some((surah, ayah, reciter_name)) = app
        .active
        .as_ref()
        .map(|a| (a.surah, a.queue.current(), a.reciter.display_name()))
    else {
        return;
    };

    // Preload 10 before & 10 after on a new surah/jump, and next 5 on every new ayah.
    app.preload_ayah_meanings_window(surah, ayah);

    let now = ui.input(|i| i.time);
    let anim_id = eframe::egui::Id::unique("listen-ayah-slide-anim-v6");
    let mut state: AyahSlideAnimState = ui.ctx().data(|d| d.get_temp(anim_id)).unwrap_or(
        AyahSlideAnimState {
            cur_surah: 0,
            cur_ayah: 0,
            cur_edition: crate::mushaf_data::MushafEdition::Hafs,
            cur_q_w: 0,
            cur_q_h: 0,
            cur_terms_sig: 0,
            cur_tex: None,
            cur_tajweed_tex: None,
            prev_tex: None,
            waiting_tajweed: false,
            changed_at: now - 10.0,
            pending_target: None,
            pending_since: now,
        },
    );

    // Sync sequential ayah transitions with the audio output buffer (~180 ms) so the
    // fade in/out happens right as the previous ayah finishes instead of ahead of it.
    let is_initial = state.cur_surah == 0 || state.cur_ayah == 0;
    let is_sequential_next = state.cur_surah == surah
        && ayah == state.cur_ayah.saturating_add(1);
    let (display_surah, display_ayah) = if !reduced && !is_initial && is_sequential_next {
        const AUDIO_SYNC_DELAY: f64 = 0.18;
        if state.pending_target != Some((surah, ayah)) {
            state.pending_target = Some((surah, ayah));
            state.pending_since = now;
            ui.ctx().request_repaint();
            (state.cur_surah, state.cur_ayah)
        } else if now - state.pending_since < AUDIO_SYNC_DELAY {
            ui.ctx().request_repaint();
            (state.cur_surah, state.cur_ayah)
        } else {
            state.pending_target = None;
            (surah, ayah)
        }
    } else {
        state.pending_target = None;
        (surah, ayah)
    };

    let lookup_edition = crate::mushaf_data::MushafEdition::from_riwayah(
        app.active.as_ref().and_then(|a| a.reciter.riwayah.as_deref()),
    );
    let kufan_ayah = crate::ayah_map::edition_to_kufan(lookup_edition, display_surah, display_ayah);
    if kufan_ayah != display_ayah {
        app.preload_ayah_meanings_window(display_surah, kufan_ayah);
    }
    let gharib_entries: Vec<(String, String)> = match app.ayah_tafsirs.get(&(display_surah, kufan_ayah)) {
        Some(crate::app::AyahTafsirEntry::Ready(bundle)) => bundle
            .word_meanings
            .as_deref()
            .map(crate::quran_svg::parse_gharib_entries)
            .unwrap_or_default()
            .into_iter()
            .map(|(t, m)| (arabic::clean(&t), arabic::clean(&m)))
            .filter(|(t, m)| !t.is_empty() && !m.is_empty())
            .collect(),
        _ => Vec::new(),
    };
    let highlight_terms: Vec<String> = gharib_entries.iter().map(|(t, _)| t.clone()).collect();
    let is_dark = theme.kind == theme::ThemeKind::Dark;
    let terms_sig = fnv1a_terms_sig(&highlight_terms, is_dark);

    // Follow the active app theme color so meanings and gharib word highlights update dynamically.
    let gold_color = theme.accent_text;

    let card_w = width.max(240.0);
    let inner_w = (card_w - 32.0).max(180.0);
    let slide_area_h: f32 = override_slide_h.unwrap_or(if inner_w >= 960.0 {
        220.0
    } else if inner_w >= 640.0 {
        196.0
    } else {
        172.0
    }).max(140.0);
    let meanings_area_h: f32 = override_meanings_h
        .unwrap_or(if inner_w >= 640.0 { 80.0 } else { 74.0 })
        .max(64.0);

    let q_w = ((inner_w / 40.0).round() as u32) * 40;
    let q_h = ((slide_area_h / 20.0).round() as u32) * 20;
    let px_per_pt = ui.ctx().pixels_per_point();

    // Auto-detect active reciter's Mushaf edition (5 SVG editions: Hafs, Warsh, Qalon, Shubah, Douri).
    let active_raw_riwayah = app
        .active
        .as_ref()
        .and_then(|a| a.reciter.riwayah.as_deref())
        .unwrap_or("")
        .trim()
        .to_owned();
    let active_edition = crate::mushaf_data::MushafEdition::from_riwayah(
        if active_raw_riwayah.is_empty() {
            None
        } else {
            Some(active_raw_riwayah.as_str())
        },
    );
    let prefer_hafs_id = eframe::egui::Id::unique("slide-prefer-hafs-colored");
    let mut prefer_hafs_colored: bool = ui
        .ctx()
        .data(|d| d.get_temp(prefer_hafs_id).unwrap_or(false));
    let has_riwayah_svg = !active_edition.is_hafs();
    let is_riwayah_svg = has_riwayah_svg && !prefer_hafs_colored;
    if has_riwayah_svg && is_riwayah_svg && app.quran_svg.edition() != active_edition {
        app.quran_svg.set_edition(active_edition);
    }
    let slide_edition = if is_riwayah_svg {
        active_edition
    } else {
        crate::mushaf_data::MushafEdition::Hafs
    };
    // Native riwayah audio & SVG already share the printed Mushaf's ayah count (e.g., Warsh 41:4).
    // When showing the Hafs fallback/colored view, convert native -> Kufan/Hafs (e.g., 41:4 -> 41:5).
    let svg_ayah = display_ayah;
    let reflow_ayah_for_hafs = kufan_ayah;
    let has_segmented_riwayah = is_riwayah_svg
        && crate::quran_svg::ayah_slide_path_for_edition(
            active_edition,
            display_surah,
            svg_ayah,
        )
        .is_some();
    let edition_badge: Option<String> = if is_riwayah_svg {
        Some(format!("مصحف {}", active_edition.display_name()))
    } else if has_riwayah_svg {
        Some("حفص بالتلوين".to_owned())
    } else if !active_raw_riwayah.is_empty()
        && !active_raw_riwayah.contains("حفص")
        && !active_raw_riwayah.to_lowercase().contains("hafs")
    {
        Some("رسم حفص".to_owned())
    } else {
        None
    };

    let key_changed = state.cur_surah != display_surah
        || state.cur_ayah != display_ayah
        || state.cur_edition != slide_edition;
    let needs_raster = key_changed
        || state.cur_q_w != q_w
        || state.cur_q_h != q_h
        || state.cur_terms_sig != terms_sig;

    if needs_raster {
        let reflow_edition = if has_segmented_riwayah {
            active_edition
        } else {
            crate::mushaf_data::MushafEdition::Hafs
        };
        let target_ayah = if has_segmented_riwayah {
            svg_ayah
        } else {
            reflow_ayah_for_hafs
        };
        let new_tex = crate::quran_svg::rasterize_ayah_slide_reflow_for_edition(
            reflow_edition,
            display_surah,
            target_ayah,
            q_w.max(180) as f32,
            q_h.max(60) as f32,
            px_per_pt,
            theme.text,
            gold_color,
            &highlight_terms,
        )
        .map(|img| {
            ui.ctx().load_texture(
                format!(
                    "ayah-slide-{}-{display_surah:03}-{display_ayah:03}-{q_w}x{q_h}-{terms_sig:x}",
                    reflow_edition.slug()
                ),
                img,
                eframe::egui::TextureOptions::LINEAR,
            )
        });
        if key_changed && !reduced && (state.cur_tajweed_tex.is_some() || state.cur_tex.is_some()) {
            state.prev_tex = if app.tajweed_enabled && !is_riwayah_svg {
                state.cur_tajweed_tex.take().or_else(|| state.cur_tex.take())
            } else {
                state.cur_tajweed_tex = None;
                state.cur_tex.take()
            };
            state.changed_at = now;
            state.waiting_tajweed = app.tajweed_enabled && !is_riwayah_svg;
        } else if key_changed && reduced {
            state.prev_tex = None;
            state.cur_tajweed_tex = None;
            state.changed_at = now - 10.0;
            state.waiting_tajweed = app.tajweed_enabled && !is_riwayah_svg;
        }
        state.cur_surah = display_surah;
        state.cur_ayah = display_ayah;
        state.cur_edition = slide_edition;
        state.cur_q_w = q_w;
        state.cur_q_h = q_h;
        state.cur_terms_sig = terms_sig;
        state.cur_tex = new_tex;
    }

    // Per-line fragment crops from the active riwayah's SVG page texture (fallback when
    // segmented dynamic-reflow slides have not been generated yet for this edition/ayah).
    let mut riwayah_lines: Vec<(eframe::egui::TextureId, Rect, f32)> = Vec::new();
    let mut riwayah_loading = false;
    if is_riwayah_svg && !has_segmented_riwayah {
        let r_page = app
            .quran_svg
            .page_for_ayah(display_surah, svg_ayah)
            .unwrap_or_else(|| app.quran_svg.surah_start_page(display_surah));
        if let Some(tex_id) = app.quran_svg.page_texture(r_page) {
            let page_aspect = app.quran_svg.page_aspect().max(0.4);
            let mut frags: Vec<[f32; 4]> = app
                .quran_svg
                .page_ayah_hitboxes(r_page)
                .iter()
                .filter(|hb| hb.surah == display_surah && hb.ayah == svg_ayah)
                .map(|hb| hb.rect)
                .filter(|r| r[2] > r[0] + 0.008 && r[3] > r[1] + 0.006)
                .collect();
            // Sort fragments top-to-bottom (and right-to-left on same line for Arabic reading order).
            frags.sort_by(|a, b| {
                a[1].partial_cmp(&b[1])
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| b[2].partial_cmp(&a[2]).unwrap_or(std::cmp::Ordering::Equal))
            });
            for r in frags {
                let u0 = (r[0] - 0.004).clamp(0.0, 1.0);
                let v0 = (r[1] - 0.002).clamp(0.0, 1.0);
                let u1 = (r[2] + 0.004).clamp(0.0, 1.0);
                let v1 = (r[3] + 0.002).clamp(0.0, 1.0);
                let line_aspect = (page_aspect * (u1 - u0) / (v1 - v0).max(0.01)).max(0.5);
                riwayah_lines.push((
                    tex_id,
                    Rect::from_min_max(pos2(u0, v0), pos2(u1, v1)),
                    line_aspect,
                ));
            }
        } else if app.quran_svg.is_page_pending(r_page) {
            riwayah_loading = true;
            ui.ctx().request_repaint();
        }
    }

    // Fetch current Tajweed ayah texture (Hafs only) and prefetch the next ayah in the background
    // so sequential transitions never flash the non-Tajweed fallback texture.
    let tajweed_ayah_tex = if app.tajweed_enabled && !is_riwayah_svg {
        let ayah_page = app
            .quran_svg
            .page_for_ayah(display_surah, kufan_ayah)
            .unwrap_or_else(|| crate::quran_svg::surah_start_page(display_surah));
        let tex = app.tajweed.ayah_texture(
            display_surah,
            kufan_ayah,
            ayah_page,
            q_w.max(180) as f32,
            q_h.max(60) as f32,
            px_per_pt,
            theme.text,
            is_dark,
        );
        if let Some(total) = crate::data::ayah_count(display_surah)
            && display_ayah < total
        {
            let next_ayah = display_ayah + 1;
            let next_page = app
                .quran_svg
                .page_for_ayah(display_surah, next_ayah)
                .unwrap_or(ayah_page);
            let _ = app.tajweed.ayah_texture(
                display_surah,
                next_ayah,
                next_page,
                q_w.max(180) as f32,
                q_h.max(60) as f32,
                px_per_pt,
                theme.text,
                is_dark,
            );
        }
        tex
    } else {
        None
    };

    let tajweed_pending = if app.tajweed_enabled && !is_riwayah_svg {
        if let Some(tj) = tajweed_ayah_tex.as_ref() {
            if state.waiting_tajweed {
                state.waiting_tajweed = false;
                if !reduced && state.prev_tex.is_some() {
                    state.changed_at = now;
                }
            }
            state.cur_tajweed_tex = Some(tj.clone());
            false
        } else if app.tajweed.has_ayah_error(display_surah, kufan_ayah) {
            state.waiting_tajweed = false;
            false
        } else {
            state.waiting_tajweed = true;
            ui.ctx().request_repaint();
            true
        }
    } else {
        state.waiting_tajweed = false;
        state.cur_tajweed_tex = None;
        false
    };
    ui.ctx().data_mut(|d| d.insert_temp(anim_id, state.clone()));

    let anim_dur = 0.28_f64;
    let raw_t = if reduced {
        1.0_f32
    } else {
        ((now - state.changed_at) / anim_dur).clamp(0.0, 1.0) as f32
    };
    let alpha = 1.0 - (1.0 - raw_t).powi(3);
    if raw_t < 1.0 {
        ui.ctx().request_repaint();
    }

    let mut open_mushaf = false;
    let rtl = i18n::is_rtl();

    Frame::new()
        .fill(theme.elevated)
        .stroke(Stroke::new(1.0, theme.border))
        .corner_radius(CornerRadius::same(CARD_RADIUS))
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(inner_w);
            let (hdr_r, _) = ui.allocate_exact_size(vec2(inner_w, 30.0), Sense::hover());
            let mushaf_btn_w = 204.0_f32.min(inner_w * 0.48);
            let (title_r, btn_r) = if rtl {
                (
                    Rect::from_min_max(
                        pos2(hdr_r.left() + mushaf_btn_w + 8.0, hdr_r.top()),
                        hdr_r.max,
                    ),
                    Rect::from_min_max(
                        hdr_r.min,
                        pos2(hdr_r.left() + mushaf_btn_w, hdr_r.bottom()),
                    ),
                )
            } else {
                (
                    Rect::from_min_max(
                        hdr_r.min,
                        pos2(hdr_r.right() - mushaf_btn_w - 8.0, hdr_r.bottom()),
                    ),
                    Rect::from_min_max(
                        pos2(hdr_r.right() - mushaf_btn_w, hdr_r.top()),
                        hdr_r.max,
                    ),
                )
            };
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(title_r)
                    .layout(widgets::dir_row_layout(Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let title = format!(
                        "{} · {} {}",
                        surah_display_name(display_surah),
                        i18n::t("mushaf.ayah_short"),
                        num(display_ayah),
                    );
                    ui.label(
                        RichText::new(title)
                            .font(theme::ui_semibold(12.5))
                            .color(theme.accent_text),
                    );
                    ui.label(
                        RichText::new(reciter_name)
                            .font(theme::ui(11.5))
                            .color(theme.text_muted),
                    );
                    if let Some(badge) = &edition_badge {
                        if has_riwayah_svg {
                            let toggle_tip = if is_riwayah_svg {
                                "اضغط للتبديل إلى عرض حفص الملوّن بكلمات المعاني"
                            } else {
                                "اضغط للعودة إلى مصحف القارئ الأصلي"
                            };
                            if widgets::Btn::label(badge)
                                .surface()
                                .height(22.0)
                                .font_size(10.5)
                                .tooltip(toggle_tip)
                                .show(ui, theme, reduced)
                                .clicked()
                            {
                                prefer_hafs_colored = !prefer_hafs_colored;
                                ui.ctx().data_mut(|d| d.insert_temp(prefer_hafs_id, prefer_hafs_colored));
                            }
                        } else {
                            Frame::new()
                                .fill(theme.accent_soft)
                                .stroke(Stroke::new(1.0, theme.border))
                                .corner_radius(CornerRadius::same(99))
                                .inner_margin(Margin::symmetric(8, 2))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(badge)
                                            .font(theme::ui_medium(10.5))
                                            .color(theme.accent_text),
                                    );
                                });
                        }
                    }
                },
            );
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(btn_r)
                    .layout(if rtl {
                        Layout::left_to_right(Align::Center)
                    } else {
                        Layout::right_to_left(Align::Center)
                    }),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if widgets::Btn::label(i18n::t("nav.mushaf"))
                        .with_icon("book-open")
                        .accent()
                        .height(26.0)
                        .font_size(11.5)
                        .show(ui, theme, reduced)
                        .clicked()
                    {
                        open_mushaf = true;
                    }
                    let mut tj_btn = widgets::Btn::label("التجويد")
                        .height(26.0)
                        .font_size(11.5);
                    tj_btn = if app.tajweed_enabled {
                        tj_btn.accent()
                    } else {
                        tj_btn.ghost()
                    };
                    if !is_riwayah_svg && tj_btn
                        .tooltip("تفعيل أو إخفاء تلوين أحكام التجويد في عارض الآيات")
                        .show(ui, theme, reduced)
                        .clicked()
                    {
                        app.tajweed_enabled = !app.tajweed_enabled;
                    }
                },
            );

            ui.add_space(6.0);
            let (slide_rect, _) =
                ui.allocate_exact_size(vec2(inner_w, slide_area_h), Sense::hover());
            if !riwayah_lines.is_empty() {
                let in_alpha = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
                let n = riwayah_lines.len();
                let gap_y = 4.0_f32;
                let avail_w = (slide_rect.width() - 24.0).max(80.0);
                let avail_h = (slide_rect.height() - 14.0 - gap_y * (n.saturating_sub(1) as f32)).max(40.0);
                // Compute a uniform scale so every line keeps identical glyph size.
                let unit_h = (avail_h / n as f32).clamp(22.0, 74.0);
                let max_line_w_at_unit_h = riwayah_lines
                    .iter()
                    .map(|(_, _, ar)| unit_h * ar)
                    .fold(0.0_f32, f32::max);
                let line_h = if max_line_w_at_unit_h > avail_w {
                    unit_h * (avail_w / max_line_w_at_unit_h)
                } else {
                    unit_h
                };
                let total_h = line_h * n as f32 + gap_y * (n.saturating_sub(1) as f32);
                let mut cur_y = slide_rect.center().y - total_h * 0.5;
                for (tex_id, uv_rect, ar) in riwayah_lines {
                    let lw = (line_h * ar).min(avail_w);
                    let draw_r = Rect::from_center_size(
                        pos2(slide_rect.center().x, cur_y + line_h * 0.5),
                        vec2(lw, line_h),
                    );
                    ui.painter().image(
                        tex_id,
                        draw_r,
                        uv_rect,
                        with_alpha(theme.text, in_alpha),
                    );
                    cur_y += line_h + gap_y;
                }
            } else if riwayah_loading {
                ui.painter().text(
                    slide_rect.center(),
                    Align2::CENTER_CENTER,
                    format!("جارٍ تحميل مصحف {}...", active_edition.display_name()),
                    theme::ui(13.0),
                    theme.text_muted,
                );
            } else if tajweed_pending {
                // Hold the previous Tajweed slide cleanly while the new ayah renders
                // so the non-Tajweed texture never flashes on screen.
                if let Some(prev) = &state.prev_tex {
                    paint_tex_centered(ui.painter(), prev, slide_rect, 255);
                }
            } else {
                if raw_t < 1.0
                    && let Some(prev) = &state.prev_tex
                {
                    let out_alpha = ((1.0 - alpha) * 255.0).round().clamp(0.0, 255.0) as u8;
                    paint_tex_centered(ui.painter(), prev, slide_rect, out_alpha);
                }
                if let Some(cur) = tajweed_ayah_tex.as_ref().or(state.cur_tex.as_ref()) {
                    let in_alpha = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
                    paint_tex_centered(ui.painter(), cur, slide_rect, in_alpha);
                }
            }

            ui.add_space(8.0);
            widgets::hairline(ui, theme, inner_w);
            ui.add_space(6.0);

            // Fixed-height word meanings strip: max 4 evenly spaced items per row.
            // Each item is painted explicitly in RTL order (`الكلمة` gold RIGHT, `:` middle, `المعنى` LEFT)
            // so egui's LTR LayoutJob section ordering can never reverse them.
            let a_u8 = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
            let term_color = with_alpha(gold_color, a_u8);
            let meaning_color = with_alpha(theme.text_secondary, a_u8);
            let colon_color = with_alpha(theme.text_muted, a_u8);
            let sep_color = with_alpha(theme.border_strong, (alpha * 220.0) as u8);
            let muted_color = with_alpha(theme.text_muted, (alpha * 200.0) as u8);

            ui.allocate_ui(vec2(inner_w, meanings_area_h), |ui| {
                ui.set_min_height(meanings_area_h);
                ui.set_max_height(meanings_area_h);
                if gharib_entries.is_empty() {
                    ui.centered_and_justified(|ui| {
                        let empty_txt = if rtl {
                            "لا توجد كلمات غريبة في هذه الآية"
                        } else {
                            "No rare word meanings for this ayah"
                        };
                        ui.label(
                            RichText::new(empty_txt)
                                .font(theme::ui_medium(13.0))
                                .color(muted_color),
                        );
                    });
                } else {
                    ScrollArea::vertical()
                        .id_salt("ayah-slide-meanings-scroll")
                        .max_height(meanings_area_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = vec2(0.0, 4.0);
                            // Use KFGQPC Uthman for Quranic terms, and ThmanyahSans (theme::ui)
                            // for modern, crisp Arabic prose meanings with clean punctuation.
                            let mf_sz = app.settings.meaning_font_size.clamp(11.0, 26.0);
                            let term_font = theme::quran((mf_sz + 4.0).clamp(15.0, 30.0));
                            let meaning_font = theme::ui(mf_sz);
                            let painter = ui.painter().clone();
                            let pad_g = 5.0_f32;
                            // Adapt columns per row when entries are long so nothing overflows outside the box.
                            let max_len = gharib_entries
                                .iter()
                                .map(|(t, m)| t.chars().count() + m.chars().count())
                                .max()
                                .unwrap_or(0);
                            let max_per_row = if max_len > 75 || inner_w < 460.0 {
                                1
                            } else if max_len > 48 || inner_w < 700.0 {
                                2
                            } else if max_len > 32 || inner_w < 900.0 {
                                3
                            } else {
                                4
                            };
                            for row_entries in gharib_entries.chunks(max_per_row) {
                                let count = row_entries.len();
                                let col_gap = 14.0;
                                let col_w = ((inner_w - col_gap * (count.saturating_sub(1) as f32))
                                    / count as f32)
                                    .max(80.0);
                                // Pre-measure wrapped galleys for each cell to determine exact row height.
                                let mut laid_out = Vec::with_capacity(count);
                                let mut row_h: f32 = 34.0;
                                for (term, meaning) in row_entries {
                                    let term_max_w = (col_w * 0.44).max(48.0);
                                    let clean_term = arabic::clean(term);
                                    let clean_meaning = arabic::clean(meaning);
                                    let g_term = painter.layout(
                                        clean_term,
                                        term_font.clone(),
                                        term_color,
                                        term_max_w,
                                    );
                                    let g_colon = painter.layout_no_wrap(
                                        ":".to_owned(),
                                        meaning_font.clone(),
                                        colon_color,
                                    );
                                    let mean_max_w = (col_w - g_term.size().x - g_colon.size().x - pad_g * 2.0 - 8.0)
                                        .max(col_w * 0.42);
                                    let g_mean = painter.layout(
                                        clean_meaning,
                                        meaning_font.clone(),
                                        meaning_color,
                                        mean_max_w,
                                    );
                                    let h = g_term.size().y.max(g_mean.size().y).max(g_colon.size().y) + 8.0;
                                    row_h = row_h.max(h);
                                    laid_out.push((g_term, g_colon, g_mean));
                                }
                                let (row_rect, _) =
                                    ui.allocate_exact_size(vec2(inner_w, row_h), Sense::hover());
                                for (idx, (g_term, g_colon, g_mean)) in laid_out.into_iter().enumerate() {
                                    let x0 = if rtl {
                                        row_rect.right()
                                            - (idx + 1) as f32 * col_w
                                            - idx as f32 * col_gap
                                    } else {
                                        row_rect.left() + idx as f32 * (col_w + col_gap)
                                    };
                                    let cell = Rect::from_min_size(
                                        pos2(x0, row_rect.top()),
                                        vec2(col_w, row_h),
                                    );
                                    if idx > 0 {
                                        let sx = if rtl {
                                            cell.right() + col_gap * 0.5
                                        } else {
                                            cell.left() - col_gap * 0.5
                                        };
                                        painter.line_segment(
                                            [
                                                pos2(sx, cell.top() + 5.0),
                                                pos2(sx, cell.bottom() - 5.0),
                                            ],
                                            Stroke::new(1.0, sep_color),
                                        );
                                    }
                                    let cp = painter.with_clip_rect(cell);
                                    let total_g_w = (g_term.size().x
                                        + pad_g
                                        + g_colon.size().x
                                        + pad_g
                                        + g_mean.size().x)
                                        .min(col_w - 6.0);
                                    let cy = cell.center().y;
                                    if rtl {
                                        let start_x = (cell.center().x + total_g_w * 0.5)
                                            .min(cell.right() - 3.0);
                                        let term_x = start_x - g_term.size().x;
                                        let colon_x = term_x - pad_g - g_colon.size().x;
                                        let mean_x = (colon_x - pad_g - g_mean.size().x)
                                            .max(cell.left() + 3.0);
                                        cp.galley(
                                            pos2(term_x, cy - g_term.size().y * 0.5),
                                            g_term,
                                            term_color,
                                        );
                                        cp.galley(
                                            pos2(colon_x, cy - g_colon.size().y * 0.5),
                                            g_colon,
                                            colon_color,
                                        );
                                        cp.galley(
                                            pos2(mean_x, cy - g_mean.size().y * 0.5),
                                            g_mean,
                                            meaning_color,
                                        );
                                    } else {
                                        let start_x = (cell.center().x - total_g_w * 0.5)
                                            .max(cell.left() + 3.0);
                                        let term_x = start_x;
                                        let colon_x = term_x + g_term.size().x + pad_g;
                                        let mean_x = colon_x + g_colon.size().x + pad_g;
                                        cp.galley(
                                            pos2(term_x, cy - g_term.size().y * 0.5),
                                            g_term,
                                            term_color,
                                        );
                                        cp.galley(
                                            pos2(colon_x, cy - g_colon.size().y * 0.5),
                                            g_colon,
                                            colon_color,
                                        );
                                        cp.galley(
                                            pos2(mean_x, cy - g_mean.size().y * 0.5),
                                            g_mean,
                                            meaning_color,
                                        );
                                    }
                                }
                            }
                        });
                }
            });
        });

    ui.add_space(12.0);
    if open_mushaf {
        app.player_expanded = false;
        app.tab = Tab::Mushaf;
        if let Some(page) = app.quran_svg.page_for_ayah(display_surah, display_ayah) {
            app.mushaf_page = page;
        }
        app.animate_content();
    }
}


/// Full-screen expanded audio player panel above the bottom Player bar.
///
/// Follows the user's layout:
/// * **Right pane** (~32% width): Reciter photo placeholder (ready for reciter photos in Item 16),
///   plus reciter name, current surah, and riwayah badge.
/// * **Left pane** (~68% width): Full-height Ayah Slide Viewer with dynamic reflow,
///   gold gharib word highlights, `KFGQPC Uthman` word meanings bar, and audio-synced fades.
pub fn show_expanded_player_animated(
    app: &mut App,
    ctx: &Context,
    sheet_rect: Rect,
    t: f32,
) {
    let theme = app.theme.clone();
    let reduced = app.settings.reduced_motion;
    let rtl = i18n::is_rtl();
    let t = t.clamp(0.0, 1.0);
    let slide_y = (1.0 - t) * sheet_rect.height();
    let cur_rect = sheet_rect.translate(vec2(0.0, slide_y));
    let bg_alpha = (t * 255.0).round().clamp(0.0, 255.0) as u8;

    // Subtle dim scrim behind the rising sheet.
    eframe::egui::Area::new(Id::unique("expanded-player-scrim"))
        .order(eframe::egui::Order::Middle)
        .fixed_pos(sheet_rect.min)
        .interactable(false)
        .show(ctx, |ui| {
            ui.set_clip_rect(sheet_rect);
            let (r, _) = ui.allocate_exact_size(sheet_rect.size(), Sense::hover());
            ui.painter()
                .rect_filled(r, CornerRadius::ZERO, Color32::from_black_alpha((t * 110.0) as u8));
        });

    eframe::egui::Area::new(Id::unique("expanded-player-sheet"))
        .order(eframe::egui::Order::Foreground)
        .fixed_pos(cur_rect.min)
        .interactable(false)
        .show(ctx, |ui| {
            ui.set_clip_rect(sheet_rect);
            ui.set_opacity(t);
            let (full, _) = ui.allocate_exact_size(sheet_rect.size(), Sense::hover());
            ui.painter()
                .rect_filled(full, CornerRadius::ZERO, with_alpha(theme.canvas, bg_alpha));
            ui.painter().line_segment(
                [full.left_top(), full.right_top()],
                Stroke::new(1.0, theme.border_strong),
            );
            render_expanded_player_contents(app, ui, &theme, reduced, rtl, full);
        });
}

pub fn show_expanded_player(app: &mut App, ui: &mut Ui) {
    let theme = app.theme.clone();
    let reduced = app.settings.reduced_motion;
    let rtl = i18n::is_rtl();

    CentralPanel::default()
        .frame(Frame::new().fill(theme.canvas).inner_margin(0.0))
        .show(ui, |ui| {
            let full = ui.available_rect_before_wrap();
            render_expanded_player_contents(app, ui, &theme, reduced, rtl, full);
        });
}

fn render_expanded_player_contents(
    app: &mut App,
    ui: &mut Ui,
    theme: &Theme,
    reduced: bool,
    rtl: bool,
    full: Rect,
) {
            if full.width() < 120.0 || full.height() < 120.0 {
                return;
            }
            let right_w = (full.width() * 0.30).clamp(230.0, 380.0);
            let div_x = full.right() - right_w;
            let right_rect = Rect::from_min_max(pos2(div_x + 1.0, full.top()), full.max);
            let left_rect = Rect::from_min_max(full.min, pos2(div_x, full.bottom()));

            // Crisp vertical hairline divider separating Ayah Slide Viewer (left) and Reciter Photo (right).
            ui.painter().line_segment(
                [pos2(div_x, full.top()), pos2(div_x, full.bottom())],
                Stroke::new(1.0, theme.border_strong),
            );

            // RIGHT PANE: Polished reciter portrait, ambient glow, double frame,
            // live mini audio visualizer, compact riwayah badge, juz/page meta & quick actions.
            let playing = app.play_state.is_playing();
            let viz_snap = app.player.visualizer_snapshot(playing);
            if playing {
                ui.ctx().request_repaint_after(Duration::from_millis(60));
            }
            let gold = theme.accent;
            let pane_pad = 24.0_f32;
            let avail_w = (right_rect.width() - pane_pad * 2.0).max(120.0);
            let avail_h = (right_rect.height() - pane_pad * 2.0).max(200.0);
            let cx = right_rect.center().x;

            let photo_side = avail_w
                .min((avail_h - 196.0).max(120.0))
                .clamp(132.0, 276.0);
            let total_block_h = photo_side + 178.0;
            let start_y = (right_rect.center().y - total_block_h * 0.5)
                .max(right_rect.top() + 18.0);
            let photo_r = Rect::from_center_size(
                pos2(cx, start_y + photo_side * 0.5),
                vec2(photo_side, photo_side),
            );

            // 1) Dedicated ambient organic audio visualizer (ONLY inside the fullscreen audio player).
            //    Slow multi-directional drifting particles, constellation links, flowing wave ribbons,
            //    and soft audio-reactive pulse rings — all dynamically matching the active app theme.
            {
                let raw_rms = viz_snap.rms.clamp(0.0, 1.0);
                let energy = if playing {
                    (raw_rms * 2.5 + 0.18).clamp(0.18, 1.0)
                } else {
                    0.08
                };
                let reduced_v = app.settings.reduced_motion;
                let t = if reduced_v {
                    0.0_f32
                } else {
                    ui.input(|i| i.time) as f32
                };
                if !reduced_v {
                    ui.ctx().request_repaint();
                }

                let p = ui.painter().with_clip_rect(right_rect);
                let rw = right_rect.width().max(1.0);
                let rh = right_rect.height().max(1.0);
                let pc = photo_r.center();

                // (a) Soft ambient theme glow breathing behind the portrait
                let glow_r = photo_side * (0.85 + 0.22 * energy);
                for layer in 0..4 {
                    let frac = 1.0 - layer as f32 * 0.2;
                    let a = ((10.0 + 16.0 * energy) * (1.0 - frac * 0.45)).round().clamp(2.0, 28.0) as u8;
                    let drift_x = (t * (0.17 + layer as f32 * 0.04)).sin() * 22.0;
                    let drift_y = (t * (0.13 + layer as f32 * 0.05)).cos() * 18.0;
                    p.circle_filled(
                        pos2(pc.x + drift_x, pc.y + drift_y),
                        glow_r * frac,
                        with_alpha(if layer % 2 == 0 { gold } else { theme.accent_text }, a),
                    );
                }

                // (b) Subtle concentric audio-reactive ripple rings expanding outward
                let ring_count = 3usize;
                for ri in 0..ring_count {
                    let speed = if playing { 0.26 } else { 0.09 };
                    let phase = (t * speed + ri as f32 / ring_count as f32).fract();
                    let radius = photo_side * 0.48 + phase * (photo_side * 0.72 + 48.0 * energy);
                    let fade = (1.0 - phase) * (1.0 - phase);
                    let alpha = (fade * (26.0 + 52.0 * energy)).round().clamp(0.0, 72.0) as u8;
                    if alpha > 2 {
                        p.circle_stroke(
                            pc,
                            radius,
                            Stroke::new(1.0 + 0.8 * energy * (1.0 - phase), with_alpha(gold, alpha)),
                        );
                    }
                }

                // (c) Layered flowing wave ribbons gently undulating horizontally & vertically
                for wi in 0..3 {
                    let wf = wi as f32;
                    let base_y = right_rect.top() + rh * (0.28 + wf * 0.22);
                    let amp = (14.0 + 28.0 * energy) * (0.85 + wf * 0.18);
                    let freq = 0.011 + wf * 0.004;
                    let phase_w = t * (0.42 + wf * 0.14) * (if wi % 2 == 0 { 1.0 } else { -1.0 });
                    let steps = 44usize;
                    let mut pts = Vec::with_capacity(steps + 1);
                    for s in 0..=steps {
                        let u = s as f32 / steps as f32;
                        let x = right_rect.left() + u * rw;
                        let wave = (x * freq + phase_w).sin() * amp * 0.65
                            + (x * freq * 1.9 - phase_w * 0.7 + wf * 1.7).cos() * amp * 0.35;
                        let edge_env = (u * std::f32::consts::PI).sin().powf(0.75);
                        pts.push(pos2(x, base_y + wave * edge_env));
                    }
                    let wa = ((18.0 + 36.0 * energy) * (1.0 - wf * 0.18)).round().clamp(8.0, 56.0) as u8;
                    let wcol = if wi == 1 { theme.accent_text } else { gold };
                    p.add(eframe::egui::Shape::line(pts, Stroke::new(1.3, with_alpha(wcol, wa))));
                }

                // (d) Organic slow random-drifting particles in all directions + constellation links
                const PCOUNT: usize = 54;
                let mut nodes: Vec<(eframe::egui::Pos2, f32, u8)> = Vec::with_capacity(PCOUNT);
                for idx in 0..PCOUNT {
                    let fi = idx as f32;
                    // Deterministic pseudo-random base coordinates & prime-ratio drift frequencies
                    let bx = (fi * 0.618_034 + (fi * 1.732).sin() * 0.25).rem_euclid(1.0);
                    let by = (fi * 0.381_966 + (fi * 2.236).cos() * 0.25).rem_euclid(1.0);
                    let fx = 0.08 + (fi * 0.17).sin().abs() * 0.14;
                    let fy = 0.07 + (fi * 0.23).cos().abs() * 0.13;
                    let dx = (t * fx + fi * 1.37).sin() * 0.09 + (t * fx * 0.43 + fi * 2.91).cos() * 0.05;
                    let dy = (t * fy + fi * 2.13).cos() * 0.09 + (t * fy * 0.37 + fi * 0.87).sin() * 0.05;
                    let wave_push = (t * 0.55 + bx * 5.2 + by * 3.1).sin() * (0.012 + 0.022 * energy);

                    let nx = (bx + dx + wave_push * 0.5).rem_euclid(1.0);
                    let ny = (by + dy + wave_push).rem_euclid(1.0);
                    let pos = pos2(right_rect.left() + nx * rw, right_rect.top() + ny * rh);

                    let twinkle = 0.55 + 0.45 * (t * (0.9 + (fi * 0.11).sin().abs() * 1.2) + fi * 0.9).sin();
                    let radius = (1.3 + (fi * 0.71).sin().abs() * 2.2) * (0.85 + 0.45 * energy);
                    let alpha = ((32.0 + 96.0 * energy) * twinkle).round().clamp(14.0, 165.0) as u8;
                    nodes.push((pos, radius, alpha));
                }

                // Soft constellation links between close particles
                let max_dist = 78.0 + 26.0 * energy;
                let max_dist_sq = max_dist * max_dist;
                for i in 0..nodes.len() {
                    let (pi, _, ai) = nodes[i];
                    for j in (i + 1)..nodes.len() {
                        let (pj, _, _) = nodes[j];
                        let dx = pi.x - pj.x;
                        let dy = pi.y - pj.y;
                        let d2 = dx * dx + dy * dy;
                        if d2 < max_dist_sq {
                            let prox = 1.0 - (d2.sqrt() / max_dist);
                            let la = (prox * prox * (28.0 + 44.0 * energy) * (ai as f32 / 140.0))
                                .round()
                                .clamp(0.0, 58.0) as u8;
                            if la > 2 {
                                p.line_segment([pi, pj], Stroke::new(0.8, with_alpha(gold, la)));
                            }
                        }
                    }
                }

                // Draw glowing halos + crisp particle cores
                for (i, (pos, radius, alpha)) in nodes.into_iter().enumerate() {
                    let col = if i % 3 == 0 { theme.accent_text } else { gold };
                    let halo_a = (alpha as f32 * 0.28).round().clamp(4.0, 48.0) as u8;
                    p.circle_filled(pos, radius * 2.6, with_alpha(col, halo_a));
                    p.circle_filled(pos, radius, with_alpha(col, alpha));
                }
            }

            // 2) Portrait texture (or clean placeholder) with crisp double-ring frame.
            let photo_tex = app.active.as_ref().and_then(|a| {
                crate::reciter_photos::get_texture(
                    ui.ctx(),
                    &a.reciter.id,
                    &a.reciter.display_name(),
                )
            });
            if let Some(tex) = photo_tex {
                ui.painter().rect_filled(
                    photo_r,
                    CornerRadius::same(CARD_RADIUS),
                    theme.elevated,
                );
                ui.put(
                    photo_r,
                    eframe::egui::Image::new(&tex)
                        .fit_to_exact_size(photo_r.size())
                        .corner_radius(CornerRadius::same(CARD_RADIUS)),
                );
                // Subtle bottom gradient scrim so bright edges blend smoothly into the dark panel.
                let scrim_steps = 8;
                let scrim_h = photo_r.height() * 0.28;
                let step_h = scrim_h / scrim_steps as f32;
                let p = ui.painter();
                for i in 0..scrim_steps {
                    let frac = (i + 1) as f32 / scrim_steps as f32;
                    let a = (frac * frac * 92.0) as u8;
                    let y0 = photo_r.bottom() - scrim_h + i as f32 * step_h;
                    let sr = Rect::from_min_max(
                        pos2(photo_r.left() + 1.0, y0),
                        pos2(photo_r.right() - 1.0, (y0 + step_h + 0.5).min(photo_r.bottom())),
                    );
                    p.rect_filled(
                        sr,
                        if i + 1 == scrim_steps {
                            CornerRadius {
                                nw: 0,
                                ne: 0,
                                sw: CARD_RADIUS,
                                se: CARD_RADIUS,
                            }
                        } else {
                            CornerRadius::ZERO
                        },
                        Color32::from_rgba_unmultiplied(
                            theme.canvas.r(),
                            theme.canvas.g(),
                            theme.canvas.b(),
                            a,
                        ),
                    );
                }
            } else {
                let p = ui.painter();
                p.rect(
                    photo_r,
                    CornerRadius::same(CARD_RADIUS),
                    theme.elevated,
                    Stroke::new(1.0, theme.border_strong),
                    StrokeKind::Inside,
                );
                icons::paint(
                    p,
                    photo_r.center(),
                    "user",
                    (photo_side * 0.30).clamp(36.0, 72.0),
                    with_alpha(theme.text_muted, 170),
                );
                let placeholder_lbl = if rtl {
                    "صورة القارئ"
                } else {
                    "Reciter Photo"
                };
                p.text(
                    pos2(photo_r.center().x, photo_r.bottom() - 42.0),
                    Align2::CENTER_CENTER,
                    placeholder_lbl,
                    theme::ui_medium(11.5),
                    theme.text_muted,
                );
                let gap = 6.0_f32;
                let total_bw = (photo_r.width() - 20.0).clamp(150.0, 210.0);
                let single_bw = (total_bw - gap) * 0.5;
                let btn_y = photo_r.bottom() - 20.0;
                let left_r = Rect::from_center_size(
                    pos2(photo_r.center().x - (single_bw + gap) * 0.5, btn_y),
                    vec2(single_bw, 24.0),
                );
                let right_r = Rect::from_center_size(
                    pos2(photo_r.center().x + (single_bw + gap) * 0.5, btn_y),
                    vec2(single_bw, 24.0),
                );
                let (pick_r, email_r) = if rtl {
                    (right_r, left_r)
                } else {
                    (left_r, right_r)
                };

                // Local pick & save button
                let pick_resp = ui.interact(
                    pick_r,
                    ui.scope_id().with("pick-reciter-photo-btn"),
                    Sense::click(),
                );
                if pick_resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                ui.painter().rect(
                    pick_r,
                    CornerRadius::same(12),
                    if pick_resp.hovered() { theme.accent } else { with_alpha(theme.accent, 42) },
                    Stroke::new(1.0, with_alpha(theme.accent, 130)),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    pick_r.center(),
                    Align2::CENTER_CENTER,
                    if rtl { "إضافة صورة" } else { "Add Photo" },
                    theme::ui_medium(10.0),
                    if pick_resp.hovered() { theme.icon_on_accent } else { theme.accent_text },
                );
                if pick_resp.clicked()
                    && let Some(active) = app.active.as_ref()
                {
                    crate::reciter_photos::pick_and_save_custom_photo_async(
                        ui.ctx().clone(),
                        active.reciter.id.clone(),
                        active.reciter.display_name(),
                    );
                }

                // Email submission button
                let submit_resp = ui.interact(
                    email_r,
                    ui.scope_id().with("submit-reciter-photo-btn"),
                    Sense::click(),
                );
                if submit_resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                ui.painter().rect(
                    email_r,
                    CornerRadius::same(12),
                    if submit_resp.hovered() { theme.elevated } else { with_alpha(theme.elevated, 180) },
                    Stroke::new(1.0, theme.border_strong),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    email_r.center(),
                    Align2::CENTER_CENTER,
                    if rtl { "إرسال بالإيميل" } else { "Email Us" },
                    theme::ui_medium(10.0),
                    theme.text_secondary,
                );
                if submit_resp.clicked() {
                    let (rid, rname) = app
                        .active
                        .as_ref()
                        .map(|a| (a.reciter.id.clone(), a.reciter.display_name()))
                        .unwrap_or_default();
                    let pct_encode = |s: &str| -> String {
                        let mut out = String::with_capacity(s.len() * 2);
                        for b in s.bytes() {
                            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                                out.push(b as char);
                            } else {
                                out.push_str(&format!("%{b:02X}"));
                            }
                        }
                        out
                    };
                    let safe_id = pct_encode(&rid);
                    let safe_name = pct_encode(&rname);
                    let mail_url = format!(
                        "https://mail.google.com/mail/?view=cm&fs=1&to=Qur2nStream@gmail.com&su=Reciter%20Photo%20-%20{safe_name}&body=Reciter%20ID%3A%20{safe_id}%0AReciter%20Name%3A%20{safe_name}"
                    );
                    crate::updater::open_in_browser(&mail_url);
                    app.push_toast(if rtl {
                        "تم فتح البريد الإلكتروني لإرسال صورة القارئ"
                    } else {
                        "Opened email to submit reciter photo"
                    });
                }
            }
            // Delicate double border around portrait.
            {
                let p = ui.painter();
                p.rect_stroke(
                    photo_r,
                    CornerRadius::same(CARD_RADIUS),
                    Stroke::new(1.2, with_alpha(gold, if playing { 150 } else { 70 })),
                    StrokeKind::Inside,
                );
                p.rect_stroke(
                    photo_r.expand(3.0),
                    CornerRadius::same(CARD_RADIUS + 3),
                    Stroke::new(1.0, with_alpha(theme.border_strong, 110)),
                    StrokeKind::Outside,
                );
            }

            // 3) Clean spacing below portrait (gold bar removed as requested).
            // 4) Perfectly centered reciter name, surah/ayah, compact riwayah pill & juz/page meta.
            let mut cursor_y = photo_r.bottom() + 24.0;
            let active_meta = app.active.as_ref().map(|a| {
                let reciter = a.reciter.clone();
                let surah = a.surah;
                let ayah = a.queue.current();
                let riwayah = a.reciter.riwayah.clone().unwrap_or_default();
                let page = app.quran_svg.page_for_ayah(surah, ayah);
                let juz = page.map(|pg| app.quran_svg.juz_for_page(pg));
                (reciter, surah, ayah, riwayah, page, juz)
            });

            if let Some((reciter, surah, ayah, riwayah, page_opt, juz_opt)) = active_meta {
                let p = ui.painter();
                let name_g = p.layout_no_wrap(
                    reciter.display_name(),
                    theme::ui_semibold(17.5),
                    theme.text,
                );
                p.galley(
                    pos2(cx - name_g.size().x * 0.5, cursor_y),
                    name_g.clone(),
                    theme.text,
                );
                cursor_y += name_g.size().y + 5.0;

                let surah_line = format!(
                    "{} · {} {}",
                    surah_display_name(surah),
                    i18n::t("mushaf.ayah_short"),
                    num(ayah),
                );
                let surah_g = p.layout_no_wrap(
                    surah_line,
                    theme::ui_medium(13.0),
                    theme.accent_text,
                );
                p.galley(
                    pos2(cx - surah_g.size().x * 0.5, cursor_y),
                    surah_g.clone(),
                    theme.accent_text,
                );
                cursor_y += surah_g.size().y + 10.0;

                // Compact centered riwayah pill (hugs text width, never stretches full width!).
                if !riwayah.trim().is_empty() {
                    let rw_g = p.layout_no_wrap(
                        riwayah.trim().to_owned(),
                        theme::quran(16.0),
                        theme.text_secondary,
                    );
                    let pill_w = rw_g.size().x + 24.0;
                    let pill_h = (rw_g.size().y + 6.0).max(24.0);
                    let pill_r = Rect::from_center_size(
                        pos2(cx, cursor_y + pill_h * 0.5),
                        vec2(pill_w, pill_h),
                    );
                    p.rect(
                        pill_r,
                        CornerRadius::same(99),
                        theme.elevated,
                        Stroke::new(1.0, theme.border_strong),
                        StrokeKind::Inside,
                    );
                    p.galley(
                        pos2(cx - rw_g.size().x * 0.5, pill_r.center().y - rw_g.size().y * 0.5),
                        rw_g,
                        theme.text_secondary,
                    );
                    cursor_y += pill_h + 8.0;
                }

                // Juz & page metadata line.
                if let (Some(pg), Some(jz)) = (page_opt, juz_opt) {
                    let meta_txt = if rtl {
                        format!("جزء {} · صفحة {}", num(jz), num(pg))
                    } else {
                        format!("Juz {} · Page {}", num(jz), num(pg))
                    };
                    let meta_g = p.layout_no_wrap(
                        meta_txt,
                        theme::ui(11.5),
                        theme.text_muted,
                    );
                    p.galley(
                        pos2(cx - meta_g.size().x * 0.5, cursor_y),
                        meta_g.clone(),
                        theme.text_muted,
                    );
                    cursor_y += meta_g.size().y + 12.0;
                } else {
                    cursor_y += 6.0;
                }

                // 5) Centered compact 3-icon quick action row: Favorite | Download | Share.
                let act_w = 3.0 * 34.0 + 2.0 * 10.0;
                let act_rect = Rect::from_min_size(pos2(cx - act_w * 0.5, cursor_y), vec2(act_w, 34.0));
                let mut do_fav = false;
                let mut do_dl = false;
                let mut do_share = false;
                let fav = app.is_favorite_surah(&reciter.id, surah);
                let dl = app.download_entry(&reciter.id, surah).cloned();
                let (dl_icon, dl_active, dl_tip) = match &dl {
                    Some(entry) if entry.status == DownloadStatus::Completed => (
                        "circle-check",
                        true,
                        i18n::t("player.dl_completed_tip").to_owned(),
                    ),
                    Some(entry) if entry.status == DownloadStatus::InProgress => (
                        "loader",
                        true,
                        i18n::t_args("player.dl_progress_tip", &[("percent", &num(entry.progress))]),
                    ),
                    Some(entry) if entry.status == DownloadStatus::Queued => (
                        "clock",
                        true,
                        i18n::t("player.dl_queued_tip").to_owned(),
                    ),
                    Some(_) => (
                        "rotate-ccw",
                        true,
                        i18n::t("player.dl_retry_tip").to_owned(),
                    ),
                    None => ("download", false, i18n::t("player.dl_start_tip").to_owned()),
                };
                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(act_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        if widgets::Btn::icon("heart")
                            .surface()
                            .size(34.0, 34.0)
                            .round(true)
                            .active(fav)
                            .tooltip(if fav {
                                i18n::t("player.remove_fav_tip")
                            } else {
                                i18n::t("player.add_fav_tip")
                            })
                            .show(ui, theme, reduced)
                            .clicked()
                        {
                            do_fav = true;
                        }
                        if widgets::Btn::icon(dl_icon)
                            .surface()
                            .size(34.0, 34.0)
                            .round(true)
                            .active(dl_active)
                            .tooltip(&dl_tip)
                            .show(ui, theme, reduced)
                            .clicked()
                        {
                            do_dl = true;
                        }
                        if widgets::Btn::icon("share-2")
                            .surface()
                            .size(34.0, 34.0)
                            .round(true)
                            .tooltip(i18n::t("player.share_tip"))
                            .show(ui, theme, reduced)
                            .clicked()
                        {
                            do_share = true;
                        }
                    },
                );
                if do_fav {
                    app.toggle_favorite_surah(&reciter, surah);
                }
                if do_dl {
                    match dl.as_ref().map(|entry| entry.status) {
                        Some(DownloadStatus::Completed) => {
                            app.push_toast(i18n::t("toast.surah_already_downloaded"))
                        }
                        Some(DownloadStatus::InProgress | DownloadStatus::Queued) => {
                            app.push_toast(i18n::t("toast.download_in_progress"))
                        }
                        Some(DownloadStatus::Failed) => {
                            if let Some(entry) = &dl {
                                app.retry_download(&entry.key);
                            }
                        }
                        None => app.start_download(&reciter.id, surah),
                    }
                }
                if do_share {
                    let share_text = format!(
                        "{} — {} ({})",
                        reciter.display_name(),
                        surah_display_name(surah),
                        format!("{}:{}", surah, ayah),
                    );
                    ui.ctx().copy_text(share_text);
                    app.push_toast(i18n::t("toast.share_copied"));
                }
            } else {
                let p = ui.painter();
                let no_g = p.layout_no_wrap(
                    i18n::t("player.no_playback").to_owned(),
                    theme::ui_medium(13.5),
                    theme.text_muted,
                );
                p.galley(
                    pos2(cx - no_g.size().x * 0.5, cursor_y),
                    no_g,
                    theme.text_muted,
                );
            }

            // LEFT PANE: Full-height Ayah Slide Viewer with all controls & meanings bar.
            let left_pad = 24.0_f32;
            let inner_left = left_rect.shrink(left_pad);
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(inner_left)
                    .layout(Layout::top_down(Align::Center)),
                |ui| {
                    if app.active.is_some() {
                        let meanings_h = (inner_left.height() * 0.22).clamp(84.0, 128.0);
                        let slide_h = (inner_left.height() - meanings_h - 92.0).max(180.0);
                        show_active_ayah_slide_sized(
                            app,
                            ui,
                            theme,
                            reduced,
                            inner_left.width(),
                            Some(slide_h),
                            Some(meanings_h),
                        );
                    } else {
                        ui.centered_and_justified(|ui| {
                            let msg = if rtl {
                                "شغّل أي سورة لعرض شرائح الآيات ومعاني الكلمات"
                            } else {
                                "Play any surah to display ayah slides and word meanings"
                            };
                            ui.label(
                                RichText::new(msg)
                                    .font(theme::ui_medium(16.0))
                                    .color(theme.text_muted),
                            );
                        });
                    }
                },
            );
}

