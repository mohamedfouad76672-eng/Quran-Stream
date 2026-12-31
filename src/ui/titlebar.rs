//! Custom undecorated title bar (RTL): brand and catalog status on the right,
//! theme/settings and window controls on the left.

use eframe::egui::{
    self, Align, Color32, CornerRadius, CursorIcon, Id, Layout, Order, Panel, Rect,
    ResizeDirection, Response, Role, Sense, Stroke, StrokeKind, Ui, UiBuilder, ViewportCommand,
    WidgetInfo, pos2, vec2,
};

use crate::app::App;
use crate::ui::theme::{self, TITLEBAR_HEIGHT, Theme};
use crate::ui::{i18n, icons, logo, widgets};

/// Public Ko-fi link opened by the support dialog.
pub const KOFI_URL: &str = "https://ko-fi.com/mohamedfoad55010";
/// Local Egyptian mobile wallet (Etisalat Cash / e& cash) number for direct support.
pub const ETISALAT_CASH_NUMBER: &str = "01127682414";
const SUPPORT_DIALOG_ID: &str = "support-dialog-open";

pub fn show(app: &mut App, ui: &mut Ui) {
    let theme = app.theme.clone();
    let reduced = app.settings.reduced_motion;
    let ctx = ui.ctx().clone();
    resize_borders(&ctx);

    Panel::top("titlebar")
        .exact_size(TITLEBAR_HEIGHT)
        .frame(egui::Frame::new().fill(theme.panel).inner_margin(0.0))
        .show_separator_line(false)
        .show(ui, |ui| {
            let rect = ui.max_rect();
            if rect.width() < 10.0 {
                return;
            }
            // Hairline along the bottom.
            ui.painter().rect_filled(
                Rect::from_min_max(pos2(rect.left(), rect.bottom() - 1.0), rect.max),
                CornerRadius::ZERO,
                theme.border,
            );

            // Drag region underneath the controls.
            let drag = ui.interact(
                rect,
                ui.scope_id().with("titlebar-drag"),
                Sense::click_and_drag(),
            );
            if drag.drag_started() {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }
            let maximized = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
            if drag.double_clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
            }
            if drag.secondary_clicked() {
                show_win32_system_menu(maximized);
            }

            let rtl = i18n::is_rtl();
            let brand_width = 300.0_f32.min(rect.width() - 360.0).max(160.0);
            let brand_rect = if rtl {
                Rect::from_min_max(
                    pos2(rect.right() - brand_width, rect.top()),
                    pos2(rect.right(), rect.bottom()),
                )
            } else {
                Rect::from_min_max(
                    pos2(rect.left(), rect.top()),
                    pos2(rect.left() + brand_width, rect.bottom()),
                )
            };
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(brand_rect)
                    .layout(widgets::dir_row_layout(Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    ui.add_space(14.0);
                    logo::show(ui, 26.0);
                    ui.label(
                        egui::RichText::new(i18n::t("app.name"))
                            .font(theme::semibold(15.0))
                            .color(theme.text),
                    );
                },
            );

            // Window controls, settings, theme, and support button.
            let controls_width = 368.0_f32.min(rect.width() * 0.58);
            let controls_rect = if rtl {
                Rect::from_min_max(rect.min, pos2(rect.left() + controls_width, rect.bottom()))
            } else {
                Rect::from_min_max(
                    pos2(rect.right() - controls_width, rect.top()),
                    pos2(rect.right(), rect.bottom()),
                )
            };
            let controls_layout = if rtl {
                Layout::left_to_right(Align::Center)
            } else {
                Layout::right_to_left(Align::Center)
            };
            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(controls_rect)
                    .layout(controls_layout),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let close =
                        window_button(ui, &theme, "x", reduced, true, i18n::t("titlebar.close"));
                    if widgets::activated(ui, &close) {
                        ctx.send_viewport_cmd(ViewportCommand::Close);
                    }
                    let maximize_label = if maximized {
                        i18n::t("titlebar.restore")
                    } else {
                        i18n::t("titlebar.maximize")
                    };
                    let maximize = window_button(
                        ui,
                        &theme,
                        if maximized { "square" } else { "maximize-2" },
                        reduced,
                        false,
                        maximize_label,
                    );
                    if widgets::activated(ui, &maximize) {
                        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                    }
                    let minimize = window_button(
                        ui,
                        &theme,
                        "minimize-2",
                        reduced,
                        false,
                        i18n::t("titlebar.minimize"),
                    );
                    if widgets::activated(ui, &minimize) {
                        ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                    }

                    ui.add_space(10.0);
                    let settings_btn = widgets::Btn::icon("settings")
                        .size(32.0, 32.0)
                        .round(true)
                        .active(app.settings_open)
                        .tooltip(i18n::t("nav.settings"))
                        .show(ui, &theme, reduced);
                    if settings_btn.clicked() {
                        app.settings_open = !app.settings_open;
                        app.repeat_popover = false;
                        app.queue_popover = false;
                        app.cache_note = None;
                    }
                    ui.add_space(2.0);
                    let theme_icon = if app.settings.dark { "sun" } else { "moon" };
                    let theme_tip = if app.settings.dark {
                        i18n::t("titlebar.light_mode")
                    } else {
                        i18n::t("titlebar.dark_mode")
                    };
                    let theme_btn = widgets::Btn::icon(theme_icon)
                        .size(32.0, 32.0)
                        .round(true)
                        .tooltip(theme_tip)
                        .show(ui, &theme, reduced);
                    if theme_btn.clicked() {
                        app.toggle_theme();
                    }
                    ui.add_space(6.0);
                    let support_open: bool =
                        ctx.data(|d| d.get_temp(Id::unique(SUPPORT_DIALOG_ID)).unwrap_or(false));
                    let support_label = i18n::t("titlebar.support");
                    let sup_font = theme::ui_semibold(11.5);
                    let sup_galley = ui.painter().layout_no_wrap(
                        support_label.to_owned(),
                        sup_font,
                        theme.icon_on_accent,
                    );
                    let pad_x = 12.0_f32;
                    let icon_w = 13.0_f32;
                    let icon_gap = 6.0_f32;
                    let content_w = icon_w + icon_gap + sup_galley.size().x;
                    let sup_w = (content_w + pad_x * 2.0).ceil();
                    let sup_h = 28.0_f32;
                    let (sup_rect, support_btn) =
                        ui.allocate_exact_size(egui::vec2(sup_w, sup_h), Sense::click());
                    let support_btn = support_btn.on_hover_text(i18n::t("titlebar.support_tip"));
                    if support_btn.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let sup_bg = if support_open || support_btn.hovered() {
                        theme.accent_hover
                    } else {
                        theme.accent
                    };
                    let p = ui.painter();
                    p.rect(
                        sup_rect,
                        CornerRadius::same(14),
                        sup_bg,
                        Stroke::new(1.0, theme::with_alpha(theme.icon_on_accent, 40)),
                        StrokeKind::Inside,
                    );
                    let sup_rtl = i18n::is_rtl();
                    let group_left = sup_rect.center().x - content_w * 0.5;
                    let group_right = sup_rect.center().x + content_w * 0.5;
                    let heart_x = if sup_rtl {
                        group_right - icon_w * 0.5
                    } else {
                        group_left + icon_w * 0.5
                    };
                    let text_pos_x = if sup_rtl {
                        group_left - sup_galley.rect.min.x
                    } else {
                        group_left + icon_w + icon_gap - sup_galley.rect.min.x
                    };
                    let text_pos_y = sup_rect.center().y - sup_galley.rect.center().y;
                    let heart_color = egui::Color32::from_rgb(244, 63, 94);
                    let t_now = ctx.input(|i| i.time);
                    icons::paint_animated(
                        p,
                        pos2(heart_x, sup_rect.center().y),
                        "heart",
                        icon_w,
                        heart_color,
                        true,
                        t_now,
                        reduced || !(support_btn.hovered() || support_open),
                    );
                    p.galley(
                        pos2(text_pos_x, text_pos_y),
                        sup_galley,
                        theme.icon_on_accent,
                    );
                    if support_btn.clicked() {
                        ctx.data_mut(|d| {
                            d.insert_temp(Id::unique(SUPPORT_DIALOG_ID), !support_open);
                        });
                    }
                    ui.add_space(8.0);
                },
            );
        });

    support_modal(app, &ctx, &theme, reduced);
}

