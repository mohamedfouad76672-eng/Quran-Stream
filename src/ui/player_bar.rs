//! Fixed 94px bottom player bar (RTL): track info on the right, volume on
//! the left, transport + progress in the middle. Mirrored skip icons, RTL
//! progress fill, Arabic-Indic time labels, and fully visible at the bottom.

use eframe::egui::{
    Align, Align2, Area, Color32, CornerRadius, CursorIcon, Frame, Id, Key, Layout, Margin, Order,
    Panel, Pos2, Rect, Response, RichText, Role, ScrollArea, Sense, Shadow, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};

use crate::api::PlaybackMode;
use crate::app::{App, DownloadStatus, PlayState, RepeatDraftMode};
use crate::audio::queue::RepeatMode;
use crate::data::surah_meta;
use crate::ui::theme::{self, PLAYER_HEIGHT, Theme, with_alpha};
use crate::ui::{arabic, clock, format_time, i18n, icons, num, num_ltr, widgets};

const POPOVER_MARGIN: f32 = 12.0;

/// Horizontal layout that mirrors a fixed Arabic-authored row in English:
/// RTL keeps the original left-to-right arrangement, LTR reverses it.
fn mirror_row_layout() -> Layout {
    if i18n::is_rtl() {
        Layout::left_to_right(Align::Center)
    } else {
        Layout::right_to_left(Align::Center)
    }
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let theme = app.theme.clone();
    let reduced = app.settings.reduced_motion;
    let rtl = i18n::is_rtl();

    Panel::bottom("player")
        .exact_size(PLAYER_HEIGHT)
        .frame(
            Frame::new()
                .fill(theme.panel)
                .inner_margin(0.0)
                .corner_radius(CornerRadius::same(0)),
        )
        .show_separator_line(false)
        .show(ui, |ui| {
            let rect = ui.max_rect();
            if rect.width() < 20.0 {
                return;
            }
            // Top hairline.
            ui.painter().rect_filled(
                Rect::from_min_size(rect.min, vec2(rect.width(), 1.0)),
                CornerRadius::ZERO,
                theme.border,
            );
            let top = rect.top() + 1.0;
            let width = rect.width();
            let track_w = (width * 0.27).clamp(210.0, 340.0);
            let util_w = (width * 0.30).clamp(230.0, 355.0);
            let divider_color = with_alpha(theme.border_strong, 145);

            // Zones mirror with the reading direction: the track zone sits at
            // the start edge (right in RTL, left in LTR) and the utility zone at
            // the trailing edge, with the transport controls in between.
            // Small expand/collapse arrow on the far right edge of the bottom player bar.
            let expand_rect = Rect::from_center_size(
                pos2(rect.right() - 24.0, top + (rect.bottom() - top) * 0.5),
                vec2(28.0, 28.0),
            );
            let expand_icon = if app.player_expanded {
                "chevron-down"
            } else {
                "chevron-up"
            };
            let expand_tip = if app.player_expanded {
                if rtl {
                    "تصغير المشغل"
                } else {
                    "Collapse player"
                }
            } else if rtl {
                "تكبير المشغل"
            } else {
                "Expand player"
            };
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(expand_rect)
                    .layout(Layout::top_down(Align::Center)),
                |ui| {
                    if widgets::Btn::icon(expand_icon)
                        .surface()
                        .size(28.0, 28.0)
                        .round(true)
                        .active(app.player_expanded)
                        .tooltip(expand_tip)
                        .show(ui, &theme, reduced)
                        .clicked()
                    {
                        app.player_expanded = !app.player_expanded;
                    }
                },
            );
            let right_edge = rect.right() - 46.0;

            let (track_div_x, util_div_x, track_rect, util_rect) = if rtl {
                (
                    right_edge - track_w - 14.0,
                    rect.left() + 16.0 + util_w + 10.0,
                    Rect::from_min_max(
                        pos2(right_edge - track_w, top),
                        pos2(right_edge - 8.0, rect.bottom()),
                    ),
                    Rect::from_min_max(
                        pos2(rect.left() + 20.0, top),
                        pos2(rect.left() + 16.0 + util_w, rect.bottom()),
                    ),
                )
            } else {
                (
                    rect.left() + track_w + 14.0,
                    right_edge - 16.0 - util_w - 10.0,
                    Rect::from_min_max(
                        pos2(rect.left() + 20.0, top),
                        pos2(rect.left() + track_w, rect.bottom()),
                    ),
                    Rect::from_min_max(
                        pos2(right_edge - 16.0 - util_w, top),
                        pos2(right_edge - 8.0, rect.bottom()),
                    ),
                )
            };
            let _ = divider_color;

            // Start zone: clean text-only track summary + share/favorite/download actions.
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(track_rect)
                    .layout(widgets::dir_row_layout(Align::Center)),
                |ui| track_info(app, ui, &theme, reduced),
            );

            // Trailing zone: volume + percentage + speed + sleep + queue + playlist.
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(util_rect)
                    .layout(widgets::dir_row_layout(Align::Center)),
                |ui| volume_controls(app, ui, &theme, reduced),
            );

            // Center: glowing primary transport controls + seek progress bar.
            let center_min_x = track_div_x.min(util_div_x);
            let center_max_x = track_div_x.max(util_div_x);
            let center_rect = Rect::from_min_max(
                pos2(center_min_x + 18.0, top + 9.0),
                pos2(center_max_x - 18.0, rect.bottom() - 9.0),
            );
            if center_rect.width() > 150.0 {
                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(center_rect)
                        .layout(Layout::top_down(Align::Center)),
                    |ui| transport_and_progress(app, ui, &theme, reduced, center_rect.width()),
                );
            }
        });
}

// ---------------------------------------------------------------------------
// Right: what is playing
// ---------------------------------------------------------------------------

