//! Bottom-tab main content: Listen, Favorites, Playlists, History, Downloads.
//! (The `Mushaf` tab is routed to [`crate::ui::mushaf_view`].)
//!
//! All rows are painted manually (RTL, right-aligned text on the right and
//! compact tool clusters on the left) so the content adapts to any width.

use std::time::{Duration, Instant};

use eframe::egui::scroll_area::ScrollBarVisibility;
use eframe::egui::{
    Align, Align2, CentralPanel, Color32, Context, CornerRadius, CursorIcon, Frame, Id, Layout,
    Margin, Rect, Response, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui,
    UiBuilder, pos2, vec2,
};

use crate::api::Reciter;
use crate::app::{
    App, DownloadStatus, FavSub, HistoryEntry, ListenSub, Playlist, SEARCH_FIELD_ID, Tab, TrackRef,
    format_bytes, source_index,
};
use crate::cache::unix_now;
use crate::data::{SURAH_COUNT, surah_meta};
use crate::ui::theme::{self, CONTENT_MAX_WIDTH, Theme, with_alpha};
use crate::ui::{arabic, format_time, i18n, icons, num, num_ltr, widgets};

const CARD_RADIUS: u8 = 12;

/// Horizontal layout that mirrors a fixed Arabic-authored row in English:
/// RTL keeps the original left-to-right arrangement, LTR reverses it.
fn authored_row() -> Layout {
    if i18n::is_rtl() {
        Layout::left_to_right(Align::Center)
    } else {
        Layout::right_to_left(Align::Center)
    }
}

fn start_edge(rect: Rect, rtl: bool) -> f32 {
    if rtl { rect.right() } else { rect.left() }
}

fn end_edge(rect: Rect, rtl: bool) -> f32 {
    if rtl { rect.left() } else { rect.right() }
}

fn from_start(rect: Rect, rtl: bool, distance: f32) -> f32 {
    start_edge(rect, rtl) + if rtl { -distance } else { distance }
}

fn from_end(rect: Rect, rtl: bool, distance: f32) -> f32 {
    end_edge(rect, rtl) + if rtl { distance } else { -distance }
}

fn start_align(rtl: bool) -> Align2 {
    if rtl {
        Align2::RIGHT_CENTER
    } else {
        Align2::LEFT_CENTER
    }
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

pub fn show(app: &mut App, ui: &mut Ui) {
    if app.tab == Tab::Mushaf {
        crate::ui::mushaf_view::show(app, ui);
        return;
    }
    let theme = app.theme.clone();
    let reduced = app.settings.reduced_motion;
    let anim = content_anim_progress(app, reduced);
    CentralPanel::default()
        .frame(Frame::new().fill(theme.canvas).inner_margin(0.0))
        .show(ui, |ui| {
            let full = ui.max_rect();
            let available = full.width();
            let width = (available - 56.0).clamp(280.0, CONTENT_MAX_WIDTH);
            let pad = ((available - width) * 0.5).max(14.0);
            let tab = app.tab;
            let mut scroll = ScrollArea::vertical()
                .id_salt(("tabs-scroll", tab))
                .auto_shrink([false, false]);
            if let Some(offset) = app.pending_scroll_restore.take() {
                scroll = scroll.vertical_scroll_offset(offset);
            }
            let scroll_out = scroll.show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(pad);
                    ui.allocate_ui_with_layout(
                        vec2(width, 0.0),
                        Layout::top_down(widgets::dir_align()),
                        |ui| {
                            ui.set_width(width);
                            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                            ui.add_space(16.0);
                            if app.pending_session_prompt.is_some() {
                                Frame::new()
                                    .fill(theme.elevated)
                                    .stroke(Stroke::new(1.0, theme.accent))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(Margin::symmetric(12, 10))
                                    .show(ui, |ui| {
                                        ui.with_layout(
                                            widgets::dir_row_layout(Align::Center),
                                            |ui| {
                                                ui.spacing_mut().item_spacing.x = 10.0;
                                                ui.label(
                                                    RichText::new(i18n::t("session.prompt_title"))
                                                        .font(theme::ui_semibold(12.5))
                                                        .color(theme.text),
                                                );
                                                ui.label(
                                                    RichText::new(i18n::t("session.prompt_desc"))
                                                        .font(theme::ui(11.5))
                                                        .color(theme.text_muted),
                                                );
                                                if widgets::Btn::label(i18n::t("session.resume"))
                                                    .accent()
                                                    .height(28.0)
                                                    .font_size(11.5)
                                                    .show(ui, &theme, reduced)
                                                    .clicked()
                                                {
                                                    app.resume_expired_session();
                                                }
                                                if widgets::Btn::label(i18n::t(
                                                    "session.fresh_start",
                                                ))
                                                .ghost()
                                                .height(28.0)
                                                .font_size(11.5)
                                                .show(ui, &theme, reduced)
                                                .clicked()
                                                {
                                                    app.discard_expired_session();
                                                }
                                            },
                                        );
                                    });
                                ui.add_space(12.0);
                            }
                            top_bar(app, ui, &theme, width);
                            ui.add_space(10.0);
                            if tab == Tab::Listen {
                                filters_bar(app, ui, &theme, width);
                                ui.add_space(14.0);
                            } else {
                                ui.add_space(4.0);
                            }
                            // Subtle fade + slide for tab / sub-tab / filter switches.
                            if anim < 1.0 {
                                ui.add_space((1.0 - anim) * 8.0);
                            }
                            ui.scope(|ui| {
                                if anim < 1.0 {
                                    ui.set_opacity(0.25 + 0.75 * anim);
                                }
                                match tab {
                                    Tab::Listen => listen_tab(app, ui, &theme, reduced, width),
                                    // The Mushaf tab is routed above before this panel is built.
                                    Tab::Mushaf => {}
                                    Tab::Favorites => {
                                        favorites_tab(app, ui, &theme, reduced, width)
                                    }
                                    Tab::Playlists => {
                                        playlists_tab(app, ui, &theme, reduced, width)
                                    }
                                    Tab::History => history_tab(app, ui, &theme, reduced, width),
                                    Tab::Downloads => {
                                        downloads_tab(app, ui, &theme, reduced, width)
                                    }
                                }
                            });
                            ui.add_space(60.0);
                        },
                    );
                });
            });
            app.session_scroll_offset = scroll_out.state.clamped_offset().y;
        });
}

