//! «المصحف» tab (RTL, Arabic): the sole Quran reading surface.
//!
//! Full 604-page Mushaf SVGs, per-page word text, ayah hitboxes and surah/juz
//! indexes are read offline from the bundled `quran-svg-elements` v2.0.1
//! dataset (`assets/mushaf/` in development, `<exe>/mushaf/` when installed).
//!
//! Reading works without choosing a reciter. Recitation sync is optional and
//! follows the active playing ayah while enabled; any manual navigation turns
//! it off with a notice. Tafsir is only fetched from the network when the user
//! presses «التفسير» inside the ayah card.

use eframe::egui::{
    Align, Align2, Area, CentralPanel, Color32, CornerRadius, CursorIcon, DragValue, Frame, Id,
    Layout, Margin, Order, Rect, RichText, ScrollArea, Sense, Shadow, Slider, Stroke, StrokeKind,
    Ui, pos2, vec2,
};

use crate::api::tafsir::{self, AyahTafsirBundle};
use crate::app::{App, AyahTafsirEntry, PlayState};
use crate::data::ayah_count;
use crate::mushaf_data::PageWord;
use crate::quran_svg::TOTAL_MUSHAF_PAGES;
use crate::ui::theme::{self, CONTENT_MAX_WIDTH, Theme, with_alpha};
use crate::ui::{arabic, i18n, num, num_ltr, surah_display_name, widgets};

const JUMP_PANEL_ID: &str = "mushaf-jump-panel";

/// Fixed RTL-authored horizontal cluster, mirrored in LTR.
fn authored_row() -> Layout {
    if i18n::is_rtl() {
        Layout::left_to_right(Align::Center)
    } else {
        Layout::right_to_left(Align::Center)
    }
}

fn start_align(rtl: bool) -> Align2 {
    if rtl {
        Align2::RIGHT_CENTER
    } else {
        Align2::LEFT_CENTER
    }
}

fn end_align(rtl: bool) -> Align2 {
    if rtl {
        Align2::LEFT_CENTER
    } else {
        Align2::RIGHT_CENTER
    }
}

fn from_start(rect: Rect, rtl: bool, distance: f32) -> f32 {
    if rtl {
        rect.right() - distance
    } else {
        rect.left() + distance
    }
}

fn from_end(rect: Rect, rtl: bool, distance: f32) -> f32 {
    if rtl {
        rect.left() + distance
    } else {
        rect.right() - distance
    }
}

fn wrapped_row() -> Layout {
    if i18n::is_rtl() {
        Layout::right_to_left(Align::Center)
    } else {
        Layout::left_to_right(Align::Center)
    }
    .with_main_wrap(true)
}
const TAFSIR_OPEN_ID: &str = "mushaf-ayah-tafsir-open";
const TAFSIR_TAB_ID: &str = "mushaf-ayah-tafsir-tab";
const WORD_HOVER_FETCH_ID: &str = "mushaf-word-hover-fetch";
const WORD_HOVER_DELAY_SECS: f64 = 0.22;
const GRID_GAP: f32 = 6.0;

/// One-frame UI intents collected in the view and applied after painting.
#[derive(Default)]
struct Actions {
    goto_page: Option<u16>,
    open_surah: Option<u8>,
    prev_page: bool,
    next_page: bool,
    toggle_focus: bool,
    toggle_bookmark: bool,
    clicked_ayah: Option<(u8, u16)>,
    page_tapped: bool,
    retry_page: bool,
}

