//! Reciter sidebar (RTL, right-hand panel): expanded list and a collapsed rail.

#![allow(dead_code)]

use eframe::egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, Id, Layout, Panel, Rect, RichText, Role,
    ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};

use crate::api::{Reciter, Source};
use crate::app::{App, SourceStatus, source_index};
use crate::ui::i18n;
use crate::ui::theme::{self, SIDEBAR_COLLAPSED_WIDTH, SIDEBAR_WIDTH, Theme, with_alpha};
use crate::ui::{num, num_ltr, widgets};

const FOOTER_HEIGHT: f32 = 62.0;

pub fn show(app: &mut App, ui: &mut Ui) {
    let theme = app.theme.clone();
    let reduced = app.settings.reduced_motion;
    let collapsed = app.settings.sidebar_collapsed;
    let width = if collapsed {
        SIDEBAR_COLLAPSED_WIDTH
    } else {
        SIDEBAR_WIDTH
    };

    let rtl = i18n::is_rtl();
    let panel = if rtl {
        Panel::right("sidebar")
    } else {
        Panel::left("sidebar")
    };
    panel
        .exact_size(width)
        .resizable(false)
        .frame(
            eframe::egui::Frame::new()
                .fill(theme.panel)
                .inner_margin(0.0),
        )
        .show_separator_line(false)
        .show(ui, |ui| {
            let rect = ui.max_rect();
            // Inner hairline separates the sidebar from the canvas.
            let hairline_x = if rtl { rect.left() } else { rect.right() - 1.0 };
            ui.painter().rect_filled(
                Rect::from_min_max(
                    pos2(hairline_x, rect.top()),
                    pos2(hairline_x + 1.0, rect.bottom()),
                ),
                CornerRadius::ZERO,
                theme.border,
            );
            if collapsed {
                collapsed_sidebar(app, ui, &theme, reduced);
            } else {
                expanded_sidebar(app, ui, &theme, reduced);
            }
        });
}

