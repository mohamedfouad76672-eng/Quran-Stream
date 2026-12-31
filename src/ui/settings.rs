//! Left-hand settings sheet (RTL, Arabic): appearance, audio, downloads,
//! notifications, language, accessibility, storage, and about.
//!
//! The sheet is an overlay (scrim + panel) so it never reflows the surah view.
//! Every toggle acts immediately.

use eframe::egui::{
    Align, Area, Color32, Context, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, Order,
    Rect, Response, RichText, Role, ScrollArea, Sense, Shadow, Stroke, StrokeKind, Ui, WidgetInfo,
    pos2, vec2,
};

use crate::app::{APP_VERSION, App, Language, ThemeMode, format_bytes, format_bytes_ltr};
use crate::ui::theme::{self, Theme};
use crate::ui::{i18n, icons, num, num_ltr, widgets};

const SHEET_WIDTH: f32 = 456.0;
const SHEET_MARGIN_X: i8 = 24;
const SHEET_MARGIN_Y: i8 = 20;

pub fn show(app: &mut App, ctx: &Context) {
    if !app.settings_open {
        return;
    }
    let mut theme = app.theme.clone();
    let reduced = app.settings.reduced_motion;
    let screen = ctx.content_rect();
    if screen.width() < 40.0 || screen.height() < 40.0 {
        return;
    }
    let width = SHEET_WIDTH.min(screen.width() - 16.0).max(260.0);

    // Scrim: clicking outside the sheet closes it.
    let scrim = Area::new(Id::unique("settings-scrim"))
        .order(Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, response) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, theme.scrim);
            response
        });
    if scrim.inner.clicked() {
        app.settings_open = false;
        app.settings_device_open = false;
        return;
    }

    let inner_width = width - f32::from(SHEET_MARGIN_X) * 2.0;
    let inner_height = screen.height() - f32::from(SHEET_MARGIN_Y) * 2.0;
    // The sheet slides in from the start-side edge (left in RTL, right in LTR)
    // and is rounded on its inner-facing side.
    let rtl = i18n::is_rtl();
    let sheet_pos = pos2(
        if rtl {
            screen.left()
        } else {
            screen.right() - width
        },
        screen.top(),
    );

    Area::new(Id::unique("settings-sheet"))
        .order(Order::Foreground)
        .fixed_pos(sheet_pos)
        .show(ctx, |ui| {
            sheet_frame(&theme, rtl).show(ui, |ui| {
                ui.set_width(inner_width);
                ui.set_min_height(inner_height);
                ui.set_max_height(inner_height);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                ui.allocate_ui_with_layout(
                    vec2(inner_width, inner_height),
                    Layout::top_down(widgets::dir_align()),
                    |ui| {
                        ui.set_width(inner_width);
                        ui.set_max_height(inner_height);
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);

                        // Header: title at the start edge, close button at the far edge.
                        let (hdr_rect, _) =
                            ui.allocate_exact_size(vec2(inner_width, 32.0), Sense::hover());
                        let (close_rect, title_pos, title_align) = if rtl {
                            (
                                Rect::from_min_max(
                                    hdr_rect.min,
                                    pos2(hdr_rect.left() + 34.0, hdr_rect.bottom()),
                                ),
                                pos2(hdr_rect.right(), hdr_rect.center().y),
                                eframe::egui::Align2::RIGHT_CENTER,
                            )
                        } else {
                            (
                                Rect::from_min_max(
                                    pos2(hdr_rect.right() - 34.0, hdr_rect.top()),
                                    hdr_rect.max,
                                ),
                                pos2(hdr_rect.left(), hdr_rect.center().y),
                                eframe::egui::Align2::LEFT_CENTER,
                            )
                        };
                        ui.painter().text(
                            title_pos,
                            title_align,
                            i18n::t("settings.title"),
                            theme::ui_semibold(18.0),
                            theme.text,
                        );
                        ui.scope_builder(
                            eframe::egui::UiBuilder::new()
                                .max_rect(close_rect)
                                .layout(widgets::dir_row_layout(Align::Center)),
                            |ui| {
                                let close = widgets::Btn::icon("x")
                                    .size(28.0, 28.0)
                                    .round(true)
                                    .tooltip(i18n::t("settings.close"))
                                    .show(ui, &theme, reduced);
                                if close.clicked() {
                                    app.settings_open = false;
                                    app.settings_device_open = false;
                                }
                            },
                        );
                        ui.add_space(10.0);

                        // Clean 4-tab category bar inside Settings for fast navigation.
                        let tab_id = Id::unique("settings-active-tab");
                        let mut active_tab: u8 = ctx.data(|d| d.get_temp(tab_id).unwrap_or(0));
                        let tabs = [
                            (i18n::t("settings.tab.appearance"), 0u8),
                            (i18n::t("settings.tab.audio"), 1u8),
                            (i18n::t("settings.tab.storage"), 2u8),
                            (i18n::t("settings.tab.system"), 3u8),
                        ];
                        if let Some(next_tab) = widgets::segmented(
                            ui,
                            &theme,
                            &tabs,
                            active_tab,
                            32.0,
                            12.0,
                            Some(inner_width),
                            reduced,
                        ) {
                            active_tab = next_tab;
                            ctx.data_mut(|d| d.insert_temp(tab_id, active_tab));
                        }

                        ui.add_space(14.0);
                        widgets::hairline(ui, &theme, inner_width);
                        ui.add_space(14.0);

                        let scroll_height = (inner_height - 108.0).max(60.0);
                        let card_inner = (inner_width - 36.0).max(160.0);
                        ScrollArea::vertical()
                            .id_salt(("settings-scroll", active_tab))
                            .auto_shrink([false, false])
                            .max_height(scroll_height)
                            .show(ui, |ui| {
                                ui.set_width(inner_width);
                                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                                ui.with_layout(Layout::top_down(widgets::dir_align()), |ui| {
                                    ui.set_width(inner_width);
                                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);

                                    match active_tab {
                                        0 => {
                                            setting_card(ui, &theme, inner_width, |ui| {
                                                appearance_section(
                                                    app, ui, &theme, reduced, card_inner,
                                                );
                                            });
                                            if app.theme.kind != theme.kind
                                                || app.theme.accent != theme.accent
                                            {
                                                theme = app.theme.clone();
                                            }
                                            ui.add_space(18.0);
                                            setting_card(ui, &theme, inner_width, |ui| {
                                                visualizer_section(
                                                    app, ui, &theme, reduced, card_inner,
                                                );
                                            });
                                            ui.add_space(18.0);
                                            setting_card(ui, &theme, inner_width, |ui| {
                                                reading_tajweed_section(
                                                    app, ui, &theme, reduced, card_inner,
                                                );
                                            });
                                            ui.add_space(18.0);
                                            setting_card(ui, &theme, inner_width, |ui| {
                                                accessibility_section(
                                                    app, ui, &theme, reduced, card_inner,
                                                );
                                            });
                                            if app.theme.kind != theme.kind
                                                || app.theme.accent != theme.accent
                                            {
                                                theme = app.theme.clone();
                                            }
                                        }
                                        1 => {
                                            setting_card(ui, &theme, inner_width, |ui| {
                                                audio_extra_section(
                                                    app, ui, &theme, reduced, card_inner,
                                                );
                                            });
                                            ui.add_space(18.0);
                                            setting_card(ui, &theme, inner_width, |ui| {
                                                output_section(
                                                    app, ui, &theme, reduced, card_inner,
                                                );
                                            });
                                        }
                                        2 => {
                                            setting_card(ui, &theme, inner_width, |ui| {
                                                storage_section(
                                                    app, ui, &theme, reduced, card_inner,
                                                );
                                            });
                                            ui.add_space(18.0);
                                            setting_card(ui, &theme, inner_width, |ui| {
                                                downloads_section(
                                                    app, ui, &theme, reduced, card_inner,
                                                );
                                            });
                                        }
                                        _ => {
                                            setting_card(ui, &theme, inner_width, |ui| {
                                                language_section(
                                                    app, ui, &theme, reduced, card_inner,
                                                );
                                            });
                                            ui.add_space(18.0);
                                            setting_card(ui, &theme, inner_width, |ui| {
                                                notifications_section(
                                                    app, ui, &theme, reduced, card_inner,
                                                );
                                            });
                                            ui.add_space(18.0);
                                            setting_card(ui, &theme, inner_width, |ui| {
                                                account_sync_section(
                                                    app, ui, &theme, reduced, card_inner,
                                                );
                                            });
                                            ui.add_space(18.0);
                                            setting_card(ui, &theme, inner_width, |ui| {
                                                about_section(app, ui, &theme, card_inner);
                                            });
                                        }
                                    }
                                    ui.add_space(14.0);
                                });
                            });
                    },
                );
            });
        });
}