pub fn show(app: &mut App, ui: &mut Ui) {
    let theme = app.theme.clone();
    let reduced = app.settings.reduced_motion;

    // Auto-switch Mushaf edition to match the active (or selected) reciter's riwayah.
    let target_riwayah = app
        .active
        .as_ref()
        .and_then(|active| active.reciter.riwayah.as_deref())
        .or_else(|| {
            app.selected_reciter
                .as_ref()
                .and_then(|reciter| reciter.riwayah.as_deref())
        });
    let target_edition = crate::mushaf_data::MushafEdition::from_riwayah(target_riwayah);
    app.quran_svg.set_edition(target_edition);

    // Optional recitation sync: follow the active playing ayah's page. The
    // ayah -> page table comes from the bundled offline index, so this works
    // with no network and without waiting for artwork requests.
    if app.mushaf_sync
        && let Some((surah, ayah)) = app
            .active
            .as_ref()
            .map(|active| (active.surah, active.queue.current()))
    {
        app.selected_surah = surah;
        if let Some(synced_page) = app.quran_svg.page_for_ayah(surah, ayah)
            && synced_page != app.mushaf_page
        {
            app.mushaf_page = synced_page;
            app.selected_tafsir_ayah = None;
        }
    }

    let current_page = app.mushaf_page.clamp(1, TOTAL_MUSHAF_PAGES);
    if app.mushaf_page != current_page {
        app.mushaf_page = current_page;
    }
    // Keep the visible page and its neighbors hot in the raster worker.
    app.quran_svg.prefetch_page(current_page);
    let page_surah = app.quran_svg.surah_for_page(current_page);
    let page_juz = app.quran_svg.juz_for_page(current_page);
    let focus = app.reader_focus_mode;
    let is_bookmarked = app.mushaf_bookmarks.contains(&current_page);
    let selected_tafsir = app.selected_tafsir_ayah;

    let jump_panel_id = Id::unique(JUMP_PANEL_ID);
    let mut open_panel: u8 = ui.ctx().data(|d| d.get_temp(jump_panel_id).unwrap_or(0));
    let mut actions = Actions::default();

    CentralPanel::default()
        .frame(Frame::new().fill(theme.canvas).inner_margin(0.0))
        .show(ui, |ui| {
            let available_width = ui.available_width();
            let content_width = if focus {
                (available_width - 28.0).clamp(280.0, 980.0)
            } else {
                (available_width - 56.0).clamp(280.0, CONTENT_MAX_WIDTH)
            };
            let pad = ((available_width - content_width) * 0.5).max(12.0);
            let top_pad = if focus { 12.0 } else { 20.0 };
            let bottom_pad = if focus { 28.0 } else { 96.0 };
            let viewport_h = ui.available_height();
            let now = std::time::Instant::now();
            let user_scrolled = ui.input(|i| i.smooth_scroll_delta.y.abs() > 0.5);
            if user_scrolled && app.mushaf_follow_mode.is_active() {
                app.mushaf_scroll_last_user = Some(now);
                app.mushaf_scroll_anim_to = None;
                app.mushaf_scroll_anim_start = None;
            }
            let scroll_offset_override = if let (Some(target), Some(started)) =
                (app.mushaf_scroll_anim_to, app.mushaf_scroll_anim_start)
            {
                let duration = match app.mushaf_follow_mode {
                    crate::app::MushafFollowMode::CameraFollow => 0.35_f32,
                    _ => 0.38_f32,
                };
                let t = (started.elapsed().as_secs_f32() / duration).clamp(0.0, 1.0);
                // Cubic ease-out curve.
                let eased = 1.0 - (1.0 - t).powi(3);
                if t >= 1.0 {
                    app.mushaf_scroll_anim_to = None;
                    app.mushaf_scroll_anim_start = None;
                } else {
                    ui.ctx().request_repaint();
                }
                Some(app.mushaf_scroll_anim_from + (target - app.mushaf_scroll_anim_from) * eased)
            } else {
                None
            };
            let mut scroll = ScrollArea::vertical()
                .id_salt(("mushaf-scroll", focus))
                .auto_shrink([false, false]);
            if let Some(y) = scroll_offset_override {
                scroll = scroll.vertical_scroll_offset(y.max(0.0));
            }
            let scroll_out = scroll.show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(pad);
                    ui.allocate_ui_with_layout(
                        vec2(content_width, 0.0),
                        Layout::top_down(widgets::dir_align()),
                        |ui| {
                            ui.set_width(content_width);
                            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                            ui.add_space(top_pad);

                            if focus {
                                focus_bar(
                                    app,
                                    ui,
                                    &theme,
                                    content_width,
                                    current_page,
                                    page_surah,
                                    page_juz,
                                    reduced,
                                    &mut actions,
                                );
                                ui.add_space(8.0);
                            } else {
                                header(
                                    app,
                                    ui,
                                    &theme,
                                    content_width,
                                    current_page,
                                    page_surah,
                                    page_juz,
                                    is_bookmarked,
                                    reduced,
                                    &mut actions,
                                );
                                ui.add_space(8.0);
                                toolbar(
                                    app,
                                    ui,
                                    &theme,
                                    content_width,
                                    current_page,
                                    page_surah,
                                    page_juz,
                                    reduced,
                                    &mut open_panel,
                                    &mut actions,
                                );
                                ui.add_space(8.0);
                                if app.tajweed_enabled {
                                    let is_dark_bg = app.mushaf_theme != 1;
                                    let items = app.tajweed.legend_items(is_dark_bg);
                                    if !items.is_empty() {
                                        Frame::new()
                                            .fill(theme.panel)
                                            .stroke(Stroke::new(1.0, theme.border))
                                            .corner_radius(CornerRadius::same(10))
                                            .inner_margin(Margin::symmetric(10, 5))
                                            .show(ui, |ui| {
                                                let inner_w = (content_width - 20.0).max(160.0);
                                                ui.set_width(inner_w);
                                                ui.horizontal_wrapped(|ui| {
                                                    ui.spacing_mut().item_spacing = vec2(12.0, 4.0);
                                                    for (label, color) in items {
                                                        ui.horizontal(|ui| {
                                                            ui.spacing_mut().item_spacing.x = 4.0;
                                                            let (dot_r, _) = ui.allocate_exact_size(vec2(9.0, 9.0), Sense::hover());
                                                            ui.painter().circle_filled(dot_r.center(), 4.0, color);
                                                            ui.label(
                                                                RichText::new(label)
                                                                    .font(theme::ui(10.5))
                                                                    .color(theme.text_muted),
                                                            );
                                                        });
                                                    }
                                                });
                                            });
                                        ui.add_space(6.0);
                                    }
                                    if let Some(tj_err) = app.tajweed.page_error(current_page) {
                                        ui.label(
                                            RichText::new(format!("تعذّر تفعيل تلوين التجويد: {tj_err}"))
                                                .font(theme::ui(10.5))
                                                .color(theme.gold),
                                        );
                                        ui.add_space(4.0);
                                    }
                                }
                                if open_panel != 0 && open_panel != 4 {
                                    jump_panel(
                                        app,
                                        ui,
                                        &theme,
                                        content_width,
                                        open_panel,
                                        current_page,
                                        page_surah,
                                        reduced,
                                        &mut open_panel,
                                        &mut actions,
                                    );
                                    ui.add_space(8.0);
                                }
                            }

                            // Layout sizes for the page card + optional ayah card.
                            let page_aspect = app.quran_svg.page_aspect().max(0.4);
                            let show_surah_info_side = open_panel == 4;
                            let use_side_panel = (selected_tafsir.is_some() || show_surah_info_side)
                                && content_width >= 720.0;
                            let side_gap = 16.0;
                            let side_w = if use_side_panel {
                                (content_width * 0.42).clamp(310.0, 430.0)
                            } else {
                                0.0
                            };
                            let mushaf_w = if use_side_panel {
                                (content_width - side_w - side_gap).max(280.0)
                            } else {
                                content_width
                            };
                            let base_w = if focus {
                                mushaf_w.min(680.0)
                            } else {
                                mushaf_w.min(540.0)
                            };
                            let target_w = (base_w * app.mushaf_zoom)
                                .clamp(240.0, (mushaf_w - 28.0).max(240.0));
                            let target_h = (target_w / page_aspect).clamp(320.0, 1250.0);

                            if use_side_panel {
                                if show_surah_info_side {
                                    ui.allocate_ui_with_layout(
                                        vec2(content_width, 0.0),
                                        widgets::dir_row_layout(Align::Min),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.x = side_gap;
                                            ui.allocate_ui_with_layout(
                                                vec2(mushaf_w, 0.0),
                                                Layout::top_down(widgets::dir_align()),
                                                |ui| {
                                                    page_card(
                                                        app,
                                                        ui,
                                                        &theme,
                                                        current_page,
                                                        page_surah,
                                                        page_juz,
                                                        mushaf_w,
                                                        target_w,
                                                        target_h,
                                                        focus,
                                                        reduced,
                                                        &mut actions,
                                                    );
                                                },
                                            );
                                            let panel_h = (target_h + 54.0).clamp(480.0, 820.0);
                                            let inner_w = (side_w - 28.0).max(200.0);
                                            ui.allocate_ui_with_layout(
                                                vec2(side_w, panel_h),
                                                Layout::top_down(widgets::dir_align()),
                                                |ui| {
                                                    Frame::new()
                                                        .fill(theme.panel)
                                                        .stroke(Stroke::new(1.0, theme.border))
                                                        .corner_radius(CornerRadius::same(12))
                                                        .inner_margin(Margin::same(14))
                                                        .show(ui, |ui| {
                                                            ui.set_width(inner_w);
                                                            // Fixed-height header row (30px) pinned cleanly to top.
                                                            let (hdr_r, _) = ui.allocate_exact_size(vec2(inner_w, 30.0), Sense::hover());
                                                            let rtl = i18n::is_rtl();
                                                            let close_w = 28.0;
                                                            let (title_r, close_r) = if rtl {
                                                                (
                                                                    Rect::from_min_max(pos2(hdr_r.left() + close_w + 4.0, hdr_r.top()), hdr_r.max),
                                                                    Rect::from_min_max(hdr_r.min, pos2(hdr_r.left() + close_w, hdr_r.bottom())),
                                                                )
                                                            } else {
                                                                (
                                                                    Rect::from_min_max(hdr_r.min, pos2(hdr_r.right() - close_w - 4.0, hdr_r.bottom())),
                                                                    Rect::from_min_max(pos2(hdr_r.right() - close_w, hdr_r.top()), hdr_r.max),
                                                                )
                                                            };
                                                            ui.scope_builder(
                                                                eframe::egui::UiBuilder::new().max_rect(title_r).layout(widgets::dir_row_layout(Align::Center)),
                                                                |ui| {
                                                                    ui.label(
                                                                        RichText::new("معلومات السورة وأسباب النزول")
                                                                            .font(theme::ui_semibold(14.0))
                                                                            .color(theme.text),
                                                                    );
                                                                },
                                                            );
                                                            ui.scope_builder(
                                                                eframe::egui::UiBuilder::new().max_rect(close_r).layout(Layout::centered_and_justified(eframe::egui::Direction::LeftToRight)),
                                                                |ui| {
                                                                    if widgets::Btn::icon("x")
                                                                        .ghost()
                                                                        .size(26.0, 26.0)
                                                                        .show(ui, &theme, reduced)
                                                                        .clicked()
                                                                    {
                                                                        open_panel = 0;
                                                                    }
                                                                },
                                                            );
                                                            ui.add_space(6.0);
                                                            widgets::hairline(ui, &theme, inner_w);
                                                            ui.add_space(8.0);
                                                            // Exact remaining height for metadata badge + scrollable asbab list.
                                                            let scroll_h = (panel_h - 122.0).max(340.0);
                                                            surah_info_panel(
                                                                app,
                                                                ui,
                                                                &theme,
                                                                inner_w,
                                                                page_surah,
                                                                scroll_h,
                                                            );
                                                        });
                                                },
                                            );
                                        },
                                    );
                                } else if let Some((t_surah, t_ayah)) = selected_tafsir {
                                    ui.allocate_ui_with_layout(
                                        vec2(content_width, 0.0),
                                        widgets::dir_row_layout(Align::Min),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.x = side_gap;
                                            // Start column: Mushaf page.
                                            ui.allocate_ui_with_layout(
                                                vec2(mushaf_w, 0.0),
                                                Layout::top_down(widgets::dir_align()),
                                                |ui| {
                                                    page_card(
                                                        app,
                                                        ui,
                                                        &theme,
                                                        current_page,
                                                        page_surah,
                                                        page_juz,
                                                        mushaf_w,
                                                        target_w,
                                                        target_h,
                                                        focus,
                                                        reduced,
                                                        &mut actions,
                                                    );
                                                },
                                            );
                                            // End column: ayah card.
                                            let panel_h = (target_h + 54.0).clamp(420.0, 760.0);
                                            ui.allocate_ui_with_layout(
                                                vec2(side_w, panel_h),
                                                Layout::top_down(widgets::dir_align()),
                                                |ui| {
                                                    ayah_card(
                                                        app,
                                                        ui,
                                                        &theme,
                                                        t_surah,
                                                        t_ayah,
                                                        current_page,
                                                        side_w,
                                                        Some(panel_h),
                                                        reduced,
                                                    );
                                                },
                                            );
                                        },
                                    );
                                }
                            } else {
                                page_card(
                                    app,
                                    ui,
                                    &theme,
                                    current_page,
                                    page_surah,
                                    page_juz,
                                    content_width,
                                    target_w,
                                    target_h,
                                    focus,
                                    reduced,
                                    &mut actions,
                                );
                                if let Some((t_surah, t_ayah)) = selected_tafsir {
                                    ui.add_space(12.0);
                                    ayah_card(
                                        app,
                                        ui,
                                        &theme,
                                        t_surah,
                                        t_ayah,
                                        current_page,
                                        content_width,
                                        None,
                                        reduced,
                                    );
                                }
                            }

                            ui.add_space(10.0);
                            bottom_bar(
                                ui,
                                &theme,
                                content_width,
                                current_page,
                                reduced,
                                &mut actions,
                            );
                            ui.add_space(bottom_pad);
                        },
                    );
                });
            });
            // Drive Mode A (AutoScroll) / Mode B (CameraFollow) after painting active ayah.
            let mode = app.mushaf_follow_mode;
            let current_scroll_y = scroll_out.state.clamped_offset().y;
            let inner_top = scroll_out.inner_rect.top();
            if mode.is_active()
                && let Some((ps, pa)) = app.active.as_ref().map(|a| (a.surah, a.queue.current()))
                && let Some(ayah_screen_y) = ui
                    .ctx()
                    .data(|d| d.get_temp::<f32>(Id::unique("mushaf-active-ayah-y")))
            {
                let ayah_content_y = (ayah_screen_y - inner_top) + current_scroll_y;
                let max_scroll_y =
                    (scroll_out.content_size.y - scroll_out.inner_rect.height()).max(0.0);
                let target_y = (ayah_content_y - viewport_h * 0.5).clamp(0.0, max_scroll_y);
                let dist = (target_y - current_scroll_y).abs();
                let ayah_changed = app.mushaf_last_tracked_ayah != Some((ps, pa));
                let idle_secs = app
                    .mushaf_scroll_last_user
                    .map(|t| t.elapsed().as_secs_f32())
                    .unwrap_or(99.0);
                let should_scroll = match mode {
                    crate::app::MushafFollowMode::AutoScroll => {
                        (ayah_changed && dist > 2.0) || (idle_secs >= 3.0 && dist > 28.0)
                    }
                    crate::app::MushafFollowMode::CameraFollow => {
                        idle_secs >= 0.30 && dist > 6.0
                    }
                    crate::app::MushafFollowMode::Off => false,
                };
                if ayah_changed {
                    app.mushaf_last_tracked_ayah = Some((ps, pa));
                }
                if should_scroll && dist > 2.0 && app.mushaf_scroll_anim_to.is_none() {
                    app.mushaf_scroll_anim_from = current_scroll_y;
                    app.mushaf_scroll_anim_to = Some(target_y);
                    app.mushaf_scroll_anim_start = Some(now);
                    ui.ctx().request_repaint();
                } else if app.mushaf_scroll_last_user.is_some()
                    && idle_secs
                        < match mode {
                            crate::app::MushafFollowMode::CameraFollow => 0.35,
                            _ => 3.1,
                        }
                {
                    ui.ctx()
                        .request_repaint_after(std::time::Duration::from_millis(120));
                }
            }
        });

    // ----- Apply collected actions after painting -----
    let mut navigated = false;
    if let Some(surah) = actions.open_surah {
        app.mushaf_manual_open_surah(surah);
        navigated = true;
    } else if let Some(page) = actions.goto_page {
        if page != current_page {
            app.mushaf_manual_goto_page(page);
            navigated = true;
        }
    } else if actions.prev_page {
        if current_page > 1 {
            app.mushaf_manual_goto_page(current_page - 1);
            navigated = true;
        }
    } else if actions.next_page && current_page < TOTAL_MUSHAF_PAGES {
        app.mushaf_manual_goto_page(current_page + 1);
        navigated = true;
    }

    if actions.toggle_focus {
        app.reader_focus_mode = !app.reader_focus_mode;
        open_panel = 0;
    }

    if actions.toggle_bookmark {
        if app.mushaf_bookmarks.contains(&current_page) {
            app.mushaf_bookmarks.retain(|&page| page != current_page);
            app.push_toast(i18n::t("toast.bookmark_removed"));
        } else {
            app.mushaf_bookmarks.push(current_page);
            let msg = i18n::t_args("toast.bookmark_saved", &[("page", &num(current_page))]);
            app.push_toast(msg);
        }
    }

    if actions.retry_page {
        app.quran_svg.retry_page(current_page);
    }

    if navigated {
        open_panel = 0;
    } else if let Some((clicked_surah, clicked_ayah)) = actions.clicked_ayah {
        open_panel = 0;
        if app.selected_tafsir_ayah != Some((clicked_surah, clicked_ayah)) {
            // Opening another ayah starts with tafsir collapsed; it is only
            // requested from the network after pressing «التفسير».
            ui.ctx()
                .data_mut(|d| d.insert_temp(Id::unique(TAFSIR_OPEN_ID), false));
            app.select_ayah(clicked_surah, clicked_ayah);
        }
    } else if actions.page_tapped {
        open_panel = 0;
        app.reader_focus_mode = false;
    }

    ui.ctx()
        .data_mut(|d| d.insert_temp(jump_panel_id, open_panel));
}