fn track_info(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool) {
    // Reserve space for share + favorite + download quick actions on the left of track_info.
    let actions_reserve = if ui.available_width() >= 195.0 {
        108.0
    } else {
        0.0
    };
    let width = (ui.available_width() - actions_reserve).max(60.0);
    let (text_rect, _) = ui.allocate_exact_size(vec2(width, 46.0), Sense::hover());

    let rtl = i18n::is_rtl();
    let (title, subtitle, subtitle_color) = match &app.active {
        None => (
            i18n::t("player.nothing_playing").to_owned(),
            i18n::t("player.choose_surah_to_start").to_owned(),
            theme.text_muted,
        ),
        Some(active) => {
            let surah_name = surah_meta(active.surah)
                .map(|meta| arabic::clean(meta.arabic))
                .unwrap_or_else(|| i18n::t_args("common.surah_n", &[("n", &num(active.surah))]));
            let count = active.queue.ayah_count();
            let current = active.queue.current();
            let reciter = active.reciter.display_name();
            let position_text = i18n::t_args(
                "player.ayah_position",
                &[
                    ("current", &num(current)),
                    ("total", &num(count)),
                    ("reciter", &reciter),
                ],
            );
            match &app.play_state {
                PlayState::Loading { label } => (
                    surah_name,
                    format!("{label} · {reciter}"),
                    theme.accent_text,
                ),
                PlayState::Error { .. } => (
                    surah_name,
                    i18n::t("player.playback_failed").to_owned(),
                    theme.error,
                ),
                PlayState::Paused => (
                    surah_name,
                    i18n::t_args("player.paused_position", &[("position", &position_text)]),
                    theme.text_muted,
                ),
                PlayState::Playing => (surah_name, position_text, theme.text_muted),
                PlayState::Stopped => (surah_name, position_text, theme.text_muted),
            }
        }
    };

    if ui.is_rect_visible(text_rect) {
        let painter = ui.painter();
        let title_font = theme::ui_semibold(15.5);
        let sub_font = theme::ui(11.5);
        let (text_x, text_align) = if rtl {
            (text_rect.right(), Align2::RIGHT_CENTER)
        } else {
            (text_rect.left(), Align2::LEFT_CENTER)
        };
        let title_elided = widgets::elide(painter, &title, title_font.clone(), text_rect.width());
        painter.text(
            pos2(text_x, text_rect.center().y - 10.0),
            text_align,
            title_elided,
            title_font,
            theme.text,
        );
        let sub_elided = widgets::elide(painter, &subtitle, sub_font.clone(), text_rect.width());
        painter.text(
            pos2(text_x, text_rect.center().y + 11.0),
            text_align,
            sub_elided,
            sub_font,
            subtitle_color,
        );
    }

    // Quick Share, Favorite & Download buttons aligned cleanly to the left of the surah title.
    if actions_reserve > 0.0 {
        ui.add_space(6.0);
        ui.spacing_mut().item_spacing.x = 6.0;
        let active_info = app.active.as_ref().map(|active| {
            (
                active.reciter.clone(),
                active.surah,
                active.queue.current(),
                active.queue.ayah_count(),
            )
        });
        if let Some((reciter, surah, current, count)) = active_info {
            let reciter_name = reciter.display_name();
            let share_text = i18n::t_args(
                "player.share_text",
                &[
                    ("surah", &full_surah_name(surah)),
                    ("current", &num(current)),
                    ("total", &num(count)),
                    ("reciter", &reciter_name),
                ],
            );
            if widgets::Btn::icon("share-2")
                .size(32.0, 32.0)
                .round(true)
                .tooltip(i18n::t("player.share_tip"))
                .show(ui, theme, reduced)
                .clicked()
            {
                ui.ctx().copy_text(share_text);
                app.push_toast(i18n::t("toast.share_copied"));
            }

            let fav = app.is_favorite_surah(&reciter.id, surah);
            if widgets::Btn::icon("heart")
                .size(32.0, 32.0)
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
                app.toggle_favorite_surah(&reciter, surah);
            }

            let dl = app.download_entry(&reciter.id, surah).cloned();
            let dl_status = dl.as_ref().map(|entry| entry.status);
            let dl_progress = dl.as_ref().map(|entry| entry.progress).unwrap_or(0);
            let dl_tip = match &dl {
                Some(entry) if entry.status == DownloadStatus::Completed => {
                    i18n::t("player.dl_completed_tip").to_owned()
                }
                Some(entry) if entry.status == DownloadStatus::Queued => {
                    i18n::t("player.dl_queued_tip").to_owned()
                }
                Some(entry) if entry.status == DownloadStatus::InProgress => i18n::t_args(
                    "player.dl_progress_tip",
                    &[("percent", &num(entry.progress))],
                ),
                Some(_) => i18n::t("player.dl_retry_tip").to_owned(),
                None => i18n::t("player.dl_start_tip").to_owned(),
            };
            let (dl_rect, dl_resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
            let dl_resp = dl_resp.on_hover_text(&dl_tip);
            if dl_resp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            let p = ui.painter();
            let c = dl_rect.center();
            if dl_resp.hovered() {
                p.circle_filled(c, 15.0, theme.hover_fill);
            }
            let t_now = ui.input(|i| i.time);
            match dl_status {
                Some(DownloadStatus::Completed) => {
                    let green = Color32::from_rgb(34, 197, 94);
                    icons::paint(p, c, "circle-check", 16.5, green);
                }
                Some(DownloadStatus::InProgress) => {
                    let frac = (dl_progress as f32 / 100.0).clamp(0.03, 1.0);
                    icons::paint_progress_ring(
                        p,
                        c,
                        13.0,
                        frac,
                        with_alpha(theme.border_strong, 140),
                        theme.accent,
                        2.2,
                    );
                    icons::paint_animated(
                        p,
                        c,
                        "download",
                        13.5,
                        theme.accent_text,
                        true,
                        t_now,
                        reduced,
                    );
                    if !reduced {
                        ui.ctx().request_repaint();
                    }
                }
                Some(DownloadStatus::Queued) => {
                    let pulse = 0.25 + 0.15 * (t_now as f32 * 3.0).sin();
                    icons::paint_progress_ring(
                        p,
                        c,
                        13.0,
                        pulse,
                        with_alpha(theme.border_strong, 120),
                        with_alpha(theme.accent, 180),
                        1.8,
                    );
                    icons::paint(p, c, "download", 13.5, theme.accent_text);
                    if !reduced {
                        ui.ctx().request_repaint();
                    }
                }
                Some(DownloadStatus::Failed) => {
                    icons::paint(p, c, "rotate-ccw", 15.0, theme.error);
                }
                None => {
                    let col = if dl_resp.hovered() {
                        theme.text
                    } else {
                        theme.text_secondary
                    };
                    icons::paint(p, c, "download", 15.5, col);
                }
            }
            if dl_resp.clicked() {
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
        } else {
            for icon in ["share-2", "heart", "download"] {
                let _ = widgets::Btn::icon(icon)
                    .size(32.0, 32.0)
                    .round(true)
                    .enabled(false)
                    .tooltip(i18n::t("player.no_playback"))
                    .show(ui, theme, reduced);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Center: transport buttons + progress
// ---------------------------------------------------------------------------

fn transport_and_progress(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool, width: f32) {
    let active_exists = app.active.is_some();
    let info = progress_info(app);
    let can_seek = info.is_some_and(|(_, _, seekable, _)| seekable) && app.can_seek();
    let repeat_mode = app
        .active
        .as_ref()
        .map(|active| active.queue.repeat().clone())
        .unwrap_or(RepeatMode::Off);
    let badge = repeat_mode.badge();
    let repeat_width = if badge.is_some() { 50.0 } else { 32.0 };
    let show_seek_steps = width >= 340.0;
    // Cluster: repeat + next + (+10) + play + (-10) + prev + shuffle
    let gap = 8.0;
    let steps_w = if show_seek_steps {
        2.0 * (34.0 + gap)
    } else {
        0.0
    };
    let cluster_width = repeat_width + gap + 32.0 + gap + steps_w + 42.0 + gap + 32.0 + gap + 32.0;

    let mut seek_delta_ms: Option<i64> = None;

    // Allocate a fixed 44px row so every icon (32px), step pill (28px), and the
    // primary play circle (42px) share the exact same vertical centerline.
    ui.allocate_ui_with_layout(vec2(width, 44.0), mirror_row_layout(), |ui| {
        ui.spacing_mut().item_spacing.x = gap;
        let offset = ((width - cluster_width) * 0.5).max(0.0);
        if offset > 0.0 {
            ui.add_space(offset);
        }

        // Repeat.
        let repeat_tip = if active_exists {
            i18n::t_args(
                "player.repeat_change_tip",
                &[("mode", &repeat_mode.label())],
            )
        } else {
            i18n::t("player.repeat_start_tip").to_owned()
        };
        let repeat = repeat_control(
            ui,
            theme,
            &repeat_mode,
            badge.as_deref(),
            app.repeat_popover,
            active_exists,
            &repeat_tip,
            reduced,
        );
        if repeat.clicked() && active_exists {
            app.repeat_popover = !app.repeat_popover;
            app.queue_popover = false;
            if app.repeat_popover {
                app.sync_repeat_draft();
            }
            app.repeat_anchor = Some(repeat.rect);
        }

        // Next ayah (points towards the end edge: left in RTL, right in LTR).
        let next = widgets::Btn::icon("skip-next-rtl")
            .size(32.0, 32.0)
            .round(true)
            .enabled(app.can_skip(true))
            .tooltip(i18n::t("player.next_ayah"))
            .show(ui, theme, reduced);
        if next.clicked() {
            app.skip(true);
        }

        if show_seek_steps {
            let fwd = widgets::Btn::label("+10")
                .size(34.0, 28.0)
                .font_size(11.0)
                .enabled(can_seek)
                .kind(widgets::BtnKind::Surface)
                .tooltip(&i18n::t_args(
                    "player.forward_tip",
                    &[("seconds", &num(10))],
                ))
                .show(ui, theme, reduced);
            if fwd.clicked() {
                seek_delta_ms = Some(10_000);
            }
        }

        // Primary play / pause.
        let can_primary = active_exists
            || app
                .selected_reciter
                .as_ref()
                .is_some_and(|reciter| reciter.supports_surah(app.selected_surah));
        let primary = transport_primary(
            ui,
            theme,
            &app.play_state,
            can_primary,
            active_exists,
            reduced,
        );
        if primary.clicked() {
            app.primary_toggle();
        }

        if show_seek_steps {
            let back = widgets::Btn::label("-10")
                .size(34.0, 28.0)
                .font_size(11.0)
                .enabled(can_seek)
                .kind(widgets::BtnKind::Surface)
                .tooltip(&i18n::t_args(
                    "player.backward_tip",
                    &[("seconds", &num(10))],
                ))
                .show(ui, theme, reduced);
            if back.clicked() {
                seek_delta_ms = Some(-10_000);
            }
        }

        // Previous ayah (points towards the start edge).
        let previous = widgets::Btn::icon("skip-prev-rtl")
            .size(32.0, 32.0)
            .round(true)
            .enabled(app.can_skip(false))
            .tooltip(i18n::t("player.prev_ayah"))
            .show(ui, theme, reduced);
        if previous.clicked() {
            app.skip(false);
        }

        // Shuffle.
        let shuffle_btn = widgets::Btn::icon("shuffle")
            .size(32.0, 32.0)
            .round(true)
            .active(app.shuffle)
            .tooltip(if app.shuffle {
                i18n::t("player.shuffle_off_tip")
            } else {
                i18n::t("player.shuffle_on_tip")
            })
            .show(ui, theme, reduced);
        if shuffle_btn.clicked() {
            app.set_shuffle(!app.shuffle);
        }
    });

    if let Some(delta) = seek_delta_ms
        && let Some((cur, total, seekable, base)) = info
        && seekable
        && total > 0
    {
        let target = (cur as i64 + delta).clamp(0, total.saturating_sub(1) as i64) as u64;
        let abs_target = if base > 0 && info_is_clip(app) {
            base + target
        } else {
            target
        };
        app.seek_full(abs_target);
    }

    ui.add_space(5.0);
    progress_row(app, ui, theme, width, reduced);
}

fn transport_primary(
    ui: &mut Ui,
    theme: &Theme,
    state: &PlayState,
    enabled: bool,
    active_exists: bool,
    reduced: bool,
) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(42.0, 42.0), Sense::click());
    let id = response.id;
    let (tooltip, icon) = match state {
        _ if !active_exists && !enabled => (i18n::t("player.pick_surah_first"), "play"),
        PlayState::Loading { .. } if active_exists => (i18n::t("player.loading_tip"), "loader"),
        PlayState::Playing if active_exists => (i18n::t("player.pause_tip"), "pause"),
        PlayState::Paused if active_exists => (i18n::t("player.resume_tip"), "play"),
        PlayState::Error { .. } if active_exists => (i18n::t("player.retry_tip"), "rotate-ccw"),
        _ => (i18n::t("player.play_selected_tip"), "play"),
    };
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, tooltip));
    let hovered = enabled && response.hovered();
    let t = widgets::hover_amount(ui, id, hovered, reduced);
    if hovered {
        response = response.on_hover_cursor(CursorIcon::PointingHand);
    }
    let pressed = enabled && response.is_pointer_button_down_on();
    if enabled {
        widgets::animate_press(ui, &response, reduced);
    }
    let pop = if enabled {
        widgets::pop_scale(ui, id, reduced)
    } else {
        1.0
    };

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let center = rect.center();
        let radius = 19.5;
        let loading = icon == "loader";
        if loading {
            painter.circle_filled(center, radius + 4.0, with_alpha(theme.accent, 34));
            painter.circle_filled(center, radius, theme.accent_soft);
            widgets::spinner(ui, center, 7.5, theme.accent_text, reduced);
        } else {
            let base = if enabled {
                theme.accent
            } else {
                with_alpha(theme.accent, 60)
            };
            let fill = if !enabled {
                base
            } else if pressed {
                theme::mix(base, Color32::BLACK, 0.18)
            } else if t > 0.0 {
                theme::mix(base, theme.accent_hover, t)
            } else {
                base
            };
            // Soft outer glow halo around primary play/pause circle.
            if enabled {
                let glow_boost = if hovered { 1.35 } else { 1.0 };
                painter.circle_filled(
                    center,
                    radius + 7.5,
                    with_alpha(theme.accent, (22.0 * glow_boost) as u8),
                );
                painter.circle_filled(
                    center,
                    radius + 3.5,
                    with_alpha(theme.accent, (48.0 * glow_boost) as u8),
                );
            }
            painter.circle_filled(center, radius, fill);
            if enabled {
                widgets::paint_ripple(ui, painter, id, rect, theme.icon_on_accent, reduced);
            }
            let icon_color = if enabled {
                theme.icon_on_accent
            } else {
                with_alpha(theme.icon_on_accent, 170)
            };
            if icon == "play" {
                // Optically centered solid play triangle (centroid aligns with circle center).
                let s = pop;
                let cx = center.x + 1.5 * s;
                let cy = center.y;
                let half_h = 7.2 * s;
                let back_x = cx - 5.2 * s;
                let tip_x = cx + 6.8 * s;
                let pts = vec![
                    pos2(back_x, cy - half_h),
                    pos2(tip_x, cy),
                    pos2(back_x, cy + half_h),
                ];
                painter.add(eframe::egui::Shape::convex_polygon(
                    pts,
                    icon_color,
                    Stroke::NONE,
                ));
            } else {
                icons::paint(painter, center, icon, 15.0 * pop, icon_color);
            }
        }
        if response.has_focus() {
            painter.circle_stroke(center, radius + 2.5, Stroke::new(1.5, theme.accent));
        }
    }
    response.on_hover_text(tooltip)
}

