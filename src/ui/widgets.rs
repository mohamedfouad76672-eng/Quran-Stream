//! Small custom-painted controls used across the app.
//!
//! Every control reports accessibility information and supports keyboard
//! activation (Tab focus + Enter/Space) where it makes sense.

use std::f32::consts::TAU;

use eframe::egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Id, Key, Layout, Margin, Pos2, Rect,
    Response, Role, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, WidgetInfo, pos2, vec2,
};

use super::i18n;
use super::icons;
use super::theme::{self, Theme, with_alpha};

/// Horizontal row layout for the active locale (first widget at the right in
/// Arabic/RTL, at the left in English/LTR).
pub fn dir_row_layout(align: Align) -> Layout {
    if i18n::is_rtl() {
        Layout::right_to_left(align)
    } else {
        Layout::left_to_right(align)
    }
}

/// Horizontal alignment for `Layout::top_down` / `centered_and_justified`
/// that follows the active locale (start edge: right in RTL, left in LTR).
pub fn dir_align() -> Align {
    if i18n::is_rtl() {
        Align::Max
    } else {
        Align::Min
    }
}

/// Run `add` in a locale-direction horizontal row.
#[allow(dead_code)]
pub fn rtl<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.with_layout(dir_row_layout(Align::Center), add).inner
}

pub fn hover_amount(ui: &Ui, id: Id, hovered: bool, reduced_motion: bool) -> f32 {
    let duration = if reduced_motion {
        0.0
    } else {
        theme::HOVER_ANIMATION
    };
    ui.ctx()
        .animate_bool_with_time(id.with("hover"), hovered, duration)
}

/// Record a press/click on a control so `pop_scale` and `paint_ripple` can
/// animate the outline → filled pop and a soft ripple. No-op with reduced motion.
pub fn animate_press(ui: &Ui, response: &Response, reduced: bool) {
    if reduced {
        return;
    }
    let now = ui.input(|i| i.time);
    let id = response.id;
    let started = response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_pressed());
    if started || response.clicked() {
        ui.ctx()
            .data_mut(|d| d.insert_temp(id.with("press-pop"), now));
    }
    if started && let Some(pos) = response.interact_pointer_pos() {
        ui.ctx()
            .data_mut(|d| d.insert_temp(id.with("press-ripple"), (now, pos)));
    }
}

/// Calm, subtle press-settle scale (1.0 → 0.96 → 1.0) with no bounce or shake.
pub fn pop_scale(ui: &Ui, id: Id, reduced: bool) -> f32 {
    if reduced {
        return 1.0;
    }
    let Some(t0) = ui.ctx().data(|d| d.get_temp::<f64>(id.with("press-pop"))) else {
        return 1.0;
    };
    let elapsed = ui.input(|i| i.time) - t0;
    let duration = 0.12;
    if !(0.0..duration).contains(&elapsed) {
        return 1.0;
    }
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_secs_f64(duration - elapsed));
    let p = (elapsed / duration) as f32;
    let ease = 1.0 - (1.0 - p) * (1.0 - p);
    0.96 + 0.04 * ease
}

/// Expanding, fading ripple clipped to the control's rectangle.
pub fn paint_ripple(
    ui: &Ui,
    painter: &eframe::egui::Painter,
    id: Id,
    rect: Rect,
    color: Color32,
    reduced: bool,
) {
    if reduced {
        return;
    }
    let Some((t0, pos)) = ui
        .ctx()
        .data(|d| d.get_temp::<(f64, Pos2)>(id.with("press-ripple")))
    else {
        return;
    };
    let elapsed = ui.input(|i| i.time) - t0;
    let duration = 0.24;
    if !(0.0..duration).contains(&elapsed) {
        return;
    }
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_secs_f64(duration - elapsed));
    let p = (elapsed / duration).clamp(0.0, 1.0) as f32;
    let radius = rect.width().max(rect.height()) * (0.20 + 0.65 * p);
    let alpha = ((1.0 - p) * (1.0 - p) * 14.0) as u8;
    if alpha == 0 {
        return;
    }
    let center = Pos2::new(
        pos.x.clamp(rect.left(), rect.right()),
        pos.y.clamp(rect.top(), rect.bottom()),
    );
    let clipped = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    clipped.circle_filled(center, radius, with_alpha(color, alpha));
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BtnKind {
    /// No background until hovered.
    Ghost,
    /// Outlined surface, used for secondary actions.
    Surface,
    /// Filled accent, used for the primary action.
    Accent,
    /// Ghost whose hover fill is the destructive red.
    Danger,
}