/// Eased 0→1 progress of the current content switch (1.0 when idle or with
/// reduced motion). Also schedules repaints until the animation completes.
fn content_anim_progress(app: &App, reduced: bool) -> f32 {
    if reduced {
        return 1.0;
    }
    let Some(started) = app.content_anim else {
        return 1.0;
    };
    let elapsed = started.elapsed().as_secs_f32();
    let duration = 0.22;
    if elapsed >= duration {
        return 1.0;
    }
    app.ctx
        .request_repaint_after(Duration::from_secs_f32(duration - elapsed));
    let p = (elapsed / duration).clamp(0.0, 1.0);
    1.0 - (1.0 - p).powi(3)
}

/// Overlays rendered above everything else (toast, add-to-playlist sheet).
pub fn show_overlays(app: &mut App, ctx: &Context) {
    toast(app, ctx);
    if app.add_to_playlist_key.is_some() {
        add_to_playlist_modal(app, ctx);
    }
}

// ---------------------------------------------------------------------------
// Background visualizer (dotted pattern reacting to live audio)
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct VizState {
    smooth_rms: f32,
    prev_rms: f32,
    smooth_bands: [f32; 24],
    /// `(birth_time_sec, strength)`
    beat_rings: Vec<(f32, f32)>,
    last_beat_time: f32,
}

impl Default for VizState {
    fn default() -> Self {
        Self {
            smooth_rms: 0.0,
            prev_rms: 0.0,
            smooth_bands: [0.0; 24],
            beat_rings: Vec::new(),
            last_beat_time: -10.0,
        }
    }
}

fn blend_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let inv = 1.0 - t;
    Color32::from_rgba_unmultiplied(
        (a.r() as f32 * inv + b.r() as f32 * t) as u8,
        (a.g() as f32 * inv + b.g() as f32 * t) as u8,
        (a.b() as f32 * inv + b.b() as f32 * t) as u8,
        255,
    )
}

fn harmonic_color(theme: &Theme, band_frac: f32) -> Color32 {
    // Low frequencies -> warm gold, mid (voice) -> accent, high -> emerald.
    let f = band_frac.clamp(0.0, 1.0);
    if f < 0.5 {
        blend_color(theme.gold, theme.accent_text, f * 2.0)
    } else {
        blend_color(theme.accent_text, theme.emerald, (f - 0.5) * 2.0)
    }
}

#[inline]
fn mesh_diamond(mesh: &mut eframe::egui::Mesh, pos: eframe::egui::Pos2, r: f32, color: Color32) {
    let base = mesh.vertices.len() as u32;
    let ry = r * 1.25;
    let rx = r * 1.05;
    mesh.colored_vertex(pos2(pos.x, pos.y - ry), color);
    mesh.colored_vertex(pos2(pos.x + rx, pos.y), color);
    mesh.colored_vertex(pos2(pos.x, pos.y + ry), color);
    mesh.colored_vertex(pos2(pos.x - rx, pos.y), color);
    mesh.add_triangle(base, base + 1, base + 2);
    mesh.add_triangle(base, base + 2, base + 3);
}

#[inline]
fn mesh_circle(mesh: &mut eframe::egui::Mesh, pos: eframe::egui::Pos2, r: f32, color: Color32) {
    // Fast 8-segment polygon fan inside a single shared GPU mesh (zero per-dot allocations).
    const COS: [f32; 8] = [
        1.0,
        0.707_106_77,
        0.0,
        -0.707_106_77,
        -1.0,
        -0.707_106_77,
        0.0,
        0.707_106_77,
    ];
    const SIN: [f32; 8] = [
        0.0,
        0.707_106_77,
        1.0,
        0.707_106_77,
        0.0,
        -0.707_106_77,
        -1.0,
        -0.707_106_77,
    ];
    let center = mesh.vertices.len() as u32;
    mesh.colored_vertex(pos, color);
    for i in 0..8 {
        mesh.colored_vertex(pos2(pos.x + COS[i] * r, pos.y + SIN[i] * r), color);
    }
    for i in 0..8u32 {
        mesh.add_triangle(center, center + 1 + i, center + 1 + ((i + 1) & 7));
    }
}