fn sheet_frame(theme: &Theme, rtl: bool) -> Frame {
    let radius = if rtl {
        CornerRadius {
            nw: 0,
            sw: 0,
            ne: 14,
            se: 14,
        }
    } else {
        CornerRadius {
            nw: 14,
            sw: 14,
            ne: 0,
            se: 0,
        }
    };
    Frame::new()
        .fill(theme.panel)
        .stroke(Stroke::new(1.0, theme.border_strong))
        .corner_radius(radius)
        .inner_margin(Margin {
            left: SHEET_MARGIN_X,
            right: SHEET_MARGIN_X,
            top: SHEET_MARGIN_Y,
            bottom: SHEET_MARGIN_Y,
        })
        .shadow(Shadow {
            offset: [if rtl { 6 } else { -6 }, 0],
            blur: 32,
            spread: 0,
            color: theme.shadow,
        })
}

#[allow(dead_code)]
fn section_gap(ui: &mut Ui) {
    ui.add_space(16.0);
}

fn setting_card(ui: &mut Ui, theme: &Theme, width: f32, add_contents: impl FnOnce(&mut Ui)) {
    let inner = (width - 36.0).max(160.0);
    Frame::new()
        .fill(theme.elevated)
        .stroke(Stroke::new(1.0, theme.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::symmetric(18, 18))
        .show(ui, |ui| {
            ui.set_width(inner);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.with_layout(Layout::top_down(widgets::dir_align()), |ui| {
                ui.set_width(inner);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                add_contents(ui);
            });
        });
}

fn section_title(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.label(
        RichText::new(text)
            .font(theme::ui_semibold(11.5))
            .color(theme.text_muted),
    );
    ui.add_space(8.0);
}

fn field_title(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.label(
        RichText::new(text)
            .font(theme::ui_medium(13.5))
            .color(theme.text),
    );
    ui.add_space(2.0);
}

fn field_description(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.label(
        RichText::new(text)
            .font(theme::ui(11.5))
            .color(theme.text_muted),
    );
}

// ---------------------------------------------------------------------------
// Appearance
// ---------------------------------------------------------------------------

fn appearance_section(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool, width: f32) {
    section_title(ui, theme, i18n::t("settings.appearance.section"));

    field_title(ui, theme, i18n::t("settings.theme.title"));
    field_description(ui, theme, i18n::t("settings.theme.desc"));
    ui.add_space(8.0);
    let options = [
        (i18n::t("theme.dark"), ThemeMode::Dark),
        (i18n::t("theme.light"), ThemeMode::Light),
        (i18n::t("theme.auto"), ThemeMode::System),
    ];
    if let Some(mode) = widgets::segmented(
        ui,
        theme,
        &options,
        app.settings.theme_mode,
        32.0,
        12.5,
        Some(width),
        reduced,
    ) && mode != app.settings.theme_mode
    {
        app.set_theme_mode(mode);
    }

    ui.add_space(14.0);
    field_title(ui, theme, i18n::t("settings.accent.title"));
    field_description(ui, theme, i18n::t("settings.accent.desc"));
    ui.add_space(8.0);
    accent_swatches(app, ui, theme, width);
}

fn viz_slider_row(
    ui: &mut Ui,
    theme: &Theme,
    width: f32,
    label: &str,
    value: f32,
    min: f32,
    max: f32,
) -> Option<f32> {
    let mut pct = (value * 100.0).round();
    let rtl = i18n::is_rtl();
    let (lbl_row, _) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
    ui.painter().text(
        pos2(
            if rtl { lbl_row.right() } else { lbl_row.left() },
            lbl_row.center().y,
        ),
        if rtl {
            eframe::egui::Align2::RIGHT_CENTER
        } else {
            eframe::egui::Align2::LEFT_CENTER
        },
        label,
        theme::ui_medium(12.5),
        theme.text,
    );
    let pct_text = i18n::t_args("common.percent", &[("n", &num_ltr(pct as u32))]);
    ui.painter().text(
        pos2(
            if rtl { lbl_row.left() } else { lbl_row.right() },
            lbl_row.center().y,
        ),
        if rtl {
            eframe::egui::Align2::LEFT_CENTER
        } else {
            eframe::egui::Align2::RIGHT_CENTER
        },
        pct_text,
        theme::mono(11.5),
        theme.accent_text,
    );
    ui.add_space(6.0);
    let mut changed = None;
    ui.scope(|ui| {
        ui.spacing_mut().slider_width = width;
        let resp = ui.add(
            eframe::egui::Slider::new(&mut pct, (min * 100.0)..=(max * 100.0))
                .show_value(false)
                .trailing_fill(true),
        );
        if resp.changed() {
            changed = Some(pct / 100.0);
        }
    });
    changed
}

fn visualizer_section(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool, width: f32) {
    section_title(ui, theme, i18n::t("settings.viz.section"));
    ui.add_space(10.0);
    if let Some(value) = toggle_row(
        ui,
        theme,
        reduced,
        width,
        i18n::t("settings.viz.enable"),
        i18n::t("settings.viz.enable_desc"),
        i18n::t("settings.viz.enable"),
        app.settings.visualizer_enabled,
    ) {
        app.set_visualizer(value);
    }

    if app.settings.visualizer_enabled {
        ui.add_space(14.0);
        widgets::hairline(ui, theme, width);
        ui.add_space(14.0);

        // Geometric Style picker
        ui.label(
            RichText::new(i18n::t("settings.viz.style"))
                .font(theme::ui_medium(12.5))
                .color(theme.text),
        );
        ui.add_space(8.0);
        let styles = [
            (i18n::t("settings.viz.style.grid"), 0u8),
            (i18n::t("settings.viz.style.star"), 1u8),
            (i18n::t("settings.viz.style.wave"), 2u8),
            (i18n::t("settings.viz.style.hex"), 3u8),
        ];
        if let Some(s) = widgets::segmented(
            ui,
            theme,
            &styles,
            app.settings.visualizer_style,
            30.0,
            11.5,
            Some(width),
            reduced,
        ) {
            app.set_visualizer_style(s);
        }

        ui.add_space(14.0);

        // Dot Shape picker
        ui.label(
            RichText::new(i18n::t("settings.viz.shape"))
                .font(theme::ui_medium(12.5))
                .color(theme.text),
        );
        ui.add_space(8.0);
        let shapes = [
            (i18n::t("settings.viz.shape.circles"), 0u8),
            (i18n::t("settings.viz.shape.diamonds"), 1u8),
        ];
        if let Some(sh) = widgets::segmented(
            ui,
            theme,
            &shapes,
            app.settings.visualizer_shape,
            30.0,
            11.5,
            Some(width),
            reduced,
        ) {
            app.set_visualizer_shape(sh);
        }

        ui.add_space(16.0);
        widgets::hairline(ui, theme, width);
        ui.add_space(14.0);

        // Intensity, Density, Speed sliders
        if let Some(v) = viz_slider_row(
            ui,
            theme,
            width,
            i18n::t("settings.viz.intensity"),
            app.settings.visualizer_intensity,
            0.2,
            2.0,
        ) {
            app.set_visualizer_intensity(v);
        }
        ui.add_space(14.0);
        if let Some(v) = viz_slider_row(
            ui,
            theme,
            width,
            i18n::t("settings.viz.density"),
            app.settings.visualizer_density,
            0.6,
            1.6,
        ) {
            app.set_visualizer_density(v);
        }
        ui.add_space(14.0);
        if let Some(v) = viz_slider_row(
            ui,
            theme,
            width,
            i18n::t("settings.viz.speed"),
            app.settings.visualizer_speed,
            0.3,
            2.0,
        ) {
            app.set_visualizer_speed(v);
        }

        ui.add_space(16.0);
        widgets::hairline(ui, theme, width);
        ui.add_space(14.0);

        // Effect toggles
        if let Some(v) = toggle_row(
            ui,
            theme,
            reduced,
            width,
            i18n::t("settings.viz.glow"),
            i18n::t("settings.viz.glow_desc"),
            i18n::t("settings.viz.glow_a11y"),
            app.settings.visualizer_glow,
        ) {
            app.set_visualizer_glow(v);
        }
        ui.add_space(12.0);
        if let Some(v) = toggle_row(
            ui,
            theme,
            reduced,
            width,
            i18n::t("settings.viz.ripple"),
            i18n::t("settings.viz.ripple_desc"),
            i18n::t("settings.viz.ripple_a11y"),
            app.settings.visualizer_ripple,
        ) {
            app.set_visualizer_ripple(v);
        }
        ui.add_space(12.0);
        if let Some(v) = toggle_row(
            ui,
            theme,
            reduced,
            width,
            i18n::t("settings.viz.beat_rings"),
            i18n::t("settings.viz.beat_rings_desc"),
            i18n::t("settings.viz.beat_rings_a11y"),
            app.settings.visualizer_beat_rings,
        ) {
            app.set_visualizer_beat_rings(v);
        }
        ui.add_space(12.0);
        if let Some(v) = toggle_row(
            ui,
            theme,
            reduced,
            width,
            i18n::t("settings.viz.links"),
            i18n::t("settings.viz.links_desc"),
            i18n::t("settings.viz.links_a11y"),
            app.settings.visualizer_links,
        ) {
            app.set_visualizer_links(v);
        }
        ui.add_space(12.0);
        if let Some(v) = toggle_row(
            ui,
            theme,
            reduced,
            width,
            i18n::t("settings.viz.vignette"),
            i18n::t("settings.viz.vignette_desc"),
            i18n::t("settings.viz.vignette_a11y"),
            app.settings.visualizer_vignette,
        ) {
            app.set_visualizer_vignette(v);
        }
        ui.add_space(12.0);
        if let Some(v) = toggle_row(
            ui,
            theme,
            reduced,
            width,
            i18n::t("settings.viz.parallax"),
            i18n::t("settings.viz.parallax_desc"),
            i18n::t("settings.viz.parallax_a11y"),
            app.settings.visualizer_parallax,
        ) {
            app.set_visualizer_parallax(v);
        }
    }
}

fn accent_swatches(app: &mut App, ui: &mut Ui, theme: &Theme, width: f32) {
    let count = theme::ACCENT_CHOICES.len();
    let swatch = 30.0_f32;
    let gap = ((width - count as f32 * swatch) / (count as f32 - 1.0).max(1.0)).clamp(6.0, 16.0);
    let rtl = i18n::is_rtl();
    let (row, _) = ui.allocate_exact_size(vec2(width, swatch + 4.0), Sense::hover());
    let mut choose: Option<u8> = None;
    for i in 0..count {
        let (key, dark_hex, light_hex) = theme::ACCENT_CHOICES[i];
        let color = theme::rgb_hex(if theme.is_dark() { dark_hex } else { light_hex });
        let x = if rtl {
            row.right() - i as f32 * (swatch + gap) - swatch
        } else {
            row.left() + i as f32 * (swatch + gap)
        };
        let rect = Rect::from_min_size(pos2(x, row.top() + 2.0), vec2(swatch, swatch));
        let id = ui.scope_id().with(("accent-swatch", i));
        let resp = ui.interact(rect, id, Sense::click());
        let selected = app.settings.accent as usize == i;
        let hovered = resp.hovered();
        let clicked = resp.clicked();
        let p = ui.painter();
        if selected {
            p.circle_stroke(rect.center(), swatch * 0.5 + 3.0, Stroke::new(1.5, color));
        }
        p.circle_filled(rect.center(), swatch * 0.5, color);
        if selected {
            icons::paint(p, rect.center(), "check", 14.0, theme.icon_on_accent);
        } else if hovered {
            p.circle_stroke(
                rect.center(),
                swatch * 0.5 + 2.0,
                Stroke::new(1.0, theme.border_strong),
            );
        }
        let tip = i18n::t(key);
        let _ = resp.on_hover_text(tip);
        if clicked {
            choose = Some(i as u8);
        }
    }
    if let Some(index) = choose {
        app.set_accent(index);
    }
}

fn audio_extra_section(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool, width: f32) {
    section_title(ui, theme, i18n::t("settings.audio.section"));

    field_title(ui, theme, i18n::t("settings.audio.speed"));
    field_description(ui, theme, i18n::t("settings.audio.speed_desc"));
    ui.add_space(8.0);
    let current = app.settings.playback_speed;
    let options: [(&str, f32); 5] = [
        ("0.75x", 0.75),
        ("1x", 1.0),
        ("1.25x", 1.25),
        ("1.5x", 1.5),
        ("2x", 2.0),
    ];
    let selected = options
        .iter()
        .map(|(_, speed)| *speed)
        .find(|speed| (speed - current).abs() < 0.01)
        .unwrap_or(1.0);
    if let Some(speed) = widgets::segmented(
        ui,
        theme,
        &options,
        selected,
        32.0,
        12.0,
        Some(width),
        reduced,
    ) && (speed - current).abs() > 0.001
    {
        app.set_speed(speed);
    }

    ui.add_space(14.0);
    if let Some(value) = toggle_row(
        ui,
        theme,
        reduced,
        width,
        i18n::t("settings.audio.gapless"),
        i18n::t("settings.audio.gapless_desc"),
        i18n::t("settings.audio.gapless"),
        app.settings.gapless,
    ) {
        app.settings.gapless = value;
        app.settings.save();
    }
    ui.add_space(12.0);
    if let Some(value) = toggle_row(
        ui,
        theme,
        reduced,
        width,
        i18n::t("settings.audio.autoplay"),
        i18n::t("settings.audio.autoplay_desc"),
        i18n::t("settings.audio.autoplay_a11y"),
        app.settings.auto_play_next,
    ) {
        app.settings.auto_play_next = value;
        app.settings.save();
    }

    ui.add_space(14.0);
    field_title(ui, theme, i18n::t("settings.audio.crossfade"));
    field_description(ui, theme, i18n::t("settings.audio.crossfade_desc"));
    ui.add_space(8.0);
    let fade_options: [(&str, u32); 4] = [
        (i18n::t("common.none"), 0),
        (i18n::t("settings.audio.fade_1s"), 1000),
        (i18n::t("settings.audio.fade_3s"), 3000),
        (i18n::t("settings.audio.fade_5s"), 5000),
    ];
    let fade_selected = fade_options
        .iter()
        .map(|(_, ms)| *ms)
        .find(|ms| *ms == app.settings.crossfade_ms)
        .unwrap_or(0);
    if let Some(ms) = widgets::segmented(
        ui,
        theme,
        &fade_options,
        fade_selected,
        32.0,
        12.0,
        Some(width),
        reduced,
    ) && ms != app.settings.crossfade_ms
    {
        app.settings.crossfade_ms = ms;
        app.settings.save();
    }
}

fn downloads_section(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool, width: f32) {
    section_title(ui, theme, i18n::t("settings.downloads.section"));

    if let Some(value) = toggle_row(
        ui,
        theme,
        reduced,
        width,
        i18n::t("settings.downloads.wifi"),
        i18n::t("settings.downloads.wifi_desc"),
        i18n::t("settings.downloads.wifi"),
        app.settings.wifi_only,
    ) {
        app.settings.wifi_only = value;
        app.settings.save();
    }

    ui.add_space(14.0);
    field_title(ui, theme, i18n::t("settings.downloads.quality"));
    field_description(ui, theme, i18n::t("settings.downloads.quality_desc"));
    ui.add_space(8.0);
    let quality_options: [(&str, u8); 3] = [
        (i18n::t("settings.downloads.q_low"), 0),
        (i18n::t("settings.downloads.q_balanced"), 1),
        (i18n::t("settings.downloads.q_high"), 2),
    ];
    if let Some(quality) = widgets::segmented(
        ui,
        theme,
        &quality_options,
        app.settings.download_quality.min(2),
        32.0,
        12.5,
        Some(width),
        reduced,
    ) && quality != app.settings.download_quality
    {
        app.settings.download_quality = quality;
        app.settings.save();
    }

    ui.add_space(14.0);
    field_title(ui, theme, i18n::t("settings.downloads.location"));
    field_description(ui, theme, i18n::t("settings.downloads.current_path"));
    ui.add_space(4.0);
    let path_inner = (width - 20.0).max(60.0);
    Frame::new()
        .fill(theme.field)
        .stroke(Stroke::new(1.0, theme.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(path_inner);
            ui.allocate_ui_with_layout(
                vec2(path_inner, 0.0),
                widgets::dir_row_layout(Align::Center),
                |ui| {
                    ui.add(
                        eframe::egui::Label::new(
                            RichText::new(app.storage_path_label())
                                .font(theme::mono(10.5))
                                .color(theme.text_secondary),
                        )
                        .wrap(),
                    );
                },
            );
        });
    ui.add_space(8.0);
    let location_options = [
        (i18n::t("settings.downloads.app_data"), false),
        (i18n::t("settings.downloads.downloads_folder"), true),
    ];
    let use_downloads = app.settings.storage_location.is_some();
    if let Some(choice) = widgets::segmented(
        ui,
        theme,
        &location_options,
        use_downloads,
        32.0,
        12.5,
        Some(width),
        reduced,
    ) && choice != use_downloads
    {
        // Moves cached + downloaded files to the new location so offline
        // playback and saved downloads keep working.
        app.set_storage_location(choice);
    }

    ui.add_space(12.0);
    let clear = widgets::Btn::label(i18n::t("settings.downloads.clear_cache"))
        .with_icon("trash-2")
        .danger()
        .surface()
        .height(30.0)
        .font_size(12.0)
        .enabled(app.cache_used > 0)
        .tooltip(i18n::t("settings.downloads.clear_tip"))
        .show(ui, theme, reduced);
    if clear.clicked() {
        app.clear_cache();
    }
    ui.add_space(6.0);
    ui.allocate_ui_with_layout(
        vec2(width, 20.0),
        widgets::dir_row_layout(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(
                RichText::new(i18n::t("settings.downloads.used"))
                    .font(theme::ui(11.0))
                    .color(theme.text_muted),
            );
            ui.label(
                RichText::new(if i18n::is_rtl() {
                    format_bytes(app.cache_used)
                } else {
                    format_bytes_ltr(app.cache_used)
                })
                .font(theme::mono(11.0))
                .color(theme.text_secondary),
            );
        },
    );
}

fn notifications_section(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool, width: f32) {
    section_title(ui, theme, i18n::t("settings.notifications.section"));

    if let Some(value) = toggle_row(
        ui,
        theme,
        reduced,
        width,
        i18n::t("settings.notifications.controls"),
        i18n::t("settings.notifications.controls_desc"),
        i18n::t("settings.notifications.controls"),
        app.settings.notifications_playback,
    ) {
        app.settings.notifications_playback = value;
        app.settings.save();
    }

    ui.add_space(14.0);
    field_title(ui, theme, i18n::t("settings.sleep.default"));
    field_description(ui, theme, i18n::t("settings.sleep.default_desc"));
    ui.add_space(8.0);
    let rtl_timer = i18n::is_rtl();
    let t15 = if rtl_timer {
        format!("{} د", num(15))
    } else {
        i18n::t("settings.sleep.15").to_owned()
    };
    let t30 = if rtl_timer {
        format!("{} د", num(30))
    } else {
        i18n::t("settings.sleep.30").to_owned()
    };
    let t45 = if rtl_timer {
        format!("{} د", num(45))
    } else {
        i18n::t("settings.sleep.45").to_owned()
    };
    let t60 = if rtl_timer {
        format!("{} د", num(60))
    } else {
        i18n::t("settings.sleep.60").to_owned()
    };
    let timer_options: [(&str, u16); 5] = [
        (i18n::t("common.none"), 0),
        (&t15, 15),
        (&t30, 30),
        (&t45, 45),
        (&t60, 60),
    ];
    if let Some(mins) = widgets::segmented(
        ui,
        theme,
        &timer_options,
        app.settings.sleep_timer_default,
        32.0,
        12.0,
        Some(width),
        reduced,
    ) && mins != app.settings.sleep_timer_default
    {
        app.settings.sleep_timer_default = mins;
        app.settings.save();
    }
}

fn language_section(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool, width: f32) {
    section_title(ui, theme, i18n::t("settings.language.section"));

    field_title(ui, theme, i18n::t("settings.language.title"));
    field_description(ui, theme, i18n::t("settings.language.desc"));
    ui.add_space(8.0);
    let lang_options = [
        (i18n::t("lang.system"), Language::System),
        (i18n::t("lang.arabic"), Language::Arabic),
        (i18n::t("lang.english"), Language::English),
    ];
    if let Some(language) = widgets::segmented(
        ui,
        theme,
        &lang_options,
        app.settings.language,
        32.0,
        12.0,
        Some(width),
        reduced,
    ) && language != app.settings.language
    {
        // Live switch: updates the active locale, reading direction, window
        // title, and persists the manual override (no restart needed).
        app.set_language(language);
    }
}

fn accessibility_section(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool, width: f32) {
    section_title(ui, theme, i18n::t("settings.accessibility.section"));

    field_title(ui, theme, i18n::t("settings.font_size"));
    field_description(ui, theme, i18n::t("settings.font_size_desc"));
    ui.add_space(8.0);
    let size_options: [(&str, u8); 4] = [
        (i18n::t("settings.font.small"), 0),
        (i18n::t("settings.font.normal"), 1),
        (i18n::t("settings.font.large"), 2),
        (i18n::t("settings.font.larger"), 3),
    ];
    if let Some(level) = widgets::segmented(
        ui,
        theme,
        &size_options,
        app.settings.font_scale.min(3),
        32.0,
        12.5,
        Some(width),
        reduced,
    ) && level != app.settings.font_scale
    {
        app.set_zoom_level(level);
    }

    ui.add_space(16.0);
    let rtl = i18n::is_rtl();
    field_title(
        ui,
        theme,
        if rtl {
            "حجم خط المعاني"
        } else {
            "Meanings font size"
        },
    );
    field_description(
        ui,
        theme,
        if rtl {
            "تكبير أو تصغير خط معاني الآيات في عارض الشرائح."
        } else {
            "Adjust the font size of ayah meanings in the slide viewer."
        },
    );
    ui.add_space(6.0);
    ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let mut sz = app.settings.meaning_font_size.clamp(11.0, 26.0);
        let slider = eframe::egui::Slider::new(&mut sz, 11.0..=26.0)
            .step_by(0.5)
            .show_value(false)
            .trailing_fill(true);
        if ui
            .add_sized([220.0_f32.min((width - 130.0).max(120.0)), 22.0], slider)
            .changed()
        {
            app.settings.meaning_font_size = sz;
            app.settings.save();
        }
        ui.label(
            RichText::new(format!(
                "{:.0} px",
                app.settings.meaning_font_size.clamp(11.0, 26.0)
            ))
            .font(theme::mono(12.0))
            .color(theme.accent_text),
        );
        if (app.settings.meaning_font_size - 15.0).abs() > 0.25 {
            if widgets::Btn::label(if rtl { "افتراضي" } else { "Reset" })
                .ghost()
                .height(24.0)
                .font_size(11.0)
                .show(ui, theme, reduced)
                .clicked()
            {
                app.settings.meaning_font_size = 15.0;
                app.settings.save();
            }
        }
    });

    ui.add_space(14.0);
    if let Some(value) = toggle_row(
        ui,
        theme,
        reduced,
        width,
        i18n::t("settings.reduced_motion"),
        i18n::t("settings.reduced_motion_desc"),
        i18n::t("settings.reduced_motion"),
        app.settings.reduced_motion,
    ) {
        app.set_reduced_motion(value);
    }
    ui.add_space(12.0);
    if let Some(value) = toggle_row(
        ui,
        theme,
        reduced,
        width,
        i18n::t("settings.high_contrast"),
        i18n::t("settings.high_contrast_desc"),
        i18n::t("settings.high_contrast_a11y"),
        app.settings.high_contrast,
    ) {
        app.set_high_contrast(value);
    }
}

