#[derive(Clone, Debug)]
struct AsbabEntry {
    ayahs: Vec<u16>,
    occasions: Vec<String>,
}

#[derive(Clone, Debug, Default)]
struct SurahInfoData {
    chapter_overview: Option<String>,
    source_name: Option<String>,
    asbab: Vec<AsbabEntry>,
    error: Option<String>,
}

#[derive(Clone, Debug)]
enum SurahInfoState {
    Loading,
    Ready(SurahInfoData),
}

fn surah_info_store() -> &'static std::sync::Mutex<std::collections::HashMap<u8, SurahInfoState>> {
    static STORE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<u8, SurahInfoState>>,
    > = std::sync::OnceLock::new();
    STORE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                if !out.ends_with(' ') && !out.ends_with('\n') {
                    out.push(' ');
                }
            }
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn ensure_surah_info_loaded(app: &App, surah: u8, ctx: &eframe::egui::Context) {
    if let Ok(mut map) = surah_info_store().lock() {
        if map.contains_key(&surah) {
            return;
        }
        map.insert(surah, SurahInfoState::Loading);
    } else {
        return;
    }

    let ctx_bg = ctx.clone();
    app.rt.spawn(async move {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(12))
            .build()
            .ok();
        let mut data = SurahInfoData::default();
        if let Some(client) = client {
            // Use ONLY authenticated Arabic Asbab al-Nuzul dataset (no English fallback).
            let asbab_url = format!(
                "https://raw.githubusercontent.com/mostafaahmed97/asbab-al-nuzul-dataset/main/data/structured/json/{surah:03}.json"
            );
            if let Ok(resp) = client.get(&asbab_url).send().await
                && resp.status().is_success()
                && let Ok(arr) = resp.json::<serde_json::Value>().await
                && let Some(items) = arr.as_array()
            {
                for item in items {
                    let ayahs: Vec<u16> = item
                        .get("ayahs")
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_u64().map(|n| n as u16))
                                .collect()
                        })
                        .unwrap_or_default();
                    let occasions: Vec<String> = item
                        .get("occasions")
                        .and_then(|v| v.as_array())
                        .map(|a| {
                            a.iter()
                                .filter_map(|x| x.as_str().map(|s| s.trim().to_owned()))
                                .filter(|s| !s.is_empty())
                                .collect()
                        })
                        .unwrap_or_default();
                    if !occasions.is_empty() {
                        data.asbab.push(AsbabEntry { ayahs, occasions });
                    }
                }
            }

            if data.chapter_overview.is_none() && data.asbab.is_empty() {
                data.error = Some("تعذّر تحميل التفاصيل الإضافية حاليًا. تحقق من الاتصال بالإنترنت.".to_owned());
            }
        } else {
            data.error = Some("تعذّر تهيئة الاتصال بالإنترنت.".to_owned());
        }

        if let Ok(mut map) = surah_info_store().lock() {
            map.insert(surah, SurahInfoState::Ready(data));
        }
        ctx_bg.request_repaint();
    });
}