// ---------------------------------------------------------------------------
// Header / focus bar / toolbar
// ---------------------------------------------------------------------------

fn page_is_active_this(app: &App, page_surah: u8) -> bool {
    app.active
        .as_ref()
        .is_some_and(|active| active.surah == page_surah)
}

/// Primary play/pause action for the surah shown on the page.
fn page_play_action(app: &mut App, page_surah: u8) {
    if page_is_active_this(app, page_surah) {
        match &app.play_state {
            PlayState::Stopped => app.mushaf_play_surah(page_surah),
            PlayState::Loading { .. } => {}
            _ => app.primary_toggle(),
        }
    } else {
        app.mushaf_play_surah(page_surah);
    }
}

fn page_play_icon(app: &App, page_surah: u8) -> &'static str {
    if page_is_active_this(app, page_surah) && matches!(app.play_state, PlayState::Playing) {
        "pause"
    } else {
        "play"
    }
}

#[allow(clippy::too_many_arguments)]
fn header(
    app: &mut App,
    ui: &mut Ui,
    theme: &Theme,
    width: f32,
    current_page: u16,
    page_surah: u8,
    page_juz: u8,
    is_bookmarked: bool,
    reduced: bool,
    actions: &mut Actions,
) {
    let surah_label = surah_display_name(page_surah);
    let rtl = i18n::is_rtl();
    let (hdr_rect, _) = ui.allocate_exact_size(vec2(width, 66.0), Sense::hover());
    let actions_w = 104.0_f32.min(hdr_rect.width() * 0.36);
    let (actions_rect, text_rect) = if rtl {
        (
            Rect::from_min_max(
                hdr_rect.min,
                pos2(hdr_rect.left() + actions_w, hdr_rect.bottom()),
            ),
            Rect::from_min_max(
                pos2(hdr_rect.left() + actions_w + 10.0, hdr_rect.top()),
                hdr_rect.max,
            ),
        )
    } else {
        (
            Rect::from_min_max(
                pos2(hdr_rect.right() - actions_w, hdr_rect.top()),
                hdr_rect.max,
            ),
            Rect::from_min_max(
                hdr_rect.min,
                pos2(hdr_rect.right() - actions_w - 10.0, hdr_rect.bottom()),
            ),
        )
    };
    if ui.is_rect_visible(text_rect) {
        let painter = ui.painter();
        let start = from_start(text_rect, rtl, 2.0);
        let align = start_align(rtl);
        let edition = i18n::t_args(
            "mushaf.riwayah_note",
            &[("riwayah", app.quran_svg.edition().display_name())],
        );
        painter.text(
            pos2(start, text_rect.top() + 9.0),
            align,
            edition,
            theme::ui_medium(10.5),
            theme.gold,
        );
        painter.text(
            pos2(start, text_rect.top() + 32.0),
            align,
            i18n::t("mushaf.title"),
            theme::ui_semibold(25.0),
            theme.text,
        );
        let meta = i18n::t_args(
            "mushaf.header_meta",
            &[
                ("surah", &surah_label),
                ("juz", &num(page_juz)),
                ("page", &num(current_page)),
                ("total", &num(TOTAL_MUSHAF_PAGES)),
            ],
        );
        painter.text(
            pos2(start, text_rect.top() + 55.0),
            align,
            meta,
            theme::ui(11.5),
            theme.text_muted,
        );
    }

    ui.scope_builder(
        eframe::egui::UiBuilder::new()
            .max_rect(actions_rect)
            .layout(authored_row()),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if widgets::Btn::icon("maximize-2")
                .ghost()
                .size(30.0, 30.0)
                .tooltip(i18n::t("mushaf.focus_hide_tip"))
                .show(ui, theme, reduced)
                .clicked()
            {
                actions.toggle_focus = true;
            }
            let bm_icon = if is_bookmarked {
                "bookmark-fill"
            } else {
                "bookmark"
            };
            if widgets::Btn::icon(bm_icon)
                .ghost()
                .size(30.0, 30.0)
                .active(is_bookmarked)
                .tooltip(if is_bookmarked {
                    i18n::t("mushaf.bm_remove_tip")
                } else {
                    i18n::t("mushaf.bm_add_tip")
                })
                .show(ui, theme, reduced)
                .clicked()
            {
                actions.toggle_bookmark = true;
            }
            let active_this = page_is_active_this(app, page_surah);
            let play_tip = if page_play_icon(app, page_surah) == "pause" {
                i18n::t("mushaf.pause_tip")
            } else if active_this {
                i18n::t("mushaf.resume_tip")
            } else {
                i18n::t("mushaf.play_surah_tip")
            };
            if widgets::Btn::icon(page_play_icon(app, page_surah))
                .accent()
                .round(true)
                .size(30.0, 30.0)
                .tooltip(play_tip)
                .show(ui, theme, reduced)
                .clicked()
            {
                page_play_action(app, page_surah);
            }
        },
    );
}

