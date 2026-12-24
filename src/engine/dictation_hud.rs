//! Off-Grid Industrial Telemetry × 1-Bit Ditherpunk per-pixel-alpha renderer for Cronista's
//! floating dictation bar (`UpdateLayeredWindow` + `WS_EX_LAYERED`).
//!
//! Dynamically syncs with all 10 Cronista themes, rendering a true 45-degree chamfered plate,
//! hard risograph offset shadow, diagonal hazard telemetry strip, 1-bit Bayer 4x4 halftone
//! texture, and crisp square pixel-matrix audio meters.

#[cfg(windows)]
pub mod render {
    use crate::engine::dictation::HudPhase;
    use crate::ui::theme::{palette_for, ThemePalette};
    use egui::Color32;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT, SIZE};
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC, DeleteObject, DrawTextW,
        GetDC, ReleaseDC, SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER,
        ANTIALIASED_QUALITY, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
        CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CENTER,
        DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FF_SWISS,
        OUT_DEFAULT_PRECIS, TRANSPARENT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

    /// Shadow padding around the bar for hard offset print shadow + crisp anti-aliased edge.
    pub const SHADOW_PAD: i32 = 16;
    pub const PILL_IDLE_W: i32 = 364;
    pub const PILL_IDLE_H: i32 = 54;
    pub const PILL_ACTIVE_W: i32 = 516;
    pub const PILL_ACTIVE_H: i32 = 66;

    pub const SURF_IDLE_W: i32 = PILL_IDLE_W + SHADOW_PAD * 2;
    pub const SURF_IDLE_H: i32 = PILL_IDLE_H + SHADOW_PAD * 2;
    pub const SURF_ACTIVE_W: i32 = PILL_ACTIVE_W + SHADOW_PAD * 2;
    pub const SURF_ACTIVE_H: i32 = PILL_ACTIVE_H + SHADOW_PAD * 2;

    const BAYER4: [[f32; 4]; 4] = [
        [0.0 / 16.0, 8.0 / 16.0, 2.0 / 16.0, 10.0 / 16.0],
        [12.0 / 16.0, 4.0 / 16.0, 14.0 / 16.0, 6.0 / 16.0],
        [3.0 / 16.0, 11.0 / 16.0, 1.0 / 16.0, 9.0 / 16.0],
        [15.0 / 16.0, 7.0 / 16.0, 13.0 / 16.0, 5.0 / 16.0],
    ];

    #[inline]
    fn c32(c: Color32) -> (f32, f32, f32) {
        (c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0)
    }

    #[inline]
    fn rgba(c: (f32, f32, f32), a: f32) -> (f32, f32, f32, f32) {
        (c.0, c.1, c.2, a)
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub enum HoverZone {
        #[default]
        None,
        Body,
        OpenApp,
        CloseOrCancel,
    }

    pub struct HudRenderInput<'a> {
        pub phase: &'a HudPhase,
        pub preview: &'a str,
        pub level: f32,
        pub bars: [f32; 7],
        pub tick: u32,
        pub hotkey_label: &'a str,
        pub lang_es: bool,
        pub push_to_talk: bool,
        pub hover: HoverZone,
        pub theme_id: &'a str,
        pub system_dark: bool,
    }

    pub fn surface_size(compact: bool) -> (i32, i32) {
        if compact {
            (SURF_IDLE_W, SURF_IDLE_H)
        } else {
            (SURF_ACTIVE_W, SURF_ACTIVE_H)
        }
    }

    /// Hit-test a surface-local cursor coordinate `(lx, ly)` against the bar & controls.
    pub fn hit_test(lx: i32, ly: i32, compact: bool, phase: &HudPhase) -> HoverZone {
        let (sw, sh) = surface_size(compact);
        let pad = SHADOW_PAD;
        let pw = sw - pad * 2;
        let ph = sh - pad * 2;
        let px = lx - pad;
        let py = ly - pad;
        if px < 0 || py < 0 || px > pw || py > ph {
            return HoverZone::None;
        }
        if compact {
            let cy = ph / 2;
            let close_cx = pw - 23;
            let open_cx = pw - 56;
            if (px - close_cx).abs() <= 14 && (py - cy).abs() <= 16 {
                return HoverZone::CloseOrCancel;
            }
            if (px - open_cx).abs() <= 14 && (py - cy).abs() <= 16 {
                return HoverZone::OpenApp;
            }
            HoverZone::Body
        } else if matches!(phase, HudPhase::Listening | HudPhase::LoadingModel) {
            let cy = ph / 2;
            let close_cx = pw - 25;
            if (px - close_cx).abs() <= 15 && (py - cy).abs() <= 16 {
                return HoverZone::CloseOrCancel;
            }
            HoverZone::Body
        } else {
            HoverZone::Body
        }
    }

    struct Canvas {
        w: usize,
        h: usize,
        /// Premultiplied BGRA bytes (length = w * h * 4).
        px: Vec<u8>,
    }

    impl Canvas {
        fn new(w: i32, h: i32) -> Self {
            let wu = w as usize;
            let hu = h as usize;
            Self {
                w: wu,
                h: hu,
                px: vec![0u8; wu * hu * 4],
            }
        }

        #[inline]
        fn blend_pixel(&mut self, x: i32, y: i32, r: f32, g: f32, b: f32, a: f32) {
            if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 || a <= 0.001 {
                return;
            }
            let a = a.clamp(0.0, 1.0);
            let idx = (y as usize * self.w + x as usize) * 4;
            let inv = 1.0 - a;
            let db = self.px[idx] as f32 / 255.0;
            let dg = self.px[idx + 1] as f32 / 255.0;
            let dr = self.px[idx + 2] as f32 / 255.0;
            let da = self.px[idx + 3] as f32 / 255.0;

            let out_b = b * a + db * inv;
            let out_g = g * a + dg * inv;
            let out_r = r * a + dr * inv;
            let out_a = a + da * inv;

            self.px[idx] = (out_b.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            self.px[idx + 1] = (out_g.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            self.px[idx + 2] = (out_r.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            self.px[idx + 3] = (out_a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }

        #[inline]
        fn sd_chamfer_rect(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, ch: f32) -> f32 {
            let dx = (px - cx).abs();
            let dy = (py - cy).abs();
            let d_box = (dx - hx).max(dy - hy);
            let d_diag = (dx + dy - (hx + hy - ch)) * std::f32::consts::FRAC_1_SQRT_2;
            d_box.max(d_diag)
        }

        #[allow(clippy::too_many_arguments)]
        fn fill_chamfer_rect(
            &mut self,
            x0: f32,
            y0: f32,
            x1: f32,
            y1: f32,
            ch: f32,
            rgba: (f32, f32, f32, f32),
        ) {
            let cx = (x0 + x1) * 0.5;
            let cy = (y0 + y1) * 0.5;
            let hx = (x1 - x0) * 0.5;
            let hy = (y1 - y0) * 0.5;
            let min_x = ((x0 - 1.5).floor() as i32).max(0);
            let max_x = ((x1 + 1.5).ceil() as i32).min(self.w as i32 - 1);
            let min_y = ((y0 - 1.5).floor() as i32).max(0);
            let max_y = ((y1 + 1.5).ceil() as i32).min(self.h as i32 - 1);

            for y in min_y..=max_y {
                let fy = y as f32 + 0.5;
                for x in min_x..=max_x {
                    let fx = x as f32 + 0.5;
                    let d = Self::sd_chamfer_rect(fx, fy, cx, cy, hx, hy, ch);
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov > 0.001 {
                        self.blend_pixel(x, y, rgba.0, rgba.1, rgba.2, rgba.3 * cov);
                    }
                }
            }
        }

        #[allow(clippy::too_many_arguments)]
        fn stroke_chamfer_rect(
            &mut self,
            x0: f32,
            y0: f32,
            x1: f32,
            y1: f32,
            ch: f32,
            thickness: f32,
            rgba: (f32, f32, f32, f32),
        ) {
            let cx = (x0 + x1) * 0.5;
            let cy = (y0 + y1) * 0.5;
            let hx = (x1 - x0) * 0.5;
            let hy = (y1 - y0) * 0.5;
            let min_x = ((x0 - 1.5).floor() as i32).max(0);
            let max_x = ((x1 + 1.5).ceil() as i32).min(self.w as i32 - 1);
            let min_y = ((y0 - 1.5).floor() as i32).max(0);
            let max_y = ((y1 + 1.5).ceil() as i32).min(self.h as i32 - 1);
            let half_t = thickness * 0.5;

            for y in min_y..=max_y {
                let fy = y as f32 + 0.5;
                for x in min_x..=max_x {
                    let fx = x as f32 + 0.5;
                    let d = Self::sd_chamfer_rect(fx, fy, cx, cy, hx, hy, ch);
                    let sd = (d + half_t).abs() - half_t;
                    let cov = (0.5 - sd).clamp(0.0, 1.0);
                    if cov > 0.001 {
                        self.blend_pixel(x, y, rgba.0, rgba.1, rgba.2, rgba.3 * cov);
                    }
                }
            }
        }

        /// Paints a crisp 45-degree diagonal hazard/telemetry stripe bar inside `[x0..x1, y0..y1]`.
        #[allow(clippy::too_many_arguments)]
        fn fill_hazard_strip(
            &mut self,
            x0: f32,
            y0: f32,
            x1: f32,
            y1: f32,
            rgba: (f32, f32, f32, f32),
        ) {
            let min_x = (x0.floor() as i32).max(0);
            let max_x = (x1.ceil() as i32).min(self.w as i32 - 1);
            let min_y = (y0.floor() as i32).max(0);
            let max_y = (y1.ceil() as i32).min(self.h as i32 - 1);
            for y in min_y..=max_y {
                for x in min_x..=max_x {
                    let phase = (x + y).rem_euclid(6);
                    if phase < 2 {
                        self.blend_pixel(x, y, rgba.0, rgba.1, rgba.2, rgba.3);
                    }
                }
            }
        }

        /// Paints a subtle 1-bit Bayer 4x4 halftone gradient clipped inside the chamfered body.
        #[allow(clippy::too_many_arguments)]
        fn fill_bayer_stipple(
            &mut self,
            bx0: f32,
            by0: f32,
            bx1: f32,
            by1: f32,
            ch: f32,
            start_x: f32,
            rgba: (f32, f32, f32, f32),
        ) {
            let cx = (bx0 + bx1) * 0.5;
            let cy = (by0 + by1) * 0.5;
            let hx = (bx1 - bx0) * 0.5 - 2.0;
            let hy = (by1 - by0) * 0.5 - 2.0;
            let cell = 3;
            let x_start = (start_x.floor() as i32).max(bx0 as i32 + 2);
            let x_end = (bx1 as i32 - 3).min(self.w as i32 - 1);
            let y_start = (by0 as i32 + 3).max(0);
            let y_end = (by1 as i32 - 3).min(self.h as i32 - 1);
            let span = (x_end - x_start).max(1) as f32;

            let mut y = y_start;
            let mut gy = 0usize;
            while y < y_end {
                let mut x = x_start;
                let mut gx = 0usize;
                while x < x_end {
                    let t = (x - x_start) as f32 / span;
                    let density = t * 0.58;
                    if density > BAYER4[gy & 3][gx & 3] {
                        let fx = x as f32 + 1.0;
                        let fy = y as f32 + 1.0;
                        if Self::sd_chamfer_rect(fx, fy, cx, cy, hx, hy, ch) < 0.0 {
                            self.fill_rect_crisp(x, y, x + 2, y + 2, rgba);
                        }
                    }
                    x += cell;
                    gx += 1;
                }
                y += cell;
                gy += 1;
            }
        }

        fn fill_rect_crisp(
            &mut self,
            x0: i32,
            y0: i32,
            x1: i32,
            y1: i32,
            rgba: (f32, f32, f32, f32),
        ) {
            let min_x = x0.max(0);
            let max_x = x1.min(self.w as i32);
            let min_y = y0.max(0);
            let max_y = y1.min(self.h as i32);
            for y in min_y..max_y {
                for x in min_x..max_x {
                    self.blend_pixel(x, y, rgba.0, rgba.1, rgba.2, rgba.3);
                }
            }
        }

        #[inline]
        fn sd_round_rect(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, rad: f32) -> f32 {
            let qx = (px - cx).abs() - (hx - rad);
            let qy = (py - cy).abs() - (hy - rad);
            let ox = qx.max(0.0);
            let oy = qy.max(0.0);
            (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - rad
        }

        #[allow(clippy::too_many_arguments)]
        fn fill_shadow(
            &mut self,
            x0: f32,
            y0: f32,
            x1: f32,
            y1: f32,
            rad: f32,
            blur: f32,
            offset_y: f32,
            max_alpha: f32,
        ) {
            let cx = (x0 + x1) * 0.5;
            let cy = (y0 + y1) * 0.5 + offset_y;
            let hx = (x1 - x0) * 0.5;
            let hy = (y1 - y0) * 0.5;
            let min_x = ((x0 - blur - 1.0).floor() as i32).max(0);
            let max_x = ((x1 + blur + 1.0).ceil() as i32).min(self.w as i32 - 1);
            let min_y = ((y0 + offset_y - blur - 1.0).floor() as i32).max(0);
            let max_y = ((y1 + offset_y + blur + 1.0).ceil() as i32).min(self.h as i32 - 1);

            for y in min_y..=max_y {
                let fy = y as f32 + 0.5;
                for x in min_x..=max_x {
                    let fx = x as f32 + 0.5;
                    let d = Self::sd_round_rect(fx, fy, cx, cy, hx, hy, rad);
                    if d < blur {
                        let t = (1.0 - (d.max(0.0) / blur)).clamp(0.0, 1.0);
                        let a = t * t * t * max_alpha;
                        self.blend_pixel(x, y, 0.0, 0.0, 0.0, a);
                    }
                }
            }
        }

        fn fill_round_rect(
            &mut self,
            x0: f32,
            y0: f32,
            x1: f32,
            y1: f32,
            rad: f32,
            rgba: (f32, f32, f32, f32),
        ) {
            let cx = (x0 + x1) * 0.5;
            let cy = (y0 + y1) * 0.5;
            let hx = (x1 - x0) * 0.5;
            let hy = (y1 - y0) * 0.5;
            let min_x = ((x0 - 1.5).floor() as i32).max(0);
            let max_x = ((x1 + 1.5).ceil() as i32).min(self.w as i32 - 1);
            let min_y = ((y0 - 1.5).floor() as i32).max(0);
            let max_y = ((y1 + 1.5).ceil() as i32).min(self.h as i32 - 1);

            for y in min_y..=max_y {
                let fy = y as f32 + 0.5;
                for x in min_x..=max_x {
                    let fx = x as f32 + 0.5;
                    let d = Self::sd_round_rect(fx, fy, cx, cy, hx, hy, rad);
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov > 0.001 {
                        self.blend_pixel(x, y, rgba.0, rgba.1, rgba.2, rgba.3 * cov);
                    }
                }
            }
        }

        #[allow(clippy::too_many_arguments)]
        fn stroke_round_rect(
            &mut self,
            x0: f32,
            y0: f32,
            x1: f32,
            y1: f32,
            rad: f32,
            thickness: f32,
            rgba: (f32, f32, f32, f32),
        ) {
            let cx = (x0 + x1) * 0.5;
            let cy = (y0 + y1) * 0.5;
            let hx = (x1 - x0) * 0.5;
            let hy = (y1 - y0) * 0.5;
            let min_x = ((x0 - 1.5).floor() as i32).max(0);
            let max_x = ((x1 + 1.5).ceil() as i32).min(self.w as i32 - 1);
            let min_y = ((y0 - 1.5).floor() as i32).max(0);
            let max_y = ((y1 + 1.5).ceil() as i32).min(self.h as i32 - 1);
            let half_t = thickness * 0.5;

            for y in min_y..=max_y {
                let fy = y as f32 + 0.5;
                for x in min_x..=max_x {
                    let fx = x as f32 + 0.5;
                    let d = Self::sd_round_rect(fx, fy, cx, cy, hx, hy, rad);
                    let sd = (d + half_t).abs() - half_t;
                    let cov = (0.5 - sd).clamp(0.0, 1.0);
                    if cov > 0.001 {
                        self.blend_pixel(x, y, rgba.0, rgba.1, rgba.2, rgba.3 * cov);
                    }
                }
            }
        }

        /// Draws a crisp anti-aliased semicircular bottom U-arc centered at `(cx, cy)`.
        fn stroke_bottom_arc(
            &mut self,
            cx: f32,
            cy: f32,
            rad: f32,
            half_w: f32,
            rgba: (f32, f32, f32, f32),
        ) {
            let min_x = ((cx - rad - half_w - 2.0).floor() as i32).max(0);
            let max_x = ((cx + rad + half_w + 2.0).ceil() as i32).min(self.w as i32 - 1);
            let min_y = ((cy - half_w - 2.0).floor() as i32).max(0);
            let max_y = ((cy + rad + half_w + 2.0).ceil() as i32).min(self.h as i32 - 1);
            for y in min_y..=max_y {
                let py = y as f32 + 0.5;
                let dy = py - cy;
                for x in min_x..=max_x {
                    let px = x as f32 + 0.5;
                    let dx = px - cx;
                    let d = if dy >= 0.0 {
                        ((dx * dx + dy * dy).sqrt() - rad).abs() - half_w
                    } else {
                        // Round endcaps at (-rad, 0) and (+rad, 0)
                        let d_l = ((dx + rad).powi(2) + dy * dy).sqrt() - half_w;
                        let d_r = ((dx - rad).powi(2) + dy * dy).sqrt() - half_w;
                        d_l.min(d_r)
                    };
                    let cov = (0.5 - d).clamp(0.0, 1.0);
                    if cov > 0.001 {
                        self.blend_pixel(x, y, rgba.0, rgba.1, rgba.2, rgba.3 * cov);
                    }
                }
            }
        }

        #[allow(clippy::too_many_arguments)]
        fn stroke_segment(
            &mut self,
            ax: f32,
            ay: f32,
            bx: f32,
            by: f32,
            half_w: f32,
            rgba: (f32, f32, f32, f32),
        ) {
            let min_x = (ax.min(bx) - half_w - 1.5).floor().max(0.0) as i32;
            let max_x = (ax.max(bx) + half_w + 1.5).ceil().min(self.w as f32 - 1.0) as i32;
            let min_y = (ay.min(by) - half_w - 1.5).floor().max(0.0) as i32;
            let max_y = (ay.max(by) + half_w + 1.5).ceil().min(self.h as f32 - 1.0) as i32;
            let vx = bx - ax;
            let vy = by - ay;
            let len_sq = (vx * vx + vy * vy).max(1e-6);

            for y in min_y..=max_y {
                let py = y as f32 + 0.5;
                for x in min_x..=max_x {
                    let px = x as f32 + 0.5;
                    let t = (((px - ax) * vx + (py - ay) * vy) / len_sq).clamp(0.0, 1.0);
                    let dx = px - (ax + vx * t);
                    let dy = py - (ay + vy * t);
                    let cov = (0.5 - ((dx * dx + dy * dy).sqrt() - half_w)).clamp(0.0, 1.0);
                    if cov > 0.001 {
                        self.blend_pixel(x, y, rgba.0, rgba.1, rgba.2, rgba.3 * cov);
                    }
                }
            }
        }

        /// Draws the Off-Grid 4-arm stencil `×` glyph (with surgical center cutout gap).
        fn draw_stencil_x(&mut self, cx: f32, cy: f32, rgba: (f32, f32, f32, f32)) {
            self.stroke_segment(cx - 4.2, cy - 4.2, cx - 1.3, cy - 1.3, 0.90, rgba);
            self.stroke_segment(cx + 1.3, cy + 1.3, cx + 4.2, cy + 4.2, 0.90, rgba);
            self.stroke_segment(cx + 4.2, cy - 4.2, cx + 1.3, cy - 1.3, 0.90, rgba);
            self.stroke_segment(cx - 1.3, cy + 1.3, cx - 4.2, cy + 4.2, 0.90, rgba);
        }

        /// Draws a razor-sharp, universal anti-aliased Microphone icon centered at `(cx, cy)`.
        fn draw_mic_icon(&mut self, cx: f32, cy: f32, rgba: (f32, f32, f32, f32)) {
            // Mic capsule head
            self.fill_round_rect(cx - 3.2, cy - 8.5, cx + 3.2, cy + 1.2, 3.2, rgba);
            // U-cradle arc around bottom of capsule
            self.stroke_bottom_arc(cx, cy - 1.2, 6.0, 0.80, rgba);
            // Vertical stem
            self.stroke_segment(cx, cy + 4.8, cx, cy + 8.4, 0.80, rgba);
            // Flat base bar
            self.stroke_segment(cx - 3.8, cy + 8.4, cx + 3.8, cy + 8.4, 0.80, rgba);
        }
    }

    fn wide_null(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_aa_text(
        canvas: &mut Canvas,
        rect: RECT,
        text: &str,
        font_px: i32,
        weight: i32,
        rgb: (f32, f32, f32),
        alpha: f32,
        centered: bool,
    ) {
        let tw = (rect.right - rect.left).max(1);
        let th = (rect.bottom - rect.top).max(1);
        let screen_dc = GetDC(None);
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: tw,
                biHeight: -th,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = ptr::null_mut();
        let Ok(dib) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);
            return;
        };
        if bits.is_null() {
            let _ = DeleteObject(dib);
            let _ = DeleteDC(mem_dc);
            let _ = ReleaseDC(None, screen_dc);
            return;
        }
        let old_bmp = SelectObject(mem_dc, dib);

        let byte_len = (tw as usize) * (th as usize) * 4;
        ptr::write_bytes(bits as *mut u8, 0, byte_len);

        let face = wide_null("Segoe UI");
        let font = CreateFontW(
            -font_px,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            ANTIALIASED_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
            PCWSTR(face.as_ptr()),
        );
        let old_font = SelectObject(mem_dc, font);
        SetBkMode(mem_dc, TRANSPARENT);
        SetTextColor(mem_dc, COLORREF(0x00FFFFFF));

        let mut local_r = RECT {
            left: 0,
            top: 0,
            right: tw,
            bottom: th,
        };
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let flags = if centered {
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX
        } else {
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX
        };
        DrawTextW(mem_dc, &mut wide, &mut local_r, flags);

        let src = std::slice::from_raw_parts(bits as *const u8, byte_len);
        for y in 0..th {
            let row = y as usize * tw as usize * 4;
            for x in 0..tw {
                let cov = src[row + x as usize * 4 + 2];
                if cov > 0 {
                    let a = (cov as f32 / 255.0).powf(0.88) * alpha;
                    canvas.blend_pixel(rect.left + x, rect.top + y, rgb.0, rgb.1, rgb.2, a);
                }
            }
        }

        SelectObject(mem_dc, old_font);
        SelectObject(mem_dc, old_bmp);
        let _ = DeleteObject(font);
        let _ = DeleteObject(dib);
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);
    }

    pub unsafe fn update_layered_hud(hwnd: HWND, pos: Option<(i32, i32)>, inp: &HudRenderInput<'_>) {
        let p: ThemePalette = palette_for(inp.theme_id, inp.system_dark);
        let c_bg = c32(p.bg);
        let c_surf = c32(p.surface);
        let c_surf2 = c32(p.surface2);
        let c_surf3 = c32(p.surface3);
        let c_border = c32(p.border);
        let c_border_strong = c32(p.border_strong);
        let c_text = c32(p.text);
        let c_text2 = c32(p.text2);
        let c_text3 = c32(p.text3);
        let c_accent = c32(p.accent);
        let c_on_accent = c32(p.on_accent);
        let c_rec = c32(p.rec);
        let c_ok = c32(p.ok);
        let c_warn = c32(p.warn);

        let compact = matches!(inp.phase, HudPhase::Idle);
        let (sw, sh) = surface_size(compact);
        let pad = SHADOW_PAD as f32;
        let x0 = pad;
        let y0 = pad;
        let x1 = (sw - SHADOW_PAD) as f32;
        let y1 = (sh - SHADOW_PAD) as f32;
        let cy = (y0 + y1) * 0.5;
        let ch = if compact { 8.0 } else { 10.0 };

        let mut canvas = Canvas::new(sw, sh);

        // 1. Crisp hard-offset Risograph print shadow (+5, +5) + light grounding
        canvas.fill_chamfer_rect(
            x0 + 5.0,
            y0 + 5.0,
            x1 + 5.0,
            y1 + 5.0,
            ch,
            (0.0, 0.0, 0.0, if p.is_dark { 0.62 } else { 0.24 }),
        );
        canvas.fill_shadow(x0, y0, x1, y1, ch, 8.0, 3.0, if p.is_dark { 0.28 } else { 0.12 });

        // 2. True 45-degree chamfered hardware plate synced to active Cronista theme
        let body_hover = inp.hover == HoverZone::Body;
        let plate_col = if compact && body_hover { c_surf2 } else { c_surf };
        canvas.fill_chamfer_rect(x0, y0, x1, y1, ch, rgba(plate_col, 0.99));

        // 3. Subtle 1-bit Bayer 4x4 halftone stipple on the right field
        let stipple_col = if body_hover && compact {
            rgba(c_accent, if p.is_dark { 0.24 } else { 0.18 })
        } else {
            rgba(c_text3, if p.is_dark { 0.18 } else { 0.22 })
        };
        canvas.fill_bayer_stipple(x0, y0, x1, y1, ch, x0 + (x1 - x0) * 0.62, stipple_col);

        // 4. Top industrial 45-degree diagonal hazard telemetry accent bar
        let strip_col = match inp.phase {
            HudPhase::Listening => c_rec,
            HudPhase::LoadingModel | HudPhase::Transcribing => c_warn,
            HudPhase::Done(_) => c_ok,
            HudPhase::Error(_) => c_rec,
            HudPhase::Idle | HudPhase::Hidden => {
                if body_hover { c_accent } else { c_border_strong }
            }
        };
        canvas.fill_hazard_strip(x0 + ch + 4.0, y0 + 2.0, x0 + ch + 40.0, y0 + 5.0, rgba(strip_col, 0.95));

        // 5. Left vertical hardware spine strip (clipped inside chamfered left edge)
        let spine_col = match inp.phase {
            HudPhase::Listening => c_rec,
            HudPhase::LoadingModel | HudPhase::Transcribing => c_warn,
            HudPhase::Done(_) => c_ok,
            HudPhase::Error(_) => c_rec,
            HudPhase::Idle | HudPhase::Hidden => c_accent,
        };
        canvas.fill_rect_crisp(
            (x0 + 1.0) as i32,
            (y0 + ch + 1.0) as i32,
            (x0 + 4.0) as i32,
            (y1 - ch - 1.0) as i32,
            rgba(spine_col, 0.98),
        );

        // 6. Crisp 1px chamfered architectural border
        let border_col = match inp.phase {
            HudPhase::Listening => c_rec,
            HudPhase::Error(_) => c_rec,
            _ if body_hover => c_accent,
            _ => c_border_strong,
        };
        canvas.stroke_chamfer_rect(x0, y0, x1, y1, ch, 1.0, rgba(border_col, 0.96));

        if compact {
            // Left: crisp chamfered 34x34 hardware Microphone key
            let mic_cx = x0 + 30.0;
            let mic_bg = if body_hover { c_accent } else { c_bg };
            canvas.fill_chamfer_rect(
                mic_cx - 17.0,
                cy - 17.0,
                mic_cx + 17.0,
                cy + 17.0,
                4.0,
                rgba(mic_bg, 1.0),
            );
            canvas.stroke_chamfer_rect(
                mic_cx - 17.0,
                cy - 17.0,
                mic_cx + 17.0,
                cy + 17.0,
                4.0,
                1.0,
                rgba(if body_hover { c_accent } else { c_border_strong }, 1.0),
            );
            let mic_fg = if body_hover {
                rgba(c_on_accent, 1.0)
            } else {
                rgba(c_text, 0.96)
            };
            canvas.draw_mic_icon(mic_cx, cy, mic_fg);

            // Uppercase architectural label ("DICTAR" / "DICTATE")
            let lbl = if inp.lang_es { "DICTAR" } else { "DICTATE" };
            draw_aa_text(
                &mut canvas,
                RECT {
                    left: (x0 + 57.0) as i32,
                    top: (y0 + 1.0) as i32,
                    right: (x0 + 124.0) as i32,
                    bottom: y1 as i32,
                },
                lbl,
                13,
                700,
                c_text,
                1.0,
                false,
            );

            // Recessed architectural hotkey keycap
            let hk_x0 = x0 + 122.0;
            let hk_x1 = x1 - 80.0;
            let hk_y0 = y0 + 14.0;
            let hk_y1 = y1 - 13.0;
            canvas.fill_round_rect(hk_x0, hk_y0, hk_x1, hk_y1, 2.0, rgba(c_bg, 1.0));
            canvas.stroke_round_rect(hk_x0, hk_y0, hk_x1, hk_y1, 2.0, 1.0, rgba(c_border_strong, 0.92));
            draw_aa_text(
                &mut canvas,
                RECT {
                    left: (hk_x0 + 5.0) as i32,
                    top: hk_y0 as i32,
                    right: (hk_x1 - 5.0) as i32,
                    bottom: hk_y1 as i32,
                },
                inp.hotkey_label,
                11,
                600,
                c_text2,
                1.0,
                true,
            );

            // Crisp 1px vertical hairline divider
            let div_x = x1 - 72.0;
            canvas.stroke_segment(div_x, y0 + 13.0, div_x, y1 - 13.0, 0.5, rgba(c_border, 1.0));

            // Crisp square hover controls: [↗ Open app] and [× Hide]
            let open_cx = x1 - 56.0;
            let open_hov = inp.hover == HoverZone::OpenApp;
            if open_hov {
                canvas.fill_round_rect(
                    open_cx - 13.0,
                    cy - 13.0,
                    open_cx + 13.0,
                    cy + 13.0,
                    2.0,
                    rgba(c_surf3, 1.0),
                );
                canvas.stroke_round_rect(
                    open_cx - 13.0,
                    cy - 13.0,
                    open_cx + 13.0,
                    cy + 13.0,
                    2.0,
                    1.0,
                    rgba(c_border_strong, 1.0),
                );
            }
            let ic_open = if open_hov { rgba(c_text, 1.0) } else { rgba(c_text3, 0.96) };
            canvas.stroke_segment(open_cx - 4.0, cy + 4.0, open_cx + 4.0, cy - 4.0, 0.85, ic_open);
            canvas.stroke_segment(open_cx - 0.8, cy - 4.0, open_cx + 4.0, cy - 4.0, 0.85, ic_open);
            canvas.stroke_segment(open_cx + 4.0, cy - 4.0, open_cx + 4.0, cy + 0.8, 0.85, ic_open);

            let close_cx = x1 - 23.0;
            let close_hov = inp.hover == HoverZone::CloseOrCancel;
            canvas.fill_chamfer_rect(
                close_cx - 13.0,
                cy - 13.0,
                close_cx + 13.0,
                cy + 13.0,
                3.0,
                rgba(if close_hov { c_rec } else { c_bg }, 1.0),
            );
            canvas.stroke_chamfer_rect(
                close_cx - 13.0,
                cy - 13.0,
                close_cx + 13.0,
                cy + 13.0,
                3.0,
                1.0,
                rgba(if close_hov { c_rec } else { c_border_strong }, 1.0),
            );
            let ic_close = if close_hov { (1.0, 1.0, 1.0, 1.0) } else { rgba(c_text2, 0.96) };
            canvas.draw_stencil_x(close_cx, cy, ic_close);
        } else {
            // Active Expanded Bar (516x66): chamfered Stop/Status button + 1-bit pixel matrix bars
            let btn_cx = x0 + 34.0;
            match inp.phase {
                HudPhase::Listening => {
                    canvas.fill_chamfer_rect(
                        btn_cx - 18.0,
                        cy - 18.0,
                        btn_cx + 18.0,
                        cy + 18.0,
                        4.0,
                        rgba(c_rec, 1.0),
                    );
                    // Razor-sharp square Stop glyph
                    canvas.fill_rect_crisp(
                        (btn_cx - 5.5) as i32,
                        (cy - 5.5) as i32,
                        (btn_cx + 6.5) as i32,
                        (cy + 6.5) as i32,
                        (1.0, 1.0, 1.0, 0.98),
                    );
                }
                HudPhase::LoadingModel | HudPhase::Transcribing => {
                    canvas.fill_chamfer_rect(
                        btn_cx - 18.0,
                        cy - 18.0,
                        btn_cx + 18.0,
                        cy + 18.0,
                        4.0,
                        rgba(c_bg, 1.0),
                    );
                    canvas.stroke_chamfer_rect(
                        btn_cx - 18.0,
                        cy - 18.0,
                        btn_cx + 18.0,
                        cy + 18.0,
                        4.0,
                        1.0,
                        rgba(c_warn, 0.85),
                    );
                    // Animated 3x3 1-bit pixel loader matrix
                    let phase_idx = ((inp.tick / 3) % 9) as i32;
                    for gy in 0..3 {
                        for gx in 0..3 {
                            let idx = gy * 3 + gx;
                            let dist = ((idx - phase_idx).rem_euclid(9)) as f32;
                            let a = if dist < 2.5 { 1.0 } else if dist < 4.5 { 0.45 } else { 0.16 };
                            let px = (btn_cx - 7.0) as i32 + gx * 5;
                            let py = (cy - 7.0) as i32 + gy * 5;
                            canvas.fill_rect_crisp(px, py, px + 3, py + 3, rgba(c_warn, a));
                        }
                    }
                }
                HudPhase::Done(_) => {
                    canvas.fill_chamfer_rect(
                        btn_cx - 18.0,
                        cy - 18.0,
                        btn_cx + 18.0,
                        cy + 18.0,
                        4.0,
                        rgba(c_bg, 1.0),
                    );
                    canvas.stroke_chamfer_rect(
                        btn_cx - 18.0,
                        cy - 18.0,
                        btn_cx + 18.0,
                        cy + 18.0,
                        4.0,
                        1.0,
                        rgba(c_ok, 0.95),
                    );
                    let ok_rgba = rgba(c_ok, 1.0);
                    canvas.stroke_segment(btn_cx - 5.5, cy + 0.5, btn_cx - 1.2, cy + 4.8, 1.1, ok_rgba);
                    canvas.stroke_segment(btn_cx - 1.2, cy + 4.8, btn_cx + 6.0, cy - 4.2, 1.1, ok_rgba);
                }
                HudPhase::Error(_) => {
                    canvas.fill_chamfer_rect(
                        btn_cx - 18.0,
                        cy - 18.0,
                        btn_cx + 18.0,
                        cy + 18.0,
                        4.0,
                        rgba(c_bg, 1.0),
                    );
                    canvas.stroke_chamfer_rect(
                        btn_cx - 18.0,
                        cy - 18.0,
                        btn_cx + 18.0,
                        cy + 18.0,
                        4.0,
                        1.0,
                        rgba(c_rec, 0.95),
                    );
                    let err_rgba = rgba(c_rec, 1.0);
                    canvas.stroke_segment(btn_cx, cy - 6.0, btn_cx, cy + 1.5, 1.1, err_rgba);
                    canvas.fill_rect_crisp(
                        (btn_cx - 1.5) as i32,
                        (cy + 4.0) as i32,
                        (btn_cx + 2.0) as i32,
                        (cy + 7.5) as i32,
                        err_rgba,
                    );
                }
                HudPhase::Idle | HudPhase::Hidden => {}
            }

            // 1-Bit Pixel-Block Spectral Matrix (7x7 crisp square pixels reacting live to mic!)
            let mut text_left = (x0 + 66.0) as i32;
            if matches!(inp.phase, HudPhase::Listening) {
                let rows = 7i32;
                let pitch_x = 6;
                let pitch_y = 4;
                let ox = (x0 + 62.0) as i32;
                let oy = (cy - (rows as f32 * pitch_y as f32) * 0.5) as i32;
                for (i, &b) in inp.bars.iter().enumerate() {
                    let amp = (0.18 + b * 0.95).clamp(0.15, 1.0);
                    for r in 0..rows {
                        let dist_c = ((r as f32 - 3.0).abs()) / 3.0;
                        let px = ox + i as i32 * pitch_x;
                        let py = oy + r * pitch_y;
                        let strength = ((amp - dist_c * 0.85) * 1.55).clamp(0.0, 1.0);
                        if strength > BAYER4[(r as usize) & 3][i & 3] + 0.04 {
                            let col = if dist_c < 0.35 { c_rec } else { c_text };
                            canvas.fill_rect_crisp(px, py, px + 3, py + 3, rgba(col, 0.95));
                        } else {
                            canvas.fill_rect_crisp(px + 1, py + 1, px + 2, py + 2, rgba(c_border_strong, 0.45));
                        }
                    }
                }
                text_left = (x0 + 114.0) as i32;
            }

            let show_cancel = matches!(inp.phase, HudPhase::Listening | HudPhase::LoadingModel);
            let text_right = if show_cancel {
                (x1 - 88.0) as i32
            } else {
                (x1 - 20.0) as i32
            };

            let (sub_txt, main_txt, main_col) = match inp.phase {
                HudPhase::LoadingModel => (
                    if inp.lang_es {
                        "CARGANDO MODELO // LOCAL"
                    } else {
                        "LOADING MODEL // LOCAL"
                    }
                    .to_string(),
                    if inp.lang_es {
                        "Esperá un segundo antes de hablar".to_string()
                    } else {
                        "Wait a second before speaking".to_string()
                    },
                    c_text2,
                ),
                HudPhase::Listening => {
                    let sub = if inp.lang_es {
                        if inp.push_to_talk {
                            format!("REC // SOLTÁ {} PARA ESCRIBIR", inp.hotkey_label.to_uppercase())
                        } else {
                            format!("REC // CLIC EN ■ O {} PARA ESCRIBIR", inp.hotkey_label.to_uppercase())
                        }
                    } else if inp.push_to_talk {
                        format!("REC // RELEASE {} TO TYPE", inp.hotkey_label.to_uppercase())
                    } else {
                        format!("REC // CLICK ■ OR {} TO TYPE", inp.hotkey_label.to_uppercase())
                    };
                    if inp.preview.is_empty() {
                        (
                            sub,
                            if inp.lang_es {
                                "Hablá ahora…".to_string()
                            } else {
                                "Speak now…".to_string()
                            },
                            c_text2,
                        )
                    } else {
                        let chars: Vec<char> = inp.preview.chars().collect();
                        let shown = if chars.len() > 44 {
                            let tail: String = chars[chars.len() - 42..].iter().collect();
                            format!("…{tail}")
                        } else {
                            inp.preview.to_string()
                        };
                        (sub, shown, c_text)
                    }
                }
                HudPhase::Transcribing => (
                    if inp.lang_es {
                        "PROCESANDO // OFF-GRID"
                    } else {
                        "TRANSCRIBING // OFF-GRID"
                    }
                    .to_string(),
                    if inp.lang_es {
                        "Escribiendo en tu cursor…".to_string()
                    } else {
                        "Typing at cursor…".to_string()
                    },
                    c_text,
                ),
                HudPhase::Done(msg) => (
                    msg.to_uppercase(),
                    if inp.preview.is_empty() {
                        String::new()
                    } else {
                        let chars: Vec<char> = inp.preview.chars().collect();
                        if chars.len() > 48 {
                            let head: String = chars[..46].iter().collect();
                            format!("{head}…")
                        } else {
                            inp.preview.to_string()
                        }
                    },
                    c_text,
                ),
                HudPhase::Error(msg) => (
                    if inp.lang_es { "AVISO // SISTEMA" } else { "NOTICE // SYSTEM" }.to_string(),
                    msg.clone(),
                    c_text,
                ),
                HudPhase::Idle | HudPhase::Hidden => (String::new(), String::new(), c_text),
            };

            if main_txt.is_empty() {
                draw_aa_text(
                    &mut canvas,
                    RECT {
                        left: text_left,
                        top: y0 as i32,
                        right: text_right,
                        bottom: y1 as i32,
                    },
                    &sub_txt,
                    14,
                    600,
                    c_text,
                    1.0,
                    false,
                );
            } else {
                draw_aa_text(
                    &mut canvas,
                    RECT {
                        left: text_left,
                        top: (y0 + 12.0) as i32,
                        right: text_right,
                        bottom: (y0 + 28.0) as i32,
                    },
                    &sub_txt,
                    10,
                    700,
                    c_text3,
                    1.0,
                    false,
                );
                draw_aa_text(
                    &mut canvas,
                    RECT {
                        left: text_left,
                        top: (y0 + 30.0) as i32,
                        right: text_right,
                        bottom: (y1 - 8.0) as i32,
                    },
                    &main_txt,
                    15,
                    500,
                    main_col,
                    1.0,
                    false,
                );
            }

            if show_cancel {
                let esc_x0 = x1 - 78.0;
                let esc_x1 = x1 - 45.0;
                let esc_y0 = cy - 11.0;
                let esc_y1 = cy + 11.0;
                canvas.fill_round_rect(esc_x0, esc_y0, esc_x1, esc_y1, 2.0, rgba(c_bg, 1.0));
                canvas.stroke_round_rect(esc_x0, esc_y0, esc_x1, esc_y1, 2.0, 1.0, rgba(c_border_strong, 0.92));
                draw_aa_text(
                    &mut canvas,
                    RECT {
                        left: esc_x0 as i32,
                        top: esc_y0 as i32,
                        right: esc_x1 as i32,
                        bottom: esc_y1 as i32,
                    },
                    "ESC",
                    10,
                    700,
                    c_text2,
                    1.0,
                    true,
                );

                let close_cx = x1 - 25.0;
                let close_hov = inp.hover == HoverZone::CloseOrCancel;
                canvas.fill_chamfer_rect(
                    close_cx - 13.0,
                    cy - 13.0,
                    close_cx + 13.0,
                    cy + 13.0,
                    3.0,
                    rgba(if close_hov { c_rec } else { c_bg }, 1.0),
                );
                canvas.stroke_chamfer_rect(
                    close_cx - 13.0,
                    cy - 13.0,
                    close_cx + 13.0,
                    cy + 13.0,
                    3.0,
                    1.0,
                    rgba(if close_hov { c_rec } else { c_border_strong }, 1.0),
                );
                let ic = if close_hov { (1.0, 1.0, 1.0, 1.0) } else { rgba(c_text2, 0.96) };
                canvas.draw_stencil_x(close_cx, cy, ic);
            }
        }

        // Push premultiplied BGRA buffer atomically via UpdateLayeredWindow
        let screen_dc = GetDC(None);
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: sw,
                biHeight: -sh,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = ptr::null_mut();
        if let Ok(dib) = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            if !bits.is_null() {
                ptr::copy_nonoverlapping(canvas.px.as_ptr(), bits as *mut u8, canvas.px.len());
                let old_bmp = SelectObject(mem_dc, dib);
                let dst_pt = pos.map(|(x, y)| POINT { x, y });
                let dst_ptr = dst_pt.as_ref().map(|p| p as *const POINT);
                let sz = SIZE { cx: sw, cy: sh };
                let src_pt = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let _ = UpdateLayeredWindow(
                    hwnd,
                    screen_dc,
                    dst_ptr,
                    Some(&sz),
                    mem_dc,
                    Some(&src_pt),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                SelectObject(mem_dc, old_bmp);
            }
            let _ = DeleteObject(dib);
        }
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(None, screen_dc);
    }
}
