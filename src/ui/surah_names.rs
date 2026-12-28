//! Surah name calligraphy drawn from bundled SVG glyphs.
//!
//! The 114 name SVGs come from the open-source surah-name-glyphs
//! collection (github.com/gyenabubakar/surah-name-glyphs). Each glyph is
//! registered with egui as a tintable monochrome SVG glyph, so names follow
//! the theme color and scale crisply at any size.

use eframe::egui::{Color32, Context, FontId, Painter, Pos2, Rect, Vec2};
use egui_extras::SvgGlyph;

macro_rules! surah_table {
    ($($n:literal),* $(,)?) => {
        const NAMES: &[&[u8]] = &[
            $( include_bytes!(concat!("../../assets/surahs/", stringify!($n), ".svg")), )*
        ];
    };
}

surah_table!(
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
    27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47, 48, 49, 50,
    51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74,
    75, 76, 77, 78, 79, 80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95, 96, 97, 98,
    99, 100, 101, 102, 103, 104, 105, 106, 107, 108, 109, 110, 111, 112, 113, 114
);

const FIRST_CLUSTER: u32 = 0xE200;
const FALLBACK_CLUSTER: char = '\u{E1FF}';
/// Baseline offset (in em) that visually centers the glyph box, matching icons.
const BASELINE_OFFSET: f32 = -0.14;

fn cluster_for(surah: u8) -> char {
    if !(1..=114).contains(&surah) {
        return FALLBACK_CLUSTER;
    }
    char::from_u32(FIRST_CLUSTER + (surah as u32 - 1)).unwrap_or(FALLBACK_CLUSTER)
}

/// Register every surah-name SVG with the egui context. Call once at startup.
pub fn init(ctx: &Context) {
    for (index, bytes) in NAMES.iter().enumerate() {
        let surah = (index + 1) as u8;
        let Some(cluster) = char::from_u32(FIRST_CLUSTER + index as u32) else {
            continue;
        };
        match SvgGlyph::from_bytes(bytes) {
            Ok(glyph) => ctx.add_glyph_rasterizer(
                glyph
                    .with_height(1.0)
                    .with_baseline_offset(BASELINE_OFFSET)
                    .into_rasterizer(cluster.to_string()),
            ),
            Err(error) => log::warn!("could not register surah name {surah}: {error}"),
        }
    }
}

fn galley(
    painter: &Painter,
    surah: u8,
    height: f32,
    color: Color32,
) -> std::sync::Arc<eframe::egui::Galley> {
    painter.layout_no_wrap(
        cluster_for(surah).to_string(),
        FontId::proportional(height),
        color,
    )
}

/// Size of the painted surah name when drawn with the given height.
pub fn measure(painter: &Painter, surah: u8, height: f32) -> Vec2 {
    galley(painter, surah, height, Color32::WHITE).size()
}

/// Draw the surah name centered on center. Returns the painted rectangle.
pub fn paint_centered(
    painter: &Painter,
    center: Pos2,
    surah: u8,
    height: f32,
    color: Color32,
) -> Rect {
    let galley = galley(painter, surah, height, color);
    let size = galley.size();
    let offset = galley.rect.center() - Pos2::ZERO;
    painter.galley(center - offset, galley, color);
    Rect::from_center_size(center, size)
}

/// Draw the surah name with its right edge at right and centered vertically on center_y.
#[allow(dead_code)]
pub fn paint_right(
    painter: &Painter,
    right: f32,
    center_y: f32,
    surah: u8,
    height: f32,
    color: Color32,
) -> Rect {
    let width = measure(painter, surah, height).x;
    paint_centered(
        painter,
        Pos2::new(right - width * 0.5, center_y),
        surah,
        height,
        color,
    )
}

/// Draw the surah name with its left edge at left and centered vertically on center_y.
#[allow(dead_code)]
pub fn paint_left(
    painter: &Painter,
    left: f32,
    center_y: f32,
    surah: u8,
    height: f32,
    color: Color32,
) -> Rect {
    let width = measure(painter, surah, height).x;
    paint_centered(
        painter,
        Pos2::new(left + width * 0.5, center_y),
        surah,
        height,
        color,
    )
}