#[cfg(windows)]
fn show_win32_system_menu(maximized: bool) {
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Point {
        x: i32,
        y: i32,
    }

    const MF_BYCOMMAND: u32 = 0x0000_0000;
    const MF_ENABLED: u32 = 0x0000_0000;
    const MF_GRAYED: u32 = 0x0000_0001;
    const TPM_RIGHTBUTTON: u32 = 0x0002;
    const TPM_RETURNCMD: u32 = 0x0100;
    const WM_SYSCOMMAND: u32 = 0x0112;
    const SC_SIZE: usize = 0xF000;
    const SC_MOVE: usize = 0xF010;
    const SC_MINIMIZE: usize = 0xF020;
    const SC_MAXIMIZE: usize = 0xF030;
    const SC_CLOSE: usize = 0xF060;
    const SC_RESTORE: usize = 0xF120;

    unsafe extern "system" {
        fn GetForegroundWindow() -> isize;
        fn GetCursorPos(lp_point: *mut Point) -> i32;
        fn GetSystemMenu(hwnd: isize, revert: i32) -> isize;
        fn EnableMenuItem(hmenu: isize, item_id: u32, enable: u32) -> i32;
        fn TrackPopupMenu(
            hmenu: isize,
            flags: u32,
            x: i32,
            y: i32,
            reserved: i32,
            hwnd: isize,
            rect: *const core::ffi::c_void,
        ) -> u32;
        fn PostMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> i32;
    }

    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd == 0 {
            return;
        }
        let hmenu = GetSystemMenu(hwnd, 0);
        if hmenu == 0 {
            return;
        }
        let _ = EnableMenuItem(
            hmenu,
            SC_RESTORE as u32,
            MF_BYCOMMAND | if maximized { MF_ENABLED } else { MF_GRAYED },
        );
        let _ = EnableMenuItem(
            hmenu,
            SC_MAXIMIZE as u32,
            MF_BYCOMMAND | if maximized { MF_GRAYED } else { MF_ENABLED },
        );
        let _ = EnableMenuItem(
            hmenu,
            SC_MOVE as u32,
            MF_BYCOMMAND | if maximized { MF_GRAYED } else { MF_ENABLED },
        );
        let _ = EnableMenuItem(
            hmenu,
            SC_SIZE as u32,
            MF_BYCOMMAND | if maximized { MF_GRAYED } else { MF_ENABLED },
        );
        let _ = EnableMenuItem(hmenu, SC_MINIMIZE as u32, MF_BYCOMMAND | MF_ENABLED);
        let _ = EnableMenuItem(hmenu, SC_CLOSE as u32, MF_BYCOMMAND | MF_ENABLED);

        let mut pt = Point { x: 0, y: 0 };
        if GetCursorPos(&mut pt) == 0 {
            return;
        }
        let cmd = TrackPopupMenu(
            hmenu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD,
            pt.x,
            pt.y,
            0,
            hwnd,
            core::ptr::null(),
        );
        if cmd != 0 {
            let _ = PostMessageW(hwnd, WM_SYSCOMMAND, cmd as usize, 0);
        }
    }
}

