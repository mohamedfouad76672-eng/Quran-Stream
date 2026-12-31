//! Lucide SVG icons registered as egui glyph rasterizers.
//!
//! Each icon is rasterized from its bundled SVG and tinted with the text color
//! of the `Painter::text` call that draws it, so one glyph works in both themes.

use std::collections::HashMap;
use std::sync::OnceLock;

use eframe::egui::{Color32, Context, FontId, Painter, Pos2};
use egui_extras::SvgGlyph;

macro_rules! icon_table {
    ($( $name:literal => $file:literal ),* $(,)?) => {
        const ICONS: &[(&str, &[u8])] = &[
            $( ($name, include_bytes!(concat!("../../assets/icons/", $file))), )*
        ];
    };
}

icon_table! {
    "arrow-left" => "arrow-left.svg",
    "arrow-right" => "arrow-right.svg",
    "audio-lines" => "audio-lines.svg",
    "bell" => "bell.svg",
    "book-open" => "book-open.svg",
    "bookmark" => "bookmark.svg",
    "bookmark-fill" => "bookmark-fill.svg",
    "circle-check" => "circle-check.svg",
    "captions" => "captions.svg",
    "cast" => "cast.svg",
    "check" => "check.svg",
    "chevron-up" => "chevron-up.svg",
    "download" => "download.svg",
    "fast-forward" => "fast-forward.svg",
    "filter" => "filter.svg",
    "rewind" => "rewind.svg",
    "globe" => "globe.svg",
    "grip-vertical" => "grip-vertical.svg",
    "list-plus" => "list-plus.svg",
    "share-2" => "share-2.svg",
    "shuffle" => "shuffle.svg",
    "star" => "star.svg",
    "star-fill" => "star-fill.svg",
    "user" => "user.svg",
    "chevron-down" => "chevron-down.svg",
    "chevron-left" => "chevron-left.svg",
    "chevron-right" => "chevron-right.svg",
    "circle-alert" => "circle-alert.svg",
    "circle-pause" => "circle-pause.svg",
    "circle-play" => "circle-play.svg",
    "circle-x" => "circle-x.svg",
    "clock" => "clock.svg",
    "cloud-off" => "cloud-off.svg",
    "copy" => "copy.svg",
    "dot" => "dot.svg",
    "external-link" => "external-link.svg",
    "folder" => "folder.svg",
    "folder-open" => "folder-open.svg",
    "hard-drive" => "hard-drive.svg",
    "hard-drive-download" => "hard-drive-download.svg",
    "heart" => "heart.svg",
    "heart-fill" => "heart-fill.svg",
    "info" => "info.svg",
    "library" => "library.svg",
    "list-music" => "list-music.svg",
    "list-restart" => "list-restart.svg",
    "loader-circle" => "loader-circle.svg",
    "maximize-2" => "maximize-2.svg",
    "menu" => "menu.svg",
    "minimize-2" => "minimize-2.svg",
    "minus" => "minus.svg",
    "moon" => "moon.svg",
    "panel-left-close" => "panel-left-close.svg",
    "panel-left-open" => "panel-left-open.svg",
    "panel-left" => "panel-left.svg",
    "panel-right-close" => "panel-right-close.svg",
    "panel-right-open" => "panel-right-open.svg",
    "pause" => "pause.svg",
    "pencil" => "pencil.svg",
    "play" => "play.svg",
    "plus" => "plus.svg",
    "radio" => "radio.svg",
    "refresh-cw" => "refresh-cw.svg",
    "repeat" => "repeat.svg",
    "repeat-1" => "repeat-1.svg",
    "rotate-ccw" => "rotate-ccw.svg",
    "search" => "search.svg",
    "settings" => "settings.svg",
    "skip-back" => "skip-back.svg",
    "skip-forward" => "skip-forward.svg",
    "skip-next-rtl" => "skip-next-rtl.svg",
    "skip-prev-rtl" => "skip-prev-rtl.svg",
    "sliders-horizontal" => "sliders-horizontal.svg",
    "square" => "square.svg",
    "sun" => "sun.svg",
    "trash-2" => "trash-2.svg",
    "triangle-alert" => "triangle-alert.svg",
    "volume-1" => "volume-1.svg",
    "volume-2" => "volume-2.svg",
    "volume-off" => "volume-off.svg",
    "volume-x" => "volume-x.svg",
    "wifi-off" => "wifi-off.svg",
    "x" => "x.svg",
}

const FIRST_CLUSTER: u32 = 0xE100;
const FALLBACK_CLUSTER: char = '\u{E0FF}';

fn registry() -> &'static HashMap<&'static str, char> {
    static REGISTRY: OnceLock<HashMap<&'static str, char>> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        ICONS
            .iter()
            .enumerate()
            .filter_map(|(index, (name, _))| {
                let cluster = char::from_u32(FIRST_CLUSTER + index as u32)?;
                Some((*name, cluster))
            })
            .collect()
    })
}

/// Register every bundled icon with the egui context. Call once at startup.
pub fn init(ctx: &Context) {
    for (index, (name, bytes)) in ICONS.iter().enumerate() {
        let Some(cluster) = char::from_u32(FIRST_CLUSTER + index as u32) else {
            continue;
        };
        match SvgGlyph::from_bytes(bytes) {
            Ok(glyph) => ctx.add_glyph_rasterizer(
                glyph
                    .with_height(1.0)
                    .with_baseline_offset(-0.14)
                    .with_advance(1.0)
                    .into_rasterizer(cluster.to_string()),
            ),
            Err(error) => log::warn!("could not register icon '{name}': {error}"),
        }
    }
}