fn paint_backdrop(app: &App, ui: &Ui, theme: &Theme, rect: Rect) {
    if !app.settings.visualizer_enabled {
        return;
    }
    let reduced = app.settings.reduced_motion;
    let style = app.settings.visualizer_style;
    let diamond = app.settings.visualizer_shape == 1;
    let intensity = app.settings.visualizer_intensity.clamp(0.2, 2.0);
    let density = app.settings.visualizer_density.clamp(0.6, 1.6);
    let speed = app.settings.visualizer_speed.clamp(0.3, 2.0);
    let show_glow = app.settings.visualizer_glow;
    let show_ripple = app.settings.visualizer_ripple && !reduced;
    let show_links = app.settings.visualizer_links && !reduced;
    let show_rings = app.settings.visualizer_beat_rings && !reduced;
    let show_vignette = app.settings.visualizer_vignette;
    let show_parallax = app.settings.visualizer_parallax && !reduced;

    let active = app.play_state.is_playing();
    let snap = app.player.visualizer_snapshot(active);
    let now = if reduced {
        0.0
    } else {
        ui.input(|i| i.time) as f32
    };
    let t = now * speed;

    // -----------------------------------------------------------------------
    // Peak Decay / Afterglow + Beat Ring detection stored in egui temp state
    // -----------------------------------------------------------------------
    let state_id = Id::unique("backdrop-viz-state");
    let mut state: VizState = ui.ctx().data(|d| d.get_temp(state_id).unwrap_or_default());

    let raw_rms = snap.rms.clamp(0.0, 1.0);
    let rms_rate = if raw_rms > state.smooth_rms {
        0.42
    } else {
        0.09
    };
    state.smooth_rms += (raw_rms - state.smooth_rms) * rms_rate;

    for i in 0..state.smooth_bands.len() {
        let raw_b = snap.bands.get(i).copied().unwrap_or(0.0).clamp(0.0, 1.0);
        let rate = if raw_b > state.smooth_bands[i] {
            0.46
        } else {
            0.11
        };
        state.smooth_bands[i] += (raw_b - state.smooth_bands[i]) * rate;
    }

    if active
        && show_rings
        && raw_rms > state.prev_rms + 0.042
        && raw_rms > 0.09
        && (now - state.last_beat_time) > 0.36
    {
        let strength = ((raw_rms - state.prev_rms) * 3.5 + raw_rms * 0.6).clamp(0.35, 1.0);
        state.beat_rings.push((now, strength));
        if state.beat_rings.len() > 4 {
            state.beat_rings.remove(0);
        }
        state.last_beat_time = now;
    }
    state.prev_rms = raw_rms;
    state.beat_rings.retain(|&(birth, _)| (now - birth) < 2.4);

    let rms = state.smooth_rms;
    let bands = state.smooth_bands;
    let rings = if state.beat_rings.is_empty() {
        Vec::new()
    } else {
        state.beat_rings.clone()
    };
    ui.ctx().data_mut(|d| d.insert_temp(state_id, state));

    let painter = ui.painter_at(rect);
    let center = rect.center();
    let max_dist = (rect.width().hypot(rect.height()) * 0.5).max(1.0);
    let n = bands.len();

    // Pointer parallax vector (normalized -1..1)
    let parallax_vec = if show_parallax {
        ui.input(|i| i.pointer.hover_pos())
            .map(|p| {
                let px = ((p.x - center.x) / (rect.width() * 0.5).max(1.0)).clamp(-1.0, 1.0);
                let py = ((p.y - center.y) / (rect.height() * 0.5).max(1.0)).clamp(-1.0, 1.0);
                vec2(-px * 12.0, -py * 12.0)
            })
            .unwrap_or(vec2(0.0, 0.0))
    } else {
        vec2(0.0, 0.0)
    };

    // -----------------------------------------------------------------------
    // 1) Expanding Beat Rings
    // -----------------------------------------------------------------------
    if show_rings && !rings.is_empty() {
        for (birth, strength) in &rings {
            let age = (now - birth) / 2.4;
            if !(0.0..=1.0).contains(&age) {
                continue;
            }
            let radius = 36.0 + age * max_dist * 0.95;
            let fade = (1.0 - age).powi(2);
            let ring_a = (fade * strength * 72.0 * intensity).clamp(0.0, 82.0) as u8;
            if ring_a >= 3 {
                let col = blend_color(theme.gold, theme.accent, age);
                painter.circle_stroke(
                    center + parallax_vec * 0.4,
                    radius,
                    Stroke::new(1.5 + (1.0 - age) * 1.4, with_alpha(col, ring_a)),
                );
            }
        }
    }

    // -----------------------------------------------------------------------
    // 2) Generate dot coordinates according to selected geometric style
    // -----------------------------------------------------------------------
    let mut points: Vec<(eframe::egui::Pos2, f32, usize)> = Vec::with_capacity(512);
    let mut link_grid: Option<(usize, usize)> = None;

    match style {
        // Style 1: Islamic-inspired Radial Rosette (12-petal concentric polar rings)
        1 => {
            let ring_count = ((8.0 * density).round() as usize).clamp(5, 11);
            let base_step = max_dist / (ring_count as f32 + 0.5);
            let petals = 12.0_f32;
            for r_idx in 1..=ring_count {
                let r_norm = r_idx as f32 / ring_count as f32;
                let count_in_ring =
                    ((12 + r_idx * 7) as f32 * density.clamp(0.75, 1.25)).round() as usize;
                let band_idx = (r_idx * 2) % n;
                let band_e = bands[band_idx];
                let spin = if show_ripple {
                    t * 0.10 * if r_idx % 2 == 0 { 1.0 } else { -1.0 }
                } else {
                    0.0
                };
                for k in 0..count_in_ring {
                    let angle = (k as f32 / count_in_ring as f32) * std::f32::consts::TAU + spin;
                    let rosette_mod = 0.88 + 0.12 * (angle * petals * 0.5).cos();
                    let radius =
                        r_idx as f32 * base_step * rosette_mod + band_e * 12.0 * intensity.min(1.5);
                    let pos = pos2(
                        center.x + angle.cos() * radius,
                        center.y + angle.sin() * radius,
                    );
                    if rect.expand(24.0).contains(pos) {
                        points.push((pos, r_norm, (band_idx + k) % n));
                    }
                }
            }
        }
        // Style 2: Silky Horizontal Audio Wave ribbons
        2 => {
            let rows = ((8.0 * density).round() as usize).clamp(5, 11);
            let cols = ((24.0 * density).round() as usize).clamp(14, 36);
            let spacing_x = rect.width() / (cols - 1).max(1) as f32;
            let row_band_h = rect.height() / (rows + 1) as f32;
            for row in 0..rows {
                let y0 = rect.top() + (row + 1) as f32 * row_band_h;
                let row_norm = row as f32 / (rows - 1).max(1) as f32;
                for col in 0..cols {
                    let x = rect.left() + col as f32 * spacing_x;
                    let x_norm = col as f32 / (cols - 1).max(1) as f32;
                    let band_idx = ((x_norm * (n - 1) as f32) as usize + row * 2) % n;
                    let band_e = bands[band_idx];
                    let wave = if show_ripple {
                        ((x_norm * 10.0 - t * 2.1 + row_norm * 3.0).sin())
                            * (6.0 + band_e * 34.0 * intensity.min(1.6))
                    } else {
                        0.0
                    };
                    let pos = pos2(x, y0 + wave);
                    points.push((
                        pos,
                        (pos.distance(center) / max_dist).clamp(0.0, 1.0),
                        band_idx,
                    ));
                }
            }
            link_grid = Some((rows, cols));
        }
        // Style 3: Organic Hexagonal Honeycomb Grid
        3 => {
            let spacing = (36.0 / density).clamp(24.0, 56.0);
            let row_h = spacing * 0.866;
            let cols = (rect.width() / spacing).ceil() as usize + 2;
            let rows = (rect.height() / row_h).ceil() as usize + 2;
            for row in 0..rows {
                let y = rect.top() + row as f32 * row_h;
                let x_off = if row % 2 == 1 { spacing * 0.5 } else { 0.0 };
                for col in 0..cols {
                    let x = rect.left() + col as f32 * spacing + x_off - spacing * 0.5;
                    let dist_norm = (pos2(x, y).distance(center) / max_dist).clamp(0.0, 1.0);
                    let band_idx = ((dist_norm * (n - 1) as f32) as usize + row + col * 2) % n;
                    points.push((pos2(x, y), dist_norm, band_idx));
                }
            }
            link_grid = Some((rows, cols));
        }
        // Style 0: Classic Grid Matrix
        _ => {
            let spacing = (34.0 / density).clamp(24.0, 56.0);
            let cols = (rect.width() / spacing).ceil() as usize + 1;
            let rows = (rect.height() / spacing).ceil() as usize + 1;
            for row in 0..rows {
                let y = rect.top() + row as f32 * spacing;
                for col in 0..cols {
                    let x = rect.right() - col as f32 * spacing;
                    let dist_norm = (pos2(x, y).distance(center) / max_dist).clamp(0.0, 1.0);
                    let band_idx = ((dist_norm * (n - 1) as f32) as usize + row + col * 2) % n;
                    points.push((pos2(x, y), dist_norm, band_idx));
                }
            }
            link_grid = Some((rows, cols));
        }
    }

    // -----------------------------------------------------------------------
    // 3) Render all dots, halos & sparks into ONE batched GPU mesh draw call
    // -----------------------------------------------------------------------
    let count = points.len();
    let need_links = active && show_links && link_grid.is_some();
    let mut energies = if need_links {
        Vec::with_capacity(count)
    } else {
        Vec::new()
    };
    let mut final_positions = if need_links {
        Vec::with_capacity(count)
    } else {
        Vec::new()
    };
    let mut mesh = eframe::egui::Mesh::default();
    let verts_per_dot = if diamond { 4 } else { 9 } + if show_glow { 9 } else { 0 };
    mesh.vertices.reserve(count * verts_per_dot);
    mesh.indices.reserve(count * verts_per_dot * 2);

    for &(base_pos, dist_norm, band_idx) in &points {
        let raw_band = bands[band_idx];
        let ripple = if !show_ripple {
            0.5
        } else {
            0.5 + 0.5 * ((dist_norm * 10.5 - t * 2.4).sin())
        };
        let ambient = if active {
            0.16 + ripple * 0.14
        } else {
            0.09 + ripple * 0.08
        };
        let audio_boost = (raw_band * 0.90 + rms * 0.55) * (0.65 + 0.65 * ripple);

        // Center Vignette softens intensity behind reading text while boosting edges.
        let vignette = if show_vignette {
            (0.42 + 0.72 * dist_norm.powf(0.85)).clamp(0.35, 1.12)
        } else {
            1.0
        };
        let energy = ((ambient + audio_boost) * intensity * vignette).clamp(0.0, 1.0);

        // Gentle radial beat push + parallax depth offset
        let dx = base_pos.x - center.x;
        let dy = base_pos.y - center.y;
        let len = dx.hypot(dy).max(1.0);
        let push = if !show_ripple {
            0.0
        } else {
            energy * (1.2 + rms * 7.5) * intensity.min(1.5) * (1.0 - dist_norm * 0.25)
        };
        let depth = 0.25 + dist_norm * 0.95;
        let pos = pos2(
            base_pos.x + (dx / len) * push + parallax_vec.x * depth,
            base_pos.y + (dy / len) * push + parallax_vec.y * depth,
        );

        if need_links {
            energies.push(energy);
            final_positions.push(pos);
        }

        let base_col = harmonic_color(theme, band_idx as f32 / (n - 1).max(1) as f32);

        // 1) Outer soft glow halo (single mesh)
        if show_glow && energy > 0.18 {
            let halo_r = (2.2 + energy * 5.2) * (0.75 + 0.25 * intensity);
            let halo_a = ((energy - 0.12) * 72.0 * intensity).clamp(0.0, 88.0) as u8;
            mesh_circle(&mut mesh, pos, halo_r, with_alpha(base_col, halo_a));
        }

        // 2) Core dot (circle or diamond, single mesh)
        let dot_r = (1.05 + energy * 2.75) * (0.72 + 0.28 * intensity) * (0.85 + 0.25 * dist_norm);
        let dot_a = ((22.0 + energy * 212.0) * intensity).clamp(0.0, 248.0) as u8;
        if diamond {
            mesh_diamond(&mut mesh, pos, dot_r, with_alpha(base_col, dot_a));
        } else {
            mesh_circle(&mut mesh, pos, dot_r, with_alpha(base_col, dot_a));
        }

        // 3) Bright inner specular spark on vocal peaks (single mesh)
        if energy > 0.48 {
            let spark_a = ((energy - 0.45) * 320.0).clamp(0.0, 185.0) as u8;
            mesh_circle(
                &mut mesh,
                pos,
                0.7 + (energy - 0.45) * 1.15,
                with_alpha(theme.icon_on_accent, spark_a),
            );
        }
    }

    if !mesh.indices.is_empty() {
        painter.add(eframe::egui::Shape::mesh(mesh));
    }

    // -----------------------------------------------------------------------
    // 4) Delicate constellation filaments between energized neighbors
    // -----------------------------------------------------------------------
    if need_links && let Some((rows, cols)) = link_grid {
        for row in 0..rows {
            for col in 0..cols {
                let idx = row * cols + col;
                if idx >= energies.len() {
                    continue;
                }
                let e = energies[idx];
                if e < 0.50 {
                    continue;
                }
                let p1 = final_positions[idx];
                if col + 1 < cols {
                    let r_idx = idx + 1;
                    if r_idx < energies.len() && energies[r_idx] >= 0.50 {
                        let line_a =
                            (((e + energies[r_idx]) * 0.5 - 0.46) * 145.0).clamp(0.0, 68.0) as u8;
                        painter.line_segment(
                            [p1, final_positions[r_idx]],
                            Stroke::new(1.0, with_alpha(theme.accent, line_a)),
                        );
                    }
                }
                if row + 1 < rows {
                    let d_idx = idx + cols;
                    if d_idx < energies.len() && energies[d_idx] >= 0.50 {
                        let line_a =
                            (((e + energies[d_idx]) * 0.5 - 0.46) * 145.0).clamp(0.0, 68.0) as u8;
                        painter.line_segment(
                            [p1, final_positions[d_idx]],
                            Stroke::new(1.0, with_alpha(theme.gold, line_a)),
                        );
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Top bar: search + clear
// ---------------------------------------------------------------------------

fn top_bar(app: &mut App, ui: &mut Ui, theme: &Theme, width: f32) {
    let reduced = app.settings.reduced_motion;
    let has_text = !app.pending_search.is_empty();
    let search_w = width - if has_text { 44.0 } else { 0.0 };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let resp = widgets::search_field(
            ui,
            theme,
            Id::unique(SEARCH_FIELD_ID),
            &mut app.pending_search,
            i18n::t("search.placeholder"),
            search_w,
            38.0,
        );
        if resp.changed() {
            app.search_debounce = Some(Instant::now());
        }
        if has_text {
            let clear = widgets::Btn::icon("x")
                .ghost()
                .size(36.0, 36.0)
                .tooltip(i18n::t("search.clear"))
                .show(ui, theme, reduced);
            if clear.clicked() {
                app.pending_search.clear();
                app.search_debounce = None;
                app.submit_search();
                app.animate_content();
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Small shared pieces
// ---------------------------------------------------------------------------

fn normalize(input: &str) -> String {
    input
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| {
            !matches!(
                c,
                '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{0640}' | '\u{06D6}'..='\u{06ED}'
            )
        })
        .map(|c| match c {
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ى' => 'ي',
            'ة' => 'ه',
            'ؤ' => 'و',
            'ئ' => 'ي',
            _ => c,
        })
        .collect()
}

fn ascii_digits(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            '٠'..='٩' => char::from_u32('0' as u32 + (c as u32 - '٠' as u32)).unwrap_or(c),
            '۰'..='۹' => char::from_u32('0' as u32 + (c as u32 - '۰' as u32)).unwrap_or(c),
            _ => c,
        })
        .collect()
}

fn surah_matches(surah: u8, query: &str) -> bool {
    let Some(meta) = surah_meta(surah) else {
        return false;
    };
    let name = normalize(&arabic::clean(meta.arabic));
    if name.contains(query) {
        return true;
    }
    if normalize(meta.name).contains(query) || normalize(meta.meaning).contains(query) {
        return true;
    }
    let digits = ascii_digits(query);
    if !digits.is_empty()
        && digits.chars().all(|c| c.is_ascii_digit())
        && digits == surah.to_string()
    {
        return true;
    }
    false
}

fn reciter_matches_query(reciter: &Reciter, query: &str) -> bool {
    let mut haystack = String::new();
    haystack.push_str(&reciter.display_name());
    haystack.push(' ');
    haystack.push_str(&reciter.name);
    if let Some(style) = reciter.pretty_style() {
        haystack.push(' ');
        haystack.push_str(&style);
    }
    if let Some(riwayah) = &reciter.riwayah {
        haystack.push(' ');
        haystack.push_str(riwayah);
    }
    if let Some(bitrate) = reciter.pretty_bitrate() {
        haystack.push(' ');
        haystack.push_str(&bitrate);
    }
    normalize(&haystack).contains(query)
}

/// All catalog reciters (source filter respected), unfiltered by text search.
fn all_reciters(app: &App) -> Vec<Reciter> {
    let mut out = Vec::new();
    for idx in [0usize, 1usize] {
        if app.filter.is_some_and(|f| source_index(f) != idx) {
            continue;
        }
        out.extend(app.catalogs[idx].reciters.iter().cloned());
    }
    out
}

fn duration_matches(app: &App, reciter_id: &str, surah: u8, filter: u8) -> bool {
    match filter {
        0 => true,
        f => {
            let mins = app.track_duration_ms(reciter_id, surah) / 60_000;
            match f {
                1 => mins < 10,
                2 => (10..30).contains(&mins),
                _ => mins >= 30,
            }
        }
    }
}

fn reciter_passes_filters(app: &App, reciter: &Reciter, query: &str) -> bool {
    if app.filter_favorite && !app.is_reciter_favorite(reciter) {
        return false;
    }
    if let Some(cat) = &app.cat_filter
        && !app.reciter_matches_category(reciter, cat)
    {
        return false;
    }
    if app.filter_downloaded
        && !reciter.surahs.iter().any(|&s| {
            app.download_entry(&reciter.id, s)
                .is_some_and(|d| d.status == DownloadStatus::Completed)
        })
    {
        return false;
    }
    if !query.is_empty()
        && !reciter_matches_query(reciter, query)
        && !reciter.surahs.iter().any(|&s| surah_matches(s, query))
    {
        return false;
    }
    true
}

fn surah_display_name(surah: u8) -> String {
    crate::ui::surah_display_name(surah)
}

fn revelation_label(makki: bool) -> &'static str {
    if makki {
        i18n::t("revelation.makki")
    } else {
        i18n::t("revelation.madani")
    }
}

fn chip(ui: &mut Ui, theme: &Theme, text: &str, active: bool, reduced: bool) -> Response {
    chip_styled(ui, theme, text, None, active, reduced)
}

/// Pill-shaped filter chip with an optional leading icon, smooth hover
/// mix, active fill, click pop and ripple press feedback.
fn chip_styled(
    ui: &mut Ui,
    theme: &Theme,
    text: &str,
    icon: Option<&str>,
    active: bool,
    reduced: bool,
) -> Response {
    let fg = if active {
        theme.icon_on_accent
    } else {
        theme.text_secondary
    };
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), theme::ui_medium(12.0), fg);
    let icon_size = 13.0;
    let icon_w = if icon.is_some() { icon_size + 5.0 } else { 0.0 };
    let size = vec2(galley.size().x + icon_w + 24.0, 30.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let id = resp.id;
    widgets::animate_press(ui, &resp, reduced);
    let hovered = resp.hovered();
    let hover = widgets::hover_amount(ui, id, hovered, reduced).clamp(0.0, 1.0);
    let pop = widgets::pop_scale(ui, id, reduced);
    let bg = if active {
        theme.accent
    } else {
        theme::mix(theme.field, theme.hover_fill, hover)
    };
    let fg = if active {
        theme.icon_on_accent
    } else if hovered {
        theme.text
    } else {
        theme.text_secondary
    };
    let galley = if !active && hovered {
        ui.painter()
            .layout_no_wrap(text.to_owned(), theme::ui_medium(12.0), fg)
    } else {
        galley
    };
    let border = if active {
        theme.accent
    } else {
        theme::mix(theme.border, theme.border_strong, hover)
    };
    let draw = Rect::from_center_size(rect.center(), rect.size() * (0.97 + 0.03 * pop));
    let p = ui.painter();
    p.rect(
        draw,
        CornerRadius::same(CARD_RADIUS),
        bg,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    widgets::paint_ripple(
        ui,
        p,
        id,
        draw,
        if active {
            theme.icon_on_accent
        } else {
            theme.text
        },
        reduced,
    );
    let content_w = icon_w + galley.size().x;
    let start_x = draw.center().x - content_w * 0.5;
    if let Some(icon) = icon {
        icons::paint_state(
            p,
            pos2(start_x + icon_size * 0.5, draw.center().y),
            icon,
            icon_size,
            fg,
            active,
        );
    }
    p.galley(
        pos2(start_x + icon_w, draw.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Icon for a stable, locale-independent category key.
fn category_icon(key: &str) -> &'static str {
    match key {
        "coverage:complete" => "library",
        "coverage:partial" => "folder",
        "mode:full_surah" => "list-music",
        "mode:ayah_by_ayah" => "audio-lines",
        _ if key.starts_with("duration:") => "clock",
        _ if key == "style:murattal" => "audio-lines",
        _ if key == "style:mujawwad" => "radio",
        _ if key == "style:muallim" => "user",
        _ => "bookmark",
    }
}

fn empty_state(ui: &mut Ui, theme: &Theme, icon: &str, title: &str, hint: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 190.0), Sense::hover());
    let p = ui.painter();
    let center = pos2(rect.center().x, rect.top() + 58.0);
    // Soft themed illustration: halo rings, tinted icon tile and a few
    // accent/gold dots echoing the app's dotted visualizer motif.
    p.circle_filled(center, 46.0, with_alpha(theme.accent, 9));
    p.circle_stroke(center, 38.0, Stroke::new(1.0, with_alpha(theme.accent, 30)));
    p.circle_stroke(
        center,
        30.0,
        Stroke::new(1.0, with_alpha(theme.border_strong, 90)),
    );
    p.circle_filled(center, 25.0, theme.accent_soft);
    let dots = [
        (0.55f32, 52.0f32, 2.2f32, with_alpha(theme.accent, 110)),
        (2.2, 46.0, 1.8, with_alpha(theme.gold, 120)),
        (4.3, 50.0, 2.0, with_alpha(theme.accent, 90)),
        (5.4, 42.0, 1.5, with_alpha(theme.border_strong, 130)),
    ];
    for (angle, radius, dot, color) in dots {
        p.circle_filled(
            center + vec2(angle.cos() * radius, angle.sin() * radius),
            dot,
            color,
        );
    }
    icons::paint_state(p, center, icon, 23.0, theme.accent_text, true);
    p.text(
        pos2(rect.center().x, rect.top() + 122.0),
        Align2::CENTER_CENTER,
        title,
        theme::ui_medium(14.0),
        theme.text_secondary,
    );
    p.text(
        pos2(rect.center().x, rect.top() + 146.0),
        Align2::CENTER_CENTER,
        hint,
        theme::ui(11.5),
        theme.text_muted,
    );
}

fn row_shell(
    ui: &mut Ui,
    theme: &Theme,
    width: f32,
    height: f32,
    active: bool,
    reduced: bool,
) -> (Rect, Response) {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let id = resp.id;
    widgets::animate_press(ui, &resp, reduced);
    let hovered = resp.hovered();
    let t = widgets::hover_amount(ui, id, hovered || active, reduced);
    let painter = ui.painter();
    if active {
        painter.rect_filled(rect, CornerRadius::same(8), theme.selected_fill);
    } else if resp.is_pointer_button_down_on() {
        painter.rect_filled(rect, CornerRadius::same(8), theme.pressed_fill);
    } else if hovered || t > 0.01 {
        let hover_bg = Color32::from_rgba_unmultiplied(
            theme.hover_fill.r(),
            theme.hover_fill.g(),
            theme.hover_fill.b(),
            (theme.hover_fill.a() as f32 * t.clamp(0.0, 1.0)) as u8,
        );
        painter.rect_filled(rect, CornerRadius::same(8), hover_bg);
    }
    painter.line_segment(
        [
            pos2(rect.left() + 12.0, rect.bottom() - 0.5),
            pos2(rect.right() - 12.0, rect.bottom() - 0.5),
        ],
        Stroke::new(1.0, theme.border),
    );
    widgets::paint_ripple(ui, painter, id, rect, theme.text, reduced);
    (rect, resp.on_hover_cursor(CursorIcon::PointingHand))
}

/// Tool cluster pinned to the end edge of a row (left in RTL, right in LTR).
fn left_tools<R>(ui: &mut Ui, rect: Rect, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let rtl = i18n::is_rtl();
    let x = if rtl {
        rect.left() + 8.0
    } else {
        rect.right() - 8.0 - width
    };
    let inner = Rect::from_min_size(pos2(x, rect.top() + 4.0), vec2(width, rect.height() - 8.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner).layout(authored_row()), add)
        .inner
}

// ---------------------------------------------------------------------------
// Filters bar
// ---------------------------------------------------------------------------

fn filters_bar(app: &mut App, ui: &mut Ui, theme: &Theme, width: f32) {
    let _ = width;
    let reduced = app.settings.reduced_motion;
    let cats = app.categories();
    let show_duration = app.tab == Tab::Listen;
    let expanded = app.filters_expanded;
    // Collapsed row: a handful of category pills + "More"; expanded: all.
    let base_visible = 4usize;
    let rtl = i18n::is_rtl();
    let init_id = eframe::egui::Id::unique(("filters-row-rtl-init", rtl));
    let needs_rtl_init = rtl
        && !ui
            .ctx()
            .data(|d| d.get_temp::<bool>(init_id).unwrap_or(false));
    let reset_scroll = app.filters_scroll_reset || needs_rtl_init;
    let mut changed = false;
    let mut toggle_more = false;

    enum FilterPillAction {
        All,
        Favorite,
        Downloaded,
        Category(String),
        ToggleMore,
        Duration,
    }

    let mut pills: Vec<(String, &'static str, bool, FilterPillAction)> = Vec::new();
    let all_active = app.cat_filter.is_none() && !app.filter_favorite && !app.filter_downloaded;
    pills.push((
        i18n::t("filter.all").to_owned(),
        "library",
        all_active,
        FilterPillAction::All,
    ));
    pills.push((
        i18n::t("filter.favorites").to_owned(),
        "heart",
        app.filter_favorite,
        FilterPillAction::Favorite,
    ));
    pills.push((
        i18n::t("filter.downloaded").to_owned(),
        "hard-drive-download",
        app.filter_downloaded,
        FilterPillAction::Downloaded,
    ));
    let shown = if expanded {
        cats.len()
    } else {
        cats.len().min(base_visible)
    };
    for cat in cats.iter().take(shown) {
        let active = app.cat_filter.as_deref() == Some(cat.as_str());
        pills.push((
            crate::app::category_label(cat),
            category_icon(cat),
            active,
            FilterPillAction::Category(cat.clone()),
        ));
    }
    if cats.len() > base_visible {
        let (label, icon) = if expanded {
            (i18n::t("filter.less"), "chevron-up")
        } else {
            (i18n::t("filter.more"), "chevron-down")
        };
        pills.push((label.to_owned(), icon, false, FilterPillAction::ToggleMore));
    }
    if show_duration {
        let label = match app.filter_duration {
            0 => i18n::t("duration.all"),
            1 => i18n::t("duration.short"),
            2 => i18n::t("duration.medium"),
            _ => i18n::t("duration.long"),
        };
        pills.push((
            label.to_owned(),
            "clock",
            app.filter_duration != 0,
            FilterPillAction::Duration,
        ));
    }
    // Always lay out left-to-right at positive X coordinates inside horizontal
    // ScrollArea so egui's scrollbar thumb matches the content direction.
    // In RTL, reverse the visual order so "All" sits on the right edge.
    let full_bar_w = ui.available_width().max(240.0);
    let scroll_out = ScrollArea::horizontal()
        .id_salt(("filters-row-v2", rtl))
        .scroll_bar_visibility(ScrollBarVisibility::VisibleWhenNeeded)
        .auto_shrink([false, true])
        .max_width(full_bar_w)
        .show(ui, |ui| {
            ui.set_min_width(full_bar_w);
            let mut all_rect: Option<Rect> = None;
            let row_layout = if rtl {
                Layout::right_to_left(Align::Center)
            } else {
                Layout::left_to_right(Align::Center)
            };
            ui.with_layout(row_layout, |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (label, icon, active, action) in pills {
                    let r = chip_styled(ui, theme, &label, Some(icon), active, reduced);
                    if matches!(action, FilterPillAction::All) {
                        all_rect = Some(r.rect);
                    }
                    if r.clicked() {
                        match action {
                            FilterPillAction::All => {
                                app.cat_filter = None;
                                app.filter_favorite = false;
                                app.filter_downloaded = false;
                                changed = true;
                            }
                            FilterPillAction::Favorite => {
                                app.filter_favorite = !app.filter_favorite;
                                changed = true;
                            }
                            FilterPillAction::Downloaded => {
                                app.filter_downloaded = !app.filter_downloaded;
                                changed = true;
                            }
                            FilterPillAction::Category(cat) => {
                                app.cat_filter = if active { None } else { Some(cat) };
                                changed = true;
                            }
                            FilterPillAction::ToggleMore => {
                                toggle_more = true;
                            }
                            FilterPillAction::Duration => {
                                app.filter_duration = (app.filter_duration + 1) % 4;
                                changed = true;
                            }
                        }
                    }
                }
                if reset_scroll && let Some(rect) = all_rect {
                    ui.scroll_to_rect(rect, Some(if rtl { Align::Max } else { Align::Min }));
                }
            });
        });
    if needs_rtl_init && scroll_out.content_size.x > 0.0 {
        ui.ctx().data_mut(|d| d.insert_temp(init_id, true));
    }
    if toggle_more {
        app.filters_expanded = !expanded;
        app.filters_scroll_reset = true;
        app.animate_content();
    }
    if changed {
        app.animate_content();
        app.trigger_filter_skeleton();
    }
    app.filters_scroll_reset = false;

    // Recent searches only when the search field is focused and empty.
    if app.pending_search.trim().is_empty()
        && app.tab == Tab::Listen
        && !app.settings.recent_searches.is_empty()
        && ui
            .ctx()
            .memory(|m| m.has_focus(Id::unique(SEARCH_FIELD_ID)))
    {
        let recents = app.settings.recent_searches.clone();
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            ui.label(
                RichText::new(i18n::t("search.recent"))
                    .font(theme::ui(11.0))
                    .color(theme.text_muted),
            );
            for q in recents.iter().take(6) {
                if chip(ui, theme, q, false, reduced).clicked() {
                    app.pending_search = q.clone();
                    app.search_debounce = None;
                    app.submit_search();
                    app.animate_content();
                }
            }
        });
    }
}

// ---------------------------------------------------------------------------
// Listen tab
// ---------------------------------------------------------------------------

const LISTEN_RIWAYAH_CHIP_ID: &str = "listen-riwayah-chip";

fn riwayah_chip_matches(app: &App, reciter: &Reciter, chip: u8) -> bool {
    use crate::mushaf_data::MushafEdition;
    match chip {
        1 => MushafEdition::from_riwayah(reciter.riwayah.as_deref()) == MushafEdition::Hafs,
        2 => MushafEdition::from_riwayah(reciter.riwayah.as_deref()) == MushafEdition::Warsh,
        3 => MushafEdition::from_riwayah(reciter.riwayah.as_deref()) == MushafEdition::Qalon,
        4 => MushafEdition::from_riwayah(reciter.riwayah.as_deref()) == MushafEdition::Shubah,
        5 => MushafEdition::from_riwayah(reciter.riwayah.as_deref()) == MushafEdition::Douri,
        6 => app.is_reciter_favorite(reciter),
        _ => true,
    }
}

fn listen_riwayah_filter_bar(ui: &mut Ui, theme: &Theme, reduced: bool) -> u8 {
    let id = Id::unique(LISTEN_RIWAYAH_CHIP_ID);
    let mut selected: u8 = ui.ctx().data(|d| d.get_temp(id).unwrap_or(0));
    let chips: [(&str, u8); 7] = [
        (i18n::t("filter.all"), 0),
        (i18n::t("riwayah.hafs"), 1),
        (i18n::t("riwayah.warsh"), 2),
        (i18n::t("riwayah.qalon"), 3),
        (i18n::t("riwayah.shubah"), 4),
        (i18n::t("riwayah.douri"), 5),
        (i18n::t("filter.favorites"), 6),
    ];
    ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (label, value) in chips {
            let active = selected == value;
            let btn = widgets::Btn::label(label)
                .height(28.0)
                .font_size(11.5)
                .kind(if active {
                    widgets::BtnKind::Accent
                } else {
                    widgets::BtnKind::Surface
                });
            if btn.show(ui, theme, reduced).clicked() && selected != value {
                selected = value;
                ui.ctx().data_mut(|d| d.insert_temp(id, selected));
            }
        }
    });
    selected
}

fn toast(app: &App, ctx: &Context) {
    let Some(text) = app.toast_text() else {
        return;
    };
    let theme = &app.theme;
    eframe::egui::Area::new(Id::unique("app-toast"))
        .order(eframe::egui::Order::Tooltip)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -168.0))
        .interactable(false)
        .show(ctx, |ui| {
            Frame::new()
                .fill(theme.elevated)
                .stroke(Stroke::new(1.0, theme.border_strong))
                .corner_radius(CornerRadius::same(CARD_RADIUS))
                .shadow(eframe::egui::Shadow {
                    offset: [0, 8],
                    blur: 24,
                    spread: 0,
                    color: with_alpha(theme.shadow, 155),
                })
                .inner_margin(Margin::symmetric(14, 9))
                .show(ui, |ui| {
                    ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        let (dot_rect, _) =
                            ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                        if ui.is_rect_visible(dot_rect) {
                            ui.painter().circle_filled(
                                dot_rect.center(),
                                11.0,
                                with_alpha(theme.accent, 34),
                            );
                            icons::paint(
                                ui.painter(),
                                dot_rect.center(),
                                "info",
                                12.5,
                                theme.accent_text,
                            );
                        }
                        ui.label(
                            RichText::new(text)
                                .font(theme::ui_medium(12.5))
                                .color(theme.text),
                        );
                    });
                });
        });
}