#[cfg(not(windows))]
fn show_win32_system_menu(_maximized: bool) {}

fn open_external_url(url: &str) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .is_ok()
    }
    #[cfg(not(windows))]
    {
        let _ = url;
        false
    }
}

fn support_modal(app: &mut App, ctx: &egui::Context, theme: &Theme, reduced: bool) {
    let open_id = Id::unique(SUPPORT_DIALOG_ID);
    let open: bool = ctx.data(|d| d.get_temp(open_id).unwrap_or(false));
    if !open {
        return;
    }

    let screen = ctx.content_rect();
    let mut close = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let mut open_kofi = false;
    let mut copy_wallet = false;

    egui::Area::new(Id::unique("support-scrim"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(rect, 0.0, theme.scrim);
            if resp.clicked() {
                close = true;
            }
        });

    let card_w = 420.0_f32.min((screen.width() - 32.0).max(280.0));
    let card_h = 274.0_f32;
    let card_pos = pos2(
        screen.center().x - card_w * 0.5,
        screen.center().y - card_h * 0.5,
    );

    egui::Area::new(Id::unique("support-card"))
        .order(Order::Tooltip)
        .fixed_pos(card_pos)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(theme.elevated)
                .stroke(Stroke::new(1.0, theme.border_strong))
                .corner_radius(CornerRadius::same(16))
                .shadow(egui::Shadow {
                    offset: [0, 12],
                    blur: 32,
                    spread: 0,
                    color: theme::with_alpha(theme.shadow, 175),
                })
                .inner_margin(egui::Margin::symmetric(20, 18))
                .show(ui, |ui| {
                    let inner_w = (card_w - 40.0).max(220.0);
                    ui.set_width(inner_w);
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);

                    let rtl = i18n::is_rtl();
                    let anchor = if rtl {
                        egui::Align2::RIGHT_CENTER
                    } else {
                        egui::Align2::LEFT_CENTER
                    };
                    // Header row (fixed height, split start/end rects — never stretches).
                    let (hdr_rect, _) = ui.allocate_exact_size(vec2(inner_w, 34.0), Sense::hover());
                    let close_rect = if rtl {
                        Rect::from_min_size(hdr_rect.min, vec2(32.0, 34.0))
                    } else {
                        Rect::from_min_size(
                            pos2(hdr_rect.right() - 32.0, hdr_rect.top()),
                            vec2(32.0, 34.0),
                        )
                    };
                    let title_rect = if rtl {
                        Rect::from_min_max(
                            pos2(hdr_rect.left() + 36.0, hdr_rect.top()),
                            hdr_rect.max,
                        )
                    } else {
                        Rect::from_min_max(
                            hdr_rect.min,
                            pos2(hdr_rect.right() - 36.0, hdr_rect.max.y),
                        )
                    };
                    ui.scope_builder(
                        UiBuilder::new()
                            .max_rect(close_rect)
                            .layout(Layout::left_to_right(Align::Center)),
                        |ui| {
                            if widgets::Btn::icon("x")
                                .ghost()
                                .size(28.0, 28.0)
                                .round(true)
                                .tooltip(i18n::t("titlebar.close"))
                                .show(ui, theme, reduced)
                                .clicked()
                            {
                                close = true;
                            }
                        },
                    );
                    if ui.is_rect_visible(title_rect) {
                        let p = ui.painter();
                        let ic_rect = if rtl {
                            Rect::from_min_size(
                                pos2(title_rect.right() - 34.0, title_rect.center().y - 17.0),
                                vec2(34.0, 34.0),
                            )
                        } else {
                            Rect::from_min_size(
                                pos2(title_rect.left(), title_rect.center().y - 17.0),
                                vec2(34.0, 34.0),
                            )
                        };
                        p.rect_filled(ic_rect, CornerRadius::same(10), theme.accent_soft);
                        icons::paint(p, ic_rect.center(), "heart-fill", 16.0, theme.heart);
                        let title_x = if rtl {
                            title_rect.right() - 44.0
                        } else {
                            title_rect.left() + 44.0
                        };
                        p.text(
                            pos2(title_x, title_rect.center().y),
                            anchor,
                            i18n::t("support.title"),
                            theme::semibold(15.5),
                            theme.text,
                        );
                    }

                    ui.add_space(10.0);
                    let (desc_rect, _) =
                        ui.allocate_exact_size(vec2(inner_w, 22.0), Sense::hover());
                    if ui.is_rect_visible(desc_rect) {
                        let desc_x = if rtl {
                            desc_rect.right()
                        } else {
                            desc_rect.left()
                        };
                        ui.painter().text(
                            pos2(desc_x, desc_rect.center().y),
                            anchor,
                            i18n::t("support.desc"),
                            theme::ui(12.0),
                            theme.text_secondary,
                        );
                    }

                    ui.add_space(12.0);
                    widgets::hairline(ui, theme, inner_w);
                    ui.add_space(14.0);

                    // Option 1: Ko-fi (International / PayPal)
                    support_option_row(
                        ui,
                        theme,
                        inner_w,
                        "globe",
                        theme.accent_text,
                        theme.accent_soft,
                        i18n::t("support.intl"),
                        "ko-fi.com/mohamedfoad55010",
                        theme.text_muted,
                        i18n::t("support.open_page"),
                        None,
                        true,
                        reduced,
                        &mut open_kofi,
                    );

                    ui.add_space(10.0);

                    // Option 2: Etisalat Cash (Local Egypt)
                    support_option_row(
                        ui,
                        theme,
                        inner_w,
                        "phone",
                        theme.warning,
                        theme::with_alpha(theme.warning, 34),
                        i18n::t("support.etisalat"),
                        ETISALAT_CASH_NUMBER,
                        theme.warning,
                        i18n::t("support.copy_number"),
                        Some("copy"),
                        false,
                        reduced,
                        &mut copy_wallet,
                    );
                });
        });

    if open_kofi {
        if open_external_url(KOFI_URL) {
            app.push_toast(i18n::t("support.thanks"));
        } else {
            ctx.copy_text(KOFI_URL.to_owned());
            app.push_toast(i18n::t("support.open_failed"));
        }
        close = true;
    }
    if copy_wallet {
        ctx.copy_text(ETISALAT_CASH_NUMBER.to_owned());
        app.push_toast(i18n::t("support.copied_wallet"));
    }
    if close {
        ctx.data_mut(|d| d.insert_temp(open_id, false));
    }
}