/// Resolve a logical directional icon name for the active locale. Icons in
/// the code base are authored for the Arabic (RTL) layout; in English (LTR)
/// the horizontal direction is mirrored.
pub fn dir(name: &str) -> &str {
    let rtl = crate::ui::i18n::is_rtl();
    match name {
        "panel-end-close" => {
            if rtl {
                "panel-right-close"
            } else {
                "panel-left-close"
            }
        }
        "panel-end-open" => {
            if rtl {
                "panel-right-open"
            } else {
                "panel-left-open"
            }
        }
        "panel-end" => {
            if rtl {
                "panel-right"
            } else {
                "panel-left"
            }
        }
        _ if rtl => name,
        "skip-next-rtl" => "skip-forward",
        "skip-prev-rtl" => "skip-back",
        "chevron-left" => "chevron-right",
        "chevron-right" => "chevron-left",
        "arrow-left" => "arrow-right",
        "arrow-right" => "arrow-left",
        other => other,
    }
}

/// The private-use cluster that draws `name`, or the fallback if unknown.
pub fn glyph(name: &str) -> char {
    let name = dir(name);
    registry().get(name).copied().unwrap_or(FALLBACK_CLUSTER)
}

/// Filled counterpart used for active toggle states (outline → filled).
pub fn filled_name(name: &str) -> Option<&'static str> {
    match name {
        "heart" => Some("heart-fill"),
        "star" => Some("star-fill"),
        "bookmark" => Some("bookmark-fill"),
        "download" => Some("circle-check"),
        _ => None,
    }
}

/// Glyph for an icon in its active (filled) or inactive (outline) state.
pub fn state_glyph(name: &str, active: bool) -> char {
    if active && let Some(filled) = filled_name(name) {
        return glyph(filled);
    }
    glyph(name)
}

/// Draw an icon dead-centered on `center` at `size` logical pixels.
pub fn paint(painter: &Painter, center: Pos2, name: &str, size: f32, color: Color32) {
    paint_glyph(painter, center, glyph(name), size, color);
}

/// Draw an icon using its filled variant when `active` is true.
pub fn paint_state(
    painter: &Painter,
    center: Pos2,
    name: &str,
    size: f32,
    color: Color32,
    active: bool,
) {
    paint_glyph(painter, center, state_glyph(name, active), size, color);
}

/// Draw an already-resolved glyph cluster.
pub fn paint_glyph(painter: &Painter, center: Pos2, ch: char, size: f32, color: Color32) {
    let galley = painter.layout_no_wrap(ch.to_string(), FontId::proportional(size), color);
    // Align using the rendered glyph's actual ink center so icons sit accurately
    // inside round buttons regardless of DM Sans's ascent/descent metrics.
    let offset = galley.rect.center() - Pos2::ZERO;
    painter.galley(center - offset, galley, color);
}

/// Draw an icon with lightweight procedural 60fps animations (spin, bob, pulse).
/// Falls back to a static icon when `reduced_motion` is enabled.
#[allow(dead_code)]
pub fn paint_animated(
    painter: &Painter,
    center: Pos2,
    name: &str,
    size: f32,
    color: Color32,
    active: bool,
    time_s: f64,
    reduced_motion: bool,
) {
    if reduced_motion || !active {
        paint_state(painter, center, name, size, color, active);
        return;
    }
    let t = time_s as f32;
    match name {
        "download" | "hard-drive-download" => {
            // Smooth falling-and-fading download arrow loop (always uses arrow glyph, never checkmark).
            let phase = (t * 1.35).fract();
            let y_off = -4.8 + phase * 9.6;
            let alpha_f = if phase < 0.24 {
                phase / 0.24
            } else if phase > 0.72 {
                (1.0 - phase) / 0.28
            } else {
                1.0
            };
            let a = ((color.a() as f32) * alpha_f.clamp(0.0, 1.0)).round() as u8;
            let draw_color = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a);
            paint(
                painter,
                Pos2::new(center.x, center.y + y_off),
                name,
                size,
                draw_color,
            );
            return;
        }
        "heart" => {
            let pulse = 1.0 + ((t * 3.8).sin().max(0.0) * 0.12);
            paint_state(painter, center, name, size * pulse, color, active);
            return;
        }
        "bell" => {
            let sway = (t * 6.0).sin() * 1.3;
            paint_state(
                painter,
                Pos2::new(center.x + sway, center.y),
                name,
                size,
                color,
                active,
            );
            return;
        }
        _ => {
            paint_state(painter, center, name, size, color, active);
        }
    }
}

/// Draw a circular progress ring around `center` (used on active download buttons).
pub fn paint_progress_ring(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    progress: f32,
    track_color: Color32,
    arc_color: Color32,
    stroke_width: f32,
) {
    use eframe::egui::Stroke;
    painter.circle_stroke(center, radius, Stroke::new(stroke_width, track_color));
    let frac = progress.clamp(0.0, 1.0);
    if frac <= 0.005 {
        return;
    }
    let steps = (36.0 * frac).ceil().max(4.0) as usize;
    let start_angle = -std::f32::consts::FRAC_PI_2;
    let total_angle = std::f32::consts::TAU * frac;
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let a = start_angle + total_angle * (i as f32 / steps as f32);
        pts.push(Pos2::new(
            center.x + a.cos() * radius,
            center.y + a.sin() * radius,
        ));
    }
    painter.add(eframe::egui::Shape::line(
        pts,
        Stroke::new(stroke_width, arc_color),
    ));
}