#[allow(clippy::too_many_arguments)]
fn repeat_control(
    ui: &mut Ui,
    theme: &Theme,
    mode: &RepeatMode,
    badge: Option<&str>,
    popover_open: bool,
    enabled: bool,
    tooltip: &str,
    reduced: bool,
) -> Response {
    let width = if badge.is_some() { 50.0 } else { 32.0 };
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let id = response.id;
    response.widget_info(|| WidgetInfo::selected(Role::Button, enabled, !mode.is_off(), tooltip));
    let hovered = enabled && response.hovered();
    let t = widgets::hover_amount(ui, id, hovered, reduced);
    if hovered {
        response = response.on_hover_cursor(CursorIcon::PointingHand);
    }
    if enabled {
        widgets::animate_press(ui, &response, reduced);
    }
    let pop = if enabled {
        widgets::pop_scale(ui, id, reduced)
    } else {
        1.0
    };
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let active = !mode.is_off();
        let fill = if popover_open {
            theme.active_fill
        } else if active && enabled {
            theme.accent_soft
        } else if t > 0.0 && enabled {
            with_alpha(theme.text, (t * 12.0) as u8)
        } else {
            Color32::TRANSPARENT
        };
        if fill != Color32::TRANSPARENT {
            painter.rect_filled(rect, CornerRadius::same(8), fill);
        }
        let icon_color = if !enabled {
            with_alpha(theme.text_muted, 120)
        } else if active || popover_open {
            theme.accent_text
        } else {
            theme.text_secondary
        };
        let icon_name = match mode {
            RepeatMode::Ayah { .. } => "repeat-1",
            _ => "repeat",
        };
        // Icon sits at the start edge of the pill (right in RTL, left in LTR)
        // and the badge at the opposite edge.
        let rtl = i18n::is_rtl();
        let icon_center = match (badge.is_some(), rtl) {
            (true, true) => pos2(rect.right() - 18.0, rect.center().y),
            (true, false) => pos2(rect.left() + 18.0, rect.center().y),
            (false, _) => rect.center(),
        };
        widgets::paint_ripple(ui, painter, id, rect, icon_color, reduced);
        icons::paint(painter, icon_center, icon_name, 17.0 * pop, icon_color);
        if let Some(badge) = badge {
            let badge_x = if rtl {
                rect.left() + 10.0
            } else {
                rect.right() - 10.0
            };
            painter.text(
                pos2(badge_x, rect.center().y + 0.5),
                Align2::CENTER_CENTER,
                badge,
                theme::mono(9.5),
                icon_color,
            );
        }
        if response.has_focus() {
            painter.rect_stroke(
                rect,
                CornerRadius::same(8),
                Stroke::new(1.5, theme.accent),
                StrokeKind::Inside,
            );
        }
    }
    response.on_hover_text(tooltip)
}

fn progress_info(app: &App) -> Option<(u64, u64, bool, u64)> {
    // Returns (current_ms, total_ms, seekable, absolute_base_ms).
    let active = app.active.as_ref()?;
    match active.mode {
        PlaybackMode::FullSurah => {
            let runtime = app.full.as_ref()?;
            let played = app.player.position().as_millis() as u64;
            if let Some(limit) = runtime.limit_ms {
                Some((played.min(limit), limit, true, runtime.base_ms))
            } else if let Some(total) = app.full_duration_ms(active) {
                let current = (runtime.base_ms + played).min(total);
                Some((current, total, true, 0))
            } else {
                let remaining = app.player.track_duration().map(|d| d.as_millis() as u64)?;
                Some((
                    runtime.base_ms + played,
                    runtime.base_ms + remaining,
                    false,
                    runtime.base_ms,
                ))
            }
        }
        PlaybackMode::AyahByAyah => {
            let total = app.player.track_duration().map(|d| d.as_millis() as u64)?;
            if total == 0 {
                return None;
            }
            let current = app.player.position().as_millis() as u64;
            Some((current.min(total), total, false, 0))
        }
    }
}