fn surah_info_panel(app: &mut App, ui: &mut Ui, theme: &Theme, inner_w: f32, surah: u8, max_scroll_h: f32) {
    ensure_surah_info_loaded(app, surah, ui.ctx());
    let rtl = i18n::is_rtl();

    // Instant built-in metadata strip
    if let Some(meta) = crate::data::surah_meta(surah) {
        let rev_lbl = if meta.revelation == "makki" {
            if rtl { "مكية" } else { "Makki" }
        } else if rtl {
            "مدنية"
        } else {
            "Madani"
        };
        let summary = format!(
            "سورة {}  ·  {}  ·  {} آية  ·  ترتيب {}",
            meta.arabic,
            rev_lbl,
            num(meta.ayah_count),
            num(surah)
        );
        let (pill_r, _) = ui.allocate_exact_size(vec2(inner_w.max(160.0), 34.0), Sense::hover());
        ui.painter().rect(
            pill_r,
            CornerRadius::same(8),
            theme.accent_soft,
            Stroke::new(1.0, theme.border),
            StrokeKind::Inside,
        );
        ui.painter().text(
            pill_r.center(),
            Align2::CENTER_CENTER,
            summary,
            theme::ui_semibold(12.0),
            theme.accent_text,
        );
        ui.add_space(8.0);
    }

    let mut asbab_fs = app.settings.asbab_font_size.clamp(11.5, 24.0);
    let mut asbab_lg = app.settings.asbab_line_gap.clamp(2.0, 18.0);
    let mut prefs_changed = false;
    ui.allocate_ui_with_layout(
        vec2(inner_w.max(160.0), 28.0),
        widgets::dir_row_layout(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.label(
                RichText::new(if rtl { "الخط:" } else { "Font:" })
                    .font(theme::ui(11.0))
                    .color(theme.text_muted),
            );
            if widgets::Btn::label("A-")
                .surface()
                .height(24.0)
                .font_size(11.0)
                .show(ui, theme, app.settings.reduced_motion)
                .clicked()
            {
                asbab_fs = (asbab_fs - 1.0).max(11.5);
                prefs_changed = true;
            }
            ui.label(
                RichText::new(format!("{:.0}", asbab_fs))
                    .font(theme::mono(11.0))
                    .color(theme.accent_text),
            );
            if widgets::Btn::label("A+")
                .surface()
                .height(24.0)
                .font_size(11.0)
                .show(ui, theme, app.settings.reduced_motion)
                .clicked()
            {
                asbab_fs = (asbab_fs + 1.0).min(24.0);
                prefs_changed = true;
            }
            ui.add_space(8.0);
            ui.label(
                RichText::new(if rtl { "السطور:" } else { "Lines:" })
                    .font(theme::ui(11.0))
                    .color(theme.text_muted),
            );
            if widgets::Btn::label("-")
                .surface()
                .height(24.0)
                .font_size(11.5)
                .show(ui, theme, app.settings.reduced_motion)
                .clicked()
            {
                asbab_lg = (asbab_lg - 2.0).max(2.0);
                prefs_changed = true;
            }
            if widgets::Btn::label("+")
                .surface()
                .height(24.0)
                .font_size(11.5)
                .show(ui, theme, app.settings.reduced_motion)
                .clicked()
            {
                asbab_lg = (asbab_lg + 2.0).min(18.0);
                prefs_changed = true;
            }
        },
    );
    if prefs_changed {
        app.settings.asbab_font_size = asbab_fs;
        app.settings.asbab_line_gap = asbab_lg;
        app.settings.save();
    }
    ui.add_space(8.0);

    let state = surah_info_store()
        .lock()
        .ok()
        .and_then(|map| map.get(&surah).cloned());

    ScrollArea::vertical()
        .id_salt(("mushaf-surah-info-scroll", surah))
        .auto_shrink([false, false])
        .max_height(max_scroll_h)
        .show(ui, |ui| {
            ui.set_width((inner_w - 8.0).max(180.0));
            match state {
                None | Some(SurahInfoState::Loading) => {
                    ui.label(
                        RichText::new(if rtl {
                            "جارٍ تحميل معلومات السورة وأسباب النزول..."
                        } else {
                            "Loading surah info and occasions of revelation..."
                        })
                        .font(theme::ui(12.0))
                        .color(theme.text_muted),
                    );
                }
                Some(SurahInfoState::Ready(data)) => {
                    if let Some(overview) = data.chapter_overview {
                        ui.label(
                            RichText::new(if rtl {
                                "نبذة وأسباب التسمية"
                            } else {
                                "Overview & Naming"
                            })
                            .font(theme::ui_semibold(12.5))
                            .color(theme.text),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(overview)
                                .font(theme::ui(asbab_fs))
                                .line_height(Some(asbab_fs + asbab_lg))
                                .color(theme.text_secondary),
                        );
                        if let Some(src) = data.source_name {
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(format!("المصدر: {src}"))
                                    .font(theme::ui(10.0))
                                    .color(theme.text_muted),
                            );
                        }
                        ui.add_space(12.0);
                    }

                    if !data.asbab.is_empty() {
                        ui.label(
                            RichText::new(if rtl {
                                "أسباب النزول"
                            } else {
                                "Occasions of Revelation"
                            })
                            .font(theme::ui_semibold(12.5))
                            .color(theme.text),
                        );
                        ui.add_space(6.0);
                        for entry in &data.asbab {
                            let ayah_label = if entry.ayahs.len() == 1 {
                                format!("آية {}", num(entry.ayahs[0]))
                            } else if let (Some(first), Some(last)) =
                                (entry.ayahs.first(), entry.ayahs.last())
                            {
                                format!("الآيات {}–{}", num(*first), num(*last))
                            } else {
                                String::new()
                            };
                            Frame::new()
                                .fill(theme.elevated)
                                .stroke(Stroke::new(1.0, theme.border))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::symmetric(12, 10))
                                .show(ui, |ui| {
                                    ui.set_width((inner_w - 34.0).max(160.0));
                                    if !ayah_label.is_empty() {
                                        ui.label(
                                            RichText::new(ayah_label)
                                                .font(theme::ui_semibold(11.5))
                                                .color(theme.accent_text),
                                        );
                                        ui.add_space(4.0);
                                    }
                                    for (idx, occ) in entry.occasions.iter().enumerate() {
                                        if idx > 0 {
                                            ui.add_space((asbab_lg * 0.85).max(4.0));
                                        }
                                        ui.label(
                                            RichText::new(occ)
                                                .font(theme::ui(asbab_fs))
                                                .line_height(Some(asbab_fs + asbab_lg))
                                                .color(theme.text_secondary),
                                        );
                                    }
                                });
                            ui.add_space(6.0);
                        }
                    } else if data.error.is_none() {
                        ui.label(
                            RichText::new(if rtl {
                                "لا توجد أسباب نزول مسجّلة لهذه السورة في المصدر."
                            } else {
                                "No recorded occasions of revelation for this surah."
                            })
                            .font(theme::ui(11.5))
                            .color(theme.text_muted),
                        );
                    }

                    if let Some(err) = data.error {
                        ui.label(
                            RichText::new(err)
                                .font(theme::ui(11.5))
                                .color(theme.text_muted),
                        );
                    }
                }
            }
        });
}