#[allow(clippy::too_many_arguments)]
fn support_option_row(
    ui: &mut Ui,
    theme: &Theme,
    width: f32,
    icon_name: &str,
    icon_color: Color32,
    icon_bg: Color32,
    title: &str,
    subtitle: &str,
    subtitle_color: Color32,
    btn_label: &str,
    btn_icon: Option<&str>,
    accent_btn: bool,
    reduced: bool,
    clicked_out: &mut bool,
) {
    let rtl = i18n::is_rtl();
    let (card_rect, _) = ui.allocate_exact_size(vec2(width, 64.0), Sense::hover());
    if ui.is_rect_visible(card_rect) {
        let p = ui.painter();
        p.rect(
            card_rect,
            CornerRadius::same(12),
            theme.panel,
            Stroke::new(1.0, theme.border),
            StrokeKind::Inside,
        );
        let ic_rect = Rect::from_min_size(
            pos2(
                if rtl {
                    card_rect.right() - 48.0
                } else {
                    card_rect.left() + 12.0
                },
                card_rect.center().y - 18.0,
            ),
            vec2(36.0, 36.0),
        );
        p.rect_filled(ic_rect, CornerRadius::same(10), icon_bg);
        icons::paint(p, ic_rect.center(), icon_name, 16.5, icon_color);

        let (text_x, anchor) = if rtl {
            (card_rect.right() - 58.0, egui::Align2::RIGHT_CENTER)
        } else {
            (card_rect.left() + 58.0, egui::Align2::LEFT_CENTER)
        };
        p.text(
            pos2(text_x, card_rect.center().y - 9.5),
            anchor,
            title,
            theme::semibold(13.0),
            theme.text,
        );
        p.text(
            pos2(text_x, card_rect.center().y + 10.0),
            anchor,
            subtitle,
            theme::mono(11.0),
            subtitle_color,
        );
    }

    let btn_rect = Rect::from_min_size(
        pos2(
            if rtl {
                card_rect.left() + 12.0
            } else {
                card_rect.right() - 118.0
            },
            card_rect.top(),
        ),
        vec2(106.0, card_rect.height()),
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(btn_rect)
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            let mut btn = widgets::Btn::label(btn_label).height(30.0).font_size(11.5);
            if let Some(ic) = btn_icon {
                btn = btn.with_icon(ic);
            }
            btn = if accent_btn {
                btn.accent()
            } else {
                btn.surface()
            };
            if btn.show(ui, theme, reduced).clicked() {
                *clicked_out = true;
            }
        },
    );
}

