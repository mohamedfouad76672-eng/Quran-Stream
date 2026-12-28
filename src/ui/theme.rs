//! Palette, typography, and egui style configuration.
//!
//! Every foreground color below was chosen to clear WCAG AA (4.5:1) against
//! the surfaces it is actually drawn on, in both dark and light themes.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
    Visuals,
};

pub const TITLEBAR_HEIGHT: f32 = 42.0;
#[allow(dead_code)]
pub const SIDEBAR_WIDTH: f32 = 248.0;
#[allow(dead_code)]
pub const SIDEBAR_COLLAPSED_WIDTH: f32 = 52.0;
pub const PLAYER_HEIGHT: f32 = 94.0;
pub const CONTENT_MAX_WIDTH: f32 = 1360.0;

/// Duration of hover color/opacity transitions.
pub const HOVER_ANIMATION: f32 = 0.15;

/// Deterministic tint palette for reciter avatar badges (teal, slate blue,
/// muted plum, warm gold-brown, olive green, dusty rose).
pub const AVATAR_TINTS: [Color32; 6] = [
    Color32::from_rgb(0x2F, 0x6F, 0x62),
    Color32::from_rgb(0x3B, 0x5B, 0x8A),
    Color32::from_rgb(0x6E, 0x52, 0x8A),
    Color32::from_rgb(0x8A, 0x6B, 0x3B),
    Color32::from_rgb(0x4E, 0x6F, 0x4E),
    Color32::from_rgb(0x7A, 0x4E, 0x5A),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ThemeKind {
    Dark,
    Light,
}

#[derive(Clone)]
pub struct Theme {
    pub kind: ThemeKind,
    /// Main content canvas.
    pub canvas: Color32,
    /// Sidebar, title bar, player bar, settings sheet.
    pub panel: Color32,
    /// Inputs and slightly raised controls inside panels.
    pub field: Color32,
    /// Cards / elevated popovers.
    pub elevated: Color32,
    /// 1px hairlines.
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_text: Color32,
    pub accent_soft: Color32,
    pub emerald: Color32,
    pub emerald_soft: Color32,
    pub gold: Color32,
    #[allow(dead_code)]
    pub gold_soft: Color32,
    pub error: Color32,
    pub error_soft: Color32,
    #[allow(dead_code)]
    pub error_border: Color32,
    pub warning: Color32,
    pub hover_fill: Color32,
    pub active_fill: Color32,
    pub selected_fill: Color32,
    pub pressed_fill: Color32,
    pub track: Color32,
    pub switch_off: Color32,
    pub knob: Color32,
    pub close_hover: Color32,
    pub shadow: Color32,
    pub scrim: Color32,
    pub icon_on_accent: Color32,
    /// Decorative heart / support icon color.
    pub heart: Color32,
}

/// Reading-surface palette for one of the four Mushaf page themes.
#[derive(Clone, Copy)]
pub struct MushafPalette {
    pub background: Color32,
    pub ink: Color32,
    pub border: Color32,
    pub playing_gold: Color32,
}

impl Theme {
    /// Page palette for the Mushaf reader. Theme 0 follows the app's light /
    /// dark surface (warm cream paper in light mode, never pure white).
    pub fn mushaf_palette(&self, mushaf_theme: u8) -> MushafPalette {
        match mushaf_theme {
            // 1: Sepia paper
            1 => MushafPalette {
                background: Color32::from_rgb(0xF5, 0xEC, 0xD7),
                ink: Color32::from_rgb(0x2B, 0x21, 0x18),
                border: Color32::from_rgb(0xD8, 0xC7, 0xA8),
                playing_gold: Color32::from_rgb(0x8A, 0x5A, 0x00),
            },
            // 2: Pure black (OLED)
            2 => MushafPalette {
                background: Color32::from_rgb(0x00, 0x00, 0x00),
                ink: Color32::from_rgb(0xF2, 0xF2, 0xF2),
                border: Color32::from_rgb(0x26, 0x26, 0x26),
                playing_gold: Color32::from_rgb(0xE8, 0xB8, 0x42),
            },
            // 3: High contrast
            3 => MushafPalette {
                background: Color32::from_rgb(0xFF, 0xFF, 0xFF),
                ink: Color32::from_rgb(0x00, 0x00, 0x00),
                border: Color32::from_rgb(0x11, 0x11, 0x11),
                playing_gold: Color32::from_rgb(0x8A, 0x5A, 0x00),
            },
            // 0: Follow app theme ("Warm Mushaf Paper" in light mode).
            _ if self.is_dark() => MushafPalette {
                background: self.panel,
                ink: self.text,
                border: self.border,
                playing_gold: Color32::from_rgb(0xE8, 0xB8, 0x42),
            },
            _ => MushafPalette {
                background: Color32::from_rgb(0xFD, 0xF6, 0xE3),
                ink: Color32::from_rgb(0x2B, 0x21, 0x18),
                border: Color32::from_rgb(0xE2, 0xD3, 0xB3),
                playing_gold: Color32::from_rgb(0x8A, 0x5A, 0x00),
            },
        }
    }
}

impl Theme {
    /// "Obsidian & Emerald" — serene dark surface tuned for long recitation sessions.
    pub fn dark() -> Self {
        let white = |alpha: u8| Color32::from_rgba_unmultiplied(245, 243, 236, alpha);
        Self {
            kind: ThemeKind::Dark,
            canvas: Color32::from_rgb(0x0B, 0x0D, 0x0E),
            panel: Color32::from_rgb(0x10, 0x13, 0x14),
            field: Color32::from_rgb(0x16, 0x1A, 0x1C),
            elevated: Color32::from_rgb(0x19, 0x1E, 0x20),
            border: white(20),
            border_strong: white(36),
            text: Color32::from_rgb(0xF2, 0xF0, 0xEA),
            text_secondary: Color32::from_rgb(0xC6, 0xC4, 0xBB),
            text_muted: Color32::from_rgb(0x8D, 0x8E, 0x86),
            accent: Color32::from_rgb(0x6B, 0x6B, 0x6B), /* neutral gray */
            accent_hover: Color32::from_rgb(0x5E, 0x5E, 0x5E),
            accent_text: Color32::from_rgb(0xD8, 0xD8, 0xD8),
            accent_soft: Color32::from_rgba_unmultiplied(0x6B, 0x6B, 0x6B, 36),
            emerald: Color32::from_rgb(0x6B, 0x6B, 0x6B), /* medium gray */
            emerald_soft: Color32::from_rgba_unmultiplied(0x6B, 0x6B, 0x6B, 32),
            gold: Color32::from_rgb(0xC8, 0xC8, 0xC8),
            gold_soft: Color32::from_rgba_unmultiplied(0xC8, 0xC8, 0xC8, 28),
            error: Color32::from_rgb(0xF8, 0x71, 0x71),
            error_soft: Color32::from_rgba_unmultiplied(0xF8, 0x71, 0x71, 28),
            error_border: Color32::from_rgba_unmultiplied(0xF8, 0x71, 0x71, 96),
            warning: Color32::from_rgb(0xE8, 0xB8, 0x42),
            hover_fill: white(12),
            active_fill: white(17),
            selected_fill: white(22),
            pressed_fill: white(28),
            track: white(30),
            switch_off: white(44),
            knob: Color32::from_rgb(0xFA, 0xFC, 0xFB),
            close_hover: Color32::from_rgb(0x88, 0x88, 0x88),
            shadow: Color32::from_rgba_unmultiplied(0, 0, 0, 175),
            scrim: Color32::from_rgba_unmultiplied(0, 0, 0, 135),
            icon_on_accent: Color32::from_rgb(0xFA, 0xFC, 0xFB),
            heart: Color32::from_rgb(0xF0, 0x6A, 0x82),
        }
    }

    /// "Warm Mushaf Paper" — calm cream parchment surface for daylight reading.
    pub fn light() -> Self {
        let ink = |alpha: u8| Color32::from_rgba_unmultiplied(0x2B, 0x21, 0x18, alpha);
        Self {
            kind: ThemeKind::Light,
            canvas: Color32::from_rgb(0xF5, 0xEF, 0xE1),
            panel: Color32::from_rgb(0xFB, 0xF6, 0xEA),
            field: Color32::from_rgb(0xFF, 0xFD, 0xF6),
            elevated: Color32::from_rgb(0xFF, 0xFD, 0xF6),
            border: ink(30),
            border_strong: ink(56),
            text: Color32::from_rgb(0x2A, 0x21, 0x18),
            text_secondary: Color32::from_rgb(0x4A, 0x3F, 0x33),
            text_muted: Color32::from_rgb(0x66, 0x59, 0x49),
            accent: Color32::from_rgb(0x6B, 0x6B, 0x6B), /* neutral gray */
            accent_hover: Color32::from_rgb(0x55, 0x55, 0x55),
            accent_text: Color32::from_rgb(0x3A, 0x3A, 0x3A),
            accent_soft: Color32::from_rgba_unmultiplied(0x6B, 0x6B, 0x6B, 24),
            emerald: Color32::from_rgb(0x7A, 0x7A, 0x7A), /* medium gray */
            emerald_soft: Color32::from_rgba_unmultiplied(0x7A, 0x7A, 0x7A, 24),
            gold: Color32::from_rgb(0x5A, 0x5A, 0x5A),
            gold_soft: Color32::from_rgba_unmultiplied(0x5A, 0x5A, 0x5A, 22),
            error: Color32::from_rgb(0xB4, 0x23, 0x18),
            error_soft: Color32::from_rgba_unmultiplied(0xB4, 0x23, 0x18, 20),
            error_border: Color32::from_rgba_unmultiplied(0xB4, 0x23, 0x18, 86),
            warning: Color32::from_rgb(0x8A, 0x5A, 0x00),
            hover_fill: ink(12),
            active_fill: ink(18),
            selected_fill: ink(24),
            pressed_fill: ink(32),
            track: ink(32),
            switch_off: ink(56),
            knob: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            close_hover: Color32::from_rgb(0x88, 0x88, 0x88),
            shadow: Color32::from_rgba_unmultiplied(0x2B, 0x21, 0x18, 36),
            scrim: Color32::from_rgba_unmultiplied(0x2B, 0x21, 0x18, 86),
            icon_on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            heart: Color32::from_rgb(0xB8, 0x32, 0x4A),
        }
    }

    pub fn for_kind(kind: ThemeKind) -> Self {
        match kind {
            ThemeKind::Dark => Self::dark(),
            ThemeKind::Light => Self::light(),
        }
    }

    pub fn is_dark(&self) -> bool {
        self.kind == ThemeKind::Dark
    }

    pub fn focus_ring(&self) -> Color32 {
        self.accent
    }
}

pub fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

/// Selectable accent colors (i18n key, dark hex, light hex).
/// Every value is dark enough that `icon_on_accent` text on the fill clears
/// WCAG AA (4.5:1) in both themes.
pub const ACCENT_CHOICES: [(&str, u32, u32); 7] = [
    ("accent.gray", 0x6B6B6B, 0x5A5A5A),
    ("accent.blue", 0x2563EB, 0x1D4ED8),
    ("accent.purple", 0x7C3AED, 0x6D28D9),
    ("accent.pink", 0xBE185D, 0x9D174D),
    ("accent.amber", 0xB45309, 0x92400E),
    ("accent.green", 0x15803D, 0x166534),
    ("accent.cyan", 0x0E7490, 0x155E75),
];

pub fn rgb_hex(hex: u32) -> Color32 {
    Color32::from_rgb(
        ((hex >> 16) & 0xFF) as u8,
        ((hex >> 8) & 0xFF) as u8,
        (hex & 0xFF) as u8,
    )
}

/// Override the emerald/accent family with the chosen accent palette index.
pub fn apply_accent(theme: &mut Theme, index: u8) {
    let (_, dark_hex, light_hex) = ACCENT_CHOICES[(index as usize) % ACCENT_CHOICES.len()];
    let base = rgb_hex(if theme.is_dark() { dark_hex } else { light_hex });
    theme.accent = base;
    // Hover darkens the fill so the light `icon_on_accent` label keeps or
    // improves its WCAG AA contrast instead of washing out.
    theme.accent_hover = mix(base, Color32::BLACK, 0.14);
    theme.accent_text = if theme.is_dark() {
        mix(base, Color32::WHITE, 0.38)
    } else {
        mix(base, Color32::BLACK, 0.22)
    };
    theme.accent_soft = with_alpha(base, if theme.is_dark() { 40 } else { 26 });
    theme.emerald = theme.accent_text;
    theme.emerald_soft = theme.accent_soft;
    theme.icon_on_accent = Color32::from_rgb(0xFA, 0xFC, 0xFB);
}

/// Boost contrast for accessibility.
pub fn apply_high_contrast(theme: &mut Theme) {
    if theme.is_dark() {
        theme.canvas = Color32::from_rgb(0x05, 0x06, 0x07);
        theme.panel = Color32::from_rgb(0x0C, 0x0E, 0x10);
        theme.text = Color32::from_rgb(0xFF, 0xFF, 0xFF);
        theme.text_secondary = Color32::from_rgb(0xE6, 0xE6, 0xE6);
        theme.text_muted = Color32::from_rgb(0xC4, 0xC4, 0xC4);
        theme.border = with_alpha(Color32::WHITE, 56);
        theme.border_strong = with_alpha(Color32::WHITE, 110);
    } else {
        theme.canvas = Color32::from_rgb(0xFF, 0xFF, 0xFF);
        theme.panel = Color32::from_rgb(0xFF, 0xFF, 0xFF);
        theme.text = Color32::from_rgb(0x00, 0x00, 0x00);
        theme.text_secondary = Color32::from_rgb(0x1F, 0x1F, 0x1F);
        theme.text_muted = Color32::from_rgb(0x3D, 0x3D, 0x3D);
        theme.border = with_alpha(Color32::BLACK, 64);
        theme.border_strong = with_alpha(Color32::BLACK, 140);
    }
}

/// Uniform UI zoom used as the accessibility font-size control.
pub fn apply_zoom(ctx: &Context, level: u8) {
    let factor = match level {
        0 => 0.9,
        1 => 1.0,
        2 => 1.1,
        _ => 1.2,
    };
    ctx.set_zoom_factor(factor);
}

pub fn mix(from: Color32, to: Color32, t: f32) -> Color32 {
    from.lerp_to_gamma(to, t.clamp(0.0, 1.0))
}

// ---------------------------------------------------------------------------
// Fonts
// ---------------------------------------------------------------------------

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(Arc::from("medium")))
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(Arc::from("semibold")))
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// Regular-weight Arabic family (Thmanyah Sans Regular), used for reciter
/// names and riwayah labels coming from the catalogs.
/// Pure Amiri family for diacritic-heavy Quranic terms and word meanings.
/// Keeps every glyph in one font so `harfrust` never breaks a shaping run
/// mid-word across mismatched fallback fonts.
pub fn amiri(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(Arc::from("amiri")))
}