// ---------------------------------------------------------------------------
// Output device
// ---------------------------------------------------------------------------

fn output_section(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool, width: f32) {
    section_title(ui, theme, i18n::t("settings.output.section"));

    field_title(ui, theme, i18n::t("settings.output.device"));
    field_description(ui, theme, i18n::t("settings.output.device_desc"));
    ui.add_space(8.0);

    let current_label = app
        .settings
        .output_device
        .clone()
        .unwrap_or_else(|| i18n::t("settings.output.system_default").to_owned());
    let field = select_field(
        ui,
        theme,
        width,
        &current_label,
        app.settings_device_open,
        reduced,
    );
    if field.clicked() {
        app.settings_device_open = !app.settings_device_open;
    }

    if app.settings_device_open {
        ui.add_space(6.0);
        let mut choice: Option<Option<String>> = None;
        Frame::new()
            .fill(theme.field)
            .stroke(Stroke::new(1.0, theme.border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(5))
            .show(ui, |ui| {
                ui.set_width(width - 12.0);
                ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                if option_row(
                    ui,
                    theme,
                    width - 12.0,
                    i18n::t("settings.output.system_default"),
                    None,
                    app.settings.output_device.is_none(),
                    reduced,
                )
                .clicked()
                {
                    choice = Some(None);
                }
                for device in app.output_devices.clone() {
                    let selected =
                        app.settings.output_device.as_deref() == Some(device.name.as_str());
                    let tag = device
                        .is_default
                        .then_some(i18n::t("settings.output.windows_default"));
                    if option_row(
                        ui,
                        theme,
                        width - 12.0,
                        &device.name,
                        tag,
                        selected,
                        reduced,
                    )
                    .clicked()
                    {
                        choice = Some(Some(device.name));
                    }
                }
            });
        if let Some(choice) = choice {
            app.set_output_device(choice);
            app.settings_device_open = false;
        }
    }

    ui.add_space(8.0);
    ui.allocate_ui_with_layout(
        vec2(width, 30.0),
        widgets::dir_row_layout(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let count_label = match app.output_devices.len() {
                0 => i18n::t("settings.output.none").to_owned(),
                1 => i18n::t("settings.output.one").to_owned(),
                n => i18n::t_args("settings.output.many", &[("n", &num(n))]),
            };
            ui.label(
                RichText::new(count_label)
                    .font(theme::ui(11.5))
                    .color(theme.text_muted),
            );
            ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
                let refresh = widgets::Btn::label(i18n::t("settings.output.refresh"))
                    .with_icon("refresh-cw")
                    .surface()
                    .height(28.0)
                    .font_size(12.0)
                    .tooltip(i18n::t("settings.output.refresh_tip"))
                    .show(ui, theme, reduced);
                if refresh.clicked() {
                    app.refresh_output_devices();
                    app.settings_device_open = false;
                }
            });
        },
    );

    if let Some(error) = app.player.open_error().map(str::to_owned) {
        ui.add_space(8.0);
        inline_note(
            ui,
            theme,
            width,
            "triangle-alert",
            theme.error,
            theme.error_soft,
            &error,
        );
    }
}

