//! Bespoke "Audio Studio" native widgets for Cronista:
//! layered specular glass cards, machined concentric record trigger, live acoustic waveform,
//! architectural dot-grid backdrop, tactile pills, and crisp frameless window controls.

use crate::ui::icons::{paint_icon, Icon};
use crate::ui::theme::ThemePalette;
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, FontId, Painter, Pos2, Rect, Response,
    Sense, Stroke, Ui, Vec2,
};
use std::f32::consts::TAU;

/// Height of every control that can share a row: combo boxes, toggles, chips, segmented
/// controls and ghost buttons. One height keeps them on one center line.
pub const CONTROL_H: f32 = 30.0;
/// Height of the bordered action buttons (Play, Folder, Copy...).
pub const BUTTON_H: f32 = 32.0;

/// Lays out a wrapping row of controls with a shared [`CONTROL_H`] row height, so labels,
/// combo boxes, chips and toggles are all centered on the same line.
pub fn control_row<R>(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = CONTROL_H;
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        ui.horizontal_wrapped(add_contents).inner
    })
    .inner
}

/// Lays out `add_contents` as one unit inside a wrapping row (such as [`control_row`]): when
/// the unit does not fit in what is left of the current row, it starts the next row instead of
/// spilling past the right edge. A wrapping row only wraps single widgets, never a group, and
/// one spilled group widens every card below it.
///
/// The unit's width is measured on the previous frame (the first frame is redrawn at once).
pub fn keep_together<R>(
    ui: &mut Ui,
    id_salt: impl egui::AsIdSalt,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    let id = ui.scope_id().with(id_salt);
    let last_width: Option<f32> = ui.data(|d| d.get_temp(id));
    match last_width {
        Some(width) => {
            let row_started = ui.cursor().min.x > ui.max_rect().min.x + 0.5;
            if row_started && ui.available_size_before_wrap().x < width {
                ui.end_row();
            }
        }
        None => ui.ctx().request_discard("keep_together measures its group"),
    }
    let inner = ui.horizontal(add_contents);
    let width = inner.response.rect.width();
    ui.data_mut(|d| d.insert_temp(id, width));
    inner
}

/// Lays out a row with `trailing` controls on the right and a wrapping `note` in the space left
/// of them. When that space is narrower than `min_note_w`, the note gets a full-width row of its
/// own below the controls, instead of wrapping a word or a letter per line.
///
/// Trailing controls that do not fit wrap onto another right-aligned row instead of spilling
/// past the left edge. Their text does not wrap, so each one moves as a whole.
pub fn row_with_note<R>(
    ui: &mut Ui,
    min_note_w: f32,
    trailing: impl FnOnce(&mut Ui) -> R,
    note: impl FnOnce(&mut Ui),
) -> R {
    let mut note = Some(note);
    let result = ui
        .horizontal(|ui| {
            let layout = egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true);
            ui.with_layout(layout, |ui| {
                let note_wrap_mode = ui.style().wrap_mode;
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                let result = trailing(ui);
                if ui.available_size_before_wrap().x >= min_note_w {
                    if let Some(note) = note.take() {
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            ui.style_mut().wrap_mode = note_wrap_mode;
                            note(ui);
                        });
                    }
                }
                result
            })
            .inner
        })
        .inner;
    if let Some(note) = note {
        note(ui);
    }
    result
}

/// Splits pills of the given `widths`, separated by `gap`, into rows no wider than `max_w`.
/// Returns the index range of each row; a pill wider than `max_w` gets a row of its own.
pub fn pill_rows(widths: &[f32], gap: f32, max_w: f32) -> Vec<std::ops::Range<usize>> {
    let mut rows = Vec::new();
    let mut start = 0;
    let mut row_w = 0.0_f32;
    for (i, w) in widths.iter().enumerate() {
        if i > start && row_w + gap + w > max_w {
            rows.push(start..i);
            start = i;
            row_w = 0.0;
        }
        row_w += if i > start { gap + w } else { *w };
    }
    if start < widths.len() {
        rows.push(start..widths.len());
    }
    rows
}