pub struct Btn<'a> {
    icon: Option<&'a str>,
    label: Option<&'a str>,
    tooltip: Option<&'a str>,
    kind: BtnKind,
    active: bool,
    enabled: bool,
    width: Option<f32>,
    height: f32,
    round: bool,
    padding: f32,
    font_size: f32,
}

impl<'a> Btn<'a> {
    pub fn icon(icon: &'a str) -> Self {
        Self {
            icon: Some(icon),
            label: None,
            tooltip: None,
            kind: BtnKind::Ghost,
            active: false,
            enabled: true,
            width: None,
            height: 32.0,
            round: true,
            padding: 8.0,
            font_size: 13.0,
        }
    }

    pub fn label(label: &'a str) -> Self {
        Self {
            icon: None,
            label: Some(label),
            tooltip: None,
            kind: BtnKind::Ghost,
            active: false,
            enabled: true,
            width: None,
            height: 32.0,
            round: false,
            padding: 12.0,
            font_size: 13.0,
        }
    }

    pub fn with_icon(mut self, icon: &'a str) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn kind(mut self, kind: BtnKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn ghost(self) -> Self {
        self.kind(BtnKind::Ghost)
    }

    pub fn surface(self) -> Self {
        self.kind(BtnKind::Surface)
    }

    pub fn accent(self) -> Self {
        self.kind(BtnKind::Accent)
    }

    pub fn danger(self) -> Self {
        self.kind(BtnKind::Danger)
    }

    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.width = Some(width);
        self.height = height;
        self.round = false;
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    pub fn round(mut self, round: bool) -> Self {
        self.round = round;
        self
    }

    pub fn tooltip(mut self, tooltip: &'a str) -> Self {
        self.tooltip = Some(tooltip);
        self
    }

    pub fn font_size(mut self, size: f32) -> Self {
        self.font_size = size;
        self
    }