pub fn arabic(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(Arc::from("arabic")))
}

/// Classical Uthmani script family (Amiri). Only used as a fallback when the
/// SVG ayah artwork cannot be fetched or rendered.
pub fn quran(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(Arc::from("quran")))
}

/// UI label font for the active locale (Arabic family for RTL, proportional
/// for Latin/English text).
pub fn ui(size: f32) -> FontId {
    if crate::ui::i18n::is_rtl() {
        arabic(size)
    } else {
        font(size)
    }
}

/// Medium-weight UI font for the active locale.
pub fn ui_medium(size: f32) -> FontId {
    medium(size)
}

/// Semibold UI font for the active locale.
pub fn ui_semibold(size: f32) -> FontId {
    semibold(size)
}

pub fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    let entries: [(&str, &[u8]); 7] = [
        (
            "thmanyah-light",
            include_bytes!("../../assets/fonts/ThmanyahSans-Light.otf"),
        ),
        (
            "thmanyah-regular",
            include_bytes!("../../assets/fonts/ThmanyahSans-Regular.otf"),
        ),
        (
            "thmanyah-medium",
            include_bytes!("../../assets/fonts/ThmanyahSans-Medium.otf"),
        ),
        (
            "thmanyah-bold",
            include_bytes!("../../assets/fonts/ThmanyahSans-Bold.otf"),
        ),
        (
            "amiri",
            include_bytes!("../../assets/fonts/Amiri-Regular.ttf"),
        ),
        (
            "amiri-bold",
            include_bytes!("../../assets/fonts/Amiri-Bold.ttf"),
        ),
        (
            "kfgqpc-hafs",
            include_bytes!("../../assets/fonts/KFGQPC-Hafs-V30.ttf"),
        ),
    ];
    for (name, bytes) in entries {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    }

    let proportional = vec![
        "thmanyah-light".to_owned(),
        "thmanyah-regular".to_owned(),
        "amiri".to_owned(),
    ];
    let medium_family = vec![
        "thmanyah-medium".to_owned(),
        "thmanyah-regular".to_owned(),
        "amiri".to_owned(),
    ];
    let semibold_family = vec![
        "thmanyah-bold".to_owned(),
        "thmanyah-medium".to_owned(),
        "amiri".to_owned(),
    ];
    let monospace = vec![
        "thmanyah-regular".to_owned(),
        "thmanyah-light".to_owned(),
        "amiri".to_owned(),
    ];
    let arabic_family = vec![
        "thmanyah-regular".to_owned(),
        "thmanyah-light".to_owned(),
        "amiri".to_owned(),
    ];
    let amiri_family = vec![
        "amiri".to_owned(),
        "amiri-bold".to_owned(),
        "thmanyah-regular".to_owned(),
    ];
    let quran_family = vec![
        "kfgqpc-hafs".to_owned(),
        "amiri".to_owned(),
        "amiri-bold".to_owned(),
        "thmanyah-regular".to_owned(),
    ];

    // Replace the default families entirely so no system font ever leaks in.
    fonts.families.clear();
    fonts
        .families
        .insert(FontFamily::Proportional, proportional);
    fonts.families.insert(FontFamily::Monospace, monospace);
    fonts
        .families
        .insert(FontFamily::Name(Arc::from("medium")), medium_family);
    fonts
        .families
        .insert(FontFamily::Name(Arc::from("semibold")), semibold_family);
    fonts
        .families
        .insert(FontFamily::Name(Arc::from("arabic")), arabic_family);
    fonts
        .families
        .insert(FontFamily::Name(Arc::from("amiri")), amiri_family);
    fonts
        .families
        .insert(FontFamily::Name(Arc::from("quran")), quran_family);
    ctx.set_fonts(fonts);
}