/// Paints a silky GPU-interpolated radial gradient (`egui::Mesh` triangle fan) with zero hard edges.
fn paint_radial_glow(painter: &Painter, center: Pos2, radius: f32, color: Color32, center_alpha: u8) {
    let steps = 48usize;
    let mut mesh = egui::Mesh::default();
    let c_col = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), center_alpha);
    let edge_col = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 0);

    // Center vertex (index 0)
    mesh.colored_vertex(center, c_col);
    // Mid-falloff ring at 45% radius for photographic Gaussian-like falloff (indices 1..=steps)
    let mid_col = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), center_alpha / 3);
    for i in 0..steps {
        let ang = (i as f32 / steps as f32) * TAU;
        let p_mid = pos2(center.x + ang.cos() * radius * 0.45, center.y + ang.sin() * radius * 0.45);
        mesh.colored_vertex(p_mid, mid_col);
    }
    // Outer ring at 100% radius fading smoothly to 0 alpha (indices steps+1..=2*steps)
    for i in 0..steps {
        let ang = (i as f32 / steps as f32) * TAU;
        let p_out = pos2(center.x + ang.cos() * radius, center.y + ang.sin() * radius);
        mesh.colored_vertex(p_out, edge_col);
    }

    for i in 0..steps {
        let next = (i + 1) % steps;
        let m0 = (1 + i) as u32;
        let m1 = (1 + next) as u32;
        let o0 = (1 + steps + i) as u32;
        let o1 = (1 + steps + next) as u32;
        mesh.add_triangle(0, m0, m1);
        mesh.add_triangle(m0, o0, o1);
        mesh.add_triangle(m0, o1, m1);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Standard 4x4 ordered Bayer threshold matrix (`0.0..1.0`) for crisp 1-bit halftone dithering.
const BAYER4: [[f32; 4]; 4] = [
    [0.0 / 16.0, 8.0 / 16.0, 2.0 / 16.0, 10.0 / 16.0],
    [12.0 / 16.0, 4.0 / 16.0, 14.0 / 16.0, 6.0 / 16.0],
    [3.0 / 16.0, 11.0 / 16.0, 1.0 / 16.0, 9.0 / 16.0],
    [15.0 / 16.0, 7.0 / 16.0, 13.0 / 16.0, 5.0 / 16.0],
];

#[inline]
fn bayer4(gx: usize, gy: usize) -> f32 {
    BAYER4[gy & 3][gx & 3]
}

/// Paints a pointer-tracking 1-bit ordered Bayer radial spotlight clipped inside `rect`.
/// Used on interactive dropzones and import tiles in Ditherpunk / Tactile Print themes.
pub fn paint_dither_spotlight(
    painter: &Painter,
    rect: Rect,
    pointer: Pos2,
    color: Color32,
    cell: f32,
    radius: f32,
    strength: f32,
) {
    let min_x = (pointer.x - radius).max(rect.left() + 2.0);
    let max_x = (pointer.x + radius).min(rect.right() - 2.0);
    let min_y = (pointer.y - radius).max(rect.top() + 2.0);
    let max_y = (pointer.y + radius).min(rect.bottom() - 2.0);
    if min_x >= max_x || min_y >= max_y {
        return;
    }

    let c0 = ((min_x - rect.left()) / cell).floor().max(0.0) as usize;
    let c1 = ((max_x - rect.left()) / cell).ceil().max(0.0) as usize;
    let r0 = ((min_y - rect.top()) / cell).floor().max(0.0) as usize;
    let r1 = ((max_y - rect.top()) / cell).ceil().max(0.0) as usize;
    let dot_sz = (cell - 1.0).max(1.5);

    for gy in r0..=r1 {
        let cy = rect.top() + gy as f32 * cell + cell * 0.5;
        if cy < rect.top() + 2.0 || cy > rect.bottom() - 2.0 {
            continue;
        }
        let dy = cy - pointer.y;
        for gx in c0..=c1 {
            let cx = rect.left() + gx as f32 * cell + cell * 0.5;
            if cx < rect.left() + 2.0 || cx > rect.right() - 2.0 {
                continue;
            }
            let dx = cx - pointer.x;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist >= radius {
                continue;
            }
            let falloff = (1.0 - dist / radius).powf(1.45) * strength;
            if falloff > bayer4(gx, gy) + 0.04 {
                painter.rect_filled(
                    Rect::from_center_size(pos2(cx, cy), Vec2::splat(dot_sz)),
                    CornerRadius::ZERO,
                    color,
                );
            }
        }
    }
}

/// Paints a 1-bit Bayer ordered-dither progress bar whose leading edge dissolves into halftone dots.
pub fn dither_progress_bar(ui: &mut Ui, progress: f32, height: f32, p: &ThemePalette) {
    let pct = progress.clamp(0.0, 1.0);
    let w = ui.available_width().max(24.0);
    let h = height.max(8.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let painter = ui.painter();

    painter.rect(
        rect,
        CornerRadius::same(2),
        p.bg,
        Stroke::new(1.0_f32, p.border_strong),
        egui::StrokeKind::Inside,
    );

    let inner = rect.shrink(2.0);
    if inner.width() <= 2.0 || inner.height() <= 2.0 {
        return;
    }

    let cell = 3.0_f32;
    let cols = (inner.width() / cell).floor().max(1.0) as usize;
    let rows = (inner.height() / cell).floor().max(1.0) as usize;
    let head_x = pct * cols as f32;
    let dissolve_cols = 8.0_f32;
    let track_dot = Color32::from_rgba_unmultiplied(
        p.text3.r(),
        p.text3.g(),
        p.text3.b(),
        if p.is_dark { 36 } else { 42 },
    );

    for gy in 0..rows {
        let y = inner.top() + gy as f32 * cell;
        for gx in 0..cols {
            let x = inner.left() + gx as f32 * cell;
            let px = Rect::from_min_size(pos2(x, y), Vec2::splat((cell - 0.8).max(1.5)));
            let fx = gx as f32 + 0.5;
            if fx <= head_x - dissolve_cols {
                painter.rect_filled(px, CornerRadius::ZERO, p.accent);
            } else if fx <= head_x + dissolve_cols * 0.5 {
                let t = ((head_x + dissolve_cols * 0.5 - fx) / (dissolve_cols * 1.5)).clamp(0.0, 1.0);
                if t > bayer4(gx, gy) {
                    painter.rect_filled(px, CornerRadius::ZERO, p.accent);
                } else if (gx + gy) % 2 == 0 {
                    painter.rect_filled(px, CornerRadius::ZERO, track_dot);
                }
            } else if (gx + gy) % 2 == 0 {
                painter.rect_filled(px, CornerRadius::ZERO, track_dot);
            }
        }
    }
}

/// Builds a crisp 45-degree chamfered octagonal polygon `Shape` (usable with `painter.set(bg_idx, ...)`).
pub fn chamfer_frame_shape(
    rect: Rect,
    chamfer: f32,
    fill: Color32,
    stroke: Stroke,
) -> egui::Shape {
    let c = chamfer
        .min(rect.width() * 0.25)
        .min(rect.height() * 0.25)
        .max(0.0);
    let r = rect.shrink(0.5);
    let pts = vec![
        pos2(r.left() + c, r.top()),
        pos2(r.right() - c, r.top()),
        pos2(r.right(), r.top() + c),
        pos2(r.right(), r.bottom() - c),
        pos2(r.right() - c, r.bottom()),
        pos2(r.left() + c, r.bottom()),
        pos2(r.left(), r.bottom() - c),
        pos2(r.left(), r.top() + c),
    ];
    egui::Shape::convex_polygon(pts, fill, stroke)
}

/// Paints a crisp 45-degree chamfered octagonal architectural plate (inspired by Orion N5 / N°.023).
pub fn paint_chamfer_frame(
    painter: &Painter,
    rect: Rect,
    chamfer: f32,
    fill: Color32,
    stroke: Stroke,
) {
    painter.add(chamfer_frame_shape(rect, chamfer, fill, stroke));
}

/// Paints crisp 45-degree diagonal industrial hazard/telemetry stripes (`//////`) clipped inside `rect`.
pub fn paint_hazard_stripes(
    painter: &Painter,
    rect: Rect,
    color: Color32,
    spacing: f32,
    thickness: f32,
) {
    if rect.width() <= 2.0 || rect.height() <= 2.0 {
        return;
    }
    let clipped = painter.with_clip_rect(rect);
    let h = rect.height();
    let step = spacing.max(4.0);
    let stroke = Stroke::new(thickness.max(1.0), color);
    let mut x = rect.left() - h;
    while x < rect.right() + h {
        clipped.line_segment(
            [pos2(x, rect.bottom() + 2.0), pos2(x + h + 4.0, rect.top() - 2.0)],
            stroke,
        );
        x += step;
    }
}

/// Paints a precision alignment reticle (`⊕`) used on industrial hardware plates and mission telemetry.
pub fn paint_reticle(painter: &Painter, center: Pos2, radius: f32, color: Color32) {
    let s = Stroke::new(1.0_f32, color);
    painter.circle_stroke(center, radius, s);
    let arm = radius * 1.7;
    painter.line_segment([pos2(center.x - arm, center.y), pos2(center.x + arm, center.y)], s);
    painter.line_segment([pos2(center.x, center.y - arm), pos2(center.x, center.y + arm)], s);
}

/// Paints crisp viewfinder corner brackets around `rect`.
pub fn paint_corner_brackets(painter: &Painter, rect: Rect, len: f32, color: Color32) {
    let s = Stroke::new(1.2_f32, color);
    let l = len.min(rect.width() * 0.25).min(rect.height() * 0.25);
    let r = rect.shrink(1.0);
    // Top-left
    painter.line_segment([pos2(r.left(), r.top() + l), pos2(r.left(), r.top())], s);
    painter.line_segment([pos2(r.left(), r.top()), pos2(r.left() + l, r.top())], s);
    // Top-right
    painter.line_segment([pos2(r.right() - l, r.top()), pos2(r.right(), r.top())], s);
    painter.line_segment([pos2(r.right(), r.top()), pos2(r.right(), r.top() + l)], s);
    // Bottom-left
    painter.line_segment([pos2(r.left(), r.bottom() - l), pos2(r.left(), r.bottom())], s);
    painter.line_segment([pos2(r.left(), r.bottom()), pos2(r.left() + l, r.bottom())], s);
    // Bottom-right
    painter.line_segment([pos2(r.right() - l, r.bottom()), pos2(r.right(), r.bottom())], s);
    painter.line_segment([pos2(r.right(), r.bottom()), pos2(r.right(), r.bottom() - l)], s);
}

/// Paints a compact deterministic hardware serial barcode (`|| | ||| | ||`) for off-grid hardware tags.
pub fn paint_barcode_tag(painter: &Painter, rect: Rect, color: Color32) {
    const PATTERN: &[u8] = &[2, 1, 1, 2, 1, 3, 1, 1, 2, 1, 1, 1, 3, 1, 2, 1, 2, 1, 1, 2];
    let mut x = rect.left();
    for (idx, &units) in PATTERN.iter().enumerate() {
        let w = units as f32 * 1.45;
        if x + w > rect.right() {
            break;
        }
        if idx % 2 == 0 {
            painter.rect_filled(
                Rect::from_min_max(pos2(x, rect.top()), pos2(x + w, rect.bottom())),
                CornerRadius::ZERO,
                color,
            );
        }
        x += w + 0.8;
    }
}

/// Paints a mini 1-bit Bayer halftone + hardware accent preview inside a theme swatch card.
pub fn paint_dither_swatch(painter: &Painter, rect: Rect, p: &ThemePalette) {
    // Left vertical hardware accent strip (like OFF-GRID / K.S.A.R. tags)
    let strip = Rect::from_min_max(rect.min, pos2(rect.left() + 6.0, rect.bottom()));
    painter.rect_filled(strip, CornerRadius::ZERO, p.accent);

    // Right Bayer 4x4 halftone gradient field
    let field = Rect::from_min_max(pos2(strip.right() + 2.0, rect.top()), rect.max);
    let cell = 3.0_f32;
    let cols = (field.width() / cell).floor() as usize;
    let rows = (field.height() / cell).floor() as usize;
    let ink = Color32::from_rgba_unmultiplied(p.text.r(), p.text.g(), p.text.b(), 170);
    for gy in 0..rows {
        for gx in 0..cols {
            let t = gx as f32 / cols.max(1) as f32;
            let density = (1.0 - t * 0.72) * 0.82;
            if density > bayer4(gx, gy) {
                let col = if gx == cols.saturating_sub(1) && gy % 2 == 0 {
                    p.ok
                } else {
                    ink
                };
                painter.rect_filled(
                    Rect::from_min_size(
                        pos2(field.left() + gx as f32 * cell, field.top() + gy as f32 * cell),
                        Vec2::splat(cell - 0.7),
                    ),
                    CornerRadius::ZERO,
                    col,
                );
            }
        }
    }
}

/// Bespoke geometric chamfered-stencil timecode renderer (inspired by Alterra / Xileon 92):
/// true 45-degree octagonal bevels, surgical stencil break notches, diagonal slashed zero,
/// and a pulsing vermilion colon while recording.
pub fn dither_stencil_clock(
    ui: &mut Ui,
    text: &str,
    height: f32,
    recording: bool,
    time: f64,
    p: &ThemePalette,
) {
    let digit_w = height * 0.58;
    let colon_w = height * 0.24;
    let tracking = height * 0.16;
    let sw = (height * 0.112).clamp(2.8, 6.0);

    let total_w: f32 = text
        .chars()
        .enumerate()
        .map(|(i, ch)| {
            let w = if ch == ':' { colon_w } else { digit_w };
            if i > 0 { w + tracking } else { w }
        })
        .sum();

    let (rect, _) = ui.allocate_exact_size(vec2(total_w.max(1.0), height), Sense::hover());
    let painter = ui.painter();
    let ink = p.text;
    let stroke = Stroke::new(sw, ink);

    let mut x = rect.left();
    for ch in text.chars() {
        if ch == ':' {
            let cx = x + colon_w * 0.5;
            let dot_sz = sw * 1.12;
            let blink = if recording {
                let wave = ((time * 2.0 * std::f64::consts::PI).sin() * 0.5 + 0.5) as f32;
                let a = (130.0 + 125.0 * wave) as u8;
                Color32::from_rgba_unmultiplied(p.rec.r(), p.rec.g(), p.rec.b(), a)
            } else {
                p.accent
            };
            painter.rect_filled(
                Rect::from_center_size(pos2(cx, rect.top() + height * 0.31), Vec2::splat(dot_sz)),
                CornerRadius::ZERO,
                blink,
            );
            painter.rect_filled(
                Rect::from_center_size(pos2(cx, rect.top() + height * 0.69), Vec2::splat(dot_sz)),
                CornerRadius::ZERO,
                blink,
            );
            x += colon_w + tracking;
            continue;
        }

        let inset = sw * 0.5;
        let l = x + inset;
        let r = x + digit_w - inset;
        let t = rect.top() + inset + 2.0;
        let b = rect.bottom() - inset - 2.0;
        let w = (r - l).max(4.0);
        let my = (t + b) * 0.5;
        let mx = (l + r) * 0.5;
        // True 45-degree chamfer in pixel space
        let chm = (w * 0.28).min((b - t) * 0.20);
        let gap = sw * 0.58 + 2.2;

        let line = |pts: &[Pos2]| {
            painter.add(egui::Shape::line(pts.to_vec(), stroke));
        };

        match ch {
            '0' => {
                // Chamfered octagon with diagonal 45-deg slash & dual stencil notches
                line(&[
                    pos2(r - chm * 0.95, t),
                    pos2(l + chm, t),
                    pos2(l, t + chm),
                    pos2(l, b - chm * 1.05),
                ]);
                line(&[
                    pos2(l + chm * 0.95, b),
                    pos2(r - chm, b),
                    pos2(r, b - chm),
                    pos2(r, t + chm * 1.05),
                ]);
                line(&[
                    pos2(l + 1.0, b - chm * 0.45),
                    pos2(r - 1.0, t + chm * 0.45),
                ]);
            }
            '1' => {
                // Architectural stencil 1: top cap tick, bent stem, split base serif
                line(&[pos2(mx, t), pos2(mx, t + chm * 0.55)]);
                line(&[
                    pos2(l + w * 0.08, t + chm * 0.95),
                    pos2(mx - chm * 0.45, t + chm * 0.95),
                    pos2(mx, t + chm * 1.4),
                    pos2(mx, b - chm * 0.45),
                    pos2(mx + chm * 0.45, b),
                    pos2(r, b),
                ]);
                line(&[pos2(l, b), pos2(mx - gap * 0.9, b)]);
            }
            '2' => {
                line(&[
                    pos2(l, t + chm * 1.45),
                    pos2(l, t + chm),
                    pos2(l + chm, t),
                    pos2(r - chm, t),
                    pos2(r, t + chm),
                    pos2(r, t + chm * 1.65),
                    pos2(l, b - chm * 0.55),
                    pos2(l, b),
                ]);
                line(&[pos2(l + gap * 0.95, b), pos2(r, b)]);
            }
            '3' => {
                line(&[
                    pos2(l + chm * 0.35, t),
                    pos2(r - chm, t),
                    pos2(r, t + chm),
                    pos2(r, my - chm * 0.65),
                    pos2(r - chm * 0.65, my),
                    pos2(l + w * 0.28, my),
                ]);
                line(&[
                    pos2(r, my + gap * 0.6),
                    pos2(r, b - chm),
                    pos2(r - chm, b),
                    pos2(l + chm, b),
                    pos2(l, b - chm * 0.75),
                ]);
            }
            '4' => {
                line(&[
                    pos2(r - chm * 0.35, t + 1.0),
                    pos2(l, my + chm * 0.3),
                    pos2(r - gap * 0.85, my + chm * 0.3),
                ]);
                line(&[pos2(r, t), pos2(r, my + chm * 0.3)]);
                line(&[pos2(r, my + chm * 0.3 + gap * 0.65), pos2(r, b)]);
            }
            '5' => {
                line(&[pos2(l + gap * 0.85, t), pos2(r, t)]);
                line(&[
                    pos2(l, t),
                    pos2(l, my - chm * 0.65),
                    pos2(l + chm * 0.65, my),
                    pos2(r - chm, my),
                    pos2(r, my + chm),
                    pos2(r, b - chm),
                    pos2(r - chm, b),
                    pos2(l, b),
                ]);
            }
            '6' => {
                line(&[
                    pos2(r, t),
                    pos2(l + chm, t),
                    pos2(l, t + chm),
                    pos2(l, b - chm),
                    pos2(l + chm, b),
                    pos2(r - chm, b),
                    pos2(r, b - chm),
                    pos2(r, my + chm * 0.65),
                    pos2(r - chm * 0.65, my),
                    pos2(l + gap * 0.9, my),
                ]);
            }
            '7' => {
                line(&[
                    pos2(l, t + chm * 1.25),
                    pos2(l, t),
                    pos2(r - chm, t),
                    pos2(r, t + chm),
                    pos2(r, t + chm * 1.5),
                    pos2(l + chm * 0.85, b - chm * 1.45),
                    pos2(l + chm * 0.85, b),
                ]);
            }
            '8' => {
                line(&[
                    pos2(l + chm * 0.55, my),
                    pos2(l, my - chm * 0.55),
                    pos2(l, t + chm),
                    pos2(l + chm, t),
                    pos2(r - chm, t),
                    pos2(r, t + chm),
                    pos2(r, my - chm * 0.55),
                    pos2(r - chm * 0.55, my),
                    pos2(l + chm * 0.55, my),
                ]);
                line(&[
                    pos2(l, my + gap * 0.55),
                    pos2(l, b - chm),
                    pos2(l + chm, b),
                    pos2(r - chm, b),
                    pos2(r, b - chm),
                    pos2(r, my + gap * 0.55),
                ]);
            }
            '9' => {
                line(&[
                    pos2(l, b),
                    pos2(r - chm, b),
                    pos2(r, b - chm),
                    pos2(r, t + chm),
                    pos2(r - chm, t),
                    pos2(l + chm, t),
                    pos2(l, t + chm),
                    pos2(l, my - chm * 0.65),
                    pos2(l + chm * 0.65, my),
                    pos2(r - gap * 0.9, my),
                ]);
            }
            _ => {}
        }

        x += digit_w + tracking;
    }
}

/// Paints a subtle architectural dot-grid and silky radial studio aura behind the main workspace.
pub fn paint_studio_backdrop(
    painter: &Painter,
    rect: Rect,
    p: &ThemePalette,
    recording: bool,
    time: f64,
) {
    if p.is_dither {
        // Tactile Print / Risograph backdrop: crisp halftone registration matrix + top Bayer ink band,
        // zero blurry radial neon gradients.
        let step = 18.0_f32;
        let dot_alpha = if p.is_dark { 22 } else { 30 };
        let dot_col = Color32::from_rgba_unmultiplied(p.text3.r(), p.text3.g(), p.text3.b(), dot_alpha);
        let start_x = ((rect.left() / step).floor() * step) + step * 0.5;
        let start_y = ((rect.top() / step).floor() * step) + step * 0.5;
        let mut y = start_y;
        while y < rect.bottom() {
            let mut x = start_x;
            while x < rect.right() {
                painter.rect_filled(
                    Rect::from_center_size(pos2(x, y), Vec2::splat(1.4)),
                    CornerRadius::ZERO,
                    dot_col,
                );
                x += step;
            }
            y += step;
        }

        // Subtle Bayer-dithered ink stipple header along the very top edge (pulses softly in crimson when recording)
        let band_h = 40.0_f32;
        let cell = 4.0_f32;
        let cols = (rect.width() / cell).ceil() as usize;
        let rows = (band_h / cell).ceil() as usize;
        let band_tint = if recording { p.rec } else { p.text3 };
        let band_alpha = if recording {
            let pulse = 0.75 + 0.25 * ((time * 3.0).sin() as f32);
            (if p.is_dark { 46.0 } else { 38.0 } * pulse) as u8
        } else if p.is_dark {
            24
        } else {
            22
        };
        let band_col = Color32::from_rgba_unmultiplied(
            band_tint.r(),
            band_tint.g(),
            band_tint.b(),
            band_alpha,
        );
        for gy in 0..rows {
            let y_norm = gy as f32 / rows.max(1) as f32;
            let density = (1.0 - y_norm).powf(2.0) * 0.62;
            let py = rect.top() + gy as f32 * cell;
            for gx in 0..cols {
                if density > bayer4(gx, gy) {
                    let px = rect.left() + gx as f32 * cell;
                    painter.rect_filled(
                        Rect::from_min_size(pos2(px, py), Vec2::splat(2.4)),
                        CornerRadius::ZERO,
                        band_col,
                    );
                }
            }
        }

        // Architectural reticles `⊕` in workspace corners + subtle Swiss scale ruler ticks along left margin
        let reg_col = Color32::from_rgba_unmultiplied(
            p.border_strong.r(),
            p.border_strong.g(),
            p.border_strong.b(),
            if p.is_dark { 115 } else { 135 },
        );
        for corner in [
            pos2(rect.left() + 36.0, rect.top() + 36.0),
            pos2(rect.right() - 36.0, rect.top() + 36.0),
        ] {
            paint_reticle(painter, corner, 3.6, reg_col);
        }

        // Swiss vertical precision scale ticks along the left margin of the workspace
        let tick_x = rect.left() + 30.0;
        let tick_col = Color32::from_rgba_unmultiplied(
            p.border_strong.r(),
            p.border_strong.g(),
            p.border_strong.b(),
            if p.is_dark { 65 } else { 85 },
        );
        let mut ty = rect.top() + 58.0;
        let mut idx = 0usize;
        while ty < rect.bottom() - 36.0 {
            let len = if idx.is_multiple_of(5) { 7.0 } else { 3.5 };
            painter.line_segment(
                [pos2(tick_x, ty), pos2(tick_x + len, ty)],
                Stroke::new(1.0_f32, tick_col),
            );
            ty += 12.0;
            idx += 1;
        }
        return;
    }

    // 1. Silky GPU mesh radial studio aura (zero hard circles!)
    let center = pos2(rect.center().x - 40.0, rect.top() + 140.0);
    let glow_color = if recording { p.rec } else { p.accent };
    let pulse = if recording {
        1.0 + 0.12 * ((time * 2.6).sin() as f32)
    } else {
        1.0
    };
    let primary_alpha = if p.is_dark {
        if recording { 38 } else { 24 }
    } else if recording {
        26
    } else {
        15
    };
    paint_radial_glow(painter, center, 440.0 * pulse, glow_color, primary_alpha);

    // Subtle cool counter-aura on the right
    let cool_alpha = if p.is_dark { 18 } else { 10 };
    paint_radial_glow(
        painter,
        pos2(rect.right() - 120.0, rect.top() + 310.0),
        380.0,
        p.computer,
        cool_alpha,
    );

    // 2. Crisp architectural dot grid (24px pitch, ultra-low opacity)
    let step = 24.0_f32;
    let dot_alpha = if p.is_dark { 15 } else { 18 };
    let dot_col = Color32::from_rgba_unmultiplied(p.text3.r(), p.text3.g(), p.text3.b(), dot_alpha);
    let start_x = ((rect.left() / step).floor() * step) + step * 0.5;
    let start_y = ((rect.top() / step).floor() * step) + step * 0.5;
    let mut y = start_y;
    while y < rect.bottom() {
        let mut x = start_x;
        while x < rect.right() {
            painter.rect_filled(
                Rect::from_center_size(pos2(x, y), Vec2::splat(1.3)),
                CornerRadius::ZERO,
                dot_col,
            );
            x += step;
        }
        y += step;
    }
}

/// Paints a silky GPU-interpolated vertical fade mask along the top or bottom edge of a ScrollArea
/// so clipped scroll content melts smoothly into `bg` instead of hard-cutting.
pub fn paint_scroll_fade(painter: &Painter, rect: Rect, bg: Color32, height: f32, is_top: bool) {
    let h = height.min(rect.height() * 0.45);
    if h <= 1.0 {
        return;
    }
    let solid = Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), 248);
    let mid = Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), 110);
    let clear = Color32::from_rgba_unmultiplied(bg.r(), bg.g(), bg.b(), 0);

    let (y0, y1, y2) = if is_top {
        (rect.top(), rect.top() + h * 0.45, rect.top() + h)
    } else {
        (rect.bottom(), rect.bottom() - h * 0.45, rect.bottom() - h)
    };

    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(pos2(rect.left(), y0), solid);
    mesh.colored_vertex(pos2(rect.right(), y0), solid);
    mesh.colored_vertex(pos2(rect.left(), y1), mid);
    mesh.colored_vertex(pos2(rect.right(), y1), mid);
    mesh.colored_vertex(pos2(rect.left(), y2), clear);
    mesh.colored_vertex(pos2(rect.right(), y2), clear);

    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    mesh.add_triangle(2, 3, 4);
    mesh.add_triangle(3, 5, 4);
    painter.add(egui::Shape::mesh(mesh));
}