    pub fn show(self, ui: &mut Ui, theme: &Theme, reduced_motion: bool) -> Response {
        let text_color = match self.kind {
            BtnKind::Accent => theme.icon_on_accent,
            BtnKind::Ghost | BtnKind::Surface | BtnKind::Danger => theme.text,
        };
        let text_color = if self.enabled {
            text_color
        } else {
            with_alpha(theme.text_muted, 130)
        };
        let font = theme::medium(self.font_size);
        let text_width = self
            .label
            .map(|label| {
                ui.painter()
                    .layout_no_wrap(label.to_owned(), font.clone(), text_color)
                    .size()
                    .x
            })
            .unwrap_or(0.0);
        let icon_size = (self.height * 0.52).clamp(14.0, 20.0);
        let gap = if self.icon.is_some() && self.label.is_some() {
            7.0
        } else {
            0.0
        };
        let content_width = if self.icon.is_some() { icon_size } else { 0.0 } + gap + text_width;
        let size = vec2(
            self.width.unwrap_or(content_width + self.padding * 2.0),
            self.height,
        );

        let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
        let id = response.id;
        response.widget_info(|| {
            WidgetInfo::selected(
                Role::Button,
                self.enabled,
                self.active,
                self.tooltip
                    .or(self.label)
                    .or(self.icon)
                    .unwrap_or(i18n::t("a11y.button")),
            )
        });

        let hovered = self.enabled && response.hovered();
        let t = hover_amount(ui, id, hovered, reduced_motion);
        let pressed = self.enabled && response.is_pointer_button_down_on();
        let focused = response.has_focus();
        if self.enabled {
            animate_press(ui, &response, reduced_motion);
        }
        let pop = if self.enabled {
            pop_scale(ui, id, reduced_motion)
        } else {
            1.0
        };
        if !self.enabled {
            response = response.on_hover_cursor(CursorIcon::NotAllowed);
        } else if hovered {
            response = response.on_hover_cursor(CursorIcon::PointingHand);
        }

        let corner = if self.round {
            CornerRadius::same((self.height * 0.5).min(127.0) as u8)
        } else {
            CornerRadius::same((self.height * 0.28).clamp(6.0, 10.0) as u8)
        };

        if ui.is_rect_visible(rect) {
            let painter = ui.painter();
            match self.kind {
                BtnKind::Ghost | BtnKind::Danger => {
                    if self.active && self.enabled {
                        painter.rect_filled(rect, corner, theme.active_fill);
                    }
                    if t > 0.0 && self.enabled {
                        let hover_color = if self.kind == BtnKind::Danger {
                            with_alpha(theme.close_hover, (t * 230.0) as u8)
                        } else {
                            with_alpha(
                                theme.hover_fill,
                                (theme.hover_fill.a() as f32 * t).max(t * 14.0) as u8,
                            )
                        };
                        painter.rect_filled(rect, corner, hover_color);
                    }
                    if pressed {
                        painter.rect_filled(rect, corner, theme.pressed_fill);
                    }
                }
                BtnKind::Surface => {
                    let fill = if !self.enabled {
                        with_alpha(theme.field, 120)
                    } else if pressed {
                        theme.selected_fill
                    } else if t > 0.0 {
                        theme::mix(theme.field, theme.active_fill, t)
                    } else {
                        theme.field
                    };
                    let border = theme::mix(
                        theme.border_strong,
                        theme.accent,
                        if self.active { 0.7 } else { t * 0.35 },
                    );
                    painter.rect(
                        rect,
                        corner,
                        fill,
                        Stroke::new(1.0, border),
                        StrokeKind::Inside,
                    );
                }
                BtnKind::Accent => {
                    let base = if self.enabled {
                        theme.accent
                    } else {
                        with_alpha(theme.accent, 70)
                    };
                    let fill = if !self.enabled {
                        base
                    } else if pressed {
                        theme::mix(base, Color32::BLACK, 0.18)
                    } else if t > 0.0 {
                        theme::mix(base, theme.accent_hover, t)
                    } else {
                        base
                    };
                    painter.rect_filled(rect, corner, fill);
                }
            }

            if self.enabled {
                paint_ripple(
                    ui,
                    painter,
                    id,
                    rect,
                    if self.kind == BtnKind::Accent {
                        theme.icon_on_accent
                    } else {
                        theme.text
                    },
                    reduced_motion,
                );
            }

            // Content follows the active direction: icon sits at the start
            // (right in RTL, left in LTR) with the label beside it. Active
            // toggle icons switch to their filled glyph and every click pops.
            let rtl = i18n::is_rtl();
            let content_right = rect.center().x + content_width * 0.5;
            let content_left = rect.center().x - content_width * 0.5;
            let icon_glyph = |icon: &str| icons::state_glyph(icon, self.active && self.enabled);
            match (self.icon, self.label) {
                (Some(icon), Some(label)) => {
                    let (icon_x, label_x, label_anchor) = if rtl {
                        (
                            content_right - icon_size * 0.5,
                            content_right - icon_size - gap,
                            Align2::RIGHT_CENTER,
                        )
                    } else {
                        (
                            content_left + icon_size * 0.5,
                            content_left + icon_size + gap,
                            Align2::LEFT_CENTER,
                        )
                    };
                    icons::paint_glyph(
                        painter,
                        pos2(icon_x, rect.center().y),
                        icon_glyph(icon),
                        icon_size * pop,
                        text_color,
                    );
                    painter.text(
                        pos2(label_x, rect.center().y),
                        label_anchor,
                        label,
                        font,
                        text_color,
                    );
                }
                (Some(icon), None) => {
                    let glyph_color = if icon == "star" && self.active && self.enabled {
                        Color32::from_rgb(0xF5, 0xB3, 0x01)
                    } else {
                        text_color
                    };
                    icons::paint_glyph(
                        painter,
                        rect.center(),
                        icon_glyph(icon),
                        icon_size * pop,
                        glyph_color,
                    );
                }
                (None, Some(label)) => {
                    painter.text(
                        pos2(rect.center().x, rect.center().y),
                        Align2::CENTER_CENTER,
                        label,
                        font,
                        text_color,
                    );
                }
                (None, None) => {}
            }

            if focused {
                painter.rect_stroke(
                    rect.expand(1.0),
                    corner,
                    Stroke::new(1.5, theme.focus_ring()),
                    StrokeKind::Outside,
                );
            }
        }

        let keyboard_activate = focused
            && self.enabled
            && ui.input(|input| input.key_pressed(Key::Enter) || input.key_pressed(Key::Space));
        if keyboard_activate {
            response.mark_changed();
        }
        if let Some(tooltip) = self.tooltip {
            response = response.on_hover_text(tooltip);
        }
        response
    }
}