fn expanded_sidebar(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool) {
    let total_width = ui.available_width();
    let inner_width = (total_width - 28.0).max(60.0);

    // Header: title + count at the start edge, collapse button at the far edge.
    let rtl = i18n::is_rtl();
    ui.add_space(9.0);
    let (header_rect, _) = ui.allocate_exact_size(vec2(total_width, 30.0), Sense::hover());
    let btn_x = if rtl {
        header_rect.left() + 8.0
    } else {
        header_rect.right() - 8.0 - 28.0
    };
    let btn_rect = Rect::from_min_size(pos2(btn_x, header_rect.top() + 1.0), vec2(28.0, 28.0));
    let mut collapse_clicked = false;
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(btn_rect)
            .layout(widgets::dir_row_layout(Align::Center)),
        |ui| {
            let collapse = widgets::Btn::icon("panel-end-close")
                .size(28.0, 28.0)
                .round(true)
                .tooltip(i18n::t("sidebar.collapse"))
                .show(ui, theme, reduced);
            if collapse.clicked() {
                collapse_clicked = true;
            }
        },
    );
    if collapse_clicked {
        app.toggle_sidebar();
    }
    if ui.is_rect_visible(header_rect) {
        let painter = ui.painter();
        let title = i18n::t("sidebar.reciters");
        let title_font = theme::ui(13.5);
        let title_galley =
            painter.layout_no_wrap(title.to_owned(), title_font, theme.text_secondary);
        let title_w = title_galley.size().x;
        let title_pos = pos2(
            if rtl {
                header_rect.right() - 14.0 - title_w
            } else {
                header_rect.left() + 14.0
            },
            header_rect.center().y - title_galley.size().y * 0.5,
        );
        painter.galley(title_pos, title_galley, theme.text_secondary);
        let count = num_ltr(app.reciters.len());
        let (count_x, count_align) = if rtl {
            (
                header_rect.right() - 14.0 - title_w - 8.0,
                Align2::RIGHT_CENTER,
            )
        } else {
            (
                header_rect.left() + 14.0 + title_w + 8.0,
                Align2::LEFT_CENTER,
            )
        };
        painter.text(
            pos2(count_x, header_rect.center().y),
            count_align,
            count,
            theme::mono(11.0),
            theme.text_muted,
        );
    }
    ui.add_space(8.0);

    // Search field.
    let mut search_changed = false;
    ui.horizontal(|ui| {
        ui.add_space(14.0);
        let response = widgets::search_field(
            ui,
            theme,
            Id::unique(crate::app::SEARCH_FIELD_ID),
            &mut app.search,
            i18n::t("sidebar.search_placeholder"),
            inner_width,
            34.0,
        );
        if response.changed() {
            search_changed = true;
        }
    });
    if search_changed {
        app.rebuild_visible_reciters();
    }
    ui.add_space(8.0);

    // Source filter (first option sits at the start edge for the active locale).
    let options = [
        (i18n::t("filter.all"), None),
        (i18n::t("mode.full_surah"), Some(Source::Mp3Quran)),
        (i18n::t("mode.ayah_by_ayah"), Some(Source::EveryAyah)),
    ];
    let mut new_filter = None;
    ui.horizontal(|ui| {
        ui.add_space(14.0);
        if let Some(selected) = widgets::segmented(
            ui,
            theme,
            &options,
            app.filter,
            30.0,
            11.0,
            Some(inner_width),
            reduced,
        ) {
            new_filter = Some(selected);
        }
    });
    if let Some(filter) = new_filter {
        app.set_filter(filter);
    }
    ui.add_space(8.0);

    // Reciter list.
    let list_height = (ui.available_height() - FOOTER_HEIGHT - 6.0).max(60.0);
    ui.allocate_ui_with_layout(
        vec2(total_width, list_height),
        Layout::top_down(widgets::dir_align()),
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ScrollArea::vertical()
                .id_salt("reciter-list")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_space(2.0);
                    if app.reciters.is_empty() {
                        empty_list_state(app, ui, theme);
                    } else {
                        let mut clicked: Option<Reciter> = None;
                        let selected_id = app
                            .selected_reciter
                            .as_ref()
                            .map(|reciter| reciter.id.clone());
                        for reciter in &app.reciters {
                            let selected = selected_id.as_deref() == Some(reciter.id.as_str());
                            let response =
                                reciter_row(ui, theme, reciter, selected, inner_width, reduced);
                            if response.clicked() {
                                clicked = Some(reciter.clone());
                            }
                        }
                        if let Some(reciter) = clicked {
                            app.select_reciter(reciter);
                        }
                    }
                    ui.add_space(6.0);
                });
        },
    );

    // Footer: per-source catalog status.
    let footer_top = ui.max_rect().bottom() - FOOTER_HEIGHT;
    let footer_rect = Rect::from_min_max(
        pos2(ui.max_rect().left(), footer_top),
        pos2(ui.max_rect().right(), ui.max_rect().bottom()),
    );
    ui.painter().rect_filled(
        Rect::from_min_max(
            footer_rect.min,
            pos2(footer_rect.right(), footer_rect.top() + 1.0),
        ),
        CornerRadius::ZERO,
        theme.border,
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(footer_rect.shrink2(vec2(14.0, 8.0)))
            .layout(Layout::top_down(widgets::dir_align())),
        |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for source in Source::ALL {
                source_footer_row(app, ui, theme, source);
            }
        },
    );
}