fn select_field(
    ui: &mut Ui,
    theme: &Theme,
    width: f32,
    label: &str,
    open: bool,
    reduced: bool,
) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    let id = response.id;
    let t = widgets::hover_amount(ui, id, response.hovered() || open, reduced);
    response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, label));
    if response.hovered() {
        response = response.on_hover_cursor(CursorIcon::PointingHand);
    }
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let border = if open {
            theme.accent
        } else {
            theme::mix(theme.border, theme.border_strong, t)
        };
        painter.rect(
            rect,
            CornerRadius::same(8),
            theme::mix(theme.field, theme.active_fill, t * 0.5),
            Stroke::new(if open { 1.5 } else { 1.0 }, border),
            StrokeKind::Inside,
        );
        // Label at the start edge, chevron at the trailing edge.
        let rtl = i18n::is_rtl();
        let (text_rect, chevron_x) = if rtl {
            (
                Rect::from_min_max(
                    pos2(rect.left() + 34.0, rect.top()),
                    pos2(rect.right() - 12.0, rect.bottom()),
                ),
                rect.left() + 18.0,
            )
        } else {
            (
                Rect::from_min_max(
                    pos2(rect.left() + 12.0, rect.top()),
                    pos2(rect.right() - 34.0, rect.bottom()),
                ),
                rect.right() - 18.0,
            )
        };
        let font = theme::ui_medium(13.0);
        if rtl {
            widgets::text_right(painter, text_rect, label, font, theme.text);
        } else {
            widgets::text_left(painter, text_rect, label, font, theme.text);
        }
        icons::paint(
            painter,
            pos2(chevron_x, rect.center().y),
            "chevron-down",
            15.0,
            if open { theme.text } else { theme.text_muted },
        );
        if response.has_focus() {
            painter.rect_stroke(
                rect.expand(1.0),
                CornerRadius::same(9),
                Stroke::new(1.5, theme.accent),
                StrokeKind::Outside,
            );
        }
    }
    response
}