#[allow(clippy::too_many_arguments)]
fn focus_bar(
    app: &mut App,
    ui: &mut Ui,
    theme: &Theme,
    width: f32,
    current_page: u16,
    page_surah: u8,
    page_juz: u8,
    reduced: bool,
    actions: &mut Actions,
) {
    let surah_label = surah_display_name(page_surah);
    Frame::new()
        .fill(with_alpha(theme.panel, 232))
        .stroke(Stroke::new(1.0, theme.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.set_width((width - 24.0).max(160.0));
            ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if widgets::Btn::label(i18n::t("mushaf.show_ui"))
                    .with_icon("minimize-2")
                    .ghost()
                    .height(28.0)
                    .font_size(12.0)
                    .show(ui, theme, reduced)
                    .clicked()
                {
                    actions.toggle_focus = true;
                }
                let info = i18n::t_args(
                    "mushaf.focus_meta",
                    &[
                        ("surah", &surah_label),
                        ("page", &num(current_page)),
                        ("juz", &num(page_juz)),
                    ],
                );
                let avail = (ui.available_width() - 122.0).max(80.0);
                let info = widgets::elide(ui.painter(), &info, theme::ui_medium(12.0), avail);
                ui.label(
                    RichText::new(info)
                        .font(theme::ui_medium(12.0))
                        .color(theme.text_secondary),
                );
                ui.with_layout(authored_row(), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let active_this = page_is_active_this(app, page_surah);
                    let tip = if page_play_icon(app, page_surah) == "pause" {
                        i18n::t("mushaf.pause_tip")
                    } else if active_this {
                        i18n::t("mushaf.resume_tip")
                    } else {
                        i18n::t("mushaf.play_surah_tip")
                    };
                    if widgets::Btn::icon(page_play_icon(app, page_surah))
                        .ghost()
                        .size(28.0, 28.0)
                        .tooltip(tip)
                        .show(ui, theme, reduced)
                        .clicked()
                    {
                        page_play_action(app, page_surah);
                    }
                    if widgets::Btn::icon("chevron-left")
                        .ghost()
                        .size(26.0, 28.0)
                        .enabled(current_page < TOTAL_MUSHAF_PAGES)
                        .tooltip(i18n::t("mushaf.next_page_tip"))
                        .show(ui, theme, reduced)
                        .clicked()
                    {
                        actions.next_page = true;
                    }
                    if widgets::Btn::icon("chevron-right")
                        .ghost()
                        .size(26.0, 28.0)
                        .enabled(current_page > 1)
                        .tooltip(i18n::t("mushaf.prev_page_tip"))
                        .show(ui, theme, reduced)
                        .clicked()
                    {
                        actions.prev_page = true;
                    }
                });
            });
        });
}