/// A response counts as clicked via pointer, keyboard activation, or accesskit.
pub fn activated(ui: &Ui, response: &Response) -> bool {
    response.clicked()
        || (response.has_focus()
            && ui.input(|input| input.key_pressed(Key::Enter) || input.key_pressed(Key::Space)))
}

/// Horizontal slider returning true when the value changed.
pub fn slider(
    ui: &mut Ui,
    theme: &Theme,
    value: &mut f32,
    width: f32,
    height: f32,
    label: &str,
    reduced_motion: bool,
) -> bool {
    let (rect, mut response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
    let id = response.id;
    response.widget_info(|| WidgetInfo::slider(true, *value as f64, label));
    let mut changed = false;

    let rtl = i18n::is_rtl();
    let track_rect = Rect::from_min_max(
        pos2(rect.left(), rect.center().y - 2.0),
        pos2(rect.right(), rect.center().y + 2.0),
    );
    // RTL slider: minimum at the right edge; LTR: minimum at the left edge.
    if response.is_pointer_button_down_on() || response.dragged() {
        if let Some(pointer) = ui.ctx().pointer_interact_pos() {
            let fraction = if rtl {
                (rect.right() - pointer.x) / rect.width()
            } else {
                (pointer.x - rect.left()) / rect.width()
            };
            let new_value = fraction.clamp(0.0, 1.0);
            if (new_value - *value).abs() > f32::EPSILON {
                *value = new_value;
                changed = true;
            }
        }
    } else if response.has_focus() {
        let step = ui.input(|input| if input.modifiers.shift { 0.1 } else { 0.05 });
        let (inc, dec) = if rtl {
            (Key::ArrowLeft, Key::ArrowRight)
        } else {
            (Key::ArrowRight, Key::ArrowLeft)
        };
        let delta = if ui.input(|i| i.key_pressed(inc) || i.key_pressed(Key::ArrowUp)) {
            step
        } else if ui.input(|i| i.key_pressed(dec) || i.key_pressed(Key::ArrowDown)) {
            -step
        } else {
            0.0
        };
        if delta != 0.0 {
            *value = (*value + delta).clamp(0.0, 1.0);
            changed = true;
        }
    }
    if changed {
        response.mark_changed();
    }

    let hovered = response.hovered() || response.is_pointer_button_down_on();
    let t = hover_amount(ui, id, hovered, reduced_motion);
    let focused = response.has_focus();
    if hovered {
        let _ = response.on_hover_cursor(CursorIcon::PointingHand);
    }

    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let fraction = value.clamp(0.0, 1.0);
        let (knob_x, filled) = if rtl {
            let knob_x = rect.right() - fraction * rect.width();
            (
                knob_x,
                Rect::from_min_max(pos2(knob_x, track_rect.min.y), track_rect.max),
            )
        } else {
            let knob_x = rect.left() + fraction * rect.width();
            (
                knob_x,
                Rect::from_min_max(track_rect.min, pos2(knob_x, track_rect.max.y)),
            )
        };
        painter.rect_filled(track_rect, CornerRadius::same(2), theme.track);
        if fraction > 0.0 {
            painter.rect_filled(filled, CornerRadius::same(2), theme.accent);
        }
        let knob_radius = 5.5 + t * 1.5;
        painter.circle_filled(pos2(knob_x, rect.center().y), knob_radius, theme.text);
        if focused {
            painter.circle_stroke(
                pos2(knob_x, rect.center().y),
                knob_radius + 3.0,
                Stroke::new(1.5, theme.focus_ring()),
            );
        }
    }
    changed
}