/// Borderless ghost button with crisp icon + subtle label (used in the top header & title row).
pub fn ghost_button(
    ui: &mut Ui,
    icon: Option<Icon>,
    label: &str,
    p: &ThemePalette,
    danger: bool,
) -> Response {
    let font = FontId::proportional(13.0);
    let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), p.text2);
    let icon_w = if icon.is_some() { 15.0 + 7.0 } else { 0.0 };
    let size = vec2(icon_w + galley.size().x + 18.0, CONTROL_H);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = resp.hovered();

    let bg = if danger && hovered {
        p.danger_soft
    } else if hovered {
        p.surface2
    } else {
        Color32::TRANSPARENT
    };
    let fg = if danger {
        p.danger
    } else if hovered {
        p.text
    } else {
        p.text2
    };

    let painter = ui.painter();
    let cr = CornerRadius::same(p.control_radius());
    if bg != Color32::TRANSPARENT {
        painter.rect(
            rect,
            cr,
            bg,
            Stroke::new(1.0_f32, if danger { p.danger.gamma_multiply(0.35) } else { p.border }),
            egui::StrokeKind::Inside,
        );
    }

    let mut x = rect.left() + 9.0;
    if let Some(ic) = icon {
        let icon_rect = Rect::from_center_size(pos2(x + 7.5, rect.center().y), vec2(15.0, 15.0));
        paint_icon(painter, icon_rect, ic, fg);
        x += 22.0;
    }
    painter.text(
        pos2(x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Square [`ghost_button`] showing only `icon`, with `label` as its tooltip. Used in the header
/// of a narrow window, where the labelled buttons do not fit.
pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    p: &ThemePalette,
    danger: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(CONTROL_H), Sense::click());
    let hovered = resp.hovered();
    if hovered {
        ui.painter().rect(
            rect,
            CornerRadius::same(p.control_radius()),
            if danger { p.danger_soft } else { p.surface2 },
            Stroke::new(1.0_f32, if danger { p.danger.gamma_multiply(0.35) } else { p.border }),
            egui::StrokeKind::Inside,
        );
    }
    let fg = if danger {
        p.danger
    } else if hovered {
        p.text
    } else {
        p.text2
    };
    paint_icon(ui.painter(), Rect::from_center_size(rect.center(), vec2(15.0, 15.0)), icon, fg);
    resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(label)
}