#[allow(clippy::too_many_arguments)]
fn toolbar(
    app: &mut App,
    ui: &mut Ui,
    theme: &Theme,
    width: f32,
    current_page: u16,
    page_surah: u8,
    page_juz: u8,
    reduced: bool,
    open_panel: &mut u8,
    actions: &mut Actions,
) {
    let surah_label = surah_display_name(page_surah);
    Frame::new()
        .fill(theme.panel)
        .stroke(Stroke::new(1.0, theme.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            let inner_w = (width - 16.0).max(160.0);
            ui.set_width(inner_w);
            ui.vertical(|ui| {
                ui.set_width(inner_w);
                ui.spacing_mut().item_spacing.y = 5.0;

                // Row 1: themes + sync (start) and zoom controls (end).
                ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let themes: [(u8, &str); 4] = [
                        (0, i18n::t("mushaf.theme_dark")),
                        (1, i18n::t("mushaf.theme_warm")),
                        (2, i18n::t("mushaf.theme_black")),
                        (3, i18n::t("mushaf.theme_contrast")),
                    ];
                    for (idx, label) in themes {
                        let active = app.mushaf_theme == idx;
                        let mut button = widgets::Btn::label(label).height(24.0).font_size(11.0);
                        button = if active {
                            button.accent()
                        } else {
                            button.ghost()
                        };
                        if button.show(ui, theme, reduced).clicked() {
                            app.mushaf_theme = idx;
                        }
                    }

                    let mode = app.mushaf_follow_mode;
                    let sync_on = mode.is_active();
                    let sync_tip = if sync_on {
                        i18n::t("mushaf.sync_tip_auto")
                    } else {
                        i18n::t("mushaf.sync_tip")
                    };
                    let mut sync_btn = widgets::Btn::label(i18n::t("mushaf.sync_off"))
                        .height(24.0)
                        .font_size(10.5);
                    sync_btn = if sync_on {
                        sync_btn.accent()
                    } else {
                        sync_btn.ghost()
                    };
                    if sync_btn
                        .tooltip(sync_tip)
                        .show(ui, theme, reduced)
                        .clicked()
                    {
                        app.toggle_mushaf_sync();
                    }

                    let mut tj_btn = widgets::Btn::label("التجويد")
                        .height(24.0)
                        .font_size(10.5);
                    tj_btn = if app.tajweed_enabled {
                        tj_btn.accent()
                    } else {
                        tj_btn.ghost()
                    };
                    if tj_btn
                        .tooltip("تفعيل أو إخفاء تلوين أحكام التجويد (دار المعرفة)")
                        .show(ui, theme, reduced)
                        .clicked()
                    {
                        app.tajweed_enabled = !app.tajweed_enabled;
                    }

                    ui.with_layout(authored_row(), |ui| {
                        ui.spacing_mut().item_spacing.x = 3.0;
                        if widgets::Btn::icon("minus")
                            .ghost()
                            .size(24.0, 24.0)
                            .tooltip(i18n::t("mushaf.zoom_out_tip"))
                            .show(ui, theme, reduced)
                            .clicked()
                        {
                            app.mushaf_zoom = (app.mushaf_zoom - 0.1).clamp(0.75, 1.6);
                        }
                        let zoom = i18n::t_args(
                            "mushaf.zoom_percent",
                            &[("n", &num((app.mushaf_zoom * 100.0).round() as u32))],
                        );
                        ui.label(
                            RichText::new(zoom)
                                .font(theme::mono(10.5))
                                .color(theme.text_muted),
                        );
                        if widgets::Btn::icon("plus")
                            .ghost()
                            .size(24.0, 24.0)
                            .tooltip(i18n::t("mushaf.zoom_in_tip"))
                            .show(ui, theme, reduced)
                            .clicked()
                        {
                            app.mushaf_zoom = (app.mushaf_zoom + 0.1).clamp(0.75, 1.6);
                        }
                    });
                });

                widgets::hairline(ui, theme, inner_w);

                // Row 2: jump pickers + page input (start) and bookmarks list (end).
                ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    let surah_text =
                        i18n::t_args("mushaf.surah_picker", &[("surah", &surah_label)]);
                    let surah_btn = widgets::Btn::label(&surah_text)
                        .with_icon("book-open")
                        .height(30.0)
                        .font_size(11.5)
                        .tooltip(i18n::t("mushaf.surah_picker_tip"));
                    let surah_btn = if *open_panel == 1 {
                        surah_btn.accent()
                    } else {
                        surah_btn.surface()
                    };
                    if surah_btn.show(ui, theme, reduced).clicked() {
                        *open_panel = if *open_panel == 1 { 0 } else { 1 };
                    }

                    let juz_text = i18n::t_args("common.juz_n", &[("n", &num(page_juz))]);
                    let juz_btn = widgets::Btn::label(&juz_text)
                        .with_icon("chevron-down")
                        .height(30.0)
                        .font_size(11.5)
                        .tooltip(i18n::t("mushaf.juz_picker_tip"));
                    let juz_btn = if *open_panel == 2 {
                        juz_btn.accent()
                    } else {
                        juz_btn.surface()
                    };
                    if juz_btn.show(ui, theme, reduced).clicked() {
                        *open_panel = if *open_panel == 2 { 0 } else { 2 };
                    }

                    let info_lbl = if i18n::is_rtl() {
                        "معلومات السورة"
                    } else {
                        "Surah Info"
                    };
                    let info_btn = widgets::Btn::label(info_lbl)
                        .with_icon("info")
                        .height(30.0)
                        .font_size(11.5)
                        .tooltip(if i18n::is_rtl() {
                            "أسماء السورة ونبذة وأسباب النزول"
                        } else {
                            "Surah overview and occasions of revelation"
                        });
                    let info_btn = if *open_panel == 4 {
                        info_btn.accent()
                    } else {
                        info_btn.surface()
                    };
                    if info_btn.show(ui, theme, reduced).clicked() {
                        *open_panel = if *open_panel == 4 { 0 } else { 4 };
                    }

                    ui.label(
                        RichText::new(i18n::t("mushaf.page_label"))
                            .font(theme::ui(11.5))
                            .color(theme.text_muted),
                    );
                    let mut page_val = current_page;
                    let drag = DragValue::new(&mut page_val)
                        .range(1..=TOTAL_MUSHAF_PAGES)
                        .speed(0.25)
                        .update_while_editing(false)
                        .custom_formatter(|value, _| {
                            (value.round().clamp(1.0, TOTAL_MUSHAF_PAGES as f64) as u32).to_string()
                        })
                        .custom_parser(parse_locale_number);
                    let drag_resp = ui.add_sized(vec2(48.0, 28.0), drag);
                    if drag_resp.changed() && page_val != current_page {
                        actions.goto_page = Some(page_val);
                    }
                    ui.label(
                        RichText::new("/")
                            .font(theme::mono(10.5))
                            .color(theme.text_muted),
                    );
                    ui.label(
                        RichText::new(num_ltr(TOTAL_MUSHAF_PAGES))
                            .font(theme::mono(10.5))
                            .color(theme.text_muted),
                    );

                    ui.with_layout(authored_row(), |ui| {
                        let count = app.mushaf_bookmarks.len();
                        let label = if count == 0 {
                            i18n::t("mushaf.bookmarks").to_owned()
                        } else {
                            i18n::t_args("mushaf.bookmarks_count", &[("n", &num(count as u32))])
                        };
                        let bm_btn = widgets::Btn::label(&label)
                            .with_icon("bookmark")
                            .height(30.0)
                            .font_size(11.5)
                            .tooltip(i18n::t("mushaf.bookmarks_tip"));
                        let bm_btn = if *open_panel == 3 {
                            bm_btn.accent()
                        } else {
                            bm_btn.surface()
                        };
                        if bm_btn.show(ui, theme, reduced).clicked() {
                            *open_panel = if *open_panel == 3 { 0 } else { 3 };
                        }
                    });
                });
            });
        });
}

