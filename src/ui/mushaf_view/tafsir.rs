#[derive(Clone, Copy, Debug)]
struct HoverFetchState {
    key: (u8, u16),
    since: f64,
}

fn maybe_fetch_hover_tafsir(app: &mut App, ctx: &eframe::egui::Context, surah: u8, ayah: u16) {
    let key = (surah, ayah);
    if app.ayah_tafsirs.contains_key(&key) {
        return;
    }
    // Load immediately if already cached on disk (zero network cost).
    if let Some(cached) = tafsir::load_cached_ayah(surah, ayah) {
        app.ayah_tafsirs.insert(key, AyahTafsirEntry::Ready(cached));
        return;
    }
    // Debounce remote fetches so sweeping the mouse over lines does not spam.
    let now = ctx.input(|i| i.time);
    let id = Id::unique(WORD_HOVER_FETCH_ID);
    let prev = ctx.data(|d| d.get_temp::<HoverFetchState>(id));
    match prev {
        Some(state) if state.key == key => {
            let elapsed = now - state.since;
            if elapsed >= WORD_HOVER_DELAY_SECS {
                app.request_ayah_tafsir(surah, ayah);
            } else {
                let wait_ms = ((WORD_HOVER_DELAY_SECS - elapsed) * 1000.0).ceil() as u64;
                ctx.request_repaint_after(std::time::Duration::from_millis(wait_ms.clamp(25, 120)));
            }
        }
        _ => {
            ctx.data_mut(|d| {
                d.insert_temp(id, HoverFetchState { key, since: now });
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(
                (WORD_HOVER_DELAY_SECS * 1000.0) as u64,
            ));
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum WordMeaningPreview {
    /// Matched a specific word/phrase entry from `word_meanings` (السراج).
    Word {
        badge: &'static str,
        context_phrase: Option<String>,
        meaning: String,
    },
    /// No word-specific entry found; concise snippet from التفسير المختصر.
    AyahSummary { meaning: String },
}

#[allow(clippy::too_many_arguments)]
fn word_hover_card(
    ui: &Ui,
    theme: &Theme,
    surah: u8,
    ayah: u16,
    hovered_word: Option<&PageWord>,
    entry: Option<&AyahTafsirEntry>,
    anchor: Rect,
    focus: bool,
) {
    let card_w = 276.0_f32;
    let vp = ui.ctx().content_rect();
    let margin = 12.0;
    let gap = 16.0;
    let h_id = Id::unique("mushaf-word-hover-card-height");
    let prev_h = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(h_id))
        .unwrap_or(130.0)
        .max(72.0);

    // Center horizontally over the hovered word, clamped safely inside viewport.
    let min_cx = vp.left() + margin + card_w * 0.5;
    let max_cx = (vp.right() - margin - card_w * 0.5).max(min_cx);
    let cx = anchor.center().x.clamp(min_cx, max_cx);

    // Pivot the card so its nearest edge is strictly separated from the ayah line,
    // regardless of how many wrapped lines the meaning occupies.
    let room_above = anchor.top() - gap - (vp.top() + margin);
    let room_below = (vp.bottom() - margin) - (anchor.bottom() + gap);
    let place_above = room_above >= prev_h || room_above >= room_below;
    let (pivot, anchor_y) = if place_above {
        (Align2::CENTER_BOTTOM, anchor.top() - gap)
    } else {
        (Align2::CENTER_TOP, anchor.bottom() + gap)
    };

    let surah_name = surah_display_name(surah);
    let preview = match (entry, hovered_word) {
        (Some(AyahTafsirEntry::Ready(bundle)), Some(word)) => {
            Some(brief_word_meaning(bundle, word))
        }
        (Some(AyahTafsirEntry::Ready(bundle)), None) => Some(WordMeaningPreview::AyahSummary {
            meaning: shorten_meaning(&bundle.mukhtasar, 115),
        }),
        _ => None,
    };

    let (badge_text, badge_color, badge_bg) = match &preview {
        Some(WordMeaningPreview::Word { badge, .. }) => {
            (*badge, theme.emerald, with_alpha(theme.emerald, 34))
        }
        Some(WordMeaningPreview::AyahSummary { .. }) => (
            i18n::t("mushaf.badge_summary"),
            theme.gold,
            with_alpha(theme.gold, 30),
        ),
        None => (
            i18n::t("mushaf.badge_word"),
            theme.accent_text,
            with_alpha(theme.accent, 28),
        ),
    };

    let area_resp = Area::new(Id::unique("mushaf-word-hover-card"))
        .order(Order::Tooltip)
        .interactable(false)
        .pivot(pivot)
        .fixed_pos(pos2(cx, anchor_y))
        .show(ui.ctx(), |ui| {
            Frame::new()
                .fill(theme.elevated)
                .stroke(Stroke::new(1.0, theme.border_strong))
                .corner_radius(CornerRadius::same(14))
                .shadow(Shadow {
                    offset: [0, 8],
                    blur: 22,
                    spread: 0,
                    color: with_alpha(theme.shadow, 150),
                })
                .inner_margin(Margin::symmetric(14, 11))
                .show(ui, |ui| {
                    let inner_w = card_w - 28.0;
                    let rtl = i18n::is_rtl();
                    ui.set_width(inner_w);
                    ui.with_layout(Layout::top_down(widgets::dir_align()), |ui| {
                        ui.set_width(inner_w);
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);

                        // Header row: badge at the start edge, surah · ayah at the end.
                        let (hdr_rect, _) =
                            ui.allocate_exact_size(vec2(inner_w, 22.0), Sense::hover());
                        let badge_galley = ui.painter().layout_no_wrap(
                            badge_text.to_owned(),
                            theme::ui_medium(10.5),
                            badge_color,
                        );
                        let pad_x = 8.0;
                        let pill_w = badge_galley.size().x + pad_x * 2.0;
                        let pill_x = if rtl {
                            hdr_rect.right() - pill_w
                        } else {
                            hdr_rect.left()
                        };
                        let pill_rect = Rect::from_min_size(
                            pos2(pill_x, hdr_rect.center().y - 10.0),
                            vec2(pill_w, 20.0),
                        );
                        ui.painter()
                            .rect_filled(pill_rect, CornerRadius::same(10), badge_bg);
                        ui.painter().galley(
                            pos2(
                                pill_rect.center().x - badge_galley.size().x * 0.5,
                                pill_rect.center().y - badge_galley.size().y * 0.5,
                            ),
                            badge_galley,
                            badge_color,
                        );
                        ui.painter().text(
                            pos2(from_end(hdr_rect, rtl, 0.0), hdr_rect.center().y),
                            end_align(rtl),
                            format!("{surah_name} · {}", num(ayah)),
                            theme::ui_medium(11.0),
                            theme.gold,
                        );

                        ui.add_space(8.0);
                        widgets::hairline(ui, theme, inner_w);
                        ui.add_space(8.0);

                        // Body: concise word meaning (never repeats the bare word in large type).
                        match (preview, entry) {
                            (
                                Some(WordMeaningPreview::Word {
                                    context_phrase,
                                    meaning,
                                    ..
                                }),
                                _,
                            ) => {
                                if let Some(phrase) = context_phrase {
                                    let phrase_line =
                                        i18n::t_args("mushaf.in_phrase", &[("phrase", &phrase)]);
                                    ui.label(
                                        RichText::new(phrase_line)
                                            .font(theme::ui(10.5))
                                            .color(theme.text_muted),
                                    );
                                    ui.add_space(4.0);
                                }
                                draw_arabic_paragraph(
                                    ui,
                                    &meaning,
                                    theme::arabic(13.5),
                                    theme.text,
                                    inner_w,
                                );
                            }
                            (Some(WordMeaningPreview::AyahSummary { meaning }), _) => {
                                draw_arabic_paragraph(
                                    ui,
                                    &meaning,
                                    theme::arabic(12.5),
                                    theme.text_secondary,
                                    inner_w,
                                );
                            }
                            (None, Some(AyahTafsirEntry::Failed(_))) => {
                                ui.label(
                                    RichText::new(i18n::t("mushaf.meaning_unavailable"))
                                        .font(theme::ui(12.0))
                                        .color(theme.text_muted),
                                );
                            }
                            (None, _) => {
                                ui.label(
                                    RichText::new(i18n::t("mushaf.meaning_loading"))
                                        .font(theme::ui(12.0))
                                        .color(theme.text_muted),
                                );
                            }
                        }

                        ui.add_space(8.0);
                        let hint = if focus {
                            i18n::t("mushaf.hover_focus_hint")
                        } else {
                            i18n::t("mushaf.hover_hint")
                        };
                        ui.label(
                            RichText::new(hint)
                                .font(theme::ui(10.0))
                                .color(with_alpha(theme.text_muted, 185)),
                        );
                    });
                });
        });
    ui.ctx()
        .data_mut(|d| d.insert_temp(h_id, area_resp.response.rect.height()));
}

fn is_arabic_diacritic(ch: char) -> bool {
    matches!(
        ch,
        '\u{0610}'..='\u{061A}'
            | '\u{064B}'..='\u{065F}'
            | '\u{0670}'
            | '\u{06D6}'..='\u{06ED}'
            | '\u{0640}'
    )
}

fn normalize_arabic_for_match(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if is_arabic_diacritic(ch) {
            continue;
        }
        let mapped = match ch {
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ى' => 'ي',
            'ة' => 'ه',
            'ؤ' => 'و',
            'ئ' => 'ي',
            c if c.is_alphanumeric() => c,
            _ => continue,
        };
        out.push(mapped);
    }
    out
}

fn strip_clitic_prefix(norm: &str) -> &str {
    for prefix in ['و', 'ف', 'ب', 'ك', 'ل'] {
        if let Some(rest) = norm.strip_prefix(prefix)
            && rest.chars().count() >= 3
        {
            return rest;
        }
    }
    norm
}

/// Extract `{phrase}؛ أي: meaning` / `{phrase}: meaning` glosses from the
/// bundled word-meanings text (`asseraj-fi-bayan-gharib-alquran`).
fn extract_word_glosses(text: &str) -> Vec<(String, String)> {
    let mut results = Vec::new();
    let mut cursor = text;
    while let Some(open) = cursor.find('{') {
        let after_open = &cursor[open + 1..];
        let Some(close) = after_open.find('}') else {
            break;
        };
        let phrase = after_open[..close].trim();
        let after_close = &after_open[close + 1..];
        cursor = after_close;

        // Skip verse number markers like `{1}` or `{1 ـ 3}`.
        let norm_phrase = normalize_arabic_for_match(phrase);
        if norm_phrase.is_empty() || norm_phrase.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }

        let trimmed = after_close.trim_start();
        let gloss_start = if let Some(rest) = trimmed.strip_prefix("؛ أي:") {
            Some(rest)
        } else if let Some(rest) = trimmed.strip_prefix("؛ أي") {
            Some(rest.trim_start_matches(':'))
        } else {
            trimmed.strip_prefix(':')
        };

        let Some(rest) = gloss_start else {
            continue;
        };
        let end = rest.find(['{', '\n']).unwrap_or(rest.len());
        let gloss = rest[..end].trim();
        if !gloss.is_empty() {
            results.push((phrase.to_owned(), gloss.to_owned()));
        }
    }
    results
}