/// A 36x20 (or 40x22) pill toggle. Returns true when toggled.
pub fn toggle(
    ui: &mut Ui,
    theme: &Theme,
    on: &mut bool,
    label: &str,
    reduced_motion: bool,
) -> bool {
    let size = vec2(40.0, 22.0);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    let id = response.id;
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, label));
    let keyboard = response.has_focus()
        && ui.input(|input| input.key_pressed(Key::Space) || input.key_pressed(Key::Enter));
    let mut changed = false;
    if response.clicked() || keyboard {
        *on = !*on;
        changed = true;
        response.mark_changed();
    }
    let hovered = response.hovered();
    let t = hover_amount(ui, id, hovered, reduced_motion);
    animate_press(ui, &response, reduced_motion);
    let pop = pop_scale(ui, id, reduced_motion);
    let on_anim = ui.ctx().animate_bool_with_time(
        id.with("knob"),
        *on,
        if reduced_motion { 0.0 } else { 0.16 },
    );
    let response = if hovered {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    };
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let bg = if *on {
            if t > 0.0 {
                theme::mix(theme.accent, theme.accent_hover, t)
            } else {
                theme.accent
            }
        } else if t > 0.0 {
            theme::mix(theme.switch_off, theme.text_muted, t * 0.6)
        } else {
            theme.switch_off
        };
        painter.rect_filled(rect, CornerRadius::same(11), bg);
        paint_ripple(ui, painter, id, rect, theme.icon_on_accent, reduced_motion);
        // Switch: knob slides from the off edge to the on edge (right → left in
        // RTL, left → right in LTR) with a small scale pop on press.
        let (off_x, on_x) = if i18n::is_rtl() {
            (rect.right() - 11.0, rect.left() + 11.0)
        } else {
            (rect.left() + 11.0, rect.right() - 11.0)
        };
        let knob_x = off_x + (on_x - off_x) * on_anim;
        painter.circle_filled(pos2(knob_x, rect.center().y), 8.0 * pop, theme.knob);
        if response.has_focus() {
            painter.rect_stroke(
                rect.expand(2.0),
                CornerRadius::same(13),
                Stroke::new(1.5, theme.focus_ring()),
                StrokeKind::Outside,
            );
        }
    }
    let response = response.on_hover_text(label);
    let _ = response;
    changed
}