fn empty_list_state(app: &mut App, ui: &mut Ui, theme: &Theme) {
    let total_width = ui.available_width();
    ui.add_space(18.0);
    let any_loading = app.catalog_refreshing.iter().any(|flag| *flag)
        || app
            .catalogs
            .iter()
            .any(|catalog| matches!(catalog.status, SourceStatus::Loading));
    let no_data = app
        .catalogs
        .iter()
        .all(|catalog| catalog.reciters.is_empty());
    ui.vertical_centered(|ui| {
        ui.set_width(total_width - 28.0);
        if any_loading && no_data {
            widgets::spinner(
                ui,
                ui.cursor().min + vec2(8.0, 8.0),
                7.0,
                theme.text_muted,
                app.settings.reduced_motion,
            );
            let _ = ui.allocate_space(vec2(1.0, 6.0));
            ui.label(
                RichText::new(i18n::t("sidebar.loading"))
                    .font(theme::ui(12.5))
                    .color(theme.text_muted),
            );
        } else if no_data {
            ui.label(
                RichText::new(i18n::t("sidebar.no_list"))
                    .font(theme::ui_medium(12.5))
                    .color(theme.text_secondary),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new(if app.settings.offline {
                    i18n::t("sidebar.offline_hint")
                } else {
                    i18n::t("sidebar.connection_hint")
                })
                .font(theme::ui(11.5))
                .color(theme.text_muted),
            );
        } else {
            ui.label(
                RichText::new(i18n::t("sidebar.no_results"))
                    .font(theme::ui_medium(12.5))
                    .color(theme.text_secondary),
            );
            ui.add_space(2.0);
            ui.label(
                RichText::new(i18n::t("sidebar.no_results_hint"))
                    .font(theme::ui(11.5))
                    .color(theme.text_muted),
            );
        }
    });
}

fn reciter_row(
    ui: &mut Ui,
    theme: &Theme,
    reciter: &Reciter,
    selected: bool,
    width: f32,
    reduced: bool,
) -> eframe::egui::Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, 38.0), Sense::click());
    let id = response.id;
    let display = reciter.display_name();
    response.widget_info(|| {
        WidgetInfo::selected(
            Role::Button,
            true,
            selected,
            format!("{} — {}", display, reciter.source_summary()),
        )
    });
    let hovered = response.hovered();
    let t = widgets::hover_amount(ui, id, hovered && !selected, reduced);
    if hovered {
        response = response.on_hover_cursor(CursorIcon::PointingHand);
    }
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let fill = if selected {
            theme.selected_fill
        } else if t > 0.0 {
            with_alpha(
                theme.hover_fill,
                (t * theme.hover_fill.a() as f32).max(t * 10.0) as u8,
            )
        } else {
            Color32::TRANSPARENT
        };
        if fill != Color32::TRANSPARENT {
            painter.rect_filled(rect.shrink2(vec2(6.0, 1.0)), CornerRadius::same(7), fill);
        }
        if selected {
            let (from_x, to_x) = if i18n::is_rtl() {
                (rect.right() - 4.5, rect.right() - 2.0)
            } else {
                (rect.left() + 2.0, rect.left() + 4.5)
            };
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(from_x, rect.top() + 8.0),
                    pos2(to_x, rect.bottom() - 8.0),
                ),
                CornerRadius::same(2),
                theme.accent,
            );
        }
        // Tag at the trailing edge, name fills the remaining width.
        let rtl = i18n::is_rtl();
        let tag = reciter.sidebar_tag();
        let tag_font = theme::mono(10.0);
        let tag_color = if selected {
            theme.text_secondary
        } else {
            theme.text_muted
        };
        let tag_width = painter
            .layout_no_wrap(tag.clone(), tag_font.clone(), tag_color)
            .size()
            .x;
        let edge_pad = 10.0;
        if rtl {
            painter.text(
                pos2(rect.left() + edge_pad, rect.center().y),
                Align2::LEFT_CENTER,
                tag,
                tag_font,
                tag_color,
            );
        } else {
            painter.text(
                pos2(rect.right() - edge_pad, rect.center().y),
                Align2::RIGHT_CENTER,
                tag,
                tag_font,
                tag_color,
            );
        }
        let (name_left, name_right) = if rtl {
            (
                rect.left() + edge_pad + tag_width + 8.0,
                rect.right() - 14.0,
            )
        } else {
            (
                rect.left() + 14.0,
                rect.right() - edge_pad - tag_width - 8.0,
            )
        };
        let color = if selected {
            theme.text
        } else if t > 0.5 {
            theme::mix(theme.text_secondary, theme.text, t)
        } else {
            theme.text_secondary
        };
        let font = theme::ui_medium(13.5);
        let name = widgets::elide(
            painter,
            &display,
            font.clone(),
            (name_right - name_left).max(30.0),
        );
        let text_rect =
            Rect::from_min_max(pos2(name_left, rect.top()), pos2(name_right, rect.bottom()));
        if rtl {
            widgets::text_right(painter, text_rect, &name, font, color);
        } else {
            widgets::text_left(painter, text_rect, &name, font, color);
        }
        if response.has_focus() {
            painter.rect_stroke(
                rect.shrink2(vec2(6.0, 1.0)),
                CornerRadius::same(7),
                Stroke::new(1.5, theme.accent),
                StrokeKind::Inside,
            );
        }
    }
    let detail = i18n::t_args(
        "sidebar.surah_count",
        &[
            ("name", &display),
            ("summary", &reciter.source_summary()),
            ("count", &num(reciter.surahs.len())),
        ],
    );
    response.on_hover_text(detail)
}