/// Filled dialog button (Delete, Next, Done...) with the same height as [`ghost_button`], so
/// both sit on one line.
pub fn solid_button(ui: &mut Ui, label: &str, fill: Color32, text: Color32) -> Response {
    let font = FontId::new(13.0, egui::FontFamily::Name("semibold".into()));
    let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), text);
    let size = vec2(galley.size().x + 28.0, CONTROL_H);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let bg = if resp.hovered() { fill.gamma_multiply(0.88) } else { fill };
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(2), bg);
    painter.text(rect.center(), Align2::CENTER_CENTER, label, font, text);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Industrial hardware frameless window control key (Minimize / Maximize / Close).
pub fn window_control_button(
    ui: &mut Ui,
    icon: Icon,
    p: &ThemePalette,
    is_close: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 28.0), Sense::click());
    let hovered = resp.hovered();
    let (bg, border, fg) = if hovered && is_close {
        (p.rec, p.rec, Color32::WHITE)
    } else if hovered {
        (p.surface3, p.border_strong, p.text)
    } else if is_close {
        (p.bg, p.border_strong, p.text2)
    } else {
        (p.bg, p.border, p.text2)
    };
    let painter = ui.painter();
    if is_close {
        paint_chamfer_frame(painter, rect, 4.0, bg, Stroke::new(1.0_f32, border));
    } else {
        painter.rect(
            rect,
            CornerRadius::same(2),
            bg,
            Stroke::new(1.0_f32, border),
            egui::StrokeKind::Inside,
        );
    }
    let ic_rect = Rect::from_center_size(rect.center(), Vec2::splat(13.5));
    paint_icon(painter, ic_rect, icon, fg);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Tactile action button with crisp icon, specular rim, and optional primary accent style.
pub fn action_button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    progress: Option<f32>,
    p: &ThemePalette,
) -> Response {
    action_button_styled(ui, icon, label, enabled, false, progress, p)
}