fn shorten_meaning(raw: &str, max_chars: usize) -> String {
    let cleaned = raw
        .trim()
        .trim_start_matches(['؛', ':', '،', '.', ' '])
        .trim_end_matches(['؛', ':', '،', ' ']);
    // Take the first concise clause if an alternative explanation follows.
    let mut slice = cleaned;
    for sep in ["، أو:", " أو: ", "\n"] {
        if let Some(pos) = slice.find(sep)
            && slice[..pos].chars().count() >= 18
        {
            slice = slice[..pos].trim();
        }
    }
    if let Some(pos) = slice.find('.')
        && slice[..pos].chars().count() >= 18
    {
        slice = slice[..pos].trim();
    }
    let slice = slice.trim_end_matches(['؛', ':', '،', '.', ' ']);
    if slice.chars().count() <= max_chars {
        return slice.to_owned();
    }
    let mut taken = String::new();
    let mut last_space = 0usize;
    for (count, ch) in slice.chars().enumerate() {
        if count >= max_chars {
            break;
        }
        if ch.is_whitespace() {
            last_space = taken.len();
        }
        taken.push(ch);
    }
    if last_space > 0 {
        taken.truncate(last_space);
    }
    format!("{}…", taken.trim_end_matches(['؛', ':', '،', '.', ' ']))
}