/// Parse a page number typed with Western or Arabic-Indic digits.
fn parse_locale_number(input: &str) -> Option<f64> {
    let mut ascii = String::new();
    for ch in input.trim().chars() {
        let digit = match ch {
            '0'..='9' => Some(ch),
            '٠'..='٩' => char::from_u32('0' as u32 + (ch as u32 - '٠' as u32)),
            '۰'..='۹' => char::from_u32('0' as u32 + (ch as u32 - '۰' as u32)),
            _ => None,
        };
        if let Some(digit) = digit {
            ascii.push(digit);
        }
    }
    if ascii.is_empty() {
        None
    } else {
        ascii.parse::<f64>().ok()
    }
}

// ---------------------------------------------------------------------------
// Jump pickers: surah / juz / bookmarks
// ---------------------------------------------------------------------------

fn panel_grid_cols(inner_w: f32, preferred: usize) -> usize {
    (((inner_w + GRID_GAP) / 106.0).floor() as usize).clamp(3, preferred)
}

#[allow(clippy::too_many_arguments)]
fn jump_panel(
    app: &mut App,
    ui: &mut Ui,
    theme: &Theme,
    width: f32,
    panel: u8,
    current_page: u16,
    page_surah: u8,
    reduced: bool,
    open_panel: &mut u8,
    actions: &mut Actions,
) {
    Frame::new()
        .fill(theme.panel)
        .stroke(Stroke::new(1.0, theme.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            let inner_w = (width - 24.0).max(160.0);
            ui.set_width(inner_w);
            ui.with_layout(Layout::top_down(widgets::dir_align()), |ui| {
                ui.set_width(inner_w);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);

                let title = match panel {
                    1 => i18n::t("mushaf.jump_pick_surah"),
                    2 => i18n::t("mushaf.jump_pick_juz"),
                    4 => {
                        if i18n::is_rtl() {
                            "معلومات السورة وأسباب النزول"
                        } else {
                            "Surah Info & Occasions of Revelation"
                        }
                    }
                    _ => i18n::t("mushaf.bookmarks_title"),
                };
                ui.label(
                    RichText::new(title)
                        .font(theme::ui_semibold(13.5))
                        .color(theme.text),
                );
                ui.add_space(8.0);

                match panel {
                    1 => surah_grid(ui, theme, inner_w, page_surah, reduced, open_panel, actions),
                    2 => juz_grid(app, ui, theme, inner_w, reduced, open_panel, actions),
                    4 => surah_info_panel(app, ui, theme, inner_w, page_surah, 420.0),
                    _ => bookmarks_panel(
                        app,
                        ui,
                        theme,
                        inner_w,
                        current_page,
                        reduced,
                        open_panel,
                        actions,
                    ),
                }

                ui.add_space(8.0);
                widgets::hairline(ui, theme, inner_w);
                ui.add_space(6.0);
                ui.with_layout(authored_row(), |ui| {
                    ui.label(
                        RichText::new("quran-svg-elements v2.0.1")
                            .font(theme::mono(9.5))
                            .color(theme.text_muted),
                    );
                });
            });
        });
}