pub fn action_button_styled(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    primary: bool,
    progress: Option<f32>,
    p: &ThemePalette,
) -> Response {
    let font = FontId::new(
        12.5,
        if primary {
            egui::FontFamily::Name("semibold".into())
        } else {
            egui::FontFamily::Proportional
        },
    );
    let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), p.text);
    let size = vec2(15.0 + 7.0 + galley.size().x + 24.0, BUTTON_H);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let hovered = enabled && resp.hovered();

    let (bg, border, fg, ic_col) = if primary && enabled {
        let bg = if hovered {
            p.accent.gamma_multiply(0.88)
        } else {
            p.accent
        };
        (bg, p.accent, p.on_accent, p.on_accent)
    } else {
        let bg = if hovered { p.surface3 } else { p.surface2 };
        let border = if hovered { p.border_strong } else { p.border };
        let fg = if enabled || progress.is_some() { p.text } else { p.text3 };
        let ic = if hovered { p.text } else { p.text2 };
        (bg, border, fg, ic)
    };

    let painter = ui.painter();
    let cr = CornerRadius::same(if p.is_dither { 3 } else { 9 });
    painter.rect(
        rect,
        cr,
        bg,
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );
    if let Some(pct) = progress {
        let fill_w = rect.width() * pct.clamp(0.0, 1.0);
        if fill_w > 1.0 {
            let fill_rect = Rect::from_min_size(rect.min, vec2(fill_w, rect.height()));
            painter.rect_filled(fill_rect, cr, p.accent_soft);
        }
    }

    let icon_rect = Rect::from_center_size(
        pos2(rect.left() + 12.0 + 7.5, rect.center().y),
        vec2(15.0, 15.0),
    );
    paint_icon(painter, icon_rect, icon, ic_col);
    painter.text(
        pos2(rect.left() + 34.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Sleek studio pill toggle switch with subtle illuminated border when active.
pub fn toggle_pill(
    ui: &mut Ui,
    on: &mut bool,
    label: &str,
    enabled: bool,
    compact: bool,
    p: &ThemePalette,
) -> Response {
    let font = FontId::proportional(if compact { 12.5 } else { 13.0 });
    let galley = ui.painter().layout_no_wrap(label.to_string(), font.clone(), p.text);
    let h = CONTROL_H;
    let pad_l = if compact { 7.0 } else { 9.0 };
    let pad_r = if compact { 11.0 } else { 13.0 };
    let track_w = 28.0_f32;
    let track_h = 16.0_f32;
    let gap = 9.0_f32;
    let size = vec2(pad_l + track_w + gap + galley.size().x + pad_r, h);

    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, mut resp) = ui.allocate_exact_size(size, sense);
    if enabled && resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }

    let hovered = enabled && resp.hovered();
    let painter = ui.painter();
    let container_bg = if *on && enabled {
        Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), if p.is_dark { 18 } else { 12 })
    } else if hovered {
        p.surface3
    } else {
        p.surface2
    };
    let container_stroke = if hovered {
        Stroke::new(1.0_f32, p.border_strong)
    } else if *on && enabled {
        Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 65),
        )
    } else {
        Stroke::new(1.0_f32, p.border)
    };
    let container_cr = CornerRadius::same(if p.is_dither { 3 } else { 9 });
    painter.rect(
        rect,
        container_cr,
        container_bg,
        container_stroke,
        egui::StrokeKind::Inside,
    );

    let track_rect = Rect::from_center_size(
        pos2(rect.left() + pad_l + track_w * 0.5, rect.center().y),
        vec2(track_w, track_h),
    );
    let track_fill = if *on {
        if enabled { p.accent } else { p.accent.gamma_multiply(0.5) }
    } else {
        p.surface3
    };
    let track_stroke = if *on {
        Stroke::NONE
    } else {
        Stroke::new(1.0_f32, p.border_strong)
    };
    painter.rect(
        track_rect,
        CornerRadius::same(p.pill_radius()),
        track_fill,
        track_stroke,
        egui::StrokeKind::Inside,
    );

    let knob_x = if *on {
        track_rect.right() - 8.0
    } else {
        track_rect.left() + 8.0
    };
    let knob_color = if *on { p.on_accent } else { p.text2 };
    if p.is_dither {
        painter.rect_filled(
            Rect::from_center_size(pos2(knob_x, track_rect.center().y), Vec2::splat(10.0)),
            CornerRadius::same(1),
            knob_color,
        );
    } else {
        painter.circle_filled(pos2(knob_x, track_rect.center().y), 5.2, knob_color);
    }

    let label_color = if !enabled {
        p.text3
    } else if *on {
        p.text
    } else {
        p.text2
    };
    painter.text(
        pos2(track_rect.right() + gap, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        label_color,
    );
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Soft tinted speaker chip (`● Yo ✎` / `● Otros ✎`), or crisp Risograph ink-stamp chip in dither themes.
pub fn speaker_pill(
    ui: &mut Ui,
    label: &str,
    fg: Color32,
    bg: Color32,
    enabled: bool,
    show_pencil: bool,
    is_dither: bool,
) -> Response {
    let display = if is_dither {
        label.to_uppercase()
    } else {
        label.to_string()
    };
    let font = FontId::new(
        if is_dither { 11.0 } else { 12.0 },
        egui::FontFamily::Name("semibold".into()),
    );
    let galley = ui.painter().layout_no_wrap(display.clone(), font.clone(), fg);
    let pencil_w = if show_pencil { 16.0 } else { 0.0 };
    let size = vec2(10.0 + 7.0 + 6.0 + galley.size().x + pencil_w + 10.0, CONTROL_H);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let hovered = enabled && resp.hovered();

    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(if is_dither { 3 } else { 99 }),
        bg,
        Stroke::new(
            1.0_f32,
            if hovered {
                fg.gamma_multiply(0.9)
            } else if is_dither {
                fg.gamma_multiply(0.45)
            } else {
                fg.gamma_multiply(0.22)
            },
        ),
        egui::StrokeKind::Inside,
    );
    if is_dither {
        painter.rect_filled(
            Rect::from_center_size(pos2(rect.left() + 13.0, rect.center().y), Vec2::splat(5.5)),
            CornerRadius::ZERO,
            fg,
        );
    } else {
        painter.circle_filled(pos2(rect.left() + 13.0, rect.center().y), 3.3, fg);
    }
    painter.text(
        pos2(rect.left() + 22.0, rect.center().y),
        Align2::LEFT_CENTER,
        display,
        font,
        fg,
    );
    if show_pencil {
        let p_rect = Rect::from_center_size(
            pos2(rect.right() - 13.0, rect.center().y),
            vec2(11.0, 11.0),
        );
        paint_icon(painter, p_rect, Icon::Pencil, fg.gamma_multiply(0.78));
    }
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

fn mix_rgb(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

fn c32_to_f32(c: Color32) -> [f32; 3] {
    [c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0]
}

/// Arc UI (`@uiarc/voice-orb`) & ElevenLabs-inspired 3D Fresnel liquid Aura Voice Orb trigger.
/// Rendered with a high-resolution polar `egui::Mesh` so internal plasma gradients, Fresnel rim
/// lighting, and atmospheric glow blend seamlessly on GPU with zero hard concentric steps.
pub fn record_button(
    ui: &mut Ui,
    active: bool,
    enabled: bool,
    audio_level: f32,
    time: f64,
    p: &ThemePalette,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::splat(94.0),
        if enabled { Sense::click() } else { Sense::hover() },
    );
    let hovered = enabled && resp.hovered();
    let hover_mix = ui.ctx().animate_bool_with_time(
        egui::Id::unique("voice_orb_hover"),
        hovered,
        0.45,
    );
    let active_mix = ui.ctx().animate_bool_with_time(
        egui::Id::unique("voice_orb_active"),
        active,
        0.38,
    );

    let painter = ui.painter();
    let c = rect.center();
    let t = time as f32;
    let lvl = if active { audio_level.clamp(0.0, 1.0) } else { 0.0 };

    if p.is_dither {
        // Tactile Print 1-Bit Ordered Bayer Dither Orb (clean-room Lambertian sphere + Bayer 4x4).
        let outer_r = 43.0_f32;
        let sphere_r = 36.5 + hover_mix * 1.4 + active_mix * (1.2 + lvl * 2.8);

        // Recessed print-plate backing circle + 1px drafting compass ring
        painter.circle_filled(c, outer_r, p.bg);
        let ring_col = if active {
            p.rec
        } else if hovered {
            p.accent
        } else {
            p.border_strong
        };
        painter.circle_stroke(c, outer_r, Stroke::new(1.0_f32, ring_col));

        // 4 technical drafting crosshair ticks (N / S / E / W)
        for (dx, dy) in [(0.0, -1.0), (0.0, 1.0), (-1.0, 0.0), (1.0, 0.0)] {
            painter.line_segment(
                [
                    pos2(c.x + dx * (outer_r - 3.5), c.y + dy * (outer_r - 3.5)),
                    pos2(c.x + dx * (outer_r + 2.5), c.y + dy * (outer_r + 2.5)),
                ],
                Stroke::new(1.0_f32, ring_col),
            );
        }

        // Orbiting key-light vector over the 3D sphere
        let light_ang = t * (0.65 + active_mix * 0.9);
        let lx = light_ang.cos() * 0.58 - 0.18;
        let ly = light_ang.sin() * 0.42 - 0.32;
        let lz = (1.0_f32 - (lx * lx + ly * ly).min(0.85)).sqrt();

        let cell = 3.0_f32;
        let px_sz = 2.35_f32;
        let half_cells = (sphere_r / cell).ceil() as i32;
        let stop_half = 8.5_f32;

        let base_ink = if active {
            p.rec
        } else if !enabled {
            p.text3
        } else {
            p.text
        };

        for gy in -half_cells..=half_cells {
            let dy = gy as f32 * cell;
            for gx in -half_cells..=half_cells {
                let dx = gx as f32 * cell;
                let dist = (dx * dx + dy * dy).sqrt();
                if dist > sphere_r {
                    continue;
                }
                // Carve clean square stop cutout in the center while recording
                if active_mix > 0.35 && dx.abs() < stop_half + 2.5 && dy.abs() < stop_half + 2.5 {
                    continue;
                }

                let nx = dx / sphere_r;
                let ny = dy / sphere_r;
                let r2 = (nx * nx + ny * ny).min(1.0);
                let nz = (1.0 - r2).sqrt();

                // Lambertian diffuse + acoustic wave ripple across the sphere surface
                let diff = (nx * lx + ny * ly + nz * lz).max(0.0);
                let wave = ((nx * 4.5 + ny * 3.2 - t * (1.8 + active_mix * 2.4)).sin() * 0.5 + 0.5)
                    * (0.14 + hover_mix * 0.12 + active_mix * (0.20 + lvl * 0.35));
                let rim = (1.0 - nz).powf(2.2) * (0.25 + hover_mix * 0.25 + active_mix * 0.35);
                let lum = (0.10 + diff * 0.78 + wave + rim * 0.45)
                    * if enabled { 1.0 } else { 0.42 };

                let bx = (gx + half_cells) as usize;
                let by = (gy + half_cells) as usize;
                if lum.clamp(0.0, 1.0) > bayer4(bx, by) {
                    // On hover while idle, tint the sunlit specular crest in vermilion ink!
                    let dot_col = if !active && hover_mix > 0.15 && (diff > 0.52 || rim > 0.22) {
                        p.accent
                    } else {
                        base_ink
                    };
                    painter.rect_filled(
                        Rect::from_center_size(pos2(c.x + dx, c.y + dy), Vec2::splat(px_sz)),
                        CornerRadius::ZERO,
                        dot_col,
                    );
                }
            }
        }

        // Crisp pixel-aligned stop square while recording
        if active_mix > 0.15 {
            let sq = Rect::from_center_size(c, Vec2::splat(14.0));
            painter.rect(
                sq,
                CornerRadius::same(1),
                p.rec,
                Stroke::new(1.0_f32, p.text),
                egui::StrokeKind::Inside,
            );
        }

        return if enabled {
            resp.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            resp
        };
    }

    // 1. Wide, dreamy red atmospheric mist aura behind the orb
    let aura_col = p.rec;
    let aura_alpha = if !enabled {
        10
    } else {
        (26.0 + hover_mix * 36.0 + active_mix * (32.0 + lvl * 46.0)).min(115.0) as u8
    };
    let aura_radius = 48.0 + hover_mix * 7.0 + active_mix * (5.0 + lvl * 12.0);
    paint_radial_glow(painter, c, aura_radius, aura_col, aura_alpha);

    // 2. High-resolution polar 3D misty red aurora orb (translucent & softly feathered edges)
    let rings = 16usize;
    let sectors = 56usize;
    let base_r = 37.5 + hover_mix * 1.8 + active_mix * (1.5 + lvl * 3.8);

    // Deep smoky crimson -> vivid red nebula -> luminous scarlet ember
    let mist_void = [0.09, 0.012, 0.016];
    let red_mid = c32_to_f32(p.rec);
    let red_deep = [
        (red_mid[0] * 0.72).clamp(0.0, 1.0),
        (red_mid[1] * 0.16).clamp(0.0, 1.0),
        (red_mid[2] * 0.18).clamp(0.0, 1.0),
    ];
    let red_ember = [
        1.0,
        (red_mid[1] * 1.18 + 0.16).min(1.0),
        (red_mid[2] * 0.92 + 0.10).min(1.0),
    ];
    let rim_red = [
        1.0,
        (red_mid[1] * 0.62 + 0.22).min(1.0),
        (red_mid[2] * 0.55 + 0.18).min(1.0),
    ];

    // Constant, slow, meditative mist drift (zero phase jump on hover!)
    let flow = t * 0.22;
    let ca = (flow * 0.35).cos();
    let sa = (flow * 0.35).sin();

    let glow_boost = (0.42 + hover_mix * 0.48 + active_mix * (0.40 + lvl * 0.30)).clamp(0.0, 1.2);

    let shade_vertex = |nx: f32, ny: f32, r_norm: f32| -> Color32 {
        let sz = (1.0 - (r_norm * r_norm).min(1.0)).sqrt();
        let rx = nx * ca - ny * sa;
        let ry = nx * sa + ny * ca;

        // Domain-warped 2-octave red smoke/nebula plumes (organic wispy clouds!)
        let w1 = organic_noise(rx * 1.75 + flow * 0.52, ry * 1.75 - flow * 0.41, sz * 1.5 + flow * 0.32);
        let w2 = organic_noise(
            rx * 2.85 + (w1 - 0.5) * 1.65 - flow * 0.38,
            ry * 2.85 - (w1 - 0.5) * 1.65 + flow * 0.34,
            sz * 2.1 - flow * 0.26,
        );
        let plume = (0.42 * w1 + 0.58 * w2).clamp(0.0, 1.0);
        // Sculpted smoky clouds with deep dark-red hollows & bright red wisps
        let cloud = smoothstep((plume - 0.18) / 0.68);
        let wisp = smoothstep((plume - 0.54) / 0.38);

        // Soft misty radial fade so the red nebula stays airy & translucent
        let soft_edge = (1.0 - smoothstep((r_norm - 0.50) / 0.50)).clamp(0.0, 1.0);
        let edge_noise = (0.60 + 0.55 * w2).clamp(0.0, 1.15);
        let base_translucency = 0.62 + 0.16 * hover_mix + 0.18 * active_mix;
        let mist_alpha =
            (soft_edge * (0.26 + 0.74 * cloud) * edge_noise * base_translucency).clamp(0.0, 0.80);

        // Soft glowing crimson Fresnel veil right inside the misty perimeter
        let veil_ring = (-(r_norm - 0.76).powi(2) / (2.0 * 0.13 * 0.13)).exp()
            * (0.16 + 0.34 * hover_mix + 0.28 * active_mix)
            * (0.55 + 0.45 * w1);

        let mut rgb = mix_rgb(mist_void, red_deep, 0.35 + 0.65 * cloud);
        rgb = mix_rgb(rgb, red_mid, (cloud * glow_boost).clamp(0.0, 1.0));
        // Luminous warm ember filaments glowing from inside when hovered or recording
        let inner_lum = (wisp * sz.powf(0.55) * (0.22 + hover_mix * 0.62 + active_mix * (0.58 + lvl * 0.40)))
            .clamp(0.0, 1.0);
        rgb = mix_rgb(rgb, red_ember, inner_lum * 0.88);
        rgb = mix_rgb(rgb, rim_red, (veil_ring * 0.72).clamp(0.0, 0.82));

        let final_alpha = (mist_alpha + veil_ring * 0.42).clamp(0.0, 0.84)
            * if enabled { 1.0 } else { 0.40 };

        Color32::from_rgba_unmultiplied(
            (rgb[0] * 255.0).clamp(0.0, 255.0) as u8,
            (rgb[1] * 255.0).clamp(0.0, 255.0) as u8,
            (rgb[2] * 255.0).clamp(0.0, 255.0) as u8,
            (final_alpha * 255.0).clamp(0.0, 255.0) as u8,
        )
    };

    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(c, shade_vertex(0.0, 0.0, 0.0));

    for ri in 1..=rings {
        let r_norm = ri as f32 / rings as f32;
        for si in 0..sectors {
            let ang = (si as f32 / sectors as f32) * TAU;
            let ca_s = ang.cos();
            let sa_s = ang.sin();

            // Gentle organic misty edge undulation (stronger with live voice)
            let wn = organic_noise(ca_s * 1.4 + flow * 0.9, sa_s * 1.4 - flow * 0.8, flow * 0.6) - 0.5;
            let wobble = wn * (1.8 + hover_mix * 1.2 + active_mix * (1.8 + lvl * 4.5)) * r_norm;

            let px_r = r_norm * (base_r + wobble);
            let pos = pos2(c.x + ca_s * px_r, c.y + sa_s * px_r);
            let col = if ri == rings {
                Color32::from_rgba_unmultiplied(p.rec.r(), p.rec.g(), p.rec.b(), 0)
            } else {
                shade_vertex(ca_s * r_norm, sa_s * r_norm, r_norm)
            };
            mesh.colored_vertex(pos, col);
        }
    }

    for si in 0..sectors {
        let next = (si + 1) % sectors;
        mesh.add_triangle(0, (1 + si) as u32, (1 + next) as u32);
    }
    for ri in 1..rings {
        let row0 = 1 + (ri - 1) * sectors;
        let row1 = 1 + ri * sectors;
        for si in 0..sectors {
            let next = (si + 1) % sectors;
            let a = (row0 + si) as u32;
            let b = (row0 + next) as u32;
            let d = (row1 + si) as u32;
            let e = (row1 + next) as u32;
            mesh.add_triangle(a, d, e);
            mesh.add_triangle(a, e, b);
        }
    }
    painter.add(egui::Shape::mesh(mesh));

    // 3. Subtle circular glass button border so it reads unmistakably as a tactile button
    let border_r = base_r - 1.5;
    let border_a = if !enabled {
        24
    } else {
        (46.0 + hover_mix * 68.0 + active_mix * 64.0).min(155.0) as u8
    };
    let border_col = Color32::from_rgba_unmultiplied(
        (p.rec.r() as f32 * 0.82 + 45.0).min(255.0) as u8,
        (p.rec.g() as f32 * 0.78 + 38.0).min(255.0) as u8,
        (p.rec.b() as f32 * 0.78 + 38.0).min(255.0) as u8,
        border_a,
    );
    painter.circle_stroke(c, border_r, Stroke::new(1.0_f32, border_col));

    // 4. Minimalist frosted stop glyph ONLY while actively recording
    if active_mix > 0.05 {
        let sq_sz = 14.0 + 2.0 * active_mix;
        let sq = Rect::from_center_size(c, Vec2::splat(sq_sz));
        let a = (active_mix * 235.0) as u8;
        painter.rect_filled(
            sq,
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(255, 255, 255, a),
        );
    }

    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Fast deterministic 3D value noise (`0.0..=1.0`) for organic, non-repetitive LED patterns.
fn hash3(ix: i32, iy: i32, iz: i32) -> f32 {
    let mut n = ix
        .wrapping_mul(374_761_393)
        .wrapping_add(iy.wrapping_mul(668_265_263))
        .wrapping_add(iz.wrapping_mul(2_147_483_647));
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    let u = (n ^ (n >> 16)) as u32;
    (u & 0x00ff_ffff) as f32 / 16_777_215.0
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn organic_noise(x: f32, y: f32, z: f32) -> f32 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let iz = z.floor() as i32;
    let fx = smoothstep(x - ix as f32);
    let fy = smoothstep(y - iy as f32);
    let fz = smoothstep(z - iz as f32);

    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let c000 = hash3(ix, iy, iz);
    let c100 = hash3(ix + 1, iy, iz);
    let c010 = hash3(ix, iy + 1, iz);
    let c110 = hash3(ix + 1, iy + 1, iz);
    let c001 = hash3(ix, iy, iz + 1);
    let c101 = hash3(ix + 1, iy, iz + 1);
    let c011 = hash3(ix, iy + 1, iz + 1);
    let c111 = hash3(ix + 1, iy + 1, iz + 1);

    let x00 = lerp(c000, c100, fx);
    let x10 = lerp(c010, c110, fx);
    let x01 = lerp(c001, c101, fx);
    let x11 = lerp(c011, c111, fx);
    lerp(lerp(x00, x10, fy), lerp(x01, x11, fy), fz)
}

/// Organic double-beat cardiac/acoustic ring (`lub-dub`) travelling outward from center (`dist = 0 -> 1`).
fn heartbeat_ring(dist: f32, time: f32, period: f32, ring_width: f32) -> f32 {
    let phase = (time % period) / period; // 0..1
    // Primary beat ("lub"): expands from 0.0 -> 1.15 over first 52% of cycle
    let r1 = phase * 2.15;
    let env1 = (1.0 - phase * 1.45).clamp(0.0, 1.0);
    let b1 = (-(dist - r1).powi(2) / (2.0 * ring_width * ring_width)).exp() * env1;

    // Secondary softer echo beat ("dub"): starts slightly later at phase 0.16
    let p2 = (phase - 0.16).max(0.0);
    let r2 = p2 * 1.95;
    let env2 = if phase > 0.16 {
        (1.0 - p2 * 1.65).clamp(0.0, 1.0) * 0.65
    } else {
        0.0
    };
    let b2 = (-(dist - r2).powi(2) / (2.0 * (ring_width * 1.15).powi(2))).exp() * env2;

    (b1 + b2).clamp(0.0, 1.0)
}

/// Arc UI (`@uiarc/dot-matrix-loader`) inspired animated 5x5 LED dot-matrix loader.
/// Emits soft center-outward heartbeat ripples with organic noise; unlit dots dissolve at edges.
pub fn dot_matrix_loader(
    ui: &mut Ui,
    cols: usize,
    rows: usize,
    size: f32,
    time: f64,
    color: Color32,
    p: &ThemePalette,
) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let painter = ui.painter();
    let pad = size * 0.14;
    let inner = rect.shrink(pad);
    let step_x = if cols > 1 { inner.width() / (cols - 1) as f32 } else { 0.0 };
    let step_y = if rows > 1 { inner.height() / (rows - 1) as f32 } else { 0.0 };
    let dot_r = (step_x.min(step_y) * 0.27).clamp(1.2, 2.3);
    let t = time as f32;
    let half_c = (cols as f32 - 1.0).max(1.0) * 0.5;
    let half_r = (rows as f32 - 1.0).max(1.0) * 0.5;

    for r in 0..rows {
        for c in 0..cols {
            let cx = inner.left() + c as f32 * step_x;
            let cy = inner.top() + r as f32 * step_y;

            let nx = (c as f32 - half_c) / half_c;
            let ny = (r as f32 - half_r) / half_r;
            let r_norm = (nx * nx + ny * ny).sqrt();
            let edge_fade = (1.0 - (r_norm * 0.82).powi(2)).clamp(0.0, 1.0).powf(1.5);

            // Organic center-outward heartbeat + subtle random shimmer
            let n = organic_noise(c as f32 * 0.65, r as f32 * 0.65, t * 1.4);
            let pulse = heartbeat_ring((r_norm * 0.85 + (n - 0.5) * 0.14).max(0.0), t, 1.9, 0.26);
            let intensity = (pulse * (0.65 + 0.45 * n) * edge_fade).clamp(0.0, 1.0);

            let unlit_alpha = ((if p.is_dark { 7.0 } else { 10.0 }) * edge_fade).round() as u8;
            if unlit_alpha >= 2 {
                let base_dot = Color32::from_rgba_unmultiplied(
                    p.text3.r(),
                    p.text3.g(),
                    p.text3.b(),
                    unlit_alpha,
                );
                painter.circle_filled(pos2(cx, cy), dot_r * 0.72, base_dot);
            }

            if intensity > 0.06 {
                let a = (intensity * 235.0) as u8;
                if a >= 4 {
                    let lit = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a);
                    if intensity > 0.55 {
                        let halo_a = ((intensity - 0.5) * 85.0 * edge_fade) as u8;
                        if halo_a >= 2 {
                            painter.circle_filled(
                                pos2(cx, cy),
                                dot_r * 1.85,
                                Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), halo_a),
                            );
                        }
                    }
                    painter.circle_filled(pos2(cx, cy), dot_r * (0.68 + 0.38 * intensity), lit);
                }
            }
        }
    }
}

