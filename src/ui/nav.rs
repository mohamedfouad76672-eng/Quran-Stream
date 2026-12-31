//! Bottom navigation bar: clean six-tab bar with a smooth sliding indicator.

use eframe::egui::{Align2, CornerRadius, Panel, Rect, Sense, Ui, pos2, vec2};

use crate::app::{App, Tab};
use crate::ui::theme;
use crate::ui::{i18n, icons};

const NAV_HEIGHT: f32 = 58.0;

const TABS: [(Tab, &str, &str); 6] = [
    (Tab::Listen, "nav.listen", "audio-lines"),
    (Tab::Mushaf, "nav.mushaf", "book-open"),
    (Tab::Favorites, "nav.favorites", "heart"),
    (Tab::Playlists, "nav.playlists", "list-music"),
    (Tab::History, "nav.history", "clock"),
    (Tab::Downloads, "nav.downloads", "hard-drive-download"),
];

pub fn show(app: &mut App, ui: &mut Ui) {
    let theme = app.theme.clone();
    let reduced = app.settings.reduced_motion;
    let current = app.tab;

    Panel::bottom("bottom-nav")
        .exact_size(NAV_HEIGHT)
        .frame(
            eframe::egui::Frame::new()
                .fill(theme.panel)
                .inner_margin(0.0),
        )
        .show_separator_line(false)
        .show(ui, |ui| {
            let rect = ui.max_rect();
            if rect.width() < 40.0 {
                return;
            }
            let painter = ui.painter().clone();
            // Subtle top divider
            painter.rect_filled(
                Rect::from_min_size(rect.left_top(), vec2(rect.width(), 1.0)),
                0.0,
                theme::with_alpha(theme.border, 160),
            );
            let seg_w = rect.width() / TABS.len() as f32;
            let rtl = i18n::is_rtl();

            // Smooth sliding active tab index
            let target_idx = TABS.iter().position(|(t, _, _)| *t == current).unwrap_or(0) as f32;
            let anim_id = ui.scope_id().with("bottom-nav-active-idx");
            let anim_time = if reduced { 0.0 } else { 0.22 };
            let cur_idx = ui
                .ctx()
                .animate_value_with_time(anim_id, target_idx, anim_time);

            let active_x = if rtl {
                rect.right() - seg_w * (cur_idx + 1.0)
            } else {
                rect.left() + seg_w * cur_idx
            };
            let active_seg =
                Rect::from_min_size(pos2(active_x, rect.top()), vec2(seg_w, rect.height()));
            let pill_w = (seg_w - 20.0).clamp(42.0, 128.0);
            let active_pill = Rect::from_center_size(active_seg.center(), vec2(pill_w, 44.0));
            painter.rect_filled(
                active_pill,
                CornerRadius::same(12),
                theme::with_alpha(theme.accent, 26),
            );
            let bar_w = (pill_w * 0.44).clamp(24.0, 46.0);
            painter.rect_filled(
                Rect::from_center_size(
                    pos2(active_seg.center().x, rect.top() + 1.5),
                    vec2(bar_w, 2.5),
                ),
                CornerRadius::same(2),
                theme.accent,
            );

            for (i, (tab, label_key, icon)) in TABS.iter().enumerate() {
                let seg_x = if rtl {
                    rect.right() - seg_w * (i as f32 + 1.0)
                } else {
                    rect.left() + seg_w * i as f32
                };
                let seg = Rect::from_min_size(pos2(seg_x, rect.top()), vec2(seg_w, rect.height()));
                let id = ui.scope_id().with(("bottom-nav-tab", i));
                let resp = ui.interact(seg, id, Sense::click());
                let active = current == *tab;
                let hovered = resp.hovered();

                if !active && hovered {
                    let hover_pill = Rect::from_center_size(seg.center(), vec2(pill_w, 44.0));
                    painter.rect_filled(
                        hover_pill,
                        CornerRadius::same(12),
                        theme::with_alpha(theme.text, 10),
                    );
                }

                let color = if active {
                    theme.accent_text
                } else if hovered {
                    theme.text
                } else {
                    theme.text_muted
                };

                icons::paint_state(
                    &painter,
                    seg.center() - vec2(0.0, 9.0),
                    icon,
                    19.0,
                    color,
                    active,
                );
                let font = if active {
                    theme::ui_semibold(11.0)
                } else {
                    theme::ui(11.0)
                };
                painter.text(
                    seg.center() + vec2(0.0, 14.0),
                    Align2::CENTER_CENTER,
                    i18n::t(label_key),
                    font,
                    color,
                );
                if resp.clicked() {
                    app.set_tab(*tab);
                }
            }
        });
}