fn source_footer_row(app: &App, ui: &mut Ui, theme: &Theme, source: Source) {
    let idx = source_index(source);
    let catalog = &app.catalogs[idx];
    let refreshing = app.catalog_refreshing[idx];
    let status = &catalog.status;
    let dot = match status {
        SourceStatus::Live { .. } => theme.emerald,
        SourceStatus::Loading => theme.accent_text,
        SourceStatus::Cached {
            reason: Some(_), ..
        } => theme.warning,
        SourceStatus::Cached { reason: None, .. } => theme.text_muted,
        SourceStatus::Offline { .. } => theme.warning,
        SourceStatus::Unavailable { .. } => theme.error,
    };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 21.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        // Start edge: dot + source name; end edge: status label.
        let rtl = i18n::is_rtl();
        let (dot_x, name_x, name_align) = if rtl {
            (
                rect.right() - 4.0,
                rect.right() - 14.0,
                Align2::RIGHT_CENTER,
            )
        } else {
            (rect.left() + 4.0, rect.left() + 14.0, Align2::LEFT_CENTER)
        };
        if refreshing && !app.settings.offline {
            widgets::spinner(
                ui,
                pos2(dot_x, rect.center().y),
                3.5,
                dot,
                app.settings.reduced_motion,
            );
        } else {
            painter.circle_filled(pos2(dot_x, rect.center().y), 3.0, dot);
        }
        painter.text(
            pos2(name_x, rect.center().y),
            name_align,
            source.label(),
            theme::medium(11.5),
            theme.text_secondary,
        );
        let (status_x, status_align) = if rtl {
            (rect.left(), Align2::LEFT_CENTER)
        } else {
            (rect.right(), Align2::RIGHT_CENTER)
        };
        painter.text(
            pos2(status_x, rect.center().y),
            status_align,
            status.short_label(refreshing),
            theme::ui(10.5),
            theme.text_muted,
        );
    }
    let _ = response.on_hover_text(status.detail(source, refreshing));
}