/// Organic center-outward LED Dot-Matrix studio indicator (`19x5`):
/// - Idle (unhovered): whisper-faint core with a rare, soft heartbeat every ~4.6s; edges vanish into bg.
/// - Hover: wakes smoothly with organic center-outward ripples and soft ember noise.
/// - Recording: reacts directly to real-time microphone/PC audio RMS (`audio_level`), radiating
///   living acoustic heartbeat pulses outward from the center as you speak.
/// - Transcribing: calm center-outward double-beat radial pulse loader.
pub fn studio_waveform(
    ui: &mut Ui,
    active: bool,
    busy_import: bool,
    hover_mix: f32,
    audio_level: f32,
    time: f64,
    p: &ThemePalette,
) {
    let cols = 19usize;
    let rows = 5usize;
    let pitch_x = 10.0_f32;
    let pitch_y = 9.5_f32;
    let total_w = (cols - 1) as f32 * pitch_x + 12.0;
    let total_h = (rows - 1) as f32 * pitch_y + 12.0;
    let (rect, _) = ui.allocate_exact_size(vec2(total_w, total_h), Sense::hover());
    let painter = ui.painter();
    let t = time as f32;

    if p.is_dither {
        // Tactile Print 1-Bit Halftone Spectral Matrix (24x7 crisp square pixels, Bayer-thresholded)
        let d_cols = 24usize;
        let d_rows = 7usize;
        let cell_x = 7.8_f32;
        let cell_y = 6.5_f32;
        let px = 4.6_f32;
        let ox = rect.center().x - (d_cols as f32 - 1.0) * cell_x * 0.5;
        let oy = rect.center().y - (d_rows as f32 - 1.0) * cell_y * 0.5;
        let socket_col = Color32::from_rgba_unmultiplied(
            p.border_strong.r(),
            p.border_strong.g(),
            p.border_strong.b(),
            if p.is_dark { 48 } else { 58 },
        );

        for c in 0..d_cols {
            let cx = ox + c as f32 * cell_x;
            let u = c as f32 / (d_cols - 1) as f32; // 0..1
            let bell = (1.0 - ((u - 0.5) * 2.0).powi(2)).max(0.0).powf(0.85);

            // Compute target column height (0.0..=1.0)
            let col_amp = if active {
                let n = organic_noise(c as f32 * 0.45, 1.3, t * 4.8);
                let wave = ((u * 14.0 - t * 6.0).sin() * 0.5 + 0.5) * 0.35;
                ((0.18 + audio_level * 1.15) * (0.45 + 0.55 * n + wave) * (0.35 + 0.65 * bell))
                    .clamp(0.08, 1.0)
            } else if busy_import {
                let sweep = ((u * 8.0 - t * 3.4).sin() * 0.5 + 0.5) * bell;
                (0.15 + sweep * 0.80).clamp(0.0, 1.0)
            } else {
                let breathe = ((u * 6.0 - t * 1.3).sin() * 0.5 + 0.5) * bell;
                let wake = 0.22 + hover_mix * 0.58;
                (0.10 + breathe * wake).clamp(0.0, 1.0)
            };

            for r in 0..d_rows {
                let cy = oy + r as f32 * cell_y;
                let dist_center =
                    ((r as f32 - (d_rows as f32 - 1.0) * 0.5).abs()) / ((d_rows as f32 - 1.0) * 0.5);
                let px_rect = Rect::from_center_size(pos2(cx, cy), Vec2::splat(px));

                // Bayer halftone falloff from center row outward
                let strength = ((col_amp - dist_center * 0.85) * 1.55).clamp(0.0, 1.0);
                if strength > bayer4(c, r) + 0.05 {
                    let ink = if active {
                        if dist_center < 0.35 { p.rec } else { p.accent_text }
                    } else if busy_import || hover_mix > 0.25 {
                        if dist_center < 0.35 { p.accent } else { p.text }
                    } else {
                        p.text2
                    };
                    painter.rect_filled(px_rect, CornerRadius::ZERO, ink);
                } else {
                    painter.rect_filled(
                        Rect::from_center_size(pos2(cx, cy), Vec2::splat(1.6)),
                        CornerRadius::ZERO,
                        socket_col,
                    );
                }
            }
        }
        return;
    }

    let center_col = (cols as f32 - 1.0) * 0.5;
    let center_row = (rows as f32 - 1.0) * 0.5;
    let dot_r = 2.05_f32;

    for c in 0..cols {
        let nx = (c as f32 - center_col) / center_col.max(1.0); // -1..1
        let h_fade = (1.0 - nx * nx).clamp(0.0, 1.0).powf(1.55);

        let x = rect.left() + 6.0 + c as f32 * pitch_x;
        for r in 0..rows {
            let y = rect.top() + 6.0 + r as f32 * pitch_y;
            let ny = (r as f32 - center_row) / center_row.max(1.0); // -1..1
            let v_fade = (1.0 - (ny * 0.92).powi(2)).clamp(0.0, 1.0).powf(1.1);
            // Elliptical vignette so edges & corners dissolve completely into the card background
            let edge_fade = (h_fade * v_fade).clamp(0.0, 1.0);

            // Normalized elliptical distance from center (0.0 at center -> ~1.0 at perimeter)
            let radial = (nx * nx * 0.85 + ny * ny * 0.65).sqrt();

            // Unlit dot socket: nearly invisible even in center, 0% at edges
            let unlit_base = if active {
                9.0
            } else {
                5.5 + 4.5 * hover_mix
            };
            let unlit_alpha = (unlit_base * edge_fade).round() as u8;
            if unlit_alpha >= 2 {
                let dim_dot = Color32::from_rgba_unmultiplied(
                    p.text3.r(),
                    p.text3.g(),
                    p.text3.b(),
                    unlit_alpha,
                );
                painter.circle_filled(pos2(x, y), dot_r * 0.68, dim_dot);
            }

            // Two-octave smooth 3D organic noise (gives natural non-mechanical variation)
            let n_slow = organic_noise(c as f32 * 0.34, r as f32 * 0.55, t * 0.55);
            let n_med = organic_noise(c as f32 * 0.62 + 11.3, r as f32 * 0.82 + 4.7, t * 1.45);
            let jitter = (n_slow - 0.5) * 0.22 + (n_med - 0.5) * 0.10;
            let org_radial = (radial + jitter).max(0.0);

            let lit_strength = if active {
                // Live recording: soft core heartbeat + real voice-driven center-outward acoustic bloom!
                let base_heart = heartbeat_ring(org_radial, t, 1.75, 0.20) * 0.42;
                let voice_reach = 0.16 + audio_level * 0.98;
                let voice_bloom = (1.0 - (org_radial / voice_reach).powf(1.8)).clamp(0.0, 1.0)
                    * (0.28 + 0.72 * audio_level);
                let voice_ripple = heartbeat_ring(org_radial, t * 1.35, 1.15, 0.22)
                    * audio_level
                    * 0.65;
                let organic_mod = 0.70 + 0.45 * n_med;
                ((base_heart + voice_bloom + voice_ripple) * organic_mod * edge_fade).clamp(0.0, 1.0)
            } else if busy_import {
                // Transcribing: calm center-outward double heartbeat pulse
                let heart = heartbeat_ring(org_radial, t, 2.0, 0.22);
                let core = (1.0 - radial * 1.6).clamp(0.0, 1.0) * 0.22;
                ((heart * (0.68 + 0.45 * n_med) + core) * edge_fade).clamp(0.0, 1.0)
            } else {
                // Idle: whisper-faint rare resting heartbeat; smoothly wakes on hover!
                let rest_heart = heartbeat_ring(org_radial, t, 4.6, 0.18) * 0.26;
                let rest_core = (1.0 - radial * 2.1).clamp(0.0, 1.0) * (0.10 + 0.08 * n_slow);
                let rest = (rest_heart + rest_core) * (0.65 + 0.35 * n_slow);

                let hover_heart = heartbeat_ring(org_radial, t, 2.1, 0.22) * 0.78;
                let hover_embers = ((n_med - 0.46) * 1.4).clamp(0.0, 1.0)
                    * (1.0 - radial * 0.95).clamp(0.0, 1.0)
                    * 0.42;
                let hover_val = hover_heart * (0.72 + 0.40 * n_slow) + hover_embers;

                ((rest * (1.0 - hover_mix) + hover_val * hover_mix) * edge_fade).clamp(0.0, 1.0)
            };

            if lit_strength > 0.04 {
                let base_col = if active {
                    p.rec
                } else if busy_import || radial < 0.42 {
                    p.accent
                } else {
                    p.accent_text
                };
                let max_a = if active {
                    242.0
                } else if busy_import {
                    220.0
                } else {
                    135.0 + 75.0 * hover_mix
                };
                let a = (lit_strength * max_a) as u8;
                if a >= 3 {
                    let col =
                        Color32::from_rgba_unmultiplied(base_col.r(), base_col.g(), base_col.b(), a);

                    if lit_strength > 0.52 {
                        let halo_a = ((lit_strength - 0.48)
                            * if active { 92.0 } else { 54.0 }
                            * edge_fade) as u8;
                        if halo_a >= 2 {
                            painter.circle_filled(
                                pos2(x, y),
                                dot_r * 2.0,
                                Color32::from_rgba_unmultiplied(
                                    base_col.r(),
                                    base_col.g(),
                                    base_col.b(),
                                    halo_a,
                                ),
                            );
                        }
                    }
                    painter.circle_filled(
                        pos2(x, y),
                        dot_r * (0.65 + 0.40 * lit_strength),
                        col,
                    );
                }
            }
        }
    }
}