fn split_track_key(key: &str) -> (String, u8) {
    match key.rsplit_once(':') {
        Some((reciter, surah)) => (reciter.to_owned(), surah.parse().unwrap_or(1)),
        None => (key.to_owned(), 1),
    }
}

fn add_to_playlist_modal(app: &mut App, ctx: &Context) {
    let theme = app.theme.clone();
    let reduced = app.settings.reduced_motion;
    let Some(key) = app.add_to_playlist_key.clone() else {
        return;
    };
    let (reciter_id, surah) = split_track_key(&key);
    let surah_name = surah_display_name(surah);
    let reciter_name = app
        .reciter_by_id(&reciter_id)
        .map(|r| r.display_name())
        .unwrap_or_default();

    let screen = ctx.content_rect();
    let mut close = false;
    eframe::egui::Area::new(Id::unique("sheet-scrim"))
        .order(eframe::egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(rect, 0.0, theme.scrim);
            if resp.clicked() {
                close = true;
            }
        });

    let mut add_to: Option<u64> = None;
    let mut create = false;
    let playlists = app.settings.playlists.clone();
    eframe::egui::Area::new(Id::unique("sheet-add-to-playlist"))
        .order(eframe::egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            Frame::new()
                .fill(theme.elevated)
                .stroke(Stroke::new(1.0, theme.border_strong))
                .corner_radius(CornerRadius::same(CARD_RADIUS))
                .inner_margin(Margin::same(18))
                .show(ui, |ui| {
                    ui.set_width(350.0);
                    ui.allocate_ui_with_layout(
                        vec2(350.0, 0.0),
                        Layout::top_down(widgets::dir_align()),
                        |ui| {
                            ui.set_width(350.0);
                            ui.label(
                                RichText::new(i18n::t("common.add_to_playlist"))
                                    .font(theme::ui_semibold(16.0))
                                    .color(theme.text),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(format!("{surah_name} · {reciter_name}"))
                                    .font(theme::ui(12.0))
                                    .color(theme.text_muted),
                            );
                            ui.add_space(10.0);
                            if playlists.is_empty() {
                                ui.label(
                                    RichText::new(i18n::t("playlist.none_in_modal"))
                                        .font(theme::ui(12.0))
                                        .color(theme.text_muted),
                                );
                                ui.add_space(6.0);
                            }
                            for playlist in &playlists {
                                let label = format!(
                                    "{}  ({})",
                                    playlist.name,
                                    num_ltr(playlist.tracks.len())
                                );
                                if widgets::Btn::label(&label)
                                    .with_icon("list-music")
                                    .surface()
                                    .height(36.0)
                                    .font_size(13.0)
                                    .show(ui, &theme, reduced)
                                    .clicked()
                                {
                                    add_to = Some(playlist.id);
                                }
                                ui.add_space(4.0);
                            }
                            ui.add_space(8.0);
                            ui.with_layout(widgets::dir_row_layout(Align::Center), |ui| {
                                if widgets::Btn::label(i18n::t("playlist.create_and_add"))
                                    .with_icon("plus")
                                    .accent()
                                    .height(34.0)
                                    .font_size(12.5)
                                    .show(ui, &theme, reduced)
                                    .clicked()
                                {
                                    create = true;
                                }
                                ui.add(
                                    TextEdit::singleline(&mut app.add_to_playlist_new)
                                        .hint_text(i18n::t("playlist.new_name_hint"))
                                        .font(theme::ui(13.0))
                                        .desired_width(190.0)
                                        .margin(Margin::symmetric(10, 8)),
                                );
                            });
                            ui.add_space(8.0);
                            if widgets::Btn::label(i18n::t("common.close"))
                                .ghost()
                                .height(30.0)
                                .font_size(12.5)
                                .show(ui, &theme, reduced)
                                .clicked()
                            {
                                close = true;
                            }
                        },
                    );
                });
        });

    if create {
        let name = app.add_to_playlist_new.trim().to_owned();
        if let Some(id) = app.create_playlist(&name) {
            add_to = Some(id);
        }
        app.add_to_playlist_new.clear();
    }
    if let Some(id) = add_to {
        app.add_to_playlist(id, &reciter_id, surah);
        close = true;
    }
    if close {
        app.add_to_playlist_key = None;
        app.add_to_playlist_new.clear();
    }
}

include!("listen.rs");
include!("ayah_slide.rs");
include!("favorites.rs");
include!("playlists.rs");
include!("history.rs");
include!("downloads.rs");