/// Segmented control. Returns `Some(index)` when the selection changed.
#[allow(clippy::too_many_arguments)]
pub fn segmented<T: Copy + PartialEq>(
    ui: &mut Ui,
    theme: &Theme,
    options: &[(&str, T)],
    selected: T,
    height: f32,
    font_size: f32,
    full_width: Option<f32>,
    reduced_motion: bool,
) -> Option<T> {
    let font = theme::medium(font_size);
    let count = options.len().max(1) as f32;
    let width = full_width.unwrap_or_else(|| {
        options
            .iter()
            .map(|(label, _)| {
                ui.painter()
                    .layout_no_wrap((*label).to_owned(), font.clone(), theme.text)
                    .size()
                    .x
                    + 24.0
            })
            .sum::<f32>()
            + 6.0
    });
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let seg_width = (rect.width() - 6.0) / count;
    // Paint the track first so the segments sit on top of it.
    if ui.is_rect_visible(rect) {
        ui.painter().rect(
            rect,
            CornerRadius::same(9),
            theme.field,
            Stroke::new(1.0, theme.border),
            StrokeKind::Inside,
        );
    }
    let mut changed = None;
    let rtl = i18n::is_rtl();
    for (index, (label, value)) in options.iter().enumerate() {
        // First option sits at the start edge (right in RTL, left in LTR).
        let seg_x = if rtl {
            rect.right() - 3.0 - (index as f32 + 1.0) * seg_width
        } else {
            rect.left() + 3.0 + index as f32 * seg_width
        };
        let seg_rect = Rect::from_min_size(
            pos2(seg_x, rect.top() + 3.0),
            vec2(seg_width, rect.height() - 6.0),
        );
        let id = ui.scope_id().with(("segment", label));
        let response = ui.interact(seg_rect, id, Sense::click());
        response.widget_info(|| {
            WidgetInfo::selected(Role::RadioButton, true, *value == selected, *label)
        });
        let keyboard = response.has_focus()
            && ui.input(|input| input.key_pressed(Key::Enter) || input.key_pressed(Key::Space));
        if (response.clicked() || keyboard) && *value != selected {
            changed = Some(*value);
        }
        let hovered = response.hovered();
        let t = hover_amount(ui, id, hovered, reduced_motion);
        animate_press(ui, &response, reduced_motion);
        if ui.is_rect_visible(seg_rect) {
            let painter = ui.painter();
            let is_selected = *value == selected;
            paint_ripple(ui, painter, id, seg_rect, theme.text, reduced_motion);
            if is_selected {
                painter.rect_filled(seg_rect, CornerRadius::same(6), theme.selected_fill);
            } else if t > 0.0 {
                painter.rect_filled(
                    seg_rect,
                    CornerRadius::same(6),
                    with_alpha(theme.hover_fill, (t * 14.0) as u8),
                );
            }
            let color = if is_selected {
                theme.text
            } else if t > 0.5 {
                theme.text_secondary
            } else {
                theme.text_muted
            };
            painter.text(
                seg_rect.center(),
                Align2::CENTER_CENTER,
                *label,
                font.clone(),
                color,
            );
            if response.has_focus() {
                painter.rect_stroke(
                    seg_rect,
                    CornerRadius::same(6),
                    Stroke::new(1.5, theme.focus_ring()),
                    StrokeKind::Inside,
                );
            }
        }
    }
    changed
}

/// Search input with a leading icon. Returns the inner TextEdit response.
pub fn search_field(
    ui: &mut Ui,
    theme: &Theme,
    id: Id,
    text: &mut String,
    hint: &str,
    width: f32,
    height: f32,
) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let focused = ui.memory(|memory| memory.has_focus(id));
    let hovered = ui.rect_contains_pointer(rect);
    let border = if focused {
        theme.accent
    } else if hovered {
        theme.border_strong
    } else {
        theme.border
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        theme.field,
        Stroke::new(if focused { 1.5 } else { 1.0 }, border),
        StrokeKind::Inside,
    );
    // Search icon sits at the start edge; text aligns to the start edge.
    let rtl = i18n::is_rtl();
    let (icon_x, inner_min_x, inner_max_x, text_align) = if rtl {
        (
            rect.right() - 18.0,
            rect.left() + 8.0,
            rect.right() - 32.0,
            Align2::RIGHT_CENTER,
        )
    } else {
        (
            rect.left() + 18.0,
            rect.left() + 32.0,
            rect.right() - 8.0,
            Align2::LEFT_CENTER,
        )
    };
    icons::paint(
        ui.painter(),
        pos2(icon_x, rect.center().y),
        "search",
        15.0,
        if focused {
            theme.text_secondary
        } else {
            theme.text_muted
        },
    );
    let inner = Rect::from_min_max(
        pos2(inner_min_x, rect.top() + 2.0),
        pos2(inner_max_x, rect.bottom() - 2.0),
    );
    ui.put(
        inner,
        TextEdit::singleline(text)
            .id(id)
            .frame(Frame::NONE)
            .align(text_align)
            .margin(Margin::symmetric(0, 4))
            .font(theme::font(13.0))
            .text_color(theme.text)
            .hint_text(hint.to_owned())
            .desired_width(inner.width()),
    )
}

