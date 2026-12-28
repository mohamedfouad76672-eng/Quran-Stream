//! In-app rendering of the rounded app logo texture (same bytes as the window icon).

use std::sync::OnceLock;

use eframe::egui::{
    self, Color32, ColorImage, Context, Painter, Pos2, Rect, TextureHandle, TextureOptions, Ui,
    Vec2,
};

static LOGO: OnceLock<TextureHandle> = OnceLock::new();
const LOGO_BYTES: &[u8] = include_bytes!("../../assets/icon_256.rgba");

pub fn init(ctx: &Context) {
    let _ = LOGO.get_or_init(|| {
        let image = ColorImage::from_rgba_unmultiplied([256, 256], LOGO_BYTES);
        ctx.load_texture("app-logo", image, TextureOptions::LINEAR)
    });
}

pub fn paint(painter: &Painter, rect: Rect) {
    if let Some(tex) = LOGO.get() {
        let uv = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0));
        painter.image(tex.id(), rect, uv, Color32::WHITE);
    }
}

pub fn show(ui: &mut Ui, size: f32) -> Rect {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        paint(ui.painter(), rect);
    }
    rect
}