fn progress_row(app: &mut App, ui: &mut Ui, theme: &Theme, width: f32, reduced: bool) {
    let width = width.max(120.0);
    let info = progress_info(app);
    let can_seek = info.is_some_and(|(_, _, seekable, _)| seekable) && app.can_seek();
    let (cur, total) = info
        .map(|(cur, total, _, _)| (cur, total))
        .unwrap_or((0, 0));
    let base = app
        .full
        .as_ref()
        .map(|runtime| runtime.base_ms)
        .unwrap_or(0);

    let (row_rect, _) = ui.allocate_exact_size(vec2(width, 18.0), Sense::hover());
    let time_width = 48.0;
    let bar_rect = Rect::from_min_max(
        pos2(row_rect.left() + time_width + 8.0, row_rect.top()),
        pos2(row_rect.right() - time_width - 8.0, row_rect.bottom()),
    );

    let rtl = i18n::is_rtl();
    // Fraction of the timeline under `pointer.x`, measured from the start edge
    // (right in RTL, left in LTR).
    let fraction_at = |pointer_x: f32| -> f32 {
        if rtl {
            ((bar_rect.right() - pointer_x) / bar_rect.width()).clamp(0.0, 1.0)
        } else {
            ((pointer_x - bar_rect.left()) / bar_rect.width()).clamp(0.0, 1.0)
        }
    };

    // Clicking the elapsed-side time toggles elapsed ↔ remaining.
    let time_rect = if rtl {
        Rect::from_min_max(
            pos2(row_rect.right() - time_width, row_rect.top()),
            pos2(row_rect.right(), row_rect.bottom()),
        )
    } else {
        Rect::from_min_max(
            pos2(row_rect.left(), row_rect.top()),
            pos2(row_rect.left() + time_width, row_rect.bottom()),
        )
    };
    let time_resp = ui.interact(time_rect, ui.scope_id().with("time-toggle"), Sense::click());
    if time_resp.clicked() {
        app.show_remaining = !app.show_remaining;
    }

    let mut commit: Option<u64> = None;
    let (bar_response, hover_t) = if can_seek {
        let response = ui.interact(
            bar_rect.expand2(vec2(4.0, 3.0)),
            ui.scope_id().with("progress-bar"),
            Sense::click_and_drag(),
        );
        let id = response.id;
        response.widget_info(|| {
            WidgetInfo::slider(
                true,
                cur as f64 / total.max(1) as f64,
                i18n::t("player.progress_a11y"),
            )
        });
        let hovered = response.hovered() || response.dragged();
        let hover_t = widgets::hover_amount(ui, id, hovered, reduced);
        let pointer = ui.ctx().pointer_interact_pos();
        if (response.drag_started() || response.dragged())
            && let Some(pointer) = pointer
        {
            let fraction = fraction_at(pointer.x);
            if app.scrub != Some(fraction) {
                app.scrub = Some(fraction);
            }
        }
        if response.drag_stopped() {
            if let Some(fraction) = app.scrub.take() {
                commit = Some(target_from_fraction(fraction, total, base, info));
            }
        } else if response.clicked() {
            if let Some(pointer) = pointer {
                let fraction = fraction_at(pointer.x);
                commit = Some(target_from_fraction(fraction, total, base, info));
            }
        } else if response.has_focus() {
            // Forward follows the reading direction: left in RTL, right in LTR.
            let (forward, backward) = if rtl {
                (Key::ArrowLeft, Key::ArrowRight)
            } else {
                (Key::ArrowRight, Key::ArrowLeft)
            };
            let delta = ui.input(|input| {
                if input.key_pressed(forward) || input.key_pressed(Key::ArrowUp) {
                    Some(1)
                } else if input.key_pressed(backward) || input.key_pressed(Key::ArrowDown) {
                    Some(-1)
                } else {
                    None
                }
            });
            if let Some(direction) = delta {
                let step = 5_000i64 * direction as i64;
                let current_absolute = if base > 0 { base + cur } else { cur };
                let current_clamped = if total > 0 {
                    if info_seekable(info) {
                        cur
                    } else {
                        current_absolute
                    }
                } else {
                    cur
                };
                let target =
                    (current_clamped as i64 + step).clamp(0, total.saturating_sub(1) as i64) as u64;
                commit = Some(if base > 0 && info_is_clip(app) {
                    base + target
                } else {
                    target
                });
            }
        }
        (Some(response), hover_t)
    } else {
        let response = ui.interact(
            bar_rect.expand2(vec2(4.0, 3.0)),
            ui.scope_id().with("progress-bar"),
            Sense::hover(),
        );
        (Some(response), 0.0)
    };

    // Consume the commit before painting so the preview snaps to the new position.
    if let Some(target) = commit {
        app.scrub = None;
        app.seek_full(target);
    }

    let fraction = if let Some(scrub) = app.scrub.filter(|_| can_seek) {
        scrub
    } else if total > 0 {
        (cur as f32 / total as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let display_cur = if let Some(scrub) = app.scrub.filter(|_| can_seek) {
        (scrub * total as f32) as u64
    } else {
        cur
    };

    if ui.is_rect_visible(row_rect) {
        let painter = ui.painter();
        let (elapsed_text, total_text) = if info.is_some() {
            if app.show_remaining {
                (
                    format!("-{}", clock(total.saturating_sub(display_cur))),
                    clock(total),
                )
            } else {
                (clock(display_cur), clock(total))
            }
        } else {
            ("--:--".to_owned(), "--:--".to_owned())
        };
        // Elapsed (or remaining) sits at the start edge next to the bar; total
        // duration at the trailing edge.
        let (elapsed_x, elapsed_align, total_x, total_align) = if rtl {
            (
                row_rect.right(),
                Align2::RIGHT_CENTER,
                row_rect.left(),
                Align2::LEFT_CENTER,
            )
        } else {
            (
                row_rect.left(),
                Align2::LEFT_CENTER,
                row_rect.right(),
                Align2::RIGHT_CENTER,
            )
        };
        painter.text(
            pos2(elapsed_x, row_rect.center().y),
            elapsed_align,
            elapsed_text,
            theme::mono(10.5),
            if (can_seek && (app.scrub.is_some() || hover_t > 0.0))
                || time_resp.hovered()
                || time_resp.has_focus()
            {
                theme.text
            } else {
                theme.text_muted
            },
        );
        if time_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        painter.text(
            pos2(total_x, row_rect.center().y),
            total_align,
            total_text,
            theme::mono(10.5),
            theme.text_muted,
        );

        let track = Rect::from_min_max(
            pos2(bar_rect.left(), bar_rect.center().y - 2.5),
            pos2(bar_rect.right(), bar_rect.center().y + 2.5),
        );
        painter.rect_filled(track, CornerRadius::same(3), theme.track);
        // Fill grows from the start edge (right in RTL, left in LTR).
        let filled_width = bar_rect.width() * fraction;
        if filled_width > 0.5 {
            let filled = if rtl {
                Rect::from_min_max(pos2(track.right() - filled_width, track.min.y), track.max)
            } else {
                Rect::from_min_max(track.min, pos2(track.left() + filled_width, track.max.y))
            };
            painter.rect_filled(filled, CornerRadius::same(3), theme.accent);
        }
        // Hover preview tooltip showing exact timestamp under cursor.
        if can_seek
            && total > 0
            && bar_response.as_ref().is_some_and(|r| r.hovered())
            && let Some(hpos) = ui.ctx().pointer_hover_pos()
        {
            let hf = fraction_at(hpos.x);
            let hms = (hf * total as f32).round() as u64;
            let htxt = clock(hms);
            let tip_rect =
                Rect::from_center_size(pos2(hpos.x, track.top() - 14.0), vec2(46.0, 18.0));
            painter.rect(
                tip_rect,
                CornerRadius::same(5),
                theme.elevated,
                Stroke::new(1.0, theme.border_strong),
                StrokeKind::Inside,
            );
            painter.text(
                tip_rect.center(),
                Align2::CENTER_CENTER,
                htxt,
                theme::mono(10.0),
                theme.text,
            );
        }
        let knob_x = if rtl {
            bar_rect.right() - filled_width
        } else {
            bar_rect.left() + filled_width
        };
        let knob_center = pos2(knob_x, bar_rect.center().y);
        let knob_radius = if can_seek {
            if app.scrub.is_some() {
                6.0
            } else {
                4.0 + hover_t * 2.0
            }
        } else {
            3.0
        };
        // Bookmark marker (full-surah playback only; bookmarks store absolute ms).
        if let Some(ms) = app.bookmark_ms {
            let full_mode = app
                .active
                .as_ref()
                .is_some_and(|active| active.mode == PlaybackMode::FullSurah);
            if full_mode && total > 0 {
                let bookmark_fraction = (ms as f32 / total as f32).clamp(0.0, 1.0);
                let bookmark_x = if rtl {
                    bar_rect.right() - bar_rect.width() * bookmark_fraction
                } else {
                    bar_rect.left() + bar_rect.width() * bookmark_fraction
                };
                let bookmark_center = pos2(bookmark_x, track.center().y);
                painter.circle_filled(bookmark_center, 4.5, theme.canvas);
                painter.circle_filled(bookmark_center, 3.0, theme.gold);
            }
        }
        painter.circle_filled(knob_center, knob_radius, theme.text);
        if can_seek {
            if app.scrub.is_some() || hover_t > 0.0 {
                painter.circle_stroke(
                    knob_center,
                    knob_radius + 2.0,
                    Stroke::new(1.5, theme::with_alpha(theme.accent, 150)),
                );
            }
            if bar_response
                .as_ref()
                .is_some_and(|response| response.has_focus())
            {
                painter.circle_stroke(
                    knob_center,
                    knob_radius + 3.5,
                    Stroke::new(1.5, theme.accent),
                );
            }
            if let Some(response) = &bar_response
                && (response.hovered() || app.scrub.is_some())
            {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
        }
    }
}

fn info_seekable(info: Option<(u64, u64, bool, u64)>) -> bool {
    info.is_some_and(|(_, _, seekable, _)| seekable)
}

fn info_is_clip(app: &App) -> bool {
    app.full
        .as_ref()
        .is_some_and(|runtime| runtime.limit_ms.is_some())
}

fn target_from_fraction(
    fraction: f32,
    total: u64,
    base: u64,
    info: Option<(u64, u64, bool, u64)>,
) -> u64 {
    // During a repeat clip the bar shows the clip timeline (base..base+limit),
    // so an absolute target is base + fraction * limit. In a free run `base`
    // is 0 and the bar already shows the absolute surah timeline.
    let clipped = base > 0 && info.is_some_and(|(cur, total, _, _)| total > 0 && cur <= total);
    let within = (fraction * total as f32).round() as u64;
    if clipped {
        base.saturating_add(within).min(base.saturating_add(total))
    } else {
        within.min(total)
    }
}

// ---------------------------------------------------------------------------
// Left: volume
// ---------------------------------------------------------------------------

fn volume_controls(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool) {
    let row_w = ui.available_width().max(120.0);
    ui.allocate_ui_with_layout(vec2(row_w, 34.0), mirror_row_layout(), |ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        volume_controls_inner(app, ui, theme, reduced);
    });
}

fn volume_controls_inner(app: &mut App, ui: &mut Ui, theme: &Theme, reduced: bool) {
    let muted = app.settings.muted || app.settings.volume <= 0.001;
    let volume = app.settings.volume;
    let percent = (volume * 100.0).round() as u32;
    let icon = if muted {
        "volume-x"
    } else if volume < 0.5 {
        "volume-1"
    } else {
        "volume-2"
    };
    let tip = if app.settings.muted {
        i18n::t("player.unmute")
    } else {
        i18n::t("player.mute")
    };
    let button = widgets::Btn::icon(icon)
        .size(32.0, 32.0)
        .round(true)
        .active(muted)
        .tooltip(tip)
        .show(ui, theme, reduced);
    if button.clicked() {
        app.toggle_mute();
    }

    // RTL slider: 0% is on the right (near the percentage), 100% on the left
    // (towards the speaker button). Mirrored automatically in LTR.
    let mut value = volume;
    let changed = widgets::slider(
        ui,
        theme,
        &mut value,
        80.0,
        24.0,
        i18n::t("player.volume_a11y"),
        reduced,
    );
    if changed {
        app.set_volume(value);
        // Persist only when the drag is released (or for keyboard nudges).
        if !ui.ctx().input(|input| input.pointer.any_down()) {
            app.settings.save();
        }
    } else if ui.ctx().input(|input| input.pointer.any_released()) {
        app.settings.save();
    }

    // Percentage readout (standalone numeric widget).
    let (rect, _) = ui.allocate_exact_size(vec2(38.0, 20.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let percent_text = i18n::t_args("common.percent", &[("n", &num_ltr(percent))]);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            percent_text,
            theme::mono(11.0),
            if muted {
                theme.text_muted
            } else {
                theme.text_secondary
            },
        );
    }

    // Secondary utility controls grouped cleanly at the trailing edge.
    if ui.available_width() >= 116.0 {
        ui.add_space(8.0);
        let active_exists = app.active.is_some();

        // Speed pill (fixed legible width).
        let speed = app.settings.playback_speed;
        let speed_text = if (speed - speed.round()).abs() < 0.01 {
            format!("{:.0}", speed)
        } else {
            format!("{speed}")
        };
        let speed_label = num_ltr(format!("{speed_text}×"));
        let speed_btn = widgets::Btn::label(&speed_label)
            .size(44.0, 28.0)
            .font_size(11.0)
            .active((speed - 1.0).abs() > 0.01)
            .kind(if (speed - 1.0).abs() > 0.01 {
                widgets::BtnKind::Surface
            } else {
                widgets::BtnKind::Ghost
            })
            .tooltip(i18n::t("player.speed_tip"))
            .show(ui, theme, reduced);
        if speed_btn.clicked() {
            app.cycle_speed();
        }

        // Direct Sleep Timer button (no need to open full player).
        let sleep_active = app.sleep_timer_end.is_some() || app.sleep_timer_label.is_some();
        let sleep_tip = if let Some(rem) = app.sleep_remaining() {
            i18n::t_args(
                "player.sleep_remaining_tip",
                &[("time", &format_time(rem.as_secs() * 1000))],
            )
        } else if let Some(lbl) = app.sleep_label() {
            i18n::t_args("player.sleep_active_tip", &[("label", &lbl)])
        } else {
            i18n::t("sleep.title").to_owned()
        };
        let sleep_pop_id = Id::unique("sleep-bar-open");
        let sleep_anchor_id = Id::unique("sleep-bar-anchor");
        let sleep_open: bool = ui.ctx().data(|d| d.get_temp(sleep_pop_id).unwrap_or(false));
        let sleep_btn = widgets::Btn::icon("clock")
            .size(32.0, 32.0)
            .round(true)
            .active(sleep_active || sleep_open)
            .tooltip(&sleep_tip)
            .show(ui, theme, reduced);
        if let Some(rem) = app.sleep_remaining() {
            let secs = rem.as_secs();
            let badge_txt = num_ltr(format!("{:02}:{:02}", secs / 60, secs % 60));
            let badge_pos = pos2(sleep_btn.rect.center().x, sleep_btn.rect.top() - 7.0);
            let galley =
                ui.painter()
                    .layout_no_wrap(badge_txt, theme::mono(9.0), theme.icon_on_accent);
            let badge_rect =
                Rect::from_center_size(badge_pos, vec2((galley.size().x + 8.0).max(26.0), 14.0));
            ui.painter()
                .rect_filled(badge_rect, CornerRadius::same(7), theme.accent);
            ui.painter().galley(
                pos2(
                    badge_rect.center().x - galley.size().x * 0.5,
                    badge_rect.center().y - galley.size().y * 0.5,
                ),
                galley,
                theme.icon_on_accent,
            );
        }
        if sleep_btn.clicked() {
            let next = !sleep_open;
            ui.ctx().data_mut(|d| {
                d.insert_temp(sleep_pop_id, next);
                d.insert_temp(sleep_anchor_id, sleep_btn.rect);
            });
            app.queue_popover = false;
            app.repeat_popover = false;
        }
        if sleep_open {
            let anchor: Rect = ui
                .ctx()
                .data(|d| d.get_temp(sleep_anchor_id).unwrap_or(sleep_btn.rect));
            let pop_w = 248.0;
            let pos = popover_position(Some(anchor), pop_w, 276.0, ui.ctx());
            let mut close_pop = false;
            let dial_mins_id = Id::unique("sleep-arc-dial-mins");
            let mut dial_mins: u32 = ui
                .ctx()
                .data(|d| d.get_temp(dial_mins_id))
                .unwrap_or(app.settings.sleep_timer_default.clamp(5, 120) as u32);

            let pop_area = Area::new(Id::unique("sleep-bar-popover"))
                .order(Order::Foreground)
                .fixed_pos(pos)
                .pivot(Align2::LEFT_BOTTOM)
                .show(ui.ctx(), |ui| {
                    popover_frame(theme).show(ui, |ui| {
                        let inner_w = pop_w - 32.0;
                        ui.set_width(inner_w);
                        ui.allocate_ui_with_layout(
                            vec2(inner_w, 0.0),
                            Layout::top_down(Align::Center),
                            |ui| {
                                ui.set_width(inner_w);
                                ui.spacing_mut().item_spacing = vec2(0.0, 8.0);
                                ui.label(
                                    RichText::new(i18n::t("sleep.title"))
                                        .font(theme::ui_semibold(13.5))
                                        .color(theme.text),
                                );

                                // Interactive rotatable circular arc dial (5..=120 min)
                                let dial_size = 152.0;
                                let (dial_rect, dial_resp) = ui.allocate_exact_size(
                                    vec2(dial_size, dial_size),
                                    Sense::click_and_drag(),
                                );
                                let center = dial_rect.center();
                                let radius = 60.0;
                                let start_angle = -std::f32::consts::FRAC_PI_2;
                                let min_m = 5.0_f32;
                                let max_m = 120.0_f32;

                                if (dial_resp.dragged() || dial_resp.clicked())
                                    && let Some(ptr) = dial_resp.interact_pointer_pos()
                                {
                                    let d = ptr - center;
                                    if d.length() > 10.0 {
                                        let mut angle = d.y.atan2(d.x) - start_angle;
                                        while angle < 0.0 {
                                            angle += std::f32::consts::TAU;
                                        }
                                        let frac = (angle / std::f32::consts::TAU).clamp(0.0, 1.0);
                                        let raw_mins = (frac * max_m).round();
                                        let snapped = ((raw_mins / 5.0).round() * 5.0)
                                            .clamp(min_m, max_m)
                                            as u32;
                                        dial_mins = snapped;
                                        ui.ctx()
                                            .data_mut(|d| d.insert_temp(dial_mins_id, dial_mins));
                                    }
                                }

                                let frac = (dial_mins as f32 / max_m).clamp(0.0, 1.0);
                                let painter = ui.painter();
                                // Background ring track
                                painter.circle_stroke(
                                    center,
                                    radius,
                                    Stroke::new(8.0, theme::with_alpha(theme.text, 26)),
                                );
                                // Subtle tick marks every 15 minutes
                                for t in 0..8 {
                                    let a = start_angle + (t as f32 / 8.0) * std::f32::consts::TAU;
                                    let p0 = pos2(
                                        center.x + a.cos() * (radius - 13.0),
                                        center.y + a.sin() * (radius - 13.0),
                                    );
                                    let p1 = pos2(
                                        center.x + a.cos() * (radius - 9.0),
                                        center.y + a.sin() * (radius - 9.0),
                                    );
                                    painter.line_segment(
                                        [p0, p1],
                                        Stroke::new(1.5, theme::with_alpha(theme.text_muted, 110)),
                                    );
                                }
                                // Active arc polyline
                                let segs = 48usize;
                                let sweep = frac * std::f32::consts::TAU;
                                let mut pts = Vec::with_capacity(segs + 1);
                                for i in 0..=segs {
                                    let a = start_angle + sweep * (i as f32 / segs as f32);
                                    pts.push(pos2(
                                        center.x + a.cos() * radius,
                                        center.y + a.sin() * radius,
                                    ));
                                }
                                if pts.len() >= 2 {
                                    painter.add(eframe::egui::Shape::line(
                                        pts,
                                        Stroke::new(8.0, theme.accent),
                                    ));
                                }
                                // Draggable knob handle
                                let knob_angle = start_angle + sweep;
                                let knob_pos = pos2(
                                    center.x + knob_angle.cos() * radius,
                                    center.y + knob_angle.sin() * radius,
                                );
                                painter.circle_filled(knob_pos, 9.5, theme.panel);
                                painter.circle_stroke(
                                    knob_pos,
                                    9.5,
                                    Stroke::new(2.5, theme.accent),
                                );
                                painter.circle_filled(knob_pos, 3.5, theme.accent);

                                // Center readout
                                painter.text(
                                    pos2(center.x, center.y - 6.0),
                                    Align2::CENTER_CENTER,
                                    num_ltr(dial_mins),
                                    theme::ui_semibold(24.0),
                                    theme.text,
                                );
                                painter.text(
                                    pos2(center.x, center.y + 16.0),
                                    Align2::CENTER_CENTER,
                                    if i18n::is_rtl() { "دقيقة" } else { "min" },
                                    theme::ui(11.0),
                                    theme.text_muted,
                                );

                                // Action buttons
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let start_lbl = if i18n::is_rtl() {
                                        "تفعيل"
                                    } else {
                                        "Start"
                                    };
                                    if widgets::Btn::label(start_lbl)
                                        .accent()
                                        .height(28.0)
                                        .font_size(11.5)
                                        .show(ui, theme, reduced)
                                        .clicked()
                                    {
                                        app.start_sleep_timer(
                                            dial_mins,
                                            format!("minutes:{dial_mins}"),
                                        );
                                        close_pop = true;
                                    }
                                    if widgets::Btn::label(i18n::t("sleep.end_of_track"))
                                        .surface()
                                        .height(28.0)
                                        .font_size(11.0)
                                        .show(ui, theme, reduced)
                                        .clicked()
                                    {
                                        app.start_sleep_end_of_track();
                                        close_pop = true;
                                    }
                                });
                                if sleep_active
                                    && widgets::Btn::label(i18n::t("sleep.cancel"))
                                        .ghost()
                                        .height(26.0)
                                        .font_size(11.0)
                                        .show(ui, theme, reduced)
                                        .clicked()
                                {
                                    app.cancel_sleep_timer();
                                    close_pop = true;
                                }
                            },
                        );
                    })
                });
            if close_pop
                || (ui.ctx().input(|i| i.pointer.primary_pressed())
                    && ui.ctx().input(|i| {
                        i.pointer.interact_pos().is_some_and(|p| {
                            !pop_area.response.rect.contains(p) && !sleep_btn.rect.contains(p)
                        })
                    }))
            {
                ui.ctx().data_mut(|d| d.insert_temp(sleep_pop_id, false));
            }
        }

        // Queue popover button.
        let queue = widgets::Btn::icon("list-music")
            .size(32.0, 32.0)
            .round(true)
            .active(app.queue_popover)
            .enabled(active_exists)
            .tooltip(i18n::t("player.up_next"))
            .show(ui, theme, reduced);
        if queue.clicked() && active_exists {
            app.queue_popover = !app.queue_popover;
            app.repeat_popover = false;
            app.queue_anchor = Some(queue.rect);
        }

        // Add to playlist button.
        if let Some(active) = app.active.as_ref() {
            let key = format!("{}:{}", active.reciter.id, active.surah);
            let sheet_open = app.add_to_playlist_key.as_deref() == Some(key.as_str());
            if widgets::Btn::icon("list-plus")
                .size(32.0, 32.0)
                .round(true)
                .active(sheet_open)
                .tooltip(i18n::t("player.add_to_playlist"))
                .show(ui, theme, reduced)
                .clicked()
            {
                app.add_to_playlist_key = if sheet_open { None } else { Some(key) };
            }
        } else {
            let _ = widgets::Btn::icon("list-plus")
                .size(32.0, 32.0)
                .round(true)
                .enabled(false)
                .tooltip(i18n::t("player.no_playback"))
                .show(ui, theme, reduced);
        }
    }
}