/// Draws a rotating loading arc, or a static one under reduced motion.
pub fn spinner(ui: &Ui, center: Pos2, radius: f32, color: Color32, reduced_motion: bool) {
    let painter = ui.painter();
    let time = if reduced_motion {
        0.0
    } else {
        ui.input(|input| input.time) as f32
    };
    let start = time * 4.0;
    let segments = 20;
    let sweep = TAU * 0.78;
    let mut points = Vec::with_capacity(segments + 1);
    for index in 0..=segments {
        let angle = start + sweep * index as f32 / segments as f32;
        points.push(pos2(
            center.x + radius * angle.cos(),
            center.y + radius * angle.sin(),
        ));
    }
    let stroke = Stroke::new((radius * 0.3).clamp(1.5, 3.0), color);
    for window in points.windows(2) {
        painter.line_segment([window[0], window[1]], stroke);
    }
    if !reduced_motion {
        ui.ctx().request_repaint();
    }
}

/// Three-bar "now playing" indicator. Animated unless reduced motion is on.
#[allow(dead_code)]
pub fn equalizer(ui: &Ui, rect: Rect, color: Color32, reduced_motion: bool) {
    let painter = ui.painter();
    let time = if reduced_motion {
        0.0
    } else {
        ui.input(|input| input.time) as f32
    };
    let bar_width = 2.5;
    let gap = 2.5;
    let total = bar_width * 3.0 + gap * 2.0;
    let left = rect.center().x - total * 0.5;
    let baseline = rect.center().y + 6.0;
    let max_height = 12.0;
    for index in 0..3 {
        let phase = index as f32 * 1.9;
        let height = if reduced_motion {
            7.0 + index as f32 * 1.5
        } else {
            3.0 + (time * 5.2 + phase).sin().abs() * (max_height - 3.0)
        };
        let x = left + index as f32 * (bar_width + gap);
        painter.rect_filled(
            Rect::from_min_max(pos2(x, baseline - height), pos2(x + bar_width, baseline)),
            CornerRadius::same(1),
            color,
        );
    }
    if !reduced_motion {
        ui.ctx().request_repaint();
    }
}

/// Thin horizontal rule.
pub fn hairline(ui: &mut Ui, theme: &Theme, width: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, theme.border);
}

/// Truncate `text` with an ellipsis so it fits within `max_width`.
pub fn elide(
    painter: &eframe::egui::Painter,
    text: &str,
    font: eframe::egui::FontId,
    max_width: f32,
) -> String {
    if max_width <= 0.0 {
        return String::new();
    }
    let full_width = painter
        .layout_no_wrap(text.to_owned(), font.clone(), Color32::TRANSPARENT)
        .size()
        .x;
    if full_width <= max_width {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    let mut low = 0usize;
    let mut high = chars.len();
    while low < high {
        let mid = (low + high).div_ceil(2);
        let candidate: String = chars[..mid].iter().collect::<String>() + "…";
        let width = painter
            .layout_no_wrap(candidate, font.clone(), Color32::TRANSPARENT)
            .size()
            .x;
        if width <= max_width {
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    if low == 0 {
        "…".to_owned()
    } else {
        chars[..low].iter().collect::<String>() + "…"
    }
}

/// Draw text clipped to `rect` with ellipsis. Returns the painted rect.
pub fn text_left(
    painter: &eframe::egui::Painter,
    rect: Rect,
    text: &str,
    font: eframe::egui::FontId,
    color: Color32,
) {
    let galley = painter.layout(text.to_owned(), font, color, rect.width().max(1.0));
    let pos = pos2(rect.left(), rect.center().y - galley.size().y * 0.5);
    painter.with_clip_rect(rect).galley(pos, galley, color);
}

pub fn text_right(
    painter: &eframe::egui::Painter,
    rect: Rect,
    text: &str,
    font: eframe::egui::FontId,
    color: Color32,
) {
    let galley = painter.layout_no_wrap(text.to_owned(), font, color);
    let pos = pos2(
        rect.right() - galley.size().x,
        rect.center().y - galley.size().y * 0.5,
    );
    painter.with_clip_rect(rect).galley(pos, galley, color);
}

/// Small rounded status badge with optional dot/icon.
#[allow(dead_code)]
pub fn badge(
    ui: &mut Ui,
    _theme: &Theme,
    text: &str,
    dot: Color32,
    text_color: Color32,
    background: Color32,
    icon: Option<&str>,
) -> Response {
    let font = theme::medium(11.5);
    let text_width = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font.clone(), text_color)
        .size()
        .x;
    let icon_width = if icon.is_some() { 14.0 } else { 0.0 };
    let dot_width = if dot != Color32::TRANSPARENT {
        12.0
    } else {
        0.0
    };
    let width = text_width + icon_width + dot_width + 16.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(11), background);
        // Dot/icon at the start edge, text beside it (mirrored in LTR).
        let rtl = i18n::is_rtl();
        let dir = if rtl { -1.0 } else { 1.0 };
        let mut x = if rtl {
            rect.right() - 8.0
        } else {
            rect.left() + 8.0
        };
        if let Some(icon) = icon {
            icons::paint(
                painter,
                pos2(x + dir * 6.0, rect.center().y),
                icon,
                12.0,
                text_color,
            );
            x += dir * icon_width;
        } else if dot != Color32::TRANSPARENT {
            painter.circle_filled(pos2(x + dir * 3.5, rect.center().y), 3.0, dot);
            x += dir * dot_width;
        }
        painter.text(
            pos2(x, rect.center().y),
            if rtl {
                Align2::RIGHT_CENTER
            } else {
                Align2::LEFT_CENTER
            },
            text,
            font,
            text_color,
        );
    }
    response
}