fn surah_grid(
    ui: &mut Ui,
    theme: &Theme,
    inner_w: f32,
    page_surah: u8,
    reduced: bool,
    open_panel: &mut u8,
    actions: &mut Actions,
) {
    let cols = panel_grid_cols(inner_w, 6);
    let tile_h = 32.0;
    let tile_w = ((inner_w - GRID_GAP * (cols as f32 - 1.0)) / cols as f32).max(40.0);
    let total = 114usize;
    let rows = total.div_ceil(cols);
    for row in 0..rows {
        ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = GRID_GAP;
            for col in 0..cols {
                let index = row * cols + col;
                if index >= total {
                    break;
                }
                let surah = (index + 1) as u8;
                let name = surah_display_name(surah);
                let label = format!("{} {}", num(surah as u32), name);
                let button = widgets::Btn::label(&label)
                    .size(tile_w, tile_h)
                    .font_size(11.5);
                let button = if surah == page_surah {
                    button.accent()
                } else {
                    button.surface()
                };
                if button.show(ui, theme, reduced).clicked() {
                    actions.open_surah = Some(surah);
                    *open_panel = 0;
                }
            }
        });
        if row + 1 < rows {
            ui.add_space(4.0);
        }
    }
}

fn juz_grid(
    app: &App,
    ui: &mut Ui,
    theme: &Theme,
    inner_w: f32,
    reduced: bool,
    open_panel: &mut u8,
    actions: &mut Actions,
) {
    let cols = 5usize;
    let tile_h = 32.0;
    let tile_w = ((inner_w - GRID_GAP * (cols as f32 - 1.0)) / cols as f32).max(40.0);
    let rows = 30usize.div_ceil(cols);
    for row in 0..rows {
        ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = GRID_GAP;
            for col in 0..cols {
                let index = row * cols + col;
                if index >= 30 {
                    break;
                }
                let juz = (index + 1) as u8;
                let label = i18n::t_args("common.juz_n", &[("n", &num(juz as u32))]);
                let button = widgets::Btn::label(&label)
                    .size(tile_w, tile_h)
                    .font_size(11.5);
                if button.show(ui, theme, reduced).clicked() {
                    actions.goto_page = Some(app.quran_svg.juz_start_page(juz));
                    *open_panel = 0;
                }
            }
        });
        if row + 1 < rows {
            ui.add_space(4.0);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn bookmarks_panel(
    app: &App,
    ui: &mut Ui,
    theme: &Theme,
    inner_w: f32,
    current_page: u16,
    reduced: bool,
    open_panel: &mut u8,
    actions: &mut Actions,
) {
    let mut pages = app.mushaf_bookmarks.clone();
    pages.sort_unstable();
    pages.dedup();
    if pages.is_empty() {
        ui.label(
            RichText::new(i18n::t("mushaf.bm_empty"))
                .font(theme::ui(12.5))
                .color(theme.text_muted),
        );
        ui.add_space(6.0);
        ui.label(
            RichText::new(i18n::t("mushaf.bm_empty_hint"))
                .font(theme::ui(11.0))
                .color(theme.text_muted),
        );
        return;
    }
    ui.with_layout(wrapped_row(), |ui| {
        ui.set_max_width(inner_w);
        ui.spacing_mut().item_spacing = vec2(GRID_GAP, GRID_GAP);
        for page in pages {
            let surah = app.quran_svg.surah_for_page(page);
            let name = surah_display_name(surah);
            let label = i18n::t_args("mushaf.bm_page", &[("page", &num(page)), ("surah", &name)]);
            let button = widgets::Btn::label(&label).height(30.0).font_size(11.5);
            let button = if page == current_page {
                button.accent()
            } else {
                button.surface()
            };
            if button.show(ui, theme, reduced).clicked() {
                actions.goto_page = Some(page);
                *open_panel = 0;
            }
        }
    });
    ui.add_space(8.0);
    ui.label(
        RichText::new(i18n::t("mushaf.bm_remove_hint"))
            .font(theme::ui(10.5))
            .color(theme.text_muted),
    );
}

// ---------------------------------------------------------------------------
// Mushaf page card
// ---------------------------------------------------------------------------


fn bottom_bar(
    ui: &mut Ui,
    theme: &Theme,
    width: f32,
    current_page: u16,
    reduced: bool,
    actions: &mut Actions,
) {
    Frame::new()
        .fill(theme.panel)
        .stroke(Stroke::new(1.0, theme.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            let inner_w = (width - 24.0).max(200.0);
            let btn_w = 88.0;
            let badge_w = 78.0;
            let gap = 10.0;
            let slider_w = (inner_w - btn_w * 2.0 - badge_w - gap * 3.0).max(80.0);
            ui.set_width(inner_w);
            ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = gap;
                if widgets::Btn::label(i18n::t("mushaf.prev_page"))
                    .with_icon("chevron-right")
                    .surface()
                    .size(btn_w, 32.0)
                    .font_size(12.0)
                    .enabled(current_page > 1)
                    .show(ui, theme, reduced)
                    .clicked()
                {
                    actions.prev_page = true;
                }
                ui.allocate_ui_with_layout(
                    vec2(badge_w, 32.0),
                    Layout::left_to_right(Align::Center).with_main_align(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        ui.label(
                            RichText::new(num_ltr(current_page))
                                .font(theme::mono(11.5))
                                .color(theme.accent_text),
                        );
                        ui.label(
                            RichText::new("/")
                                .font(theme::mono(11.5))
                                .color(theme.accent_text),
                        );
                        ui.label(
                            RichText::new(num_ltr(TOTAL_MUSHAF_PAGES))
                                .font(theme::mono(11.5))
                                .color(theme.accent_text),
                        );
                    },
                );
                let mut p_val = current_page;
                ui.scope(|ui| {
                    ui.spacing_mut().slider_width = slider_w;
                    let resp =
                        ui.add(Slider::new(&mut p_val, 1..=TOTAL_MUSHAF_PAGES).show_value(false));
                    if resp.changed() && p_val != current_page {
                        actions.goto_page = Some(p_val);
                    }
                });
                if widgets::Btn::label(i18n::t("mushaf.next_page"))
                    .with_icon("chevron-left")
                    .surface()
                    .size(btn_w, 32.0)
                    .font_size(12.0)
                    .enabled(current_page < TOTAL_MUSHAF_PAGES)
                    .show(ui, theme, reduced)
                    .clicked()
                {
                    actions.next_page = true;
                }
            });
        });
}