// ---------------------------------------------------------------------------
// Popovers (RTL)
// ---------------------------------------------------------------------------

fn popover_position(
    anchor: Option<Rect>,
    width: f32,
    height_hint: f32,
    ctx: &eframe::egui::Context,
) -> Pos2 {
    let screen = ctx.content_rect();
    let anchor = anchor.unwrap_or_else(|| Rect::from_center_size(screen.center(), Vec2::ZERO));
    let x = (anchor.center().x - width * 0.5).clamp(
        screen.left() + POPOVER_MARGIN,
        (screen.right() - width - POPOVER_MARGIN).max(screen.left() + POPOVER_MARGIN),
    );
    let y = (anchor.top() - 10.0).max(screen.top() + height_hint + POPOVER_MARGIN + 8.0);
    pos2(x, y)
}

fn popover_frame(theme: &Theme) -> Frame {
    Frame::new()
        .fill(theme.elevated)
        .stroke(Stroke::new(1.0, theme.border_strong))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(16))
        .shadow(Shadow {
            offset: [0, 10],
            blur: 28,
            spread: 0,
            color: theme.shadow,
        })
}

pub fn show_repeat_popover(app: &mut App, ctx: &eframe::egui::Context) {
    let theme = app.theme.clone();
    let reduced = app.settings.reduced_motion;
    let width = 304.0;
    let pos = popover_position(app.repeat_anchor, width, 300.0, ctx);
    let inner_width = width - 32.0;
    let mut apply = false;
    let mut cancel = false;

    let rtl = i18n::is_rtl();
    let area = Area::new(Id::unique("repeat-popover"))
        .order(Order::Foreground)
        .fixed_pos(pos)
        .pivot(Align2::LEFT_BOTTOM)
        .show(ctx, |ui| {
            popover_frame(&theme).show(ui, |ui| {
                ui.set_width(inner_width);
                ui.with_layout(Layout::top_down(widgets::dir_align()), |ui| {
                    ui.set_width(inner_width);
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);

                    // Header: title at the start edge, current mode at the end edge.
                    let (header_rect, _) =
                        ui.allocate_exact_size(vec2(inner_width, 24.0), Sense::hover());
                    let painter = ui.painter();
                    let (title_x, title_align, current_x, current_align) = if rtl {
                        (
                            header_rect.right(),
                            Align2::RIGHT_CENTER,
                            header_rect.left(),
                            Align2::LEFT_CENTER,
                        )
                    } else {
                        (
                            header_rect.left(),
                            Align2::LEFT_CENTER,
                            header_rect.right(),
                            Align2::RIGHT_CENTER,
                        )
                    };
                    painter.text(
                        pos2(title_x, header_rect.center().y),
                        title_align,
                        i18n::t("repeat.title"),
                        theme::ui_semibold(14.5),
                        theme.text,
                    );
                    let current = app
                        .active
                        .as_ref()
                        .map(|active| active.queue.repeat().label())
                        .unwrap_or_else(|| i18n::t("player.nothing_playing").to_owned());
                    let current =
                        widgets::elide(painter, &current, theme::ui(11.5), inner_width - 80.0);
                    painter.text(
                        pos2(current_x, header_rect.center().y),
                        current_align,
                        current,
                        theme::ui(11.5),
                        theme.text_muted,
                    );
                    ui.add_space(12.0);

                    let supported = app.repeat_supported();
                    let pending = app.repeat_timings_pending();
                    let count = app
                        .active
                        .as_ref()
                        .map(|active| active.queue.ayah_count())
                        .unwrap_or(1);

                    // Mode selector (first option sits at the start edge).
                    let options = [
                        (i18n::t("repeat.mode.off"), RepeatDraftMode::Off),
                        (i18n::t("repeat.mode.ayah"), RepeatDraftMode::Ayah),
                        (i18n::t("repeat.mode.range"), RepeatDraftMode::Range),
                    ];
                    if !supported && app.repeat_draft.mode != RepeatDraftMode::Off {
                        app.repeat_draft.mode = RepeatDraftMode::Off;
                    }
                    if supported {
                        if let Some(mode) = widgets::segmented(
                            ui,
                            &theme,
                            &options,
                            app.repeat_draft.mode,
                            32.0,
                            12.0,
                            Some(inner_width),
                            reduced,
                        ) {
                            app.repeat_draft.mode = mode;
                        }
                    } else {
                        ui.add_enabled_ui(false, |ui| {
                            let _ = widgets::segmented(
                                ui,
                                &theme,
                                &options,
                                app.repeat_draft.mode,
                                32.0,
                                12.0,
                                Some(inner_width),
                                true,
                            );
                        });
                    }
                    ui.add_space(12.0);

                    if !supported {
                        let note = if app.active.is_none() {
                            i18n::t("repeat.note_start")
                        } else if pending {
                            i18n::t("repeat.note_loading")
                        } else {
                            i18n::t("repeat.note_unavailable")
                        };
                        ui.label(
                            RichText::new(note)
                                .font(theme::ui(12.0))
                                .color(theme.text_muted),
                        );
                    } else {
                        match app.repeat_draft.mode {
                            RepeatDraftMode::Off => {
                                ui.label(
                                    RichText::new(i18n::t("repeat.off_note"))
                                        .font(theme::ui(12.0))
                                        .color(theme.text_muted),
                                );
                            }
                            RepeatDraftMode::Ayah => {
                                ui.label(
                                    RichText::new(i18n::t("repeat.ayah_title"))
                                        .font(theme::ui_medium(12.5))
                                        .color(theme.text_secondary),
                                );
                                ui.add_space(8.0);
                                let infinite = app.repeat_draft.infinite;
                                let mut times = app.repeat_draft.times.clamp(1, 10);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let minus = widgets::Btn::icon("minus")
                                        .size(30.0, 30.0)
                                        .surface()
                                        .enabled(!infinite && times > 1)
                                        .tooltip(i18n::t("repeat.decrease"))
                                        .show(ui, &theme, reduced);
                                    if minus.clicked() {
                                        times = times.saturating_sub(1).max(1);
                                    }
                                    let (value_rect, _) =
                                        ui.allocate_exact_size(vec2(54.0, 30.0), Sense::hover());
                                    let painter = ui.painter();
                                    painter.rect(
                                        value_rect,
                                        CornerRadius::same(8),
                                        theme.field,
                                        Stroke::new(1.0, theme.border),
                                        StrokeKind::Inside,
                                    );
                                    painter.text(
                                        value_rect.center(),
                                        Align2::CENTER_CENTER,
                                        if infinite {
                                            "∞".to_owned()
                                        } else {
                                            num_ltr(format!("×{times}"))
                                        },
                                        theme::mono(13.0),
                                        theme.text,
                                    );
                                    let plus = widgets::Btn::icon("plus")
                                        .size(30.0, 30.0)
                                        .surface()
                                        .enabled(!infinite && times < 10)
                                        .tooltip(i18n::t("repeat.increase"))
                                        .show(ui, &theme, reduced);
                                    if plus.clicked() {
                                        times = times.saturating_add(1).min(10);
                                    }
                                    ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
                                        let toggle =
                                            widgets::Btn::label(i18n::t("repeat.infinite"))
                                                .height(30.0)
                                                .font_size(12.0)
                                                .active(infinite)
                                                .kind(if infinite {
                                                    widgets::BtnKind::Surface
                                                } else {
                                                    widgets::BtnKind::Ghost
                                                })
                                                .tooltip(i18n::t("repeat.infinite_tip"))
                                                .show(ui, &theme, reduced);
                                        if toggle.clicked() {
                                            app.repeat_draft.infinite = !infinite;
                                        }
                                    });
                                });
                                app.repeat_draft.times = times;
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new(i18n::t("repeat.ayah_note"))
                                        .font(theme::ui(11.5))
                                        .color(theme.text_muted),
                                );
                            }
                            RepeatDraftMode::Range => {
                                ui.label(
                                    RichText::new(i18n::t("repeat.range_title"))
                                        .font(theme::ui_medium(12.5))
                                        .color(theme.text_secondary),
                                );
                                ui.add_space(8.0);
                                let start = app.repeat_draft.start.clamp(1, count);
                                let end = app.repeat_draft.end.clamp(1, count);
                                let mut new_start = start;
                                let mut new_end = end;
                                range_stepper(
                                    ui,
                                    &theme,
                                    i18n::t("repeat.from_ayah"),
                                    &mut new_start,
                                    count,
                                    reduced,
                                );
                                ui.add_space(6.0);
                                range_stepper(
                                    ui,
                                    &theme,
                                    i18n::t("repeat.to_ayah"),
                                    &mut new_end,
                                    count,
                                    reduced,
                                );
                                app.repeat_draft.start = new_start;
                                app.repeat_draft.end = new_end;
                                ui.add_space(8.0);
                                let row_w = ui.available_width();
                                if let Some(cur_ayah) =
                                    app.active.as_ref().map(|a| a.queue.current())
                                {
                                    let cur_clamped = cur_ayah.clamp(1, count);
                                    ui.add_space(8.0);
                                    ui.allocate_ui_with_layout(
                                        vec2(row_w, 28.0),
                                        widgets::dir_row_layout(Align::Center),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            if widgets::Btn::label(i18n::t(
                                                "repeat.set_current_from",
                                            ))
                                            .surface()
                                            .height(26.0)
                                            .font_size(11.0)
                                            .show(ui, &theme, reduced)
                                            .clicked()
                                            {
                                                new_start = cur_clamped;
                                                app.repeat_draft.start = new_start;
                                            }
                                            if widgets::Btn::label(i18n::t("repeat.set_current_to"))
                                                .surface()
                                                .height(26.0)
                                                .font_size(11.0)
                                                .show(ui, &theme, reduced)
                                                .clicked()
                                            {
                                                new_end = cur_clamped;
                                                app.repeat_draft.end = new_end;
                                            }
                                        },
                                    );
                                }
                                ui.add_space(8.0);
                                ui.allocate_ui_with_layout(
                                    vec2(row_w, 28.0),
                                    widgets::dir_row_layout(Align::Center),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        for preset in [1u8, 3, 5, 7] {
                                            let active = !app.repeat_draft.infinite
                                                && app.repeat_draft.times == preset;
                                            let label = format!("{}x", num_ltr(preset));
                                            let btn = widgets::Btn::label(&label)
                                                .height(26.0)
                                                .font_size(11.0);
                                            let btn =
                                                if active { btn.accent() } else { btn.ghost() };
                                            if btn.show(ui, &theme, reduced).clicked() {
                                                app.repeat_draft.infinite = false;
                                                app.repeat_draft.times = preset;
                                            }
                                        }
                                        let inf_btn =
                                            widgets::Btn::label("∞").height(26.0).font_size(12.0);
                                        let inf_btn = if app.repeat_draft.infinite {
                                            inf_btn.accent()
                                        } else {
                                            inf_btn.ghost()
                                        };
                                        if inf_btn.show(ui, &theme, reduced).clicked() {
                                            app.repeat_draft.infinite = true;
                                        }
                                    },
                                );
                                ui.add_space(8.0);
                                let (a, b) = if new_start <= new_end {
                                    (new_start, new_end)
                                } else {
                                    (new_end, new_start)
                                };
                                let span = b.saturating_sub(a) + 1;
                                let note = format!(
                                    "{} ({} {})",
                                    i18n::t_args(
                                        "repeat.range_note",
                                        &[("start", &num(a)), ("end", &num(b))],
                                    ),
                                    num(span),
                                    i18n::t("repeat.ayahs_unit"),
                                );
                                ui.label(
                                    RichText::new(note)
                                        .font(theme::ui(11.5))
                                        .color(theme.text_muted),
                                );
                            }
                        }
                    }

                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
                            let apply_button = widgets::Btn::label(i18n::t("common.apply"))
                                .accent()
                                .height(32.0)
                                .enabled(supported)
                                .show(ui, &theme, reduced);
                            if apply_button.clicked() {
                                apply = true;
                            }
                            let cancel_button = widgets::Btn::label(i18n::t("common.cancel"))
                                .ghost()
                                .height(32.0)
                                .show(ui, &theme, reduced);
                            if cancel_button.clicked() {
                                cancel = true;
                            }
                        });
                    });
                });
            })
        });
    app.repeat_popover_rect = Some(area.inner.response.rect);
    if apply {
        app.apply_repeat_draft();
        app.repeat_popover = false;
    } else if cancel {
        app.repeat_popover = false;
    }
}