fn brief_word_meaning(bundle: &AyahTafsirBundle, word: &PageWord) -> WordMeaningPreview {
    let target_raw = if !word.uthmani.trim().is_empty() {
        word.uthmani.as_str()
    } else {
        word.text.as_str()
    };
    let target_norm = normalize_arabic_for_match(target_raw);
    let target_stem = strip_clitic_prefix(&target_norm);

    if let Some(words_text) = &bundle.word_meanings
        && !target_norm.is_empty()
    {
        let glosses = extract_word_glosses(words_text);
        let mut best: Option<(usize, &String, &String)> = None;
        for (phrase, gloss) in &glosses {
            let tokens: Vec<String> = phrase
                .split_whitespace()
                .map(normalize_arabic_for_match)
                .filter(|t| !t.is_empty())
                .collect();
            let exact = tokens.iter().any(|t| t == &target_norm);
            let stem = !exact
                && target_stem.chars().count() >= 3
                && tokens.iter().any(|t| {
                    let ts = strip_clitic_prefix(t);
                    ts == target_stem || t == target_stem
                });
            if exact || stem {
                // Prefer exact matches and the shortest (most specific) phrase.
                let score = tokens.len() * 2 + usize::from(!exact);
                if best.is_none_or(|(best_score, _, _)| score < best_score) {
                    best = Some((score, phrase, gloss));
                }
            }
        }
        if let Some((_, phrase, gloss)) = best {
            let phrase_tokens = phrase.split_whitespace().count();
            let badge = if phrase_tokens <= 1 {
                i18n::t("mushaf.badge_word")
            } else {
                i18n::t("mushaf.badge_phrase")
            };
            let context_phrase = if phrase_tokens > 1 {
                Some(arabic::clean(phrase))
            } else {
                None
            };
            return WordMeaningPreview::Word {
                badge,
                context_phrase,
                meaning: shorten_meaning(gloss, 108),
            };
        }
    }

    WordMeaningPreview::AyahSummary {
        meaning: shorten_meaning(&bundle.mukhtasar, 112),
    }
}