fn option_row(
    ui: &mut Ui,
    theme: &Theme,
    width: f32,
    label: &str,
    tag: Option<&str>,
    selected: bool,
    reduced: bool,
) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
    let id = response.id;
    let t = widgets::hover_amount(ui, id, response.hovered(), reduced);
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, label));
    if response.hovered() {
        response = response.on_hover_cursor(CursorIcon::PointingHand);
    }
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        if selected {
            painter.rect_filled(rect, CornerRadius::same(7), theme.selected_fill);
        } else if t > 0.0 {
            let fill = theme::mix(theme.field, theme.selected_fill, t);
            painter.rect_filled(rect, CornerRadius::same(7), fill);
        }

        // Check mark at the start edge, optional tag at the trailing edge,
        // label fills the space between them.
        let rtl = i18n::is_rtl();
        let tag_font = theme::ui(11.0);
        let tag_width = tag.map(|tag| {
            painter
                .layout_no_wrap(tag.to_owned(), tag_font.clone(), theme.text_muted)
                .size()
                .x
        });
        let (text_rect, check_x) = if rtl {
            let label_left = match tag_width {
                Some(tag_width) => rect.left() + tag_width + 22.0,
                None => rect.left() + 8.0,
            };
            (
                Rect::from_min_max(
                    pos2(label_left, rect.top()),
                    pos2(rect.right() - 30.0, rect.bottom()),
                ),
                rect.right() - 15.0,
            )
        } else {
            let label_right = match tag_width {
                Some(tag_width) => rect.right() - tag_width - 22.0,
                None => rect.right() - 8.0,
            };
            (
                Rect::from_min_max(
                    pos2(rect.left() + 30.0, rect.top()),
                    pos2(label_right, rect.bottom()),
                ),
                rect.left() + 15.0,
            )
        };
        let font = if selected {
            theme::ui_medium(12.5)
        } else {
            theme::ui(12.5)
        };
        let color = if selected {
            theme.text
        } else {
            theme.text_secondary
        };
        if rtl {
            widgets::text_right(painter, text_rect, label, font, color);
        } else {
            widgets::text_left(painter, text_rect, label, font, color);
        }
        if selected {
            icons::paint(
                painter,
                pos2(check_x, rect.center().y),
                "check",
                14.0,
                theme.accent_text,
            );
        }
        if let Some(tag) = tag {
            let tag_w = tag_width.unwrap_or(0.0);
            let (tag_left, tag_right) = if rtl {
                (rect.left() + 12.0, rect.left() + 12.0 + tag_w)
            } else {
                (rect.right() - 12.0 - tag_w, rect.right() - 12.0)
            };
            let tag_rect =
                Rect::from_min_max(pos2(tag_left, rect.top()), pos2(tag_right, rect.bottom()));
            if rtl {
                widgets::text_left(painter, tag_rect, tag, tag_font, theme.text_muted);
            } else {
                widgets::text_right(painter, tag_rect, tag, tag_font, theme.text_muted);
            }
        }
        if response.has_focus() {
            painter.rect_stroke(
                rect.shrink(1.0),
                CornerRadius::same(6),
                Stroke::new(1.5, theme.accent),
                StrokeKind::Inside,
            );
        }
    }
    response
}