fn range_stepper(
    ui: &mut Ui,
    theme: &Theme,
    label: &str,
    value: &mut u16,
    count: u16,
    reduced: bool,
) {
    let rtl = i18n::is_rtl();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        // Label at the start edge of the row (right in RTL, left in LTR).
        let (label_rect, _) = ui.allocate_exact_size(vec2(82.0, 30.0), Sense::hover());
        let (label_x, label_align) = if rtl {
            (label_rect.right(), Align2::RIGHT_CENTER)
        } else {
            (label_rect.left(), Align2::LEFT_CENTER)
        };
        ui.painter().text(
            pos2(label_x, label_rect.center().y),
            label_align,
            label,
            theme::ui(12.5),
            theme.text_secondary,
        );
        let minus = widgets::Btn::icon("minus")
            .size(30.0, 30.0)
            .surface()
            .enabled(*value > 1)
            .tooltip(i18n::t("player.prev_ayah"))
            .show(ui, theme, reduced);
        if minus.clicked() {
            *value = value.saturating_sub(1).max(1);
        }
        let (value_rect, _) = ui.allocate_exact_size(vec2(54.0, 30.0), Sense::hover());
        let painter = ui.painter();
        painter.rect(
            value_rect,
            CornerRadius::same(8),
            theme.field,
            Stroke::new(1.0, theme.border),
            StrokeKind::Inside,
        );
        painter.text(
            value_rect.center(),
            Align2::CENTER_CENTER,
            num_ltr(*value),
            theme::mono(13.0),
            theme.text,
        );
        let plus = widgets::Btn::icon("plus")
            .size(30.0, 30.0)
            .surface()
            .enabled(*value < count)
            .tooltip(i18n::t("player.next_ayah"))
            .show(ui, theme, reduced);
        if plus.clicked() {
            *value = (*value + 1).min(count);
        }
        ui.label(
            RichText::new(i18n::t_args("repeat.of_count", &[("count", &num(count))]))
                .font(theme::ui(11.5))
                .color(theme.text_muted),
        );
    });
}