// ---------------------------------------------------------------------------
// Ayah card (repo text + copy + optional التفسير)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn ayah_card(
    app: &mut App,
    ui: &mut Ui,
    theme: &Theme,
    surah: u8,
    ayah: u16,
    current_page: u16,
    width: f32,
    fixed_height: Option<f32>,
    reduced: bool,
) {
    let max_ayah = ayah_count(surah).unwrap_or(ayah);
    let surah_label = surah_display_name(surah);
    let entry_state = app.ayah_tafsirs.get(&(surah, ayah)).cloned();

    // Display (`qpc`) and copy (`rasm_uthmani`) text come straight from the
    // bundled by-page word index. No external text source is consulted for
    // the Mushaf tab; tafsir is the only external data and stays on demand.
    let target_page = app
        .quran_svg
        .page_for_ayah(surah, ayah)
        .unwrap_or(current_page);
    let text_pair = app
        .quran_svg
        .ayah_text_on_page(current_page, surah, ayah)
        .or_else(|| {
            if target_page != current_page {
                app.quran_svg.ayah_text_on_page(target_page, surah, ayah)
            } else {
                None
            }
        });
    let loading_text = text_pair.is_none()
        && !app.quran_svg.has_page_failed(target_page)
        && app.quran_svg.page_words(target_page).is_none()
        && app.quran_svg.is_page_pending(target_page);
    let display_text = text_pair.as_ref().map(|(display, _)| display.clone());
    let copy_text = text_pair.as_ref().map(|(_, copy)| copy.clone());

    let tafsir_open_id = Id::unique(TAFSIR_OPEN_ID);
    let tafsir_open: bool = ui
        .ctx()
        .data(|d| d.get_temp(tafsir_open_id).unwrap_or(false));
    let tab_id = Id::unique(TAFSIR_TAB_ID);
    let mut active_tab: u8 = ui.ctx().data(|d| d.get_temp(tab_id).unwrap_or(1));

    let mut close_panel = false;
    let mut goto_ayah: Option<u16> = None;
    let mut retry_tafsir = false;
    let mut toggle_tafsir = false;
    let mut chosen_tafsir_book: Option<&'static str> = None;
    let mut copy_clicked = false;
    let mut preview_reciter: Option<crate::api::Reciter> = None;
    let compare_open_id = Id::unique("mushaf-compare-riwayah-open");
    let mut compare_open: bool = ui
        .ctx()
        .data(|d| d.get_temp(compare_open_id).unwrap_or(false));

    Frame::new()
        .fill(theme.panel)
        .stroke(Stroke::new(1.0, theme.border_strong))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::symmetric(18, 14))
        .show(ui, |ui| {
            let inner_w = (width - 36.0).max(200.0);
            ui.set_width(inner_w);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);

            ui.with_layout(Layout::top_down(widgets::dir_align()), |ui| {
                ui.set_width(inner_w);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);

                // Fixed-height header row (title at start, controls at end).
                let rtl = i18n::is_rtl();
                let (hdr_rect, _) = ui.allocate_exact_size(vec2(inner_w, 32.0), Sense::hover());
                let seg_w = 102.0_f32.min(hdr_rect.width());
                let (btns_rect, title_rect) = if rtl {
                    (
                        Rect::from_min_max(
                            hdr_rect.min,
                            pos2(hdr_rect.left() + seg_w, hdr_rect.bottom()),
                        ),
                        Rect::from_min_max(
                            pos2(
                                (hdr_rect.left() + seg_w + 4.0).min(hdr_rect.right()),
                                hdr_rect.top(),
                            ),
                            hdr_rect.max,
                        ),
                    )
                } else {
                    (
                        Rect::from_min_max(
                            pos2(hdr_rect.right() - seg_w, hdr_rect.top()),
                            hdr_rect.max,
                        ),
                        Rect::from_min_max(
                            hdr_rect.min,
                            pos2(
                                (hdr_rect.right() - seg_w - 4.0).max(hdr_rect.left()),
                                hdr_rect.bottom(),
                            ),
                        ),
                    )
                };
                let title = i18n::t_args(
                    "mushaf.ayah_title",
                    &[("surah", &surah_label), ("ayah", &num(ayah))],
                );
                ui.painter().text(
                    pos2(from_start(title_rect, rtl, 0.0), title_rect.center().y),
                    start_align(rtl),
                    title,
                    theme::ui_semibold(15.0),
                    theme.accent_text,
                );
                ui.scope_builder(
                    eframe::egui::UiBuilder::new()
                        .max_rect(btns_rect)
                        .layout(authored_row()),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if widgets::Btn::icon("x")
                            .ghost()
                            .size(28.0, 28.0)
                            .round(true)
                            .tooltip(i18n::t("mushaf.close_ayah_card"))
                            .show(ui, theme, reduced)
                            .clicked()
                        {
                            close_panel = true;
                        }
                        if widgets::Btn::icon("chevron-left")
                            .surface()
                            .size(28.0, 28.0)
                            .enabled(ayah < max_ayah)
                            .tooltip(i18n::t("player.next_ayah"))
                            .show(ui, theme, reduced)
                            .clicked()
                        {
                            goto_ayah = Some(ayah + 1);
                        }
                        if widgets::Btn::icon("chevron-right")
                            .surface()
                            .size(28.0, 28.0)
                            .enabled(ayah > 1)
                            .tooltip(i18n::t("player.prev_ayah"))
                            .show(ui, theme, reduced)
                            .clicked()
                        {
                            goto_ayah = Some(ayah - 1);
                        }
                    },
                );

                ui.add_space(10.0);
                widgets::hairline(ui, theme, inner_w);
                ui.add_space(10.0);

                let mut scroll = ScrollArea::vertical()
                    .id_salt(("mushaf-ayah-card-scroll", surah, ayah, tafsir_open))
                    .auto_shrink([false, false]);
                if let Some(fh) = fixed_height {
                    scroll = scroll.max_height((fh - 92.0).max(180.0));
                }
                scroll.show(ui, |ui| {
                    let content_w = (inner_w - 8.0).max(160.0);
                    ui.set_width(content_w);
                    ui.with_layout(Layout::top_down(widgets::dir_align()), |ui| {
                        ui.set_width(content_w);
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);

                        // Action buttons: copy ayah + optional tafsir stay at
                        // the top of the card so they remain visible for long ayat.
                        ui.allocate_ui_with_layout(
                            vec2(content_w, 30.0),
                            widgets::dir_row_layout(Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                let mut copy_btn = widgets::Btn::label(i18n::t("mushaf.copy_ayah"))
                                    .with_icon("copy")
                                    .height(30.0)
                                    .font_size(11.5);
                                if copy_text.is_none() {
                                    copy_btn = copy_btn.enabled(false);
                                }
                                if copy_btn
                                    .surface()
                                    .tooltip(i18n::t("mushaf.copy_ayah_tip"))
                                    .show(ui, theme, reduced)
                                    .clicked()
                                {
                                    copy_clicked = true;
                                }
                                let tafsir_btn = widgets::Btn::label(i18n::t("mushaf.tafsir"))
                                    .with_icon("book-open")
                                    .height(30.0)
                                    .font_size(11.5);
                                let tafsir_btn = if tafsir_open {
                                    tafsir_btn.accent()
                                } else {
                                    tafsir_btn.surface()
                                };
                                if tafsir_btn
                                    .tooltip(if tafsir_open {
                                        i18n::t("mushaf.tafsir_hide_tip")
                                    } else {
                                        i18n::t("mushaf.tafsir_show_tip")
                                    })
                                    .show(ui, theme, reduced)
                                    .clicked()
                                {
                                    toggle_tafsir = true;
                                }
                                let cmp_btn = widgets::Btn::label(i18n::t("mushaf.compare_riwayah"))
                                    .with_icon("volume-2")
                                    .height(30.0)
                                    .font_size(11.5);
                                let cmp_btn = if compare_open {
                                    cmp_btn.accent()
                                } else {
                                    cmp_btn.surface()
                                };
                                if cmp_btn
                                    .tooltip(i18n::t("mushaf.compare_riwayah_tip"))
                                    .show(ui, theme, reduced)
                                    .clicked()
                                {
                                    compare_open = !compare_open;
                                    ui.ctx()
                                        .data_mut(|d| d.insert_temp(compare_open_id, compare_open));
                                }
                            },
                        );
                        if compare_open {
                            ui.add_space(10.0);
                            let active_id = app
                                .active
                                .as_ref()
                                .map(|a| a.reciter.id.as_str())
                                .unwrap_or("");
                            let options: Vec<crate::api::Reciter> = app
                                .catalogs
                                .iter()
                                .flat_map(|c| c.reciters.iter())
                                .filter(|r| {
                                    r.mode() == crate::api::PlaybackMode::AyahByAyah
                                        && r.id != active_id
                                        && r.surahs.contains(&surah)
                                })
                                .take(8)
                                .cloned()
                                .collect();
                            if options.is_empty() {
                                ui.label(
                                    RichText::new(i18n::t("mushaf.compare_none"))
                                        .font(theme::ui(11.5))
                                        .color(theme.text_muted),
                                );
                            } else {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                    for r in options {
                                        let label = match &r.riwayah {
                                            Some(rw) if !rw.trim().is_empty() => {
                                                format!("{} · {}", r.display_name(), rw)
                                            }
                                            _ => r.display_name(),
                                        };
                                        if widgets::Btn::label(&label)
                                            .surface()
                                            .height(26.0)
                                            .font_size(11.0)
                                            .show(ui, theme, reduced)
                                            .clicked()
                                        {
                                            preview_reciter = Some(r);
                                        }
                                    }
                                });
                            }
                        }
                        ui.add_space(16.0);

                        if let Some(display) = &display_text {
                            for para in split_arabic_paragraphs(display) {
                                draw_arabic_paragraph(
                                    ui,
                                    &para,
                                    theme::quran(23.0),
                                    theme.text,
                                    content_w,
                                );
                                ui.add_space(10.0);
                            }
                            ui.label(
                                RichText::new(i18n::t("mushaf.text_source"))
                                    .font(theme::ui(10.5))
                                    .color(theme.text_muted),
                            );
                            ui.add_space(10.0);
                        } else if loading_text {
                            ui.label(
                                RichText::new(i18n::t("mushaf.text_loading"))
                                    .font(theme::ui(12.5))
                                    .color(theme.text_muted),
                            );
                            ui.add_space(12.0);
                        } else {
                            ui.label(
                                RichText::new(i18n::t("mushaf.text_unavailable"))
                                    .font(theme::ui(12.5))
                                    .color(theme.text_muted),
                            );
                            ui.add_space(12.0);
                        }

                        if tafsir_open {
                            ui.add_space(10.0);
                            widgets::hairline(ui, theme, content_w);
                            ui.add_space(10.0);
                            let tabs = [
                                (i18n::t("mushaf.tab_words"), 1u8),
                                (i18n::t("mushaf.tab_mukhtasar"), 0u8),
                            ];
                            if let Some(next) = widgets::segmented(
                                ui,
                                theme,
                                &tabs,
                                active_tab,
                                30.0,
                                11.0,
                                Some(content_w),
                                reduced,
                            ) {
                                active_tab = next;
                                ui.ctx().data_mut(|d| d.insert_temp(tab_id, active_tab));
                            }
                            if active_tab == 0 {
                                ui.add_space(8.0);
                                let current_book = app.selected_tafsir_book.as_str();
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                    for spec in crate::api::tafsir::TAFSIR_BOOKS {
                                        let active_book = current_book == spec.slug;
                                        let label = if i18n::is_rtl() {
                                            spec.label_ar
                                        } else {
                                            spec.label_en
                                        };
                                        let fill = if active_book {
                                            theme.accent_soft
                                        } else {
                                            theme.field
                                        };
                                        let stroke = Stroke::new(
                                            1.0,
                                            if active_book {
                                                theme.accent
                                            } else {
                                                theme.border
                                            },
                                        );
                                        let text_color = if active_book {
                                            theme.accent_text
                                        } else {
                                            theme.text_secondary
                                        };
                                        let btn = eframe::egui::Button::new(
                                            RichText::new(label)
                                                .font(theme::ui_medium(11.0))
                                                .color(text_color),
                                        )
                                        .fill(fill)
                                        .stroke(stroke)
                                        .corner_radius(CornerRadius::same(99))
                                        .min_size(vec2(0.0, 24.0));
                                        if ui.add(btn).clicked() && !active_book {
                                            chosen_tafsir_book = Some(spec.slug);
                                        }
                                    }
                                });
                            }
                            ui.add_space(10.0);
                            if tafsir_body(
                                ui,
                                theme,
                                entry_state.as_ref(),
                                active_tab,
                                content_w,
                                reduced,
                            ) {
                                retry_tafsir = true;
                            }
                        }
                    });
                });
            });
        });

    if let Some(slug) = chosen_tafsir_book {
        app.set_tafsir_book(slug);
    }

    if let Some(reciter) = preview_reciter {
        app.preview_ayah_in_reciter(reciter, surah, ayah);
    }

    if copy_clicked && let Some(copy) = &copy_text {
        ui.ctx().copy_text(copy.clone());
        app.push_toast(i18n::t("toast.ayah_copied"));
    }

    if close_panel {
        app.selected_tafsir_ayah = None;
        ui.ctx().data_mut(|d| d.insert_temp(tafsir_open_id, false));
    } else if let Some(next) = goto_ayah {
        let target_page = app
            .quran_svg
            .page_for_ayah(surah, next)
            .unwrap_or(current_page);
        if target_page != app.mushaf_page {
            app.mushaf_manual_goto_page(target_page);
        }
        if tafsir_open {
            ensure_ayah_tafsir(app, surah, next);
        } else {
            app.select_ayah(surah, next);
        }
    } else if toggle_tafsir {
        let next_open = !tafsir_open;
        ui.ctx()
            .data_mut(|d| d.insert_temp(tafsir_open_id, next_open));
        if next_open {
            ensure_ayah_tafsir(app, surah, ayah);
        }
    } else if retry_tafsir {
        app.retry_ayah_tafsir(surah, ayah);
    }
}