// ---------------------------------------------------------------------------
// Storage & offline
// ---------------------------------------------------------------------------

fn storage_section(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool, width: f32) {
    section_title(ui, theme, i18n::t("settings.storage.section"));

    if let Some(value) = toggle_row(
        ui,
        theme,
        reduced,
        width,
        i18n::t("settings.storage.save_audio"),
        i18n::t("settings.storage.save_audio_desc"),
        i18n::t("settings.storage.save_audio"),
        app.settings.disk_cache_enabled,
    ) {
        app.set_disk_cache_enabled(value);
    }

    ui.add_space(14.0);
    field_title(ui, theme, i18n::t("settings.storage.limit"));
    field_description(ui, theme, i18n::t("settings.storage.limit_desc"));
    ui.add_space(8.0);
    let enabled = app.settings.disk_cache_enabled;
    let limit_mb = app.settings.cache_limit_mb;
    let rtl_storage = i18n::is_rtl();
    let lim_250 = if rtl_storage {
        format!("{} م.ب", num(250))
    } else {
        i18n::t("settings.storage.limit_250").to_owned()
    };
    let lim_500 = if rtl_storage {
        format!("{} م.ب", num(500))
    } else {
        i18n::t("settings.storage.limit_500").to_owned()
    };
    let lim_1g = if rtl_storage {
        format!("{} غ.ب", num(1))
    } else {
        i18n::t("settings.storage.limit_1g").to_owned()
    };
    let lim_2g = if rtl_storage {
        format!("{} غ.ب", num(2))
    } else {
        i18n::t("settings.storage.limit_2g").to_owned()
    };
    let limit_options: [(&str, u64); 4] = [
        (&lim_250, 250),
        (&lim_500, 500),
        (&lim_1g, 1024),
        (&lim_2g, 2048),
    ];
    if enabled {
        if let Some(limit) = widgets::segmented(
            ui,
            theme,
            &limit_options,
            limit_mb,
            32.0,
            12.5,
            Some(width),
            reduced,
        ) {
            app.set_cache_limit_mb(limit);
        }
    } else {
        ui.label(
            RichText::new(i18n::t("settings.storage.enable_hint"))
                .font(theme::ui(12.0))
                .color(theme.text_muted),
        );
    }

    ui.add_space(12.0);
    // Usage panel.
    Frame::new()
        .fill(theme.field)
        .stroke(Stroke::new(1.0, theme.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            let inner = width - 24.0;
            ui.set_width(inner);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.with_layout(Layout::top_down(widgets::dir_align()), |ui| {
                ui.set_width(inner);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                ui.allocate_ui_with_layout(
                    vec2(inner, 22.0),
                    widgets::dir_row_layout(Align::Center),
                    |ui| {
                        ui.label(
                            RichText::new(i18n::t("settings.storage.saved_size"))
                                .font(theme::ui_medium(12.5))
                                .color(theme.text),
                        );
                        ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.label(
                                RichText::new(if i18n::is_rtl() {
                                    format_bytes(app.settings.cache_limit_bytes())
                                } else {
                                    format_bytes_ltr(app.settings.cache_limit_bytes())
                                })
                                .font(theme::mono(11.0))
                                .color(theme.text_muted),
                            );
                            ui.label(
                                RichText::new(i18n::t("common.of"))
                                    .font(theme::ui(10.5))
                                    .color(theme.text_muted),
                            );
                            ui.label(
                                RichText::new(format_bytes_ltr(app.cache_used))
                                    .font(theme::mono(11.0))
                                    .color(theme.text_secondary),
                            );
                        });
                    },
                );
                ui.add_space(4.0);
                let note = if app.settings.offline {
                    i18n::t("settings.storage.note_offline")
                } else if enabled {
                    i18n::t("settings.storage.note_enabled")
                } else {
                    i18n::t("settings.storage.note_disabled")
                };
                ui.label(
                    RichText::new(note)
                        .font(theme::ui(11.5))
                        .color(theme.text_muted),
                );
                if let Some(message) = app.cache_note.clone() {
                    ui.add_space(8.0);
                    inline_note(
                        ui,
                        theme,
                        inner,
                        "info",
                        theme.accent_text,
                        theme.accent_soft,
                        &message,
                    );
                }
                ui.add_space(10.0);
                let clear = widgets::Btn::label(i18n::t("settings.storage.clear"))
                    .with_icon("trash-2")
                    .danger()
                    .surface()
                    .height(30.0)
                    .font_size(12.0)
                    .enabled(app.cache_used > 0)
                    .tooltip(i18n::t("settings.downloads.clear_tip"))
                    .show(ui, theme, reduced);
                if clear.clicked() {
                    app.clear_cache();
                }
            });
        });
    ui.add_space(6.0);
    ui.label(
        RichText::new(i18n::t("settings.storage.pause_note"))
            .font(theme::ui(11.0))
            .color(theme.text_muted),
    );

    ui.add_space(14.0);
    if let Some(value) = toggle_row(
        ui,
        theme,
        reduced,
        width,
        i18n::t("settings.offline.title"),
        i18n::t("settings.offline.desc"),
        i18n::t("settings.offline.title"),
        app.settings.offline,
    ) {
        app.set_offline(value);
    }
}