/// Hand-drawn dashed rounded drop/click tile for "Transcribe a file" in the sidebar footer.
pub fn dashed_import_tile(
    ui: &mut Ui,
    title: &str,
    subtitle: &str,
    enabled: bool,
    p: &ThemePalette,
) -> Response {
    let size = vec2(ui.available_width(), 56.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    let hovered = enabled && resp.hovered();

    let painter = ui.painter();
    if p.is_dither {
        let cr = CornerRadius::same(3);
        painter.rect_filled(rect, cr, p.bg);

        // Resting faint Bayer halftone strip along the right edge
        let rest_ink = Color32::from_rgba_unmultiplied(
            p.text3.r(),
            p.text3.g(),
            p.text3.b(),
            if p.is_dark { 36 } else { 42 },
        );
        let cell = 4.0_f32;
        let cols = (rect.width() / cell).floor() as usize;
        let rows = (rect.height() / cell).floor() as usize;
        for gy in 1..rows.saturating_sub(1) {
            for gx in (cols * 2 / 3)..cols.saturating_sub(1) {
                let fade = (gx as f32 - cols as f32 * 0.66) / (cols as f32 * 0.34).max(1.0);
                if fade * 0.55 > bayer4(gx, gy) {
                    painter.rect_filled(
                        Rect::from_min_size(
                            pos2(rect.left() + gx as f32 * cell, rect.top() + gy as f32 * cell),
                            Vec2::splat(2.4),
                        ),
                        CornerRadius::ZERO,
                        rest_ink,
                    );
                }
            }
        }

        // Live pointer-tracking 1-bit Bayer spotlight on hover!
        if hovered {
            if let Some(pointer) = ui.input(|i| i.pointer.hover_pos()) {
                let spot_col = Color32::from_rgba_unmultiplied(
                    p.accent.r(),
                    p.accent.g(),
                    p.accent.b(),
                    if p.is_dark { 115 } else { 95 },
                );
                paint_dither_spotlight(painter, rect, pointer, spot_col, 4.0, 96.0, 0.92);
            }
        }

        let dash_color = if hovered { p.accent } else { p.border_strong };
        paint_dashed_rect(painter, rect, 3.0, Stroke::new(1.0_f32, dash_color), 4.0, 3.0);

        let badge = Rect::from_center_size(pos2(rect.left() + 27.0, rect.center().y), vec2(32.0, 32.0));
        painter.rect(
            badge,
            CornerRadius::same(2),
            if hovered { p.accent } else { p.surface2 },
            Stroke::new(1.0_f32, if hovered { p.accent } else { p.border_strong }),
            egui::StrokeKind::Inside,
        );
        paint_icon(
            painter,
            Rect::from_center_size(badge.center(), vec2(15.0, 15.0)),
            Icon::Upload,
            if hovered { p.on_accent } else { p.accent_text },
        );

        painter.text(
            pos2(badge.right() + 11.0, rect.center().y - 8.5),
            Align2::LEFT_CENTER,
            title,
            FontId::new(13.0, egui::FontFamily::Name("semibold".into())),
            if enabled { p.text } else { p.text3 },
        );
        painter.text(
            pos2(badge.right() + 11.0, rect.center().y + 8.5),
            Align2::LEFT_CENTER,
            subtitle,
            FontId::proportional(11.0),
            p.text3,
        );
        return if enabled {
            resp.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            resp
        };
    }

    painter.rect_filled(
        rect,
        CornerRadius::same(12),
        if hovered { p.accent_soft } else { p.surface },
    );
    let dash_color = if hovered { p.accent } else { p.border_strong };
    paint_dashed_rect(painter, rect, 12.0, Stroke::new(1.0_f32, dash_color), 5.0, 4.0);

    // Left 34x34 icon badge
    let badge = Rect::from_center_size(pos2(rect.left() + 27.0, rect.center().y), vec2(34.0, 34.0));
    painter.rect_filled(
        badge,
        CornerRadius::same(9),
        if hovered { p.accent } else { p.surface2 },
    );
    let icon_rect = Rect::from_center_size(badge.center(), vec2(16.0, 16.0));
    paint_icon(
        painter,
        icon_rect,
        Icon::Upload,
        if hovered { Color32::WHITE } else { p.accent_text },
    );

    // Bold title + muted subtitle
    painter.text(
        pos2(badge.right() + 11.0, rect.center().y - 8.5),
        Align2::LEFT_CENTER,
        title,
        FontId::new(13.0, egui::FontFamily::Name("semibold".into())),
        if enabled { p.text } else { p.text3 },
    );
    painter.text(
        pos2(badge.right() + 11.0, rect.center().y + 8.5),
        Align2::LEFT_CENTER,
        subtitle,
        FontId::proportional(11.0),
        p.text3,
    );
    if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    }
}