/// Request tafsir for an ayah (retrying a previous failure).
fn ensure_ayah_tafsir(app: &mut App, surah: u8, ayah: u16) {
    if matches!(
        app.ayah_tafsirs.get(&(surah, ayah)),
        Some(AyahTafsirEntry::Failed(_))
    ) {
        app.retry_ayah_tafsir(surah, ayah);
    } else {
        app.open_ayah_tafsir(surah, ayah);
    }
}

/// Existing tafsir content (التفسير المختصر / معاني الكلمات); returns true when
/// the user presses «إعادة المحاولة».
fn tafsir_body(
    ui: &mut Ui,
    theme: &Theme,
    entry: Option<&AyahTafsirEntry>,
    active_tab: u8,
    content_w: f32,
    reduced: bool,
) -> bool {
    let mut retry = false;
    ui.with_layout(Layout::top_down(widgets::dir_align()), |ui| {
        ui.set_width(content_w);
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        match entry {
            Some(AyahTafsirEntry::Ready(bundle)) => {
                if active_tab == 0 {
                    ui.label(
                        RichText::new(&bundle.mukhtasar_source)
                            .font(theme::ui_medium(11.5))
                            .color(theme.gold),
                    );
                    ui.add_space(10.0);
                    for para in split_arabic_paragraphs(&bundle.mukhtasar) {
                        draw_arabic_paragraph(
                            ui,
                            &para,
                            theme::arabic(14.5),
                            theme.text,
                            content_w,
                        );
                        ui.add_space(12.0);
                    }
                } else {
                    if let Some(source) = bundle.word_meanings_source.as_deref() {
                        ui.label(
                            RichText::new(source)
                                .font(theme::ui_medium(11.5))
                                .color(theme.emerald),
                        );
                        ui.add_space(10.0);
                    }
                    if let Some(words) = &bundle.word_meanings {
                        for line in words.lines().map(str::trim).filter(|l| !l.is_empty()) {
                            if let Some((term, meaning)) = line.split_once(':') {
                                let term = term.trim();
                                let meaning = meaning.trim();
                                if !term.is_empty() && !meaning.is_empty() {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        ui.label(
                                            RichText::new(term)
                                                .font(theme::ui_semibold(13.5))
                                                .color(theme.emerald),
                                        );
                                        draw_arabic_paragraph(
                                            ui,
                                            meaning,
                                            theme::arabic(13.5),
                                            theme.text_secondary,
                                            (content_w - 24.0).max(120.0),
                                        );
                                    });
                                    ui.add_space(2.0);
                                    continue;
                                }
                            }
                            draw_arabic_paragraph(
                                ui,
                                line,
                                theme::arabic(13.5),
                                theme.text_secondary,
                                content_w,
                            );
                            ui.add_space(2.0);
                        }
                    } else {
                        ui.label(
                            RichText::new(i18n::t("mushaf.no_words"))
                                .font(theme::ui(12.5))
                                .color(theme.text_muted),
                        );
                    }
                }
            }
            Some(AyahTafsirEntry::Failed(err)) => {
                ui.label(RichText::new(err).font(theme::ui(12.5)).color(theme.error));
                ui.add_space(12.0);
                if widgets::Btn::label(i18n::t("common.retry"))
                    .with_icon("refresh-cw")
                    .accent()
                    .height(30.0)
                    .show(ui, theme, reduced)
                    .clicked()
                {
                    retry = true;
                }
            }
            _ => {
                ui.label(
                    RichText::new(i18n::t("mushaf.tafsir_loading"))
                        .font(theme::ui(12.5))
                        .color(theme.text_muted),
                );
            }
        }
    });
    retry
}

// ---------------------------------------------------------------------------
// Bottom page navigation bar
// ---------------------------------------------------------------------------