// ---------------------------------------------------------------------------
// About
// ---------------------------------------------------------------------------

fn about_section(app: &mut App, ui: &mut Ui, theme: &Theme, width: f32) {
    section_title(ui, theme, i18n::t("settings.about.section"));

    // Rounded logo at the start edge, name/version stack beside it.
    let rtl = i18n::is_rtl();
    ui.allocate_ui_with_layout(
        vec2(width, 46.0),
        widgets::dir_row_layout(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            crate::ui::logo::show(ui, 42.0);
            let text_w = (width - 56.0).max(80.0);
            let (text_rect, _) = ui.allocate_exact_size(vec2(text_w, 38.0), Sense::hover());
            if ui.is_rect_visible(text_rect) {
                let painter = ui.painter();
                let (x, align) = if rtl {
                    (text_rect.right(), eframe::egui::Align2::RIGHT_CENTER)
                } else {
                    (text_rect.left(), eframe::egui::Align2::LEFT_CENTER)
                };
                painter.text(
                    pos2(x, text_rect.center().y - 8.0),
                    align,
                    i18n::t("app.name"),
                    theme::ui_semibold(13.5),
                    theme.text,
                );
                painter.text(
                    pos2(x, text_rect.center().y + 9.0),
                    align,
                    i18n::t_args(
                        "settings.about.version",
                        &[("version", &num_ltr(APP_VERSION))],
                    ),
                    theme::mono(10.5),
                    theme.text_muted,
                );
            }
        },
    );
    ui.add_space(10.0);
    ui.label(
        RichText::new(i18n::t("settings.about.desc"))
            .font(theme::ui(11.5))
            .color(theme.text_muted),
    );
    ui.add_space(10.0);
    widgets::hairline(ui, theme, width);
    ui.add_space(8.0);
    about_link_row(
        ui,
        theme,
        width,
        "info",
        i18n::t("settings.about.licenses"),
        i18n::t("settings.about.licenses_desc"),
    );
    about_link_row(
        ui,
        theme,
        width,
        "circle-alert",
        i18n::t("settings.about.privacy"),
        i18n::t("settings.about.privacy_desc"),
    );
    about_link_row(
        ui,
        theme,
        width,
        "share-2",
        i18n::t("settings.about.contact"),
        "Qur2nStream@gmail.com",
    );
    ui.add_space(8.0);
    // Quick feedback / bug report / suggestion actions via Gmail web compose.
    let mut feedback_url: Option<String> = None;
    let ver = env!("CARGO_PKG_VERSION");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        if widgets::Btn::label("الإبلاغ عن عطل")
            .with_icon("circle-alert")
            .surface()
            .height(28.0)
            .font_size(11.5)
            .show(ui, theme, app.settings.reduced_motion)
            .clicked()
        {
            feedback_url = Some(format!(
                "https://mail.google.com/mail/?view=cm&fs=1&to=Qur2nStream@gmail.com&su=Bug%20Report%20-%20QuranStream%20v{ver}&body=%D9%88%D8%B5%D9%81%20%D8%A7%D9%84%D8%B9%D8%B7%D9%84%3A%0A%0A%D8%A7%D9%84%D8%A5%D8%B5%D8%AF%D8%A7%D8%B1%3A%20v{ver}%20(Windows)"
            ));
        }
        if widgets::Btn::label("شكوى / مشكلة")
            .with_icon("triangle-alert")
            .surface()
            .height(28.0)
            .font_size(11.5)
            .show(ui, theme, app.settings.reduced_motion)
            .clicked()
        {
            feedback_url = Some(format!(
                "https://mail.google.com/mail/?view=cm&fs=1&to=Qur2nStream@gmail.com&su=Feedback%20-%20QuranStream%20v{ver}&body=%D8%AA%D9%81%D8%A7%D8%B5%D9%8A%D9%84%20%D8%A7%D9%84%D8%B4%D9%83%D9%88%D9%89%20%D8%A3%D9%88%20%D8%A7%D9%84%D9%85%D8%B4%D9%83%D9%84%D8%A9%3A%0A%0A%D8%A7%D9%84%D8%A5%D8%B5%D8%AF%D8%A7%D8%B1%3A%20v{ver}%20(Windows)"
            ));
        }
        if widgets::Btn::label("اقتراح ميزة")
            .with_icon("info")
            .surface()
            .height(28.0)
            .font_size(11.5)
            .show(ui, theme, app.settings.reduced_motion)
            .clicked()
        {
            feedback_url = Some(format!(
                "https://mail.google.com/mail/?view=cm&fs=1&to=Qur2nStream@gmail.com&su=Feature%20Suggestion%20-%20QuranStream%20v{ver}&body=%D8%A7%D9%82%D8%AA%D8%B1%D8%A7%D8%AD%D9%8A%20%D9%84%D9%84%D8%AA%D8%B7%D8%A8%D9%8A%D9%82%3A%0A%0A%D8%A7%D9%84%D8%A5%D8%B5%D8%AF%D8%A7%D8%B1%3A%20v{ver}"
            ));
        }
    });
    if let Some(url) = feedback_url {
        crate::updater::open_in_browser(&url);
    }
    ui.add_space(10.0);
    widgets::hairline(ui, theme, width);
    ui.add_space(10.0);
    let reduced = app.settings.reduced_motion;
    let checking = app.updater.is_checking();
    let update_status = app.updater.status.clone();
    let mut trigger_check = false;
    let mut open_url: Option<String> = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        let label = if checking {
            "جارٍ التحقق..."
        } else {
            "التحقق من التحديثات"
        };
        if widgets::Btn::label(label)
            .height(28.0)
            .font_size(11.5)
            .enabled(!checking)
            .show(ui, theme, reduced)
            .clicked()
        {
            trigger_check = true;
        }
        match &update_status {
            crate::updater::UpdateStatus::UpToDate(v) => {
                ui.label(
                    RichText::new(format!("أنت على أحدث إصدار ({})", num_ltr(v)))
                        .font(theme::ui(11.5))
                        .color(theme.accent),
                );
            }
            crate::updater::UpdateStatus::Available(info) => {
                ui.label(
                    RichText::new(format!("يتوفر إصدار جديد: v{}", num_ltr(&info.version)))
                        .font(theme::ui_semibold(11.5))
                        .color(theme.accent),
                );
                if widgets::Btn::label("تحميل التحديث")
                    .accent()
                    .height(28.0)
                    .font_size(11.5)
                    .show(ui, theme, reduced)
                    .clicked()
                {
                    open_url = Some(info.release_url.clone());
                }
            }
            crate::updater::UpdateStatus::Failed(err) => {
                ui.label(
                    RichText::new(format!("تعذّر التحقق: {err}"))
                        .font(theme::ui(11.0))
                        .color(theme.text_muted),
                );
            }
            _ => {}
        }
    });
    if trigger_check {
        app.check_for_updates();
    }
    if let Some(url) = open_url {
        crate::updater::open_in_browser(&url);
    }
}