/// Accent tile with the app's waveform mark, used in the title bar and about sheet.
#[allow(dead_code)]
pub fn brand_tile(ui: &mut Ui, theme: &Theme, size: f32) -> Rect {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same((size * 0.28) as u8), theme.accent);
        painter.rect_stroke(
            rect,
            CornerRadius::same((size * 0.28) as u8),
            Stroke::new(1.0, with_alpha(theme.gold, 80)),
            StrokeKind::Inside,
        );
        icons::paint(
            painter,
            rect.center(),
            "audio-lines",
            size * 0.58,
            theme.icon_on_accent,
        );
    }
    rect
}

/// Real-time spectrum visualizer bars driven by live PCM audio energy.
#[allow(dead_code)]
pub fn audio_visualizer(
    ui: &Ui,
    rect: Rect,
    bands: &[f32],
    active: bool,
    theme: &Theme,
    reduced_motion: bool,
    centered: bool,
) {
    let painter = ui.painter();
    let count = bands.len().max(1);
    let gap = if rect.width() > 260.0 { 3.5 } else { 2.0 };
    let bar_w = ((rect.width() - gap * (count - 1) as f32) / count as f32).clamp(2.0, 7.0);
    let total_w = bar_w * count as f32 + gap * (count - 1) as f32;
    let start_x = rect.center().x - total_w * 0.5;
    let max_h = rect.height().max(4.0);
    let min_h = 2.5;

    for (i, &level) in bands.iter().enumerate() {
        let t = i as f32 / (count - 1).max(1) as f32;
        let energy = if reduced_motion && active {
            0.25 + 0.35 * ((i as f32 * 0.7).sin().abs())
        } else {
            level.clamp(0.0, 1.0)
        };
        let h = min_h + energy * (max_h - min_h);
        let x = start_x + i as f32 * (bar_w + gap);
        let bar_rect = if centered {
            Rect::from_min_max(
                pos2(x, rect.center().y - h * 0.5),
                pos2(x + bar_w, rect.center().y + h * 0.5),
            )
        } else {
            Rect::from_min_max(pos2(x, rect.bottom() - h), pos2(x + bar_w, rect.bottom()))
        };
        let base_color = if active || energy > 0.02 {
            theme::mix(theme.accent_text, theme.gold, t * 0.55)
        } else {
            with_alpha(theme.text_muted, 70)
        };
        let color = with_alpha(
            base_color,
            if energy > 0.02 {
                (140.0 + energy * 115.0).min(255.0) as u8
            } else {
                90
            },
        );
        let radius = (bar_w * 0.45).clamp(1.0, 3.0) as u8;
        painter.rect_filled(bar_rect, CornerRadius::same(radius), color);
    }
}