/// Draws a continuous dashed rounded rectangle including smooth rounded corner arcs.
pub fn paint_dashed_rect(painter: &Painter, rect: Rect, r: f32, stroke: Stroke, dash: f32, gap: f32) {
    let rect = rect.shrink(stroke.width * 0.5);
    let r = r.min(rect.width() * 0.5).min(rect.height() * 0.5).max(0.0);
    let arc_steps = 8usize;
    let mut pts: Vec<Pos2> = Vec::with_capacity(arc_steps * 4 + 5);

    let mut push_arc = |center: Pos2, start_ang: f32, end_ang: f32| {
        for i in 0..=arc_steps {
            let t = i as f32 / arc_steps as f32;
            let a = start_ang + (end_ang - start_ang) * t;
            pts.push(pos2(center.x + a.cos() * r, center.y + a.sin() * r));
        }
    };

    let pi = std::f32::consts::PI;
    // Top-right -> Bottom-right -> Bottom-left -> Top-left (clockwise)
    push_arc(pos2(rect.right() - r, rect.top() + r), -pi * 0.5, 0.0);
    push_arc(pos2(rect.right() - r, rect.bottom() - r), 0.0, pi * 0.5);
    push_arc(pos2(rect.left() + r, rect.bottom() - r), pi * 0.5, pi);
    push_arc(pos2(rect.left() + r, rect.top() + r), pi, pi * 1.5);
    if let Some(&first) = pts.first() {
        pts.push(first);
    }

    // Walk along the polyline by arc-length and emit clean dashes around corners too!
    let period = (dash + gap).max(1.0);
    let mut dist_in_cycle = 0.0_f32;
    let mut current_dash: Vec<Pos2> = Vec::new();

    for seg in pts.windows(2) {
        let a = seg[0];
        let b = seg[1];
        let delta = b - a;
        let seg_len = delta.length();
        if seg_len <= 1e-4 {
            continue;
        }
        let dir = delta / seg_len;
        let mut cursor = 0.0_f32;

        while cursor < seg_len {
            let in_dash = dist_in_cycle < dash;
            let remaining_in_phase = if in_dash {
                dash - dist_in_cycle
            } else {
                period - dist_in_cycle
            };
            let step = remaining_in_phase.min(seg_len - cursor);
            let p0 = a + dir * cursor;
            let p1 = a + dir * (cursor + step);

            if in_dash {
                if current_dash.is_empty() {
                    current_dash.push(p0);
                }
                current_dash.push(p1);
            }

            cursor += step;
            dist_in_cycle += step;

            if dist_in_cycle >= dash - 1e-4 && in_dash {
                if current_dash.len() >= 2 {
                    painter.add(egui::Shape::line(std::mem::take(&mut current_dash), stroke));
                } else {
                    current_dash.clear();
                }
            }
            if dist_in_cycle >= period - 1e-4 {
                dist_in_cycle = 0.0;
            }
        }
    }
    if current_dash.len() >= 2 {
        painter.add(egui::Shape::line(current_dash, stroke));
    }
}