fn account_sync_section(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool, width: f32) {
    section_title(ui, theme, "الحساب والمزامنة");
    ui.label(
        RichText::new("اربط ملفك الشخصي وصدّر/استورد المفضلة والعلامات وقوائم التشغيل عبر OneDrive أو ملف محلي.")
            .font(theme::ui(11.5))
            .color(theme.text_muted),
    );
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let field_w = ((width - 12.0) * 0.45).max(120.0);
        ui.add_sized(
            vec2(field_w, 28.0),
            eframe::egui::TextEdit::singleline(&mut app.account_name_buf).hint_text("الاسم"),
        );
        ui.add_sized(
            vec2(field_w, 28.0),
            eframe::egui::TextEdit::singleline(&mut app.account_email_buf)
                .hint_text("البريد الإلكتروني (اختياري)"),
        );
    });
    ui.add_space(8.0);
    let mut do_save = false;
    let mut do_disconnect = false;
    let mut do_export = false;
    let mut do_import = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        if widgets::Btn::label("حفظ الحساب")
            .accent()
            .height(28.0)
            .font_size(11.5)
            .show(ui, theme, reduced)
            .clicked()
        {
            do_save = true;
        }
        if (app.settings.account_name.is_some() || app.settings.account_email.is_some())
            && widgets::Btn::label("فصل")
                .ghost()
                .height(28.0)
                .font_size(11.5)
                .show(ui, theme, reduced)
                .clicked()
        {
            do_disconnect = true;
        }
        if widgets::Btn::label("تصدير المزامنة")
            .height(28.0)
            .font_size(11.5)
            .show(ui, theme, reduced)
            .clicked()
        {
            do_export = true;
        }
        if widgets::Btn::label("استيراد ودمج")
            .height(28.0)
            .font_size(11.5)
            .show(ui, theme, reduced)
            .clicked()
        {
            do_import = true;
        }
    });
    if do_save {
        app.save_account_profile();
    }
    if do_disconnect {
        app.disconnect_account_profile();
    }
    if do_export {
        app.export_sync_bundle();
    }
    if do_import {
        app.import_sync_bundle();
    }
    ui.add_space(6.0);
    let sync_path = crate::sync::resolve_sync_path(&app.settings);
    ui.label(
        RichText::new(format!("مسار المزامنة: {}", sync_path.display()))
            .font(theme::mono(10.0))
            .color(theme.text_muted),
    );
    if let Some(status) = &app.sync_status {
        ui.add_space(4.0);
        ui.label(
            RichText::new(status)
                .font(theme::ui(11.0))
                .color(theme.accent),
        );
    }
}

fn about_link_row(ui: &mut Ui, theme: &Theme, width: f32, icon: &str, title: &str, desc: &str) {
    let rtl = i18n::is_rtl();
    let (rect, _) = ui.allocate_exact_size(vec2(width, 42.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let (icon_x, text_x, align) = if rtl {
            (
                rect.right() - 14.0,
                rect.right() - 38.0,
                eframe::egui::Align2::RIGHT_CENTER,
            )
        } else {
            (
                rect.left() + 14.0,
                rect.left() + 38.0,
                eframe::egui::Align2::LEFT_CENTER,
            )
        };
        icons::paint(
            painter,
            pos2(icon_x, rect.center().y),
            icon,
            16.0,
            theme.text_muted,
        );
        painter.text(
            pos2(text_x, rect.center().y - 7.0),
            align,
            title,
            theme::ui_medium(12.0),
            theme.text,
        );
        painter.text(
            pos2(text_x, rect.center().y + 10.0),
            align,
            desc,
            theme::ui(10.5),
            theme.text_muted,
        );
    }
    ui.add_space(2.0);
}

// ---------------------------------------------------------------------------
// Shared rows
// ---------------------------------------------------------------------------

/// Title + description on the right, a pill toggle on the left. Returns the
/// new value when the user toggled it, so the caller can apply side effects.
#[allow(clippy::too_many_arguments)]
fn toggle_row(
    ui: &mut Ui,
    theme: &Theme,
    reduced: bool,
    width: f32,
    title: &str,
    description: &str,
    a11y_label: &str,
    value: bool,
) -> Option<bool> {
    let mut state = value;
    let mut changed = false;
    let text_w = (width - 64.0).max(80.0);
    ui.allocate_ui_with_layout(
        vec2(width, 0.0),
        widgets::dir_row_layout(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.allocate_ui_with_layout(
                vec2(text_w, 0.0),
                Layout::top_down(widgets::dir_align()),
                |ui| {
                    ui.set_width(text_w);
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    field_title(ui, theme, title);
                    field_description(ui, theme, description);
                },
            );
            if widgets::toggle(ui, theme, &mut state, a11y_label, reduced) {
                changed = true;
            }
        },
    );
    changed.then_some(state)
}

#[allow(clippy::too_many_arguments)]
fn inline_note(
    ui: &mut Ui,
    theme: &Theme,
    width: f32,
    icon: &str,
    tint: Color32,
    background: Color32,
    text: &str,
) {
    let inner = (width - 20.0).max(40.0);
    Frame::new()
        .fill(background)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(inner);
            ui.allocate_ui_with_layout(
                vec2(inner, 0.0),
                widgets::dir_row_layout(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (icon_rect, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
                    icons::paint(ui.painter(), icon_rect.center(), icon, 15.0, tint);
                    ui.label(RichText::new(text).font(theme::ui(11.5)).color(theme.text));
                },
            );
        });
}

fn reading_tajweed_section(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool, width: f32) {
    section_title(ui, theme, "القراءة والتجويد");
    if let Some(v) = toggle_row(
        ui,
        theme,
        reduced,
        width,
        "تلوين التجويد افتراضياً",
        "تفعيل ألوان أحكام التجويد في المصحف وعارض الآيات",
        "تلوين التجويد افتراضياً",
        app.tajweed_enabled,
    ) {
        app.tajweed_enabled = v;
        app.settings.tajweed_enabled = v;
        app.settings.save();
    }
    ui.add_space(6.0);
    if let Some(v) = toggle_row(
        ui,
        theme,
        reduced,
        width,
        "مزامنة المصحف مع التلاوة",
        "تمرير الصفحة وتظليل الآية المتلوة تلقائياً",
        "مزامنة المصحف مع التلاوة",
        app.mushaf_sync,
    ) {
        app.mushaf_sync = v;
        app.settings.mushaf_sync = v;
        app.settings.save();
    }
    ui.add_space(6.0);
    let offline_ok = crate::tajweed::TajweedManager::offline_ready();
    let status = if offline_ok {
        "حزمة التجويد المحلية: جاهزة أوفلاين"
    } else {
        "حزمة التجويد المحلية: غير مكتملة (تحتاج تحميل الصفحات أو اتصال بالإنترنت)"
    };
    ui.label(
        RichText::new(status)
            .font(theme::ui(11.0))
            .color(if offline_ok {
                theme.accent
            } else {
                theme.text_muted
            }),
    );
}