enum UpNextAction {
    Play(usize),
    Remove(usize),
    Move(usize, usize),
    Clear,
}

pub fn show_queue_popover(app: &mut App, ctx: &eframe::egui::Context) {
    let theme = app.theme.clone();
    let upcoming = app.auto_queue.clone();
    let shuffle_on = app.shuffle;
    let mut action: Option<UpNextAction> = None;

    let width = 356.0;
    let inner_width = width - 32.0;
    let row_h = 46.0;
    let gap = 6.0;
    let screen_h = ctx.content_rect().height();
    let scroll_max_h = (screen_h - 210.0).clamp(240.0, 400.0);
    let list_est_h = if upcoming.is_empty() {
        84.0
    } else {
        (upcoming.len() as f32 * (row_h + gap) - gap).min(scroll_max_h)
    };
    let est_total_h = (list_est_h + 76.0).min(screen_h - 120.0);
    let pos = popover_position(app.queue_anchor, width, est_total_h, ctx);

    // Pre-resolve reciter display names so rows can show a subtle subtitle without borrowing `app`.
    let reciter_names: Vec<Option<String>> = upcoming
        .iter()
        .map(|track| {
            app.reciter_by_id(&track.reciter_id)
                .map(|r| r.display_name())
        })
        .collect();

    let area = Area::new(Id::unique("queue-popover"))
        .order(Order::Foreground)
        .fixed_pos(pos)
        .pivot(Align2::LEFT_BOTTOM)
        .show(ctx, |ui| {
            popover_frame(&theme).show(ui, |ui| {
                ui.set_width(inner_width);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);

                // Fixed-height header row (prevents vertical layout expansion gaps).
                let rtl = i18n::is_rtl();
                let (hdr_rect, _) = ui.allocate_exact_size(vec2(inner_width, 34.0), Sense::hover());
                let mut hdr_ui = ui.new_child(
                    UiBuilder::new()
                        .max_rect(hdr_rect)
                        .layout(widgets::dir_row_layout(Align::Center)),
                );
                hdr_ui.spacing_mut().item_spacing.x = 8.0;
                hdr_ui.label(
                    RichText::new(i18n::t("player.up_next"))
                        .font(theme::ui_semibold(15.0))
                        .color(theme.text),
                );
                if !upcoming.is_empty() {
                    let count_text = num_ltr(upcoming.len() as u64);
                    let badge_text = if shuffle_on {
                        i18n::t_args("queue.badge_shuffle", &[("count", &count_text)])
                    } else {
                        i18n::t_args("queue.badge_sequential", &[("count", &count_text)])
                    };
                    let badge_font = theme::ui_medium(10.5);
                    let galley = hdr_ui.painter().layout_no_wrap(
                        badge_text.clone(),
                        badge_font.clone(),
                        theme.accent_text,
                    );
                    let badge_w = galley.size().x + 14.0;
                    let (badge_rect, _) =
                        hdr_ui.allocate_exact_size(vec2(badge_w, 20.0), Sense::hover());
                    hdr_ui.painter().rect(
                        badge_rect,
                        CornerRadius::same(10),
                        with_alpha(theme.accent, 28),
                        Stroke::new(1.0, with_alpha(theme.accent, 70)),
                        StrokeKind::Inside,
                    );
                    hdr_ui.painter().text(
                        badge_rect.center(),
                        Align2::CENTER_CENTER,
                        badge_text,
                        badge_font,
                        theme.accent_text,
                    );
                }

                // Clear-all action button aligned to the end edge of the header.
                if !upcoming.is_empty() {
                    let clear_w = 58.0;
                    let clear_x = if rtl {
                        hdr_rect.left()
                    } else {
                        hdr_rect.right() - clear_w
                    };
                    let clear_rect = Rect::from_min_size(
                        pos2(clear_x, hdr_rect.center().y - 12.0),
                        vec2(clear_w, 24.0),
                    );
                    let clear_resp = ui.interact(
                        clear_rect,
                        ui.scope_id().with("queue-clear-all"),
                        Sense::click(),
                    );
                    let clear_bg = if clear_resp.hovered() {
                        with_alpha(theme.error, 34)
                    } else {
                        with_alpha(theme.field, 180)
                    };
                    let clear_fg = if clear_resp.hovered() {
                        theme.error
                    } else {
                        theme.text_muted
                    };
                    ui.painter().rect(
                        clear_rect,
                        CornerRadius::same(8),
                        clear_bg,
                        Stroke::new(
                            1.0,
                            if clear_resp.hovered() {
                                with_alpha(theme.error, 90)
                            } else {
                                theme.border
                            },
                        ),
                        StrokeKind::Inside,
                    );
                    ui.painter().text(
                        clear_rect.center(),
                        Align2::CENTER_CENTER,
                        i18n::t("queue.clear_all"),
                        theme::ui_medium(10.5),
                        clear_fg,
                    );
                    if clear_resp.clicked() {
                        action = Some(UpNextAction::Clear);
                    }
                }

                ui.add_space(10.0);
                hairline(ui, &theme, inner_width);
                ui.add_space(10.0);

                if upcoming.is_empty() {
                    let (empty_rect, _) =
                        ui.allocate_exact_size(vec2(inner_width, 72.0), Sense::hover());
                    icons::paint(
                        ui.painter(),
                        pos2(empty_rect.center().x, empty_rect.top() + 22.0),
                        "list-music",
                        20.0,
                        with_alpha(theme.text_muted, 160),
                    );
                    ui.painter().text(
                        pos2(empty_rect.center().x, empty_rect.top() + 50.0),
                        Align2::CENTER_CENTER,
                        i18n::t("queue.empty"),
                        theme::ui(12.5),
                        theme.text_muted,
                    );
                } else {
                    let drag_key = Id::unique("queue-upnext-drag");
                    let pointer = ui.input(|i| i.pointer.latest_pos());
                    ScrollArea::vertical()
                        .id_salt("queue-upnext-scroll")
                        .max_height(scroll_max_h)
                        .min_scrolled_height(scroll_max_h.min(list_est_h))
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.set_width(inner_width);
                            ui.spacing_mut().item_spacing = vec2(0.0, gap);
                            let list_top = ui.cursor().top();
                            let mut drag_state: Option<(usize, Pos2)> =
                                ui.ctx().data(|d| d.get_temp(drag_key));
                            let row_w = (ui.available_width() - 2.0).max(160.0);

                            for (i, track) in upcoming.iter().enumerate() {
                                let rtl = i18n::is_rtl();
                                let (rect, resp) = ui.allocate_exact_size(
                                    vec2(row_w, row_h),
                                    Sense::click_and_drag(),
                                );
                                let remove_x = if rtl {
                                    rect.left() + 6.0
                                } else {
                                    rect.right() - 6.0 - 24.0
                                };
                                let remove_rect = Rect::from_min_size(
                                    pos2(remove_x, rect.center().y - 12.0),
                                    vec2(24.0, 24.0),
                                );
                                let remove_resp = ui.interact(
                                    remove_rect,
                                    ui.scope_id().with(("queue-upnext-rm", i)),
                                    Sense::click(),
                                );
                                if resp.drag_started()
                                    && let Some(start) = ui.input(|inp| inp.pointer.interact_pos())
                                {
                                    drag_state = Some((i, start));
                                    ui.ctx().data_mut(|d| {
                                        d.insert_temp(drag_key, (i, start));
                                    });
                                }
                                let is_dragged = drag_state.is_some_and(|(idx, _)| idx == i);
                                let mut offset = Vec2::ZERO;
                                let mut swipe = 0.0f32;
                                let mut target_slot: Option<usize> = None;
                                let mut finish: Option<(f32, f32)> = None;
                                if is_dragged {
                                    if let (Some(p), Some((idx, start))) = (pointer, drag_state) {
                                        let delta = p - start;
                                        if delta.x.abs() > delta.y.abs() {
                                            swipe = delta.x;
                                            offset.x = delta.x;
                                        } else {
                                            offset.y = delta.y;
                                            let shift = (delta.y / (row_h + gap)).round() as i32;
                                            let t = (idx as i32 + shift)
                                                .clamp(0, upcoming.len() as i32)
                                                as usize;
                                            target_slot = Some(t);
                                        }
                                    }
                                    if (resp.drag_stopped()
                                        || ui.input(|inp| !inp.pointer.primary_down()))
                                        && let Some(p) = pointer
                                        && let Some((_, start)) = drag_state
                                    {
                                        let d = p - start;
                                        finish = Some((d.x, d.y));
                                    }
                                }
                                if let Some((dx, dy)) = finish {
                                    if dx.abs() > dy.abs() {
                                        if dx.abs() >= 56.0 {
                                            action = Some(UpNextAction::Remove(i));
                                        }
                                    } else {
                                        let shift = (dy / (row_h + gap)).round() as i32;
                                        let t = (i as i32 + shift)
                                            .clamp(0, upcoming.len() as i32 - 1)
                                            as usize;
                                        if t != i {
                                            action = Some(UpNextAction::Move(i, t));
                                        }
                                    }
                                    drag_state = None;
                                    ui.ctx().data_mut(|d| {
                                        d.remove::<(usize, Pos2)>(drag_key);
                                    });
                                }
                                if remove_resp.clicked() {
                                    action = Some(UpNextAction::Remove(i));
                                } else if resp.clicked() && !is_dragged {
                                    action = Some(UpNextAction::Play(i));
                                }

                                let hovered = resp.hovered() || remove_resp.hovered();
                                let draw_rect = rect.translate(offset);
                                let p = ui.painter();
                                let bg = if is_dragged {
                                    theme.elevated
                                } else if hovered {
                                    theme.hover_fill
                                } else {
                                    with_alpha(theme.field, 185)
                                };
                                let stroke = if is_dragged {
                                    theme.accent
                                } else if swipe.abs() > 26.0 {
                                    with_alpha(theme.error, 190)
                                } else if hovered {
                                    theme.border_strong
                                } else {
                                    with_alpha(theme.border, 190)
                                };
                                p.rect(
                                    draw_rect,
                                    CornerRadius::same(10),
                                    bg,
                                    Stroke::new(1.0, stroke),
                                    StrokeKind::Inside,
                                );

                                // Row mirror: start edge is the right in RTL, left in LTR.
                                let start_x = if rtl {
                                    draw_rect.right()
                                } else {
                                    draw_rect.left()
                                };
                                let dir = if rtl { -1.0 } else { 1.0 };
                                // Drag handle at the start edge of the row.
                                icons::paint(
                                    p,
                                    pos2(start_x + dir * 14.0, draw_rect.center().y),
                                    "grip-vertical",
                                    13.0,
                                    if hovered || is_dragged {
                                        theme.text_secondary
                                    } else {
                                        with_alpha(theme.text_muted, 175)
                                    },
                                );

                                // Surah number badge pill.
                                let badge_left = if rtl {
                                    draw_rect.right() - 56.0
                                } else {
                                    draw_rect.left() + 28.0
                                };
                                let badge_rect = Rect::from_min_size(
                                    pos2(badge_left, draw_rect.center().y - 14.0),
                                    vec2(28.0, 28.0),
                                );
                                p.rect(
                                    badge_rect,
                                    CornerRadius::same(8),
                                    if hovered || is_dragged {
                                        with_alpha(theme.accent, 34)
                                    } else {
                                        with_alpha(theme.canvas, 145)
                                    },
                                    Stroke::new(
                                        1.0,
                                        if hovered || is_dragged {
                                            with_alpha(theme.accent, 90)
                                        } else {
                                            with_alpha(theme.border, 140)
                                        },
                                    ),
                                    StrokeKind::Inside,
                                );
                                p.text(
                                    badge_rect.center(),
                                    Align2::CENTER_CENTER,
                                    num_ltr(track.surah),
                                    theme::ui_semibold(11.5),
                                    if hovered || is_dragged {
                                        theme.accent_text
                                    } else {
                                        theme.text_secondary
                                    },
                                );

                                // Remove button (×) at the end edge with subtle hover pill.
                                let rm_draw_rect = remove_rect.translate(offset);
                                if remove_resp.hovered() {
                                    p.rect_filled(
                                        rm_draw_rect,
                                        CornerRadius::same(6),
                                        with_alpha(theme.error, 34),
                                    );
                                }
                                let x_color = if remove_resp.hovered() {
                                    theme.error
                                } else {
                                    with_alpha(theme.text_muted, 190)
                                };
                                icons::paint(p, rm_draw_rect.center(), "x", 12.5, x_color);

                                // Surah title + subtle reciter subtitle.
                                let (text_x, text_align) = if rtl {
                                    (draw_rect.right() - 66.0, Align2::RIGHT_CENTER)
                                } else {
                                    (draw_rect.left() + 66.0, Align2::LEFT_CENTER)
                                };
                                let max_text_w = if rtl {
                                    (text_x - (draw_rect.left() + 36.0)).max(60.0)
                                } else {
                                    ((draw_rect.right() - 36.0) - text_x).max(60.0)
                                };
                                let title = widgets::elide(
                                    p,
                                    &full_surah_name(track.surah),
                                    theme::ui_medium(13.5),
                                    max_text_w,
                                );
                                let subtitle = reciter_names
                                    .get(i)
                                    .and_then(|o| o.as_deref())
                                    .filter(|s| !s.is_empty());
                                let title_color = if is_dragged || hovered {
                                    theme.text
                                } else {
                                    theme.text_secondary
                                };

                                if let Some(rec) = subtitle {
                                    let rec_elided =
                                        widgets::elide(p, rec, theme::ui(10.5), max_text_w);
                                    p.text(
                                        pos2(text_x, draw_rect.center().y - 8.0),
                                        text_align,
                                        title,
                                        theme::ui_medium(13.0),
                                        title_color,
                                    );
                                    p.text(
                                        pos2(text_x, draw_rect.center().y + 9.0),
                                        text_align,
                                        rec_elided,
                                        theme::ui(10.5),
                                        theme.text_muted,
                                    );
                                } else {
                                    p.text(
                                        pos2(text_x, draw_rect.center().y),
                                        text_align,
                                        title,
                                        theme::ui_medium(13.0),
                                        title_color,
                                    );
                                }

                                // Drop indicator line when dragging vertically.
                                if let Some(t) = target_slot
                                    && t != i
                                {
                                    let y = list_top + t as f32 * (row_h + gap) - gap * 0.5;
                                    p.rect_filled(
                                        Rect::from_min_max(
                                            pos2(rect.left() + 8.0, y - 1.5),
                                            pos2(rect.right() - 8.0, y + 1.5),
                                        ),
                                        CornerRadius::same(2),
                                        theme.accent,
                                    );
                                }
                            }
                        });
                }
            })
        });

    app.queue_popover_rect = Some(area.response.rect);
    if let Some(action) = action {
        match action {
            UpNextAction::Play(index) => app.play_from_queue(index),
            UpNextAction::Remove(index) => app.remove_queue_track(index),
            UpNextAction::Move(from, to) => app.move_queue_track(from, to),
            UpNextAction::Clear => app.clear_queue(),
        }
    }
}

fn hairline(ui: &mut Ui, theme: &Theme, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, theme.border);
}

// ---------------------------------------------------------------------------
// Shared helper
// ---------------------------------------------------------------------------

fn full_surah_name(surah: u8) -> String {
    surah_meta(surah)
        .map(|meta| arabic::clean(meta.arabic))
        .unwrap_or_else(|| i18n::t_args("common.surah_n", &[("n", &num(surah))]))
}