fn window_button(
    ui: &mut Ui,
    theme: &Theme,
    icon: &str,
    reduced_motion: bool,
    close: bool,
    tooltip: &str,
) -> Response {
    let size = vec2(46.0, TITLEBAR_HEIGHT);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    let id = response.id;
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, tooltip));
    let hovered = response.hovered();
    let t = widgets::hover_amount(ui, id, hovered, reduced_motion);
    if hovered {
        response = response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(tooltip);
    }
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let hover_fill = if close {
            theme.close_hover
        } else {
            theme.hover_fill
        };
        let background = theme::mix(theme.panel, hover_fill, t);
        painter.rect_filled(rect, CornerRadius::ZERO, background);
        let icon_color = if close && t > 0.2 {
            Color32::WHITE
        } else if t > 0.35 {
            theme.text
        } else {
            theme.text_muted
        };
        icons::paint(painter, rect.center(), icon, 15.0, icon_color);
        if response.has_focus() {
            painter.rect_stroke(
                rect.shrink(3.0),
                CornerRadius::same(4),
                Stroke::new(1.5, theme.accent),
                StrokeKind::Inside,
            );
        }
    }
    response
}

/// Invisible 6px resize grips along all 4 edges + 12px corners so a frameless
/// Windows window (`with_decorations(false)`) can be resized normally.
fn resize_borders(ctx: &egui::Context) {
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    if maximized {
        return;
    }
    let screen = ctx.content_rect();
    let e = 6.0_f32;
    let c = 12.0_f32;
    let zones: [(&str, Rect, ResizeDirection, CursorIcon); 8] = [
        (
            "nw",
            Rect::from_min_max(screen.min, pos2(screen.left() + c, screen.top() + c)),
            ResizeDirection::NorthWest,
            CursorIcon::ResizeNwSe,
        ),
        (
            "ne",
            Rect::from_min_max(
                pos2(screen.right() - c, screen.top()),
                pos2(screen.right(), screen.top() + c),
            ),
            ResizeDirection::NorthEast,
            CursorIcon::ResizeNeSw,
        ),
        (
            "sw",
            Rect::from_min_max(
                pos2(screen.left(), screen.bottom() - c),
                pos2(screen.left() + c, screen.bottom()),
            ),
            ResizeDirection::SouthWest,
            CursorIcon::ResizeNeSw,
        ),
        (
            "se",
            Rect::from_min_max(pos2(screen.right() - c, screen.bottom() - c), screen.max),
            ResizeDirection::SouthEast,
            CursorIcon::ResizeNwSe,
        ),
        (
            "n",
            Rect::from_min_max(
                pos2(screen.left() + c, screen.top()),
                pos2(screen.right() - c, screen.top() + e),
            ),
            ResizeDirection::North,
            CursorIcon::ResizeVertical,
        ),
        (
            "s",
            Rect::from_min_max(
                pos2(screen.left() + c, screen.bottom() - e),
                pos2(screen.right() - c, screen.bottom()),
            ),
            ResizeDirection::South,
            CursorIcon::ResizeVertical,
        ),
        (
            "w",
            Rect::from_min_max(
                pos2(screen.left(), screen.top() + c),
                pos2(screen.left() + e, screen.bottom() - c),
            ),
            ResizeDirection::West,
            CursorIcon::ResizeHorizontal,
        ),
        (
            "e",
            Rect::from_min_max(
                pos2(screen.right() - e, screen.top() + c),
                pos2(screen.right(), screen.bottom() - c),
            ),
            ResizeDirection::East,
            CursorIcon::ResizeHorizontal,
        ),
    ];
    for (tag, rect, dir, cursor) in zones {
        egui::Area::new(Id::unique(("win-resize", tag)))
            .order(Order::Tooltip)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                let (_, resp) = ui.allocate_exact_size(rect.size(), Sense::click_and_drag());
                if resp.hovered() || resp.dragged() {
                    ctx.set_cursor_icon(cursor);
                }
                if resp.drag_started()
                    || (resp.is_pointer_button_down_on()
                        && ui.input(|i| i.pointer.primary_pressed()))
                {
                    ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
                }
            });
    }
}