fn collapsed_sidebar(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool) {
    let total_width = ui.available_width();
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.add_space((total_width - 32.0) * 0.5);
        let expand = widgets::Btn::icon("panel-end-open")
            .size(32.0, 32.0)
            .round(true)
            .tooltip(i18n::t("sidebar.expand"))
            .show(ui, theme, reduced);
        if expand.clicked() {
            app.toggle_sidebar();
        }
    });
    ui.add_space(10.0);

    let list_height = (ui.available_height() - 54.0).max(60.0);
    ui.allocate_ui_with_layout(
        vec2(total_width, list_height),
        Layout::top_down(widgets::dir_align()),
        |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ScrollArea::vertical()
                .id_salt("reciter-rail")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut clicked: Option<Reciter> = None;
                    let selected_id = app
                        .selected_reciter
                        .as_ref()
                        .map(|reciter| reciter.id.clone());
                    for reciter in &app.reciters {
                        let selected = selected_id.as_deref() == Some(reciter.id.as_str());
                        let (rect, mut response) =
                            ui.allocate_exact_size(vec2(total_width, 40.0), Sense::click());
                        let id = response.id;
                        let display = reciter.display_name();
                        response.widget_info(|| {
                            WidgetInfo::selected(
                                Role::Button,
                                true,
                                selected,
                                format!("{} — {}", display, reciter.source_summary()),
                            )
                        });
                        let hovered = response.hovered();
                        let t = widgets::hover_amount(ui, id, hovered && !selected, reduced);
                        if hovered {
                            response = response.on_hover_cursor(CursorIcon::PointingHand);
                        }
                        if ui.is_rect_visible(rect) {
                            let painter = ui.painter();
                            let tile = Rect::from_center_size(rect.center(), vec2(32.0, 32.0));
                            let fill = if selected {
                                theme.selected_fill
                            } else if t > 0.0 {
                                with_alpha(
                                    theme.hover_fill,
                                    (t * theme.hover_fill.a() as f32).max(t * 10.0) as u8,
                                )
                            } else {
                                Color32::TRANSPARENT
                            };
                            if fill != Color32::TRANSPARENT {
                                painter.rect_filled(tile, CornerRadius::same(8), fill);
                            }
                            if selected {
                                let (from_x, to_x) = if i18n::is_rtl() {
                                    (rect.right() - 6.0, rect.right() - 3.5)
                                } else {
                                    (rect.left() + 3.5, rect.left() + 6.0)
                                };
                                painter.rect_filled(
                                    Rect::from_min_max(
                                        pos2(from_x, rect.center().y - 9.0),
                                        pos2(to_x, rect.center().y + 9.0),
                                    ),
                                    CornerRadius::same(2),
                                    theme.accent,
                                );
                            }
                            let color = if selected {
                                theme.text
                            } else if t > 0.5 {
                                theme::mix(theme.text_secondary, theme.text, t)
                            } else {
                                theme.text_secondary
                            };
                            painter.text(
                                tile.center(),
                                Align2::CENTER_CENTER,
                                reciter.monogram(),
                                theme::semibold(11.5),
                                color,
                            );
                            if response.has_focus() {
                                painter.rect_stroke(
                                    tile,
                                    CornerRadius::same(8),
                                    Stroke::new(1.5, theme.accent),
                                    StrokeKind::Inside,
                                );
                            }
                        }
                        let detail = format!("{} · {}", display, reciter.source_summary());
                        response = response.on_hover_text(detail);
                        if response.clicked() {
                            clicked = Some(reciter.clone());
                        }
                    }
                    if let Some(reciter) = clicked {
                        app.select_reciter(reciter);
                    }
                });
        },
    );

    // Footer gear opens settings.
    let footer_rect = Rect::from_min_max(
        pos2(ui.max_rect().left(), ui.max_rect().bottom() - 50.0),
        ui.max_rect().max,
    );
    ui.painter().rect_filled(
        Rect::from_min_max(
            footer_rect.min,
            pos2(footer_rect.right(), footer_rect.top() + 1.0),
        ),
        CornerRadius::ZERO,
        theme.border,
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(footer_rect)
            .layout(Layout::centered_and_justified(
                eframe::egui::Direction::TopDown,
            )),
        |ui| {
            let gear = widgets::Btn::icon("settings")
                .size(32.0, 32.0)
                .round(true)
                .active(app.settings_open)
                .tooltip(i18n::t("nav.settings"))
                .show(ui, theme, reduced);
            if gear.clicked() {
                app.settings_open = !app.settings_open;
            }
        },
    );
}