/// Apply the palette and motion setting to egui's global style.
pub fn apply_style(ctx: &Context, theme: &Theme, reduced_motion: bool) {
    let mut visuals = if theme.is_dark() {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.panel_fill = theme.canvas;
    visuals.window_fill = theme.elevated;
    visuals.extreme_bg_color = theme.field;
    visuals.faint_bg_color = theme.hover_fill;
    visuals.override_text_color = Some(theme.text);
    visuals.hyperlink_color = theme.accent_text;
    visuals.warn_fg_color = theme.warning;
    visuals.error_fg_color = theme.error;
    visuals.window_stroke = Stroke::new(1.0, theme.border_strong);
    visuals.window_corner_radius = egui::CornerRadius::same(10);
    visuals.menu_corner_radius = egui::CornerRadius::same(10);
    visuals.selection.bg_fill = theme.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0, theme.accent);
    visuals.widgets.noninteractive.bg_fill = theme.panel;
    visuals.widgets.noninteractive.weak_bg_fill = theme.panel;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, theme.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, theme.text);
    visuals.widgets.inactive.bg_fill = theme.field;
    visuals.widgets.inactive.weak_bg_fill = theme.field;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, theme.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, theme.text_secondary);
    visuals.widgets.hovered.bg_fill = theme.active_fill;
    visuals.widgets.hovered.weak_bg_fill = theme.active_fill;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, theme.border_strong);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, theme.text);
    visuals.widgets.active.bg_fill = theme.selected_fill;
    visuals.widgets.active.weak_bg_fill = theme.selected_fill;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, theme.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, theme.text);
    visuals.widgets.open.bg_fill = theme.active_fill;
    visuals.widgets.open.weak_bg_fill = theme.active_fill;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, theme.border_strong);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, theme.text);
    ctx.set_theme(if theme.is_dark() {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
    ctx.set_visuals(visuals);

    ctx.all_styles_mut(|style| {
        style.animation_time = if reduced_motion { 0.0 } else { HOVER_ANIMATION };
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(10.0, 6.0);
        let mut scroll = egui::style::ScrollStyle::solid();
        scroll.floating = false;
        scroll.bar_width = 10.0;
        scroll.handle_min_length = 28.0;
        scroll.bar_inner_margin = 2.0;
        scroll.bar_outer_margin = 2.0;
        scroll.floating_allocated_width = 14.0;
        scroll.dormant_handle_opacity = 0.45;
        scroll.active_handle_opacity = 0.9;
        scroll.interact_handle_opacity = 1.0;
        scroll.dormant_background_opacity = 0.12;
        scroll.active_background_opacity = 0.22;
        scroll.interact_background_opacity = 0.3;
        style.spacing.scroll = scroll;
        style.interaction.tooltip_delay = 0.35;
        style.text_styles = [
            (TextStyle::Small, font(12.0)),
            (TextStyle::Body, font(14.0)),
            (TextStyle::Button, medium(14.0)),
            (TextStyle::Heading, semibold(20.0)),
            (TextStyle::Monospace, mono(12.0)),
        ]
        .into();
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WCAG 2.x relative luminance for an opaque sRGB color.
    fn luminance(color: Color32) -> f32 {
        let channel = |v: u8| {
            let s = v as f32 / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
    }

    /// Composite `overlay` (with its own alpha) over an opaque backdrop.
    fn over(backdrop: Color32, overlay: Color32) -> Color32 {
        let a = overlay.a() as f32 / 255.0;
        let blend = |f: u8, b: u8| (f as f32 * a + b as f32 * (1.0 - a)).round() as u8;
        Color32::from_rgb(
            blend(overlay.r(), backdrop.r()),
            blend(overlay.g(), backdrop.g()),
            blend(overlay.b(), backdrop.b()),
        )
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
        (hi + 0.05) / (lo + 0.05)
    }

    fn assert_aa(label: &str, fg: Color32, bg: Color32) {
        let ratio = contrast(fg, bg);
        assert!(ratio >= 4.5, "{label}: contrast {ratio:.2} < 4.5");
    }

    fn assert_ui(label: &str, fg: Color32, bg: Color32) {
        let ratio = contrast(fg, bg);
        assert!(ratio >= 3.0, "{label}: contrast {ratio:.2} < 3.0");
    }

    #[test]
    fn text_tokens_pass_wcag_aa_in_both_themes() {
        for theme in [Theme::dark(), Theme::light()] {
            let name = if theme.is_dark() { "dark" } else { "light" };
            for (surface_name, surface) in [
                ("canvas", theme.canvas),
                ("panel", theme.panel),
                ("field", theme.field),
                ("elevated", theme.elevated),
            ] {
                assert_aa(
                    &format!("{name} text on {surface_name}"),
                    theme.text,
                    surface,
                );
                assert_aa(
                    &format!("{name} text_secondary on {surface_name}"),
                    theme.text_secondary,
                    surface,
                );
                assert_aa(
                    &format!("{name} text_muted on {surface_name}"),
                    theme.text_muted,
                    surface,
                );
                assert_aa(
                    &format!("{name} accent_text on {surface_name}"),
                    theme.accent_text,
                    surface,
                );
                assert_aa(
                    &format!("{name} error on {surface_name}"),
                    theme.error,
                    surface,
                );
                assert_aa(
                    &format!("{name} warning on {surface_name}"),
                    theme.warning,
                    surface,
                );
                assert_aa(
                    &format!("{name} heart on {surface_name}"),
                    theme.heart,
                    surface,
                );
                assert_ui(
                    &format!("{name} accent indicator on {surface_name}"),
                    theme.accent,
                    surface,
                );
            }
            // Accent buttons / badges: text and icons on the accent fill.
            assert_aa(
                &format!("{name} icon_on_accent on accent"),
                theme.icon_on_accent,
                theme.accent,
            );
            assert_aa(
                &format!("{name} icon_on_accent on accent_hover"),
                theme.icon_on_accent,
                theme.accent_hover,
            );
            // Selected pills / soft fills must keep readable accent text.
            let soft_on_panel = over(theme.panel, theme.accent_soft);
            assert_aa(
                &format!("{name} accent_text on accent_soft/panel"),
                theme.accent_text,
                soft_on_panel,
            );
            let selected_on_panel = over(theme.panel, theme.selected_fill);
            assert_aa(
                &format!("{name} text on selected_fill/panel"),
                theme.text,
                selected_on_panel,
            );
        }
    }

    #[test]
    fn every_accent_choice_keeps_text_readable() {
        for (key, _, _) in ACCENT_CHOICES {
            for mut theme in [Theme::dark(), Theme::light()] {
                let index = ACCENT_CHOICES
                    .iter()
                    .position(|(k, _, _)| *k == key)
                    .unwrap() as u8;
                apply_accent(&mut theme, index);
                assert_aa(
                    &format!("{key} dark/light icon_on_accent on accent"),
                    theme.icon_on_accent,
                    theme.accent,
                );
                assert_aa(
                    &format!("{key} accent_text on panel"),
                    theme.accent_text,
                    theme.panel,
                );
            }
        }
    }

    #[test]
    fn mushaf_palettes_meet_contrast() {
        let light = Theme::light();
        for (kind, palette) in (0..=3).map(|kind| (kind, light.mushaf_palette(kind))) {
            assert_aa(
                &format!("mushaf palette {kind} ink on paper"),
                palette.ink,
                palette.background,
            );
            assert_ui(
                &format!("mushaf palette {kind} playing gold on paper"),
                palette.playing_gold,
                palette.background,
            );
        }
        // Default light mushaf paper is warm cream, not pure white.
        let paper = light.mushaf_palette(0).background;
        assert_ne!(paper, Color32::WHITE);
        assert!(paper.r() > paper.b(), "paper should be warm (R > B)");
        assert!(!light.is_dark());
    }
}