// ---------------------------------------------------------------------------
// Shared drawing helpers
// ---------------------------------------------------------------------------

fn full_uv() -> Rect {
    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))
}

/// Centered status line with a spinner, used while the page is pending.
fn pending_art(ui: &mut Ui, theme: &Theme, text: &str, reduced: bool, height: f32, inner_w: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(inner_w, height), Sense::hover());
    if ui.is_rect_visible(rect) {
        widgets::spinner(
            ui,
            pos2(rect.center().x, rect.center().y - 9.0),
            7.0,
            theme.text_muted,
            reduced,
        );
        ui.painter().text(
            pos2(rect.center().x, rect.center().y + 13.0),
            Align2::CENTER_CENTER,
            text,
            theme::ui(12.0),
            theme.text_muted,
        );
    }
}

/// Merge normalized fragments of the same ayah that share a visual line into
/// clean continuous pill rectangles so the highlight never looks choppy.
fn merged_ayah_line_rects(
    hitboxes: &[crate::quran_svg::PageAyahHitbox],
    surah: u8,
    ayah: u16,
    img_rect: Rect,
) -> Vec<Rect> {
    let mut rects: Vec<Rect> = hitboxes
        .iter()
        .filter(|hb| hb.surah == surah && hb.ayah == ayah)
        .map(|hb| normalized_rect(img_rect, hb.rect))
        .collect();
    if rects.is_empty() {
        return rects;
    }
    rects.sort_by(|a, b| a.center().y.total_cmp(&b.center().y));
    let mut merged: Vec<Rect> = Vec::new();
    for r in rects {
        if let Some(last) = merged.last_mut() {
            let same_line = (last.center().y - r.center().y).abs()
                < (last.height().min(r.height()) * 0.65).max(8.0);
            if same_line {
                *last = last.union(r);
                continue;
            }
        }
        merged.push(r);
    }
    for r in &mut merged {
        *r = r.expand2(vec2(3.0, 0.5));
    }
    merged
}

/// Split Arabic prose into clean logical paragraphs.
fn split_arabic_paragraphs(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        out.push(arabic::clean(line));
    }
    if out.is_empty() && !text.trim().is_empty() {
        out.push(arabic::clean(text.trim()));
    }
    out
}

/// Word-wrap logical Arabic text into explicit top-to-bottom visual lines.
///
/// `egui 0.38` + `harfrust` shapes an entire paragraph as one RTL glyph run
/// before `epaint` wraps it, which flips line order so the start of the
/// paragraph lands at the bottom. Measuring logical word prefixes and rendering
/// each line individually preserves exact reading order and harakat/ligatures.
fn wrap_arabic_lines(
    painter: &eframe::egui::Painter,
    text: &str,
    font: &eframe::egui::FontId,
    color: Color32,
    max_width: f32,
) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        let candidate = if current.is_empty() {
            word.to_owned()
        } else {
            format!("{current} {word}")
        };
        let w = painter
            .layout_no_wrap(candidate.clone(), font.clone(), color)
            .size()
            .x;
        if !current.is_empty() && w > max_width {
            lines.push(std::mem::take(&mut current));
            current.push_str(word);
        } else {
            current = candidate;
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn draw_arabic_paragraph(
    ui: &mut Ui,
    text: &str,
    font: eframe::egui::FontId,
    color: Color32,
    max_width: f32,
) {
    let line_h = (font.size * 1.65).max(20.0);
    let lines = wrap_arabic_lines(ui.painter(), text, &font, color, max_width);
    for line in lines {
        let (rect, _) = ui.allocate_exact_size(vec2(max_width, line_h), Sense::hover());
        ui.painter().text(
            pos2(rect.right(), rect.center().y),
            Align2::RIGHT_CENTER,
            line,
            font.clone(),
            color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_locale_page_numbers() {
        assert_eq!(parse_locale_number("12"), Some(12.0));
        assert_eq!(parse_locale_number("١٢"), Some(12.0));
        assert_eq!(parse_locale_number("٦٠٤"), Some(604.0));
        assert_eq!(parse_locale_number("abc"), None);
    }

    #[test]
    fn extracts_brief_word_meaning_from_glosses() {
        let bundle = AyahTafsirBundle {
            surah: 56,
            ayah: 3,
            mukhtasar: "خافضة للكفار الفجار بإدخالهم في النار، رافعة للمؤمنين.".to_owned(),
            mukhtasar_source: "المختصر".to_owned(),
            word_meanings: Some(
                "{1 ـ 3} يخبر تعالى بحال الواقعة {خافضةٌ رافعةٌ}؛ أي: خافضةٌ لأناس في أسفل سافلين، رافعةٌ لأناس في أعلى عليين، أو: خفضت بصوتها."
                    .to_owned(),
            ),
            word_meanings_source: Some("السراج".to_owned()),
        };
        let word = PageWord {
            surah: 56,
            ayah: 3,
            line: 1,
            rect: [0.0, 0.0, 0.1, 0.1],
            text: "خَافِضَةٌ".to_owned(),
            uthmani: "خَافِضَةٌ".to_owned(),
        };
        match brief_word_meaning(&bundle, &word) {
            WordMeaningPreview::Word {
                badge,
                context_phrase,
                meaning,
            } => {
                assert_eq!(badge, i18n::t("mushaf.badge_phrase"));
                assert!(context_phrase.is_some());
                assert!(meaning.contains("خافضةٌ لأناس في أسفل سافلين"));
                assert!(!meaning.contains("خفضت بصوتها"));
            }
            other => panic!("expected Word preview, got {other:?}"),
        }
    }

    #[test]
    fn falls_back_to_mukhtasar_when_word_not_in_glosses() {
        let bundle = AyahTafsirBundle {
            surah: 1,
            ayah: 1,
            mukhtasar: "باسم الله أبدأ قراءة القرآن مستعينًا به.".to_owned(),
            mukhtasar_source: "المختصر".to_owned(),
            word_meanings: None,
            word_meanings_source: None,
        };
        let word = PageWord {
            surah: 1,
            ayah: 1,
            line: 1,
            rect: [0.0, 0.0, 0.1, 0.1],
            text: "بِسْمِ".to_owned(),
            uthmani: "بِسْمِ".to_owned(),
        };
        match brief_word_meaning(&bundle, &word) {
            WordMeaningPreview::AyahSummary { meaning } => {
                assert!(meaning.contains("باسم الله"));
            }
            other => panic!("expected AyahSummary, got {other:?}"),
        }
    }
}


// ---------------------------------------------------------------------------
// Surah Info & Asbab al-Nuzul panel (free cached JSON APIs)
// ---------------------------------------------------------------------------


include!("page_card.rs");
include!("tafsir.rs");
include!("surah_info.rs");
