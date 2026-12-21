//! Unified 60 fps native vector Visual Guide for Cronista (replaces the legacy text-only tour).
//! Accessible from the top-bar Guide (`?`) button, from Dictation settings, and once on first run.
//!
//! Four interactive visual chapters (each with a live looping 60 fps mini-demo):
//!   0. Global Voice Typing (dictate into any terminal or IDE via floating Mic bar / hotkey)
//!   1. Record Screen or Audio (Screen + Audio vs Audio only, dual-speaker live transcript)
//!   2. Transcribe Any File (drag & drop video/audio onto Cronista, 100% offline)
//!   3. Search & Export (instant FTS5 search, Word / PDF / burned-in subtitles)

use crate::settings::DictationHotkey;
use crate::ui::i18n::Strings;
use crate::ui::icons::{paint_icon, Icon};
use crate::ui::theme::ThemePalette;
use crate::ui::widgets::{ghost_button, solid_button};
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Frame, Layout, Margin,
    Painter, Pos2, Rect, RichText, Sense, Shape, Stroke, Vec2,
};

const SCENE_SECS: f64 = 3.0;

pub enum IntroAction {
    None,
    Dismiss,
    TryFloating,
}

fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_pos(a: Pos2, b: Pos2, t: f32) -> Pos2 {
    pos2(lerp(a.x, b.x, t), lerp(a.y, b.y, t))
}

fn paint_cursor(painter: &Painter, tip: Pos2, alpha: f32) {
    if alpha <= 0.02 {
        return;
    }
    let a = (alpha.clamp(0.0, 1.0) * 255.0) as u8;
    let pts = vec![
        tip,
        tip + vec2(0.0, 16.0),
        tip + vec2(4.2, 12.6),
        tip + vec2(7.6, 18.8),
        tip + vec2(10.0, 17.4),
        tip + vec2(6.8, 11.4),
        tip + vec2(12.2, 11.0),
    ];
    let shadow: Vec<Pos2> = pts.iter().map(|p| *p + vec2(1.0, 1.5)).collect();
    painter.add(Shape::convex_polygon(
        shadow,
        Color32::from_rgba_unmultiplied(0, 0, 0, (a as f32 * 0.45) as u8),
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(
        pts,
        Color32::from_rgba_unmultiplied(250, 250, 252, a),
        Stroke::new(1.2, Color32::from_rgba_unmultiplied(18, 20, 26, a)),
    ));
}

fn paint_ripple(painter: &Painter, center: Pos2, progress: f32, col: Color32) {
    if !(0.0..=1.0).contains(&progress) {
        return;
    }
    let e = ease_out(progress);
    let r = lerp(4.0, 22.0, e);
    let a = ((1.0 - e) * 200.0) as u8;
    painter.circle_stroke(
        center,
        r,
        Stroke::new(1.8, Color32::from_rgba_unmultiplied(col.r(), col.g(), col.b(), a)),
    );
}

fn hotkey_caps(hk: DictationHotkey) -> Vec<&'static str> {
    match hk {
        DictationHotkey::CtrlAltSpace => vec!["Ctrl", "Alt", "Space"],
        DictationHotkey::CtrlShiftSpace => vec!["Ctrl", "Shift", "Space"],
        DictationHotkey::CtrlAltD => vec!["Ctrl", "Alt", "D"],
        DictationHotkey::AltQ => vec!["Alt", "Q"],
        DictationHotkey::F8 => vec!["F8"],
        DictationHotkey::F9 => vec!["F9"],
    }
}

fn paint_stage_backdrop(painter: &Painter, rect: Rect, p: &ThemePalette) {
    painter.rect(
        rect,
        CornerRadius::same(13),
        Color32::from_rgb(0x0C, 0x0D, 0x11),
        Stroke::new(1.0, p.border_strong),
        egui::StrokeKind::Inside,
    );
    let dot_col = Color32::from_rgba_unmultiplied(255, 255, 255, 12);
    let mut gx = rect.left() + 18.0;
    while gx < rect.right() - 12.0 {
        let mut gy = rect.top() + 18.0;
        while gy < rect.bottom() - 12.0 {
            painter.circle_filled(pos2(gx, gy), 1.0, dot_col);
            gy += 22.0;
        }
        gx += 22.0;
    }
}

/// Chapter 0: Global Voice Dictation (4 scenes x 3s = 12s)
fn paint_dictation_stage(
    painter: &Painter,
    rect: Rect,
    elapsed: f64,
    hotkey: DictationHotkey,
    s: &Strings,
    p: &ThemePalette,
) {
    let loop_s = (SCENE_SECS * 4.0) as f32;
    let t_loop = (elapsed as f32) % loop_s;
    let scene = ((t_loop / SCENE_SECS as f32).floor() as usize).min(3);
    let st = (t_loop - scene as f32 * SCENE_SECS as f32) / SCENE_SECS as f32;

    // Mock Terminal / IDE Window
    let term = Rect::from_min_max(
        pos2(rect.left() + 34.0, rect.top() + 16.0),
        pos2(rect.right() - 34.0, rect.top() + 158.0),
    );
    let term_focused = scene >= 1 || (scene == 0 && st >= 0.48);
    let term_border = if term_focused {
        Color32::from_rgba_unmultiplied(255, 255, 255, 42)
    } else {
        Color32::from_rgb(36, 39, 48)
    };
    painter.rect(
        term,
        CornerRadius::same(10),
        Color32::from_rgb(0x13, 0x15, 0x1C),
        Stroke::new(1.0, term_border),
        egui::StrokeKind::Inside,
    );

    let bar = Rect::from_min_max(term.left_top(), pos2(term.right(), term.top() + 26.0));
    painter.rect_filled(
        bar,
        CornerRadius { nw: 10, ne: 10, sw: 0, se: 0 },
        Color32::from_rgb(0x19, 0x1B, 0x24),
    );
    painter.line_segment(
        [bar.left_bottom(), bar.right_bottom()],
        Stroke::new(1.0, Color32::from_rgb(34, 37, 46)),
    );
    for i in 0..3 {
        painter.circle_filled(
            pos2(bar.left() + 14.0 + i as f32 * 11.0, bar.center().y),
            3.2,
            Color32::from_rgb(64, 68, 80),
        );
    }
    painter.text(
        pos2(bar.left() + 50.0, bar.center().y),
        Align2::LEFT_CENTER,
        "Windows Terminal · PowerShell / Claude Code / VS Code",
        FontId::proportional(11.0),
        Color32::from_rgb(144, 150, 166),
    );
    if term_focused {
        let foc_lbl = if s.is_es { "CON FOCO" } else { "FOCUSED" };
        let br = Rect::from_min_size(pos2(bar.right() - 70.0, bar.top() + 4.0), vec2(60.0, 18.0));
        painter.rect(
            br,
            CornerRadius::same(5),
            Color32::from_rgba_unmultiplied(0x3D, 0xDC, 0x97, 26),
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x3D, 0xDC, 0x97, 90)),
            egui::StrokeKind::Inside,
        );
        painter.text(
            br.center(),
            Align2::CENTER_CENTER,
            foc_lbl,
            semibold(9.0),
            Color32::from_rgb(0x3D, 0xDC, 0x97),
        );
    }

    painter.text(
        pos2(term.left() + 16.0, term.top() + 46.0),
        Align2::LEFT_CENTER,
        "PS C:\\proyecto> claude",
        FontId::monospace(11.5),
        Color32::from_rgb(106, 112, 128),
    );

    let prompt_y = term.top() + 74.0;
    painter.text(
        pos2(term.left() + 16.0, prompt_y),
        Align2::LEFT_CENTER,
        "> ",
        FontId::monospace(13.5),
        p.accent_text,
    );

    let sample_chars: Vec<char> = s.dictation_intro_sample.chars().collect();
    let typed_count = if scene == 3 {
        let prog = ease_out(((st - 0.14) / 0.50).clamp(0.0, 1.0));
        (prog * sample_chars.len() as f32).round() as usize
    } else {
        0
    };
    let typed_str: String = sample_chars[..typed_count].iter().collect();
    let typed_galley = painter.layout_no_wrap(
        typed_str.clone(),
        FontId::monospace(13.0),
        Color32::from_rgb(0xEC, 0xEC, 0xEF),
    );
    let text_x0 = term.left() + 34.0;
    if !typed_str.is_empty() {
        painter.text(
            pos2(text_x0, prompt_y),
            Align2::LEFT_CENTER,
            &typed_str,
            FontId::monospace(13.0),
            Color32::from_rgb(0xEC, 0xEC, 0xEF),
        );
    }

    let caret_x = text_x0 + typed_galley.size().x + 2.0;
    if term_focused && (((elapsed * 2.2) as i64) % 2 == 0 || typed_count > 0) {
        painter.rect_filled(
            Rect::from_min_size(pos2(caret_x, prompt_y - 8.0), vec2(2.0, 16.0)),
            CornerRadius::same(1),
            p.accent,
        );
    }

    if scene == 3 && st >= 0.62 {
        let a = (ease_out(((st - 0.62) / 0.18).clamp(0.0, 1.0)) * 255.0) as u8;
        let note = if s.is_es {
            "✓ Escrito en tu cursor · Revisalo y apretá Enter cuando quieras"
        } else {
            "✓ Typed at your cursor · Review and press Enter whenever ready"
        };
        painter.text(
            pos2(term.left() + 16.0, term.top() + 108.0),
            Align2::LEFT_CENTER,
            note,
            FontId::proportional(11.5),
            Color32::from_rgba_unmultiplied(0x3D, 0xDC, 0x97, a),
        );
    }

    let click_target = pos2(term.left() + 56.0, prompt_y);
    if scene == 0 && st >= 0.42 {
        paint_ripple(painter, click_target, (st - 0.45) / 0.35, p.accent);
        let callout = if s.is_es {
            "1. Clic donde quieras escribir"
        } else {
            "1. Click where you want to type"
        };
        let cg = painter.layout_no_wrap(callout.to_string(), semibold(11.0), Color32::WHITE);
        let cr = Rect::from_min_size(
            pos2(click_target.x + 16.0, prompt_y + 18.0),
            vec2(cg.size().x + 16.0, 23.0),
        );
        painter.rect_filled(cr, CornerRadius::same(6), p.accent);
        painter.text(cr.center(), Align2::CENTER_CENTER, callout, semibold(11.0), Color32::WHITE);
    }

    // Floating matte Mic bar at bottom of stage (exact match to dictation_hud.rs)
    let expand_t = match scene {
        0 => 0.0,
        1 => ease_in_out(((st - 0.62) / 0.30).clamp(0.0, 1.0)),
        2 => 1.0,
        3 => {
            if st < 0.72 {
                1.0
            } else {
                1.0 - ease_in_out(((st - 0.72) / 0.22).clamp(0.0, 1.0))
            }
        }
        _ => 0.0,
    };

    let pill_w = lerp(296.0, 424.0, expand_t);
    let pill_h = lerp(44.0, 52.0, expand_t);
    let pill_bottom = rect.bottom() - 16.0;
    let pill = Rect::from_min_size(
        pos2(rect.center().x - pill_w * 0.5, pill_bottom - pill_h),
        vec2(pill_w, pill_h),
    );
    let is_listening = (scene == 1 && st >= 0.62) || scene == 2;
    let is_done = scene == 3 && st < 0.74;

    painter.rect(
        pill,
        CornerRadius::same(12),
        Color32::from_rgb(0x11, 0x12, 0x16),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 28)),
        egui::StrokeKind::Inside,
    );

    if expand_t < 0.45 {
        let mic_box = Rect::from_center_size(pos2(pill.left() + 23.0, pill.center().y), vec2(28.0, 28.0));
        painter.rect(
            mic_box,
            CornerRadius::same(8),
            Color32::from_rgb(0x1C, 0x1E, 0x26),
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 20)),
            egui::StrokeKind::Inside,
        );
        paint_icon(
            painter,
            Rect::from_center_size(mic_box.center(), vec2(15.0, 15.0)),
            Icon::Mic,
            Color32::from_rgb(0xEC, 0xEC, 0xEF),
        );
        let lbl = if s.is_es { "Dictar" } else { "Dictate" };
        painter.text(
            pos2(pill.left() + 45.0, pill.center().y),
            Align2::LEFT_CENTER,
            lbl,
            semibold(13.0),
            Color32::from_rgb(0xEC, 0xEC, 0xEF),
        );
        let hk_badge = Rect::from_min_max(
            pos2(pill.left() + 98.0, pill.top() + 9.0),
            pos2(pill.right() - 56.0, pill.bottom() - 9.0),
        );
        painter.rect(
            hk_badge,
            CornerRadius::same(6),
            Color32::from_rgb(0x18, 0x19, 0x20),
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 18)),
            egui::StrokeKind::Inside,
        );
        painter.text(
            hk_badge.center(),
            Align2::CENTER_CENTER,
            hotkey.label(),
            FontId::proportional(10.5),
            Color32::from_rgb(0x96, 0x98, 0xA2),
        );
        let ic_col = Color32::from_rgb(0x72, 0x74, 0x7E);
        let ox = pos2(pill.right() - 36.0, pill.center().y);
        painter.line_segment([ox + vec2(-3.0, 3.0), ox + vec2(3.0, -3.0)], Stroke::new(1.2, ic_col));
        painter.line_segment([ox + vec2(-0.5, -3.0), ox + vec2(3.0, -3.0)], Stroke::new(1.2, ic_col));
        painter.line_segment([ox + vec2(3.0, -3.0), ox + vec2(3.0, 0.5)], Stroke::new(1.2, ic_col));
        let xc = pos2(pill.right() - 16.0, pill.center().y);
        painter.line_segment([xc - vec2(3.0, 3.0), xc + vec2(3.0, 3.0)], Stroke::new(1.2, ic_col));
        painter.line_segment([xc + vec2(3.0, -3.0), xc + vec2(-3.0, 3.0)], Stroke::new(1.2, ic_col));
    } else {
        let btn_box = Rect::from_center_size(pos2(pill.left() + 25.0, pill.center().y), vec2(30.0, 30.0));
        if is_done {
            painter.rect_filled(btn_box, CornerRadius::same(8), Color32::from_rgb(0x15, 0x28, 0x20));
            paint_icon(
                painter,
                Rect::from_center_size(btn_box.center(), vec2(15.0, 15.0)),
                Icon::Check,
                Color32::from_rgb(0x3D, 0xDC, 0x97),
            );
        } else {
            painter.rect_filled(btn_box, CornerRadius::same(8), Color32::from_rgb(0xFF, 0x5A, 0x4E));
            painter.rect_filled(
                Rect::from_center_size(btn_box.center(), vec2(9.0, 9.0)),
                CornerRadius::same(2),
                Color32::WHITE,
            );
        }
        let mut text_l = pill.left() + 50.0;
        if is_listening {
            for i in 0..6 {
                let b = ((elapsed * 7.5 + i as f64 * 1.0).sin() * 0.5 + 0.5) as f32;
                let bh = 4.0 + b * 16.0;
                let bx = pill.left() + 50.0 + i as f32 * 5.0;
                painter.rect_filled(
                    Rect::from_center_size(pos2(bx, pill.center().y), vec2(2.2, bh)),
                    CornerRadius::same(1),
                    Color32::from_rgba_unmultiplied(0xEC, 0xEC, 0xEF, (110.0 + b * 135.0) as u8),
                );
            }
            text_l = pill.left() + 86.0;
        }
        let preview_txt = if is_done {
            if s.is_es {
                format!("Escrito · {}", s.dictation_intro_sample)
            } else {
                format!("Typed · {}", s.dictation_intro_sample)
            }
        } else if scene == 2 {
            let n = (ease_in_out(((st - 0.08) / 0.80).clamp(0.0, 1.0)) * sample_chars.len() as f32)
                .round() as usize;
            if n == 0 {
                if s.is_es { "Hablá ahora…".into() } else { "Speak now…".into() }
            } else {
                sample_chars[..n].iter().collect()
            }
        } else if s.is_es {
            "Hablá ahora…".into()
        } else {
            "Speak now…".into()
        };
        painter.text(
            pos2(text_l, pill.center().y),
            Align2::LEFT_CENTER,
            &preview_txt,
            FontId::proportional(13.0),
            Color32::from_rgb(0xEC, 0xEC, 0xEF),
        );
    }

    // Keycaps animation in Scene 2
    if scene == 1 || (scene == 3 && st < 0.25) {
        let caps = hotkey_caps(hotkey);
        let pressed = (scene == 1 && st >= 0.30 && st <= 0.72) || (scene == 3 && st < 0.16);
        let alpha = if scene == 1 {
            ease_out((st / 0.18).clamp(0.0, 1.0)) * (1.0 - ((st - 0.82) / 0.18).clamp(0.0, 1.0))
        } else {
            1.0 - ((st - 0.14) / 0.11).clamp(0.0, 1.0)
        };
        let a = (alpha.clamp(0.0, 1.0) * 255.0) as u8;
        if a > 10 {
            let cap_h = 24.0_f32;
            let gap = 14.0_f32;
            let widths: Vec<f32> = caps
                .iter()
                .map(|c| {
                    let g = painter.layout_no_wrap(c.to_string(), semibold(11.0), Color32::WHITE);
                    (g.size().x + 16.0).max(34.0)
                })
                .collect();
            let total_w: f32 =
                widths.iter().sum::<f32>() + gap * (caps.len().saturating_sub(1) as f32);
            let mut cx = rect.center().x - total_w * 0.5;
            let cy = term.bottom() + 12.0 + if pressed { 2.0 } else { 0.0 };
            for (i, (&cap, &cw)) in caps.iter().zip(widths.iter()).enumerate() {
                let kr = Rect::from_min_size(pos2(cx, cy), vec2(cw, cap_h));
                let kbg = if pressed {
                    Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), a)
                } else {
                    Color32::from_rgba_unmultiplied(32, 35, 46, a)
                };
                painter.rect(
                    kr,
                    CornerRadius::same(6),
                    kbg,
                    Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, a / 4)),
                    egui::StrokeKind::Inside,
                );
                painter.text(
                    kr.center(),
                    Align2::CENTER_CENTER,
                    cap,
                    semibold(11.0),
                    Color32::from_rgba_unmultiplied(245, 246, 250, a),
                );
                cx += cw;
                if i + 1 < caps.len() {
                    painter.text(
                        pos2(cx + gap * 0.5, cy + cap_h * 0.5),
                        Align2::CENTER_CENTER,
                        "+",
                        semibold(11.5),
                        Color32::from_rgba_unmultiplied(150, 156, 172, a),
                    );
                    cx += gap;
                }
            }
        }
    }

    // Cursor across Scenes 1 & 2
    let start_pos = pos2(rect.right() - 56.0, rect.bottom() - 56.0);
    let pill_click = pos2(pill.left() + 26.0, pill.center().y);
    match scene {
        0 => {
            let pos = lerp_pos(start_pos, click_target, ease_in_out((st / 0.44).clamp(0.0, 1.0)));
            paint_cursor(painter, pos, 1.0);
        }
        1 => {
            let pos = lerp_pos(click_target, pill_click, ease_in_out((st / 0.45).clamp(0.0, 1.0)));
            if st >= 0.48 {
                paint_ripple(painter, pill_click, (st - 0.48) / 0.34, p.accent);
            }
            paint_cursor(painter, pos, 1.0 - ((st - 0.80) / 0.20).clamp(0.0, 1.0));
        }
        _ => {}
    }
}

/// Chapter 1: Record Screen or Audio + Dual-speaker live transcript (3 scenes x 3s = 9s)
fn paint_record_stage(painter: &Painter, rect: Rect, elapsed: f64, s: &Strings, p: &ThemePalette) {
    let loop_s = (SCENE_SECS * 3.0) as f32;
    let t_loop = (elapsed as f32) % loop_s;
    let scene = ((t_loop / SCENE_SECS as f32).floor() as usize).min(2);
    let st = (t_loop - scene as f32 * SCENE_SECS as f32) / SCENE_SECS as f32;

    let card = Rect::from_min_max(
        pos2(rect.left() + 34.0, rect.top() + 18.0),
        pos2(rect.right() - 34.0, rect.bottom() - 18.0),
    );
    painter.rect(
        card,
        CornerRadius::same(12),
        Color32::from_rgb(0x11, 0x12, 0x16),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 24)),
        egui::StrokeKind::Inside,
    );

    // Top mode pills: [Pantalla + Audio] [Solo audio]
    let m1 = Rect::from_min_size(pos2(card.left() + 18.0, card.top() + 16.0), vec2(126.0, 26.0));
    let m2 = Rect::from_min_size(pos2(m1.right() + 6.0, card.top() + 16.0), vec2(96.0, 26.0));
    let audio_sel = scene == 0 && st > 0.30 && st < 0.62;
    for (r, label, sel) in [
        (m1, s.mode_screen, !audio_sel),
        (m2, s.mode_audio, audio_sel),
    ] {
        painter.rect(
            r,
            CornerRadius::same(7),
            if sel { Color32::from_rgb(0x22, 0x24, 0x2E) } else { Color32::from_rgb(0x16, 0x18, 0x1F) },
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, if sel { 36 } else { 14 })),
            egui::StrokeKind::Inside,
        );
        painter.text(
            r.center(),
            Align2::CENTER_CENTER,
            label,
            semibold(11.0),
            if sel { Color32::from_rgb(0xEC, 0xEC, 0xEF) } else { Color32::from_rgb(0x88, 0x8A, 0x94) },
        );
    }

    // Record / Stop button + clock
    let is_rec = scene == 1 || (scene == 2 && st < 0.35);
    let rec_c = pos2(card.left() + 44.0, card.top() + 82.0);
    painter.circle(
        rec_c,
        24.0,
        if is_rec { Color32::from_rgb(0xFF, 0x5A, 0x4E) } else { Color32::from_rgb(0x22, 0x17, 0x19) },
        Stroke::new(1.2, Color32::from_rgb(0xFF, 0x5A, 0x4E)),
    );
    if is_rec {
        painter.rect_filled(Rect::from_center_size(rec_c, vec2(12.0, 12.0)), CornerRadius::same(3), Color32::WHITE);
    } else {
        painter.circle_filled(rec_c, 9.0, Color32::from_rgb(0xFF, 0x5A, 0x4E));
    }

    let clock = if scene == 0 {
        "00:00".to_string()
    } else if scene == 1 {
        let secs = (st * 18.0) as u32;
        format!("00:{secs:02}")
    } else {
        "00:18".to_string()
    };
    painter.text(
        pos2(rec_c.x + 38.0, rec_c.y - 4.0),
        Align2::LEFT_CENTER,
        &clock,
        semibold(26.0),
        Color32::from_rgb(0xEC, 0xEC, 0xEF),
    );
    let hint = if scene == 2 && st >= 0.40 {
        if s.is_es { "✓ Grabación y transcripción guardadas" } else { "✓ Recording & transcript saved" }
    } else if is_rec {
        if s.is_es { "Transcribiendo micrófono y PC por separado…" } else { "Transcribing mic & PC audio separately…" }
    } else if s.is_es {
        "Elegí Pantalla + Audio o Solo audio y tocá Grabar"
    } else {
        "Choose Screen + Audio or Audio only and click Record"
    };
    painter.text(
        pos2(rec_c.x + 38.0, rec_c.y + 18.0),
        Align2::LEFT_CENTER,
        hint,
        FontId::proportional(11.5),
        if scene == 2 && st >= 0.40 {
            Color32::from_rgb(0x3D, 0xDC, 0x97)
        } else {
            Color32::from_rgb(0x90, 0x92, 0x9C)
        },
    );

    // Live dual-speaker transcript preview rows
    let lines_top = card.top() + 126.0;
    let demo_lines = if s.is_es {
        [
            ("Yo", true, "Arrancamos la demo del nuevo módulo de dictado."),
            ("Ana", false, "Buenísimo, queda todo guardado en el historial."),
        ]
    } else {
        [
            ("Me", true, "Let's start the demo of the new dictation module."),
            ("Ana", false, "Great, everything stays saved in the history."),
        ]
    };
    for (idx, (who, is_me, txt)) in demo_lines.iter().enumerate() {
        let show = (scene == 1 && st >= 0.20 + idx as f32 * 0.35) || scene == 2;
        if !show {
            continue;
        }
        let y = lines_top + idx as f32 * 34.0;
        let tag_r = Rect::from_min_size(pos2(card.left() + 20.0, y), vec2(44.0, 22.0));
        let (bg, fg) = if *is_me {
            (Color32::from_rgba_unmultiplied(0xFF, 0x5A, 0x4E, 32), Color32::from_rgb(0xFF, 0x8A, 0x7F))
        } else {
            (Color32::from_rgba_unmultiplied(0x8A, 0xB4, 0xFF, 32), Color32::from_rgb(0x8A, 0xB4, 0xFF))
        };
        painter.rect_filled(tag_r, CornerRadius::same(6), bg);
        painter.text(tag_r.center(), Align2::CENTER_CENTER, *who, semibold(11.0), fg);
        painter.text(
            pos2(tag_r.right() + 10.0, tag_r.center().y),
            Align2::LEFT_CENTER,
            *txt,
            FontId::proportional(12.5),
            Color32::from_rgb(0xEC, 0xEC, 0xEF),
        );
    }

    // Animated cursor clicking Record then Stop
    let start_pos = pos2(card.right() - 48.0, card.bottom() - 36.0);
    if scene == 0 {
        let pos = lerp_pos(start_pos, rec_c, ease_in_out(((st - 0.55) / 0.35).clamp(0.0, 1.0)));
        if st >= 0.85 {
            paint_ripple(painter, rec_c, (st - 0.85) / 0.15, p.accent);
        }
        paint_cursor(painter, pos, 1.0);
    } else if scene == 2 && st < 0.55 {
        let pos = lerp_pos(start_pos, rec_c, ease_in_out((st / 0.30).clamp(0.0, 1.0)));
        if st >= 0.32 {
            paint_ripple(painter, rec_c, (st - 0.32) / 0.22, p.accent);
        }
        paint_cursor(painter, pos, 1.0 - ((st - 0.42) / 0.13).clamp(0.0, 1.0));
    }
}

/// Chapter 2: Drag & Drop any Audio/Video file to transcribe offline (3 scenes x 3s = 9s)
fn paint_files_stage(painter: &Painter, rect: Rect, elapsed: f64, s: &Strings, p: &ThemePalette) {
    let loop_s = (SCENE_SECS * 3.0) as f32;
    let t_loop = (elapsed as f32) % loop_s;
    let scene = ((t_loop / SCENE_SECS as f32).floor() as usize).min(2);
    let st = (t_loop - scene as f32 * SCENE_SECS as f32) / SCENE_SECS as f32;

    let drop_zone = Rect::from_min_max(
        pos2(rect.left() + 56.0, rect.top() + 26.0),
        pos2(rect.right() - 56.0, rect.bottom() - 26.0),
    );
    let hovering = scene == 0 && st >= 0.48;
    let dz_bg = if hovering {
        Color32::from_rgba_unmultiplied(0xFF, 0x5A, 0x4E, 22)
    } else {
        Color32::from_rgb(0x11, 0x12, 0x16)
    };
    let dz_border = if hovering {
        p.accent
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 32)
    };
    painter.rect(drop_zone, CornerRadius::same(14), dz_bg, Stroke::new(1.2, dz_border), egui::StrokeKind::Inside);

    if scene == 0 {
        let lbl = if s.is_es {
            "Soltá cualquier MP4, MP3, WAV o M4A acá"
        } else {
            "Drop any MP4, MP3, WAV, or M4A right here"
        };
        painter.text(
            pos2(drop_zone.center().x, drop_zone.center().y + 26.0),
            Align2::CENTER_CENTER,
            lbl,
            semibold(13.5),
            Color32::from_rgb(0xEC, 0xEC, 0xEF),
        );
        painter.text(
            pos2(drop_zone.center().x, drop_zone.center().y + 48.0),
            Align2::CENTER_CENTER,
            "MP4 · MP3 · WAV · M4A · MKV · MOV · FLAC",
            FontId::monospace(10.5),
            Color32::from_rgb(0x78, 0x7A, 0x84),
        );

        // Animated dragged file card
        let f_start = pos2(rect.left() + 62.0, rect.bottom() - 28.0);
        let f_end = pos2(drop_zone.center().x, drop_zone.center().y - 16.0);
        let f_pos = lerp_pos(f_start, f_end, ease_in_out((st / 0.68).clamp(0.0, 1.0)));
        let f_rect = Rect::from_center_size(f_pos, vec2(156.0, 38.0));
        painter.rect(
            f_rect,
            CornerRadius::same(9),
            Color32::from_rgb(0x1C, 0x1E, 0x26),
            Stroke::new(1.0, p.accent),
            egui::StrokeKind::Inside,
        );
        paint_icon(
            painter,
            Rect::from_center_size(pos2(f_rect.left() + 20.0, f_rect.center().y), vec2(16.0, 16.0)),
            Icon::Upload,
            p.accent_text,
        );
        painter.text(
            pos2(f_rect.left() + 36.0, f_rect.center().y),
            Align2::LEFT_CENTER,
            if s.is_es { "reunion_lunes.mp4" } else { "monday_sync.mp4" },
            semibold(12.0),
            Color32::from_rgb(0xEC, 0xEC, 0xEF),
        );
        if st >= 0.72 {
            paint_ripple(painter, f_end, (st - 0.72) / 0.25, p.accent);
        }
        paint_cursor(painter, f_pos + vec2(32.0, 6.0), 1.0);
    } else if scene == 1 {
        let prog = ease_in_out(st);
        let pct = (prog * 100.0).round() as u32;
        let title = if s.is_es {
            format!("Transcribiendo 100% en tu PC… {pct}%")
        } else {
            format!("Transcribing 100% locally… {pct}%")
        };
        painter.text(
            pos2(drop_zone.center().x, drop_zone.center().y - 14.0),
            Align2::CENTER_CENTER,
            &title,
            semibold(14.0),
            Color32::from_rgb(0xEC, 0xEC, 0xEF),
        );
        let bar_r = Rect::from_center_size(pos2(drop_zone.center().x, drop_zone.center().y + 14.0), vec2(280.0, 7.0));
        painter.rect_filled(bar_r, CornerRadius::same(4), Color32::from_rgb(0x1D, 0x1F, 0x28));
        painter.rect_filled(
            Rect::from_min_size(bar_r.min, vec2(bar_r.width() * prog, bar_r.height())),
            CornerRadius::same(4),
            p.accent,
        );
    } else {
        let done_lbl = if s.is_es {
            "✓ Transcripción lista (tu archivo original queda intacto)"
        } else {
            "✓ Transcript ready (your original file stays untouched)"
        };
        painter.text(
            pos2(drop_zone.left() + 24.0, drop_zone.top() + 34.0),
            Align2::LEFT_CENTER,
            done_lbl,
            semibold(13.0),
            Color32::from_rgb(0x3D, 0xDC, 0x97),
        );
        let rows = if s.is_es {
            [
                ("00:00", "Revisemos los puntos pendientes del lanzamiento."),
                ("00:08", "El instalador ya incluye soporte offline completo."),
                ("00:16", "Subimos el paquete hoy mismo a la tienda."),
            ]
        } else {
            [
                ("00:00", "Let's review the remaining launch checklist."),
                ("00:08", "The installer includes full offline transcription."),
                ("00:16", "We can ship the updated package today."),
            ]
        };
        for (i, (tc, line)) in rows.iter().enumerate() {
            let y = drop_zone.top() + 72.0 + i as f32 * 36.0;
            let tr = Rect::from_min_size(pos2(drop_zone.left() + 24.0, y), vec2(46.0, 22.0));
            painter.rect_filled(tr, CornerRadius::same(5), Color32::from_rgb(0x18, 0x1A, 0x22));
            painter.text(tr.center(), Align2::CENTER_CENTER, *tc, FontId::monospace(10.5), Color32::from_rgb(0x88, 0x8A, 0x94));
            painter.text(
                pos2(tr.right() + 10.0, tr.center().y),
                Align2::LEFT_CENTER,
                *line,
                FontId::proportional(12.5),
                Color32::from_rgb(0xEC, 0xEC, 0xEF),
            );
        }
    }
}

/// Chapter 3: Instant FTS5 Search + Word / PDF / Subtitles export (3 scenes x 3s = 9s)
fn paint_search_stage(painter: &Painter, rect: Rect, elapsed: f64, s: &Strings, p: &ThemePalette) {
    let loop_s = (SCENE_SECS * 3.0) as f32;
    let t_loop = (elapsed as f32) % loop_s;
    let scene = ((t_loop / SCENE_SECS as f32).floor() as usize).min(2);
    let st = (t_loop - scene as f32 * SCENE_SECS as f32) / SCENE_SECS as f32;

    let card = Rect::from_min_max(
        pos2(rect.left() + 34.0, rect.top() + 18.0),
        pos2(rect.right() - 34.0, rect.bottom() - 18.0),
    );
    painter.rect(
        card,
        CornerRadius::same(12),
        Color32::from_rgb(0x11, 0x12, 0x16),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 24)),
        egui::StrokeKind::Inside,
    );

    // Search bar
    let sb = Rect::from_min_size(pos2(card.left() + 20.0, card.top() + 18.0), vec2(card.width() - 40.0, 34.0));
    painter.rect(
        sb,
        CornerRadius::same(9),
        Color32::from_rgb(0x0B, 0x0C, 0x0F),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 32)),
        egui::StrokeKind::Inside,
    );
    paint_icon(
        painter,
        Rect::from_center_size(pos2(sb.left() + 18.0, sb.center().y), vec2(15.0, 15.0)),
        Icon::Search,
        Color32::from_rgb(0x78, 0x7A, 0x84),
    );
    let query_full = if s.is_es { "presupuesto" } else { "roadmap" };
    let q_chars: Vec<char> = query_full.chars().collect();
    let q_len = if scene == 0 {
        (ease_out((st / 0.70).clamp(0.0, 1.0)) * q_chars.len() as f32).round() as usize
    } else {
        q_chars.len()
    };
    let q_shown: String = q_chars[..q_len].iter().collect();
    painter.text(
        pos2(sb.left() + 34.0, sb.center().y),
        Align2::LEFT_CENTER,
        &q_shown,
        FontId::proportional(13.0),
        Color32::from_rgb(0xEC, 0xEC, 0xEF),
    );

    // Highlighted search result card
    let res_r = Rect::from_min_size(pos2(card.left() + 20.0, sb.bottom() + 14.0), vec2(card.width() - 40.0, 56.0));
    painter.rect(
        res_r,
        CornerRadius::same(9),
        Color32::from_rgb(0x17, 0x18, 0x1E),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 24)),
        egui::StrokeKind::Inside,
    );
    painter.text(
        pos2(res_r.left() + 14.0, res_r.top() + 18.0),
        Align2::LEFT_CENTER,
        if s.is_es { "Reunión de equipo · 12:34" } else { "Team sync · 12:34" },
        semibold(12.5),
        Color32::from_rgb(0xEC, 0xEC, 0xEF),
    );
    let snippet = if s.is_es {
        "…aprobamos el [presupuesto] del próximo trimestre…"
    } else {
        "…we finalized the Q3 [roadmap] milestones…"
    };
    painter.text(
        pos2(res_r.left() + 14.0, res_r.top() + 38.0),
        Align2::LEFT_CENTER,
        snippet,
        FontId::proportional(12.0),
        Color32::from_rgb(0xF5, 0xC8, 0x57),
    );

    // Export buttons row: Copy, Word, PDF, Subtitled video
    let btn_y = res_r.bottom() + 18.0;
    let labels = [
        (Icon::Copy, s.copy),
        (Icon::Doc, s.word),
        (Icon::Pdf, s.pdf),
        (Icon::Captions, s.subtitled),
    ];
    let mut bx = card.left() + 20.0;
    let mut pdf_center = pos2(bx + 180.0, btn_y + 16.0);
    for (idx, (ic, lbl)) in labels.iter().enumerate() {
        let g = painter.layout_no_wrap(lbl.to_string(), semibold(11.5), Color32::WHITE);
        let bw = 34.0 + g.size().x;
        let br = Rect::from_min_size(pos2(bx, btn_y), vec2(bw, 32.0));
        let active = idx == 2 && ((scene == 1 && st >= 0.45) || scene == 2);
        if idx == 2 {
            pdf_center = br.center();
        }
        painter.rect(
            br,
            CornerRadius::same(8),
            if active { Color32::from_rgb(0x22, 0x24, 0x2E) } else { Color32::from_rgb(0x17, 0x18, 0x1E) },
            Stroke::new(1.0, if active { p.accent } else { Color32::from_rgba_unmultiplied(255, 255, 255, 20) }),
            egui::StrokeKind::Inside,
        );
        paint_icon(
            painter,
            Rect::from_center_size(pos2(br.left() + 15.0, br.center().y), vec2(14.0, 14.0)),
            *ic,
            if active { p.accent_text } else { Color32::from_rgb(0x96, 0x98, 0xA2) },
        );
        painter.text(
            pos2(br.left() + 27.0, br.center().y),
            Align2::LEFT_CENTER,
            *lbl,
            semibold(11.5),
            Color32::from_rgb(0xEC, 0xEC, 0xEF),
        );
        bx += bw + 8.0;
    }

    if scene == 2 {
        let ok_txt = if s.is_es {
            "✓ Exportado en 1 clic junto a tu grabación"
        } else {
            "✓ Exported in 1 click next to your recording"
        };
        painter.text(
            pos2(card.left() + 20.0, btn_y + 52.0),
            Align2::LEFT_CENTER,
            ok_txt,
            semibold(12.0),
            Color32::from_rgb(0x3D, 0xDC, 0x97),
        );
    }

    if scene == 1 {
        let cur = lerp_pos(pos2(card.right() - 40.0, card.bottom() - 26.0), pdf_center, ease_in_out((st / 0.45).clamp(0.0, 1.0)));
        if st >= 0.48 {
            paint_ripple(painter, pdf_center, (st - 0.48) / 0.32, p.accent);
        }
        paint_cursor(painter, cur, 1.0);
    }
}

/// Chapter 3: Filmora-style Timeline Editor ("Elegir partes")
/// Scene 0: Drag across waveform to select a range -> click "Omitir rango" -> hatched & dimmed
/// Scene 1: Scrub playhead -> click red Filmora scissors right on the playhead -> clean cut
/// Scene 2: Double-click clip to toggle Keep/Skip & drag cut edge -> ready to transcribe
fn paint_editor_stage(
    painter: &Painter,
    r: Rect,
    elapsed: f64,
    s: &Strings,
    p: &ThemePalette,
) {
    let t_loop = elapsed % (SCENE_SECS * 3.0);
    let scene = ((t_loop / SCENE_SECS).floor() as usize).min(2);
    let st = ((t_loop - scene as f64 * SCENE_SECS) / SCENE_SECS).clamp(0.0, 1.0) as f32;

    let card = r.shrink2(vec2(26.0, 16.0));
    painter.rect(
        card,
        CornerRadius::same(12),
        Color32::from_rgb(0x11, 0x12, 0x16),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 22)),
        egui::StrokeKind::Inside,
    );

    // Top mini-toolbar inside the mock editor
    let bar_y = card.top() + 22.0;
    let skip_range_btn = Rect::from_min_size(pos2(card.left() + 18.0, bar_y - 11.0), vec2(106.0, 22.0));
    let only_range_btn = Rect::from_min_size(pos2(skip_range_btn.right() + 6.0, bar_y - 11.0), vec2(108.0, 22.0));
    let cut_btn = Rect::from_min_size(pos2(only_range_btn.right() + 6.0, bar_y - 11.0), vec2(74.0, 22.0));

    let range_selected = scene == 0 && st >= 0.48 && st < 0.78;
    let skip_clicked = scene == 0 && st >= 0.72;
    let range_skipped = (scene == 0 && st >= 0.78) || scene >= 1;
    let second_cut = (scene == 1 && st >= 0.62) || scene == 2;
    let third_toggled = scene == 2 && st >= 0.52;

    // Toolbar chips
    let skip_lbl = if s.is_es { "Omitir rango" } else { "Skip range" };
    let only_lbl = if s.is_es { "Solo este rango" } else { "Keep only this" };
    let cut_lbl = if s.is_es { "Cortar (S)" } else { "Cut (S)" };

    for (rect_b, lbl, hot) in [
        (skip_range_btn, skip_lbl, range_selected || skip_clicked),
        (only_range_btn, only_lbl, false),
        (cut_btn, cut_lbl, scene == 1 && st >= 0.56 && st < 0.74),
    ] {
        let fill = if hot {
            Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 44)
        } else {
            Color32::from_rgb(0x19, 0x1B, 0x22)
        };
        let stroke = if hot { p.accent } else { Color32::from_rgba_unmultiplied(255, 255, 255, 20) };
        painter.rect(rect_b, CornerRadius::same(6), fill, Stroke::new(1.0, stroke), egui::StrokeKind::Inside);
        painter.text(
            rect_b.center(),
            Align2::CENTER_CENTER,
            lbl,
            semibold(10.5),
            if hot { Color32::WHITE } else { Color32::from_rgb(0xA1, 0xA6, 0xB3) },
        );
    }

    // Ruler + Timeline body
    let tl_left = card.left() + 18.0;
    let tl_right = card.right() - 18.0;
    let tl_w = tl_right - tl_left;
    let ruler_top = card.top() + 44.0;
    let body = Rect::from_min_max(pos2(tl_left, ruler_top + 26.0), pos2(tl_right, card.bottom() - 42.0));

    // Ruler ticks
    for i in 0..=4 {
        let frac = i as f32 / 4.0;
        let tx = tl_left + tl_w * frac;
        painter.line_segment(
            [pos2(tx, body.top() - 6.0), pos2(tx, body.top())],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 40)),
        );
        let mins = i * 15;
        painter.text(
            pos2(tx + 3.0, body.top() - 7.0),
            Align2::LEFT_BOTTOM,
            format!("00:{mins:02}"),
            FontId::monospace(9.5),
            Color32::from_rgb(0x71, 0x76, 0x84),
        );
    }

    // Track background
    painter.rect_filled(body, CornerRadius::same(8), Color32::from_rgb(0x0B, 0x0C, 0x10));

    // Dynamic cut positions (normalized 0..1)
    let cut_a = 0.22_f32;
    let cut_b = if scene == 2 {
        0.54 + 0.08 * ease_in_out(((st - 0.62) / 0.30).clamp(0.0, 1.0))
    } else {
        0.54_f32
    };
    let cut_c = 0.78_f32;

    // Draw mock waveform bars
    let bar_count = 64;
    let mid_y = body.center().y;
    let max_h = body.height() * 0.36;
    for i in 0..bar_count {
        let f = (i as f32 + 0.5) / bar_count as f32;
        let x = tl_left + f * tl_w;
        let amp = ((f * 19.0).sin().abs() * 0.6 + (f * 47.0).cos().abs() * 0.4).clamp(0.12, 1.0);
        let in_skipped_1 = range_skipped && f >= cut_a && f <= cut_b;
        let in_skipped_2 = third_toggled && f >= cut_c;
        let col = if in_skipped_1 || in_skipped_2 {
            Color32::from_rgba_unmultiplied(120, 126, 140, 95)
        } else {
            p.accent
        };
        let h = amp * max_h;
        painter.line_segment([pos2(x, mid_y - h), pos2(x, mid_y + h)], Stroke::new(2.2, col));
    }

    // Paint hatched skipped overlays
    let paint_skipped_box = |x0: f32, x1: f32| {
        let sr = Rect::from_min_max(pos2(x0, body.top()), pos2(x1, body.bottom()));
        painter.rect_filled(sr, CornerRadius::ZERO, Color32::from_black_alpha(150));
        let hatch = painter.with_clip_rect(sr.shrink(2.0));
        let st_h = Stroke::new(1.0, Color32::from_rgba_unmultiplied(180, 186, 200, 48));
        let mut hx = sr.left() - sr.height();
        while hx < sr.right() {
            hatch.line_segment([pos2(hx, sr.bottom()), pos2(hx + sr.height(), sr.top())], st_h);
            hx += 9.0;
        }
        let lbl = if s.is_es { "Omitido" } else { "Skipped" };
        if sr.width() > 60.0 {
            let pill = Rect::from_min_size(pos2(sr.left() + 6.0, sr.top() + 6.0), vec2(56.0, 17.0));
            painter.rect_filled(pill, CornerRadius::same(4), Color32::from_rgba_unmultiplied(16, 18, 24, 230));
            painter.text(pill.center(), Align2::CENTER_CENTER, lbl, semibold(9.5), Color32::from_rgb(0xA1, 0xA6, 0xB3));
        }
    };

    if range_skipped {
        paint_skipped_box(tl_left + cut_a * tl_w, tl_left + cut_b * tl_w);
    }
    if third_toggled {
        paint_skipped_box(tl_left + cut_c * tl_w, tl_right);
    }

    // Kept badge on first segment once cuts exist
    if range_skipped {
        let lbl = if s.is_es { "Transcribir" } else { "Transcribe" };
        let pill = Rect::from_min_size(pos2(tl_left + 6.0, body.top() + 6.0), vec2(66.0, 17.0));
        painter.rect_filled(pill, CornerRadius::same(4), Color32::from_rgba_unmultiplied(16, 18, 24, 225));
        painter.text(pill.center(), Align2::CENTER_CENTER, lbl, semibold(9.5), p.ok);
    }

    // Active drag selection highlight in Scene 0
    if scene == 0 && st >= 0.14 && st < 0.78 {
        let drag_p = ease_in_out(((st - 0.14) / 0.34).clamp(0.0, 1.0));
        let x0 = tl_left + cut_a * tl_w;
        let x1 = tl_left + (cut_a + (cut_b - cut_a) * drag_p) * tl_w;
        if x1 > x0 + 2.0 {
            let sel = Rect::from_min_max(pos2(x0, body.top()), pos2(x1, body.bottom()));
            painter.rect_filled(
                sel,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 58),
            );
            painter.line_segment([pos2(x0, body.top()), pos2(x0, body.bottom())], Stroke::new(2.0, p.accent));
            painter.line_segment([pos2(x1, body.top()), pos2(x1, body.bottom())], Stroke::new(2.0, p.accent));
            if x1 - x0 > 74.0 {
                let badge = Rect::from_center_size(pos2((x0 + x1) * 0.5, body.bottom() - 13.0), vec2(96.0, 18.0));
                painter.rect_filled(badge, CornerRadius::same(5), p.accent);
                painter.text(badge.center(), Align2::CENTER_CENTER, "00:13 → 00:32", FontId::monospace(9.5), Color32::WHITE);
            }
        }
    }

    // Draw cut dividers + trim handles
    let draw_cut = |frac: f32, hot: bool| {
        let cx = tl_left + frac * tl_w;
        let col = if hot { p.accent } else { Color32::from_rgb(0xEC, 0xEC, 0xEF) };
        painter.line_segment([pos2(cx, body.top()), pos2(cx, body.bottom())], Stroke::new(if hot { 3.0 } else { 2.0 }, col));
        let grip = Rect::from_center_size(pos2(cx, body.center().y), vec2(if hot { 8.0 } else { 6.0 }, 22.0));
        painter.rect_filled(grip, CornerRadius::same(3), col);
    };
    if range_skipped {
        draw_cut(cut_a, false);
        draw_cut(cut_b, scene == 2 && st >= 0.60);
    }
    if second_cut {
        draw_cut(cut_c, false);
    }

    // Filmora-style red playhead with clickable Scissors cap
    let ph_frac = match scene {
        0 => 0.12_f32,
        1 => {
            let p_move = ease_in_out((st / 0.44).clamp(0.0, 1.0));
            0.12 + (cut_c - 0.12) * p_move
        }
        _ => cut_c,
    };
    let ph_x = tl_left + ph_frac * tl_w;
    let cap = Rect::from_center_size(pos2(ph_x, ruler_top + 10.0), vec2(24.0, 19.0));
    painter.line_segment([pos2(ph_x, cap.bottom()), pos2(ph_x, body.bottom())], Stroke::new(2.0, p.rec));
    painter.add(Shape::convex_polygon(
        vec![pos2(ph_x - 4.0, cap.bottom() - 1.0), pos2(ph_x + 4.0, cap.bottom() - 1.0), pos2(ph_x, cap.bottom() + 4.5)],
        p.rec,
        Stroke::NONE,
    ));
    let cap_hot = scene == 1 && st >= 0.50 && st <= 0.72;
    painter.rect_filled(cap, CornerRadius::same(5), if cap_hot { p.accent } else { p.rec });
    paint_icon(painter, Rect::from_center_size(cap.center(), vec2(11.5, 11.5)), Icon::Scissors, Color32::WHITE);

    painter.rect_stroke(
        body,
        CornerRadius::same(8),
        Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 22)),
        egui::StrokeKind::Inside,
    );

    // Bottom status summary inside mock editor
    let foot_y = card.bottom() - 20.0;
    let kept_txt = if third_toggled {
        if s.is_es { "00:29 de 01:00 se transcribirán" } else { "00:29 of 01:00 will be transcribed" }
    } else if range_skipped {
        if s.is_es { "00:41 de 01:00 se transcribirán" } else { "00:41 of 01:00 will be transcribed" }
    } else if s.is_es {
        "01:00 de 01:00 se transcribirán"
    } else {
        "01:00 of 01:00 will be transcribed"
    };
    painter.text(
        pos2(tl_left, foot_y),
        Align2::LEFT_CENTER,
        kept_txt,
        FontId::proportional(11.0),
        Color32::from_rgb(0xA1, 0xA6, 0xB3),
    );
    let go_r = Rect::from_min_size(pos2(tl_right - 134.0, foot_y - 11.0), vec2(134.0, 22.0));
    painter.rect_filled(go_r, CornerRadius::same(6), p.accent);
    painter.text(
        go_r.center(),
        Align2::CENTER_CENTER,
        s.transcribe_selection,
        semibold(10.5),
        Color32::WHITE,
    );

    // Animated pointer demonstrating each gesture
    match scene {
        0 => {
            let cur = if st < 0.14 {
                lerp_pos(pos2(tl_left + 12.0, body.center().y), pos2(tl_left + cut_a * tl_w, body.center().y), ease_in_out(st / 0.14))
            } else if st < 0.48 {
                let d = ease_in_out((st - 0.14) / 0.34);
                pos2(tl_left + (cut_a + (cut_b - cut_a) * d) * tl_w, body.center().y)
            } else {
                let m = ease_in_out(((st - 0.48) / 0.24).clamp(0.0, 1.0));
                lerp_pos(pos2(tl_left + cut_b * tl_w, body.center().y), skip_range_btn.center(), m)
            };
            if st >= 0.72 && st < 0.92 {
                paint_ripple(painter, skip_range_btn.center(), (st - 0.72) / 0.20, p.accent);
            }
            paint_cursor(painter, cur, 1.0);
        }
        1 => {
            let cur = if st < 0.44 {
                pos2(ph_x, ruler_top + 14.0)
            } else {
                lerp_pos(pos2(ph_x, ruler_top + 14.0), cap.center(), ease_in_out(((st - 0.44) / 0.14).clamp(0.0, 1.0)))
            };
            if st >= 0.58 && st < 0.80 {
                paint_ripple(painter, cap.center(), (st - 0.58) / 0.22, p.rec);
            }
            paint_cursor(painter, cur, 1.0);
        }
        _ => {
            let last_clip = pos2(tl_left + 0.89 * tl_w, body.center().y);
            let cut_handle = pos2(tl_left + cut_b * tl_w, body.center().y);
            let cur = if st < 0.54 {
                lerp_pos(pos2(tl_left + 0.65 * tl_w, body.center().y), last_clip, ease_in_out((st / 0.34).clamp(0.0, 1.0)))
            } else {
                lerp_pos(last_clip, cut_handle, ease_in_out(((st - 0.54) / 0.20).clamp(0.0, 1.0)))
            };
            if st >= 0.40 && st < 0.54 {
                paint_ripple(painter, last_clip, (st - 0.40) / 0.14, p.accent);
            }
            paint_cursor(painter, cur, 1.0);
        }
    }
}

pub fn show_visual_guide_modal(
    ctx: &egui::Context,
    open: &mut bool,
    chapter: &mut usize,
    started_at: &mut f64,
    hotkey: DictationHotkey,
    s: &Strings,
    p: &ThemePalette,
) -> IntroAction {
    if !*open {
        return IntroAction::None;
    }

    let now = ctx.input(|i| i.time);
    if *started_at <= 0.0 {
        *started_at = now;
    }
    let cur_ch = (*chapter).min(4);
    let scene_count = if cur_ch == 0 { 4 } else { 3 };
    let loop_secs = SCENE_SECS * scene_count as f64;
    let elapsed = (now - *started_at).max(0.0);
    let t_loop = elapsed % loop_secs;
    let active_scene = ((t_loop / SCENE_SECS).floor() as usize).min(scene_count - 1);

    let mut action = IntroAction::None;
    let mut keep_open = *open;

    // Escape key closes the guide cleanly
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        keep_open = false;
        action = IntroAction::Dismiss;
    }

    let screen = ctx.content_rect();
    egui::Area::new(egui::Id::unique("visual_guide_scrim"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (r, scrim_resp) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(
                r,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(6, 8, 12, 168),
            );
            if scrim_resp.clicked() {
                keep_open = false;
                action = IntroAction::Dismiss;
            }
        });

    let chapters: [(Icon, &str, &str, &str); 5] = if s.is_es {
        [
            (Icon::Mic, "Dictado", s.dictation_intro_title, s.dictation_intro_subtitle),
            (Icon::Monitor, "Grabar", "Graba pantalla o solo audio en vivo", "Distingue tu micrófono del sonido de la PC y guarda el video con transcripción."),
            (Icon::Upload, "Archivos", "Transcribí cualquier audio o video", "Arrastrá un archivo sobre Cronista para transcribirlo 100% sin conexión."),
            (Icon::Scissors, "Elegir partes", "Elegí qué tramos transcribir antes de procesar", "Arrastrá para marcar un rango, cortá con la tijera roja del cursor o hacé doble clic para omitir/incluir."),
            (Icon::Search, "Exportar", "Encontrá cualquier frase y exportá", "Búsqueda instantánea en todo tu historial, Word, PDF y video subtitulado."),
        ]
    } else {
        [
            (Icon::Mic, "Dictate", s.dictation_intro_title, s.dictation_intro_subtitle),
            (Icon::Monitor, "Record", "Record screen or audio live", "Separates your microphone from PC audio and saves the transcript automatically."),
            (Icon::Upload, "Files", "Transcribe any audio or video", "Drop any media file onto Cronista to transcribe it 100% offline."),
            (Icon::Scissors, "Trim & Cut", "Pick which parts to transcribe first", "Drag across the wave to select a range, click the red playhead scissors to cut, or double-click a clip to skip/keep."),
            (Icon::Search, "Export", "Find any phrase and export", "Instant full-text search across your history, plus Word, PDF, and subtitled video."),
        ]
    };

    const MODAL_W: f32 = 620.0;
    egui::Window::new("Visual Guide")
        .id(egui::Id::unique("visual_guide_modal"))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(
            Frame::new()
                .fill(p.surface)
                .stroke(Stroke::new(1.0, p.border_strong))
                .corner_radius(CornerRadius::same(16))
                .inner_margin(Margin::symmetric(22, 18)),
        )
        .show(ctx, |ui| {
            ui.set_width(MODAL_W);

            // Top chapter switcher strip + crisp top-right Close (×) button
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let close_w = 32.0;
                let tab_w = (MODAL_W - close_w - 6.0 * 5.0) / 5.0;
                for (i, (ic, tab_lbl, _, _)) in chapters.iter().enumerate() {
                    let sel = i == cur_ch;
                    let (tr, tresp) = ui.allocate_exact_size(vec2(tab_w, 32.0), Sense::click());
                    let tresp = tresp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let bg = if sel {
                        p.surface3
                    } else if tresp.hovered() {
                        p.surface2
                    } else {
                        p.bg
                    };
                    let st = if sel {
                        Stroke::new(1.0, p.border_strong)
                    } else {
                        Stroke::new(1.0, p.border)
                    };
                    ui.painter().rect(tr, CornerRadius::same(8), bg, st, egui::StrokeKind::Inside);
                    paint_icon(
                        ui.painter(),
                        Rect::from_center_size(pos2(tr.left() + 14.0, tr.center().y), vec2(13.0, 13.0)),
                        *ic,
                        if sel { p.accent_text } else { p.text3 },
                    );
                    ui.painter().text(
                        pos2(tr.left() + 26.0, tr.center().y),
                        Align2::LEFT_CENTER,
                        *tab_lbl,
                        semibold(11.5),
                        if sel { p.text } else { p.text2 },
                    );
                    if tresp.clicked() && i != cur_ch {
                        *chapter = i;
                        *started_at = now;
                    }
                }

                // Crisp top-right × close button
                let (xr, xresp) = ui.allocate_exact_size(vec2(close_w, 32.0), Sense::click());
                let xresp = xresp
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(if s.is_es { "Cerrar (Esc)" } else { "Close (Esc)" });
                if xresp.hovered() {
                    ui.painter().rect_filled(xr, CornerRadius::same(8), p.surface2);
                }
                let xc = xr.center();
                let x_col = if xresp.hovered() { p.text } else { p.text3 };
                ui.painter().line_segment(
                    [pos2(xc.x - 4.5, xc.y - 4.5), pos2(xc.x + 4.5, xc.y + 4.5)],
                    Stroke::new(1.6, x_col),
                );
                ui.painter().line_segment(
                    [pos2(xc.x + 4.5, xc.y - 4.5), pos2(xc.x - 4.5, xc.y + 4.5)],
                    Stroke::new(1.6, x_col),
                );
                if xresp.clicked() {
                    keep_open = false;
                    action = IntroAction::Dismiss;
                }
            });

            ui.add_space(12.0);
            let (_, _, ch_title, ch_sub) = chapters[cur_ch];
            ui.label(RichText::new(ch_title).font(semibold(16.0)).color(p.text));
            ui.label(RichText::new(ch_sub).size(12.5).color(p.text2));

            ui.add_space(12.0);

            // 60 fps visual stage
            let (stage_r, _) = ui.allocate_exact_size(vec2(MODAL_W, 260.0), Sense::hover());
            let painter = ui.painter_at(stage_r);
            paint_stage_backdrop(&painter, stage_r, p);
            match cur_ch {
                0 => paint_dictation_stage(&painter, stage_r, elapsed, hotkey, s, p),
                1 => paint_record_stage(&painter, stage_r, elapsed, s, p),
                2 => paint_files_stage(&painter, stage_r, elapsed, s, p),
                3 => paint_editor_stage(&painter, stage_r, elapsed, s, p),
                _ => paint_search_stage(&painter, stage_r, elapsed, s, p),
            }

            ui.add_space(9.0);

            // Smooth playback bar
            let (bar_r, _) = ui.allocate_exact_size(vec2(MODAL_W, 3.5), Sense::hover());
            ui.painter().rect_filled(bar_r, CornerRadius::same(2), p.surface3);
            ui.painter().rect_filled(
                Rect::from_min_size(bar_r.min, vec2(bar_r.width() * (t_loop / loop_secs) as f32, bar_r.height())),
                CornerRadius::same(2),
                p.accent,
            );

            // Interactive step jump pills + live caption for Dictation (ch 0) and Editor (ch 3)
            if cur_ch == 0 {
                ui.add_space(9.0);
                let steps = [
                    (s.dictation_intro_step1_title, s.dictation_intro_step1_body),
                    (s.dictation_intro_step2_title, s.dictation_intro_step2_body),
                    (s.dictation_intro_step3_title, s.dictation_intro_step3_body),
                    (s.dictation_intro_step4_title, s.dictation_intro_step4_body),
                ];
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let pw = (MODAL_W - 18.0) / 4.0;
                    for i in 0..4 {
                        let act = i == active_scene;
                        let (sr, sresp) = ui.allocate_exact_size(vec2(pw, 26.0), Sense::click());
                        let sresp = sresp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        ui.painter().rect(
                            sr,
                            CornerRadius::same(7),
                            if act { p.surface3 } else { p.bg },
                            Stroke::new(1.0, if act { p.border_strong } else { p.border }),
                            egui::StrokeKind::Inside,
                        );
                        let short = match (s.is_es, i) {
                            (true, 0) => "1. Clic",
                            (true, 1) => "2. Atajo",
                            (true, 2) => "3. Hablá",
                            (true, _) => "4. Listo",
                            (false, 0) => "1. Click",
                            (false, 1) => "2. Trigger",
                            (false, 2) => "3. Speak",
                            (false, _) => "4. Typed",
                        };
                        ui.painter().text(
                            sr.center(),
                            Align2::CENTER_CENTER,
                            short,
                            semibold(11.0),
                            if act { p.text } else { p.text3 },
                        );
                        if sresp.clicked() {
                            *started_at = now - (i as f64 * SCENE_SECS);
                        }
                    }
                });
                ui.add_space(8.0);
                let (ct, cb) = steps[active_scene];
                Frame::new()
                    .fill(p.bg)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(9))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(ct).font(semibold(12.5)).color(p.text));
                        ui.label(RichText::new(cb).size(12.0).color(p.text2));
                    });
            } else if cur_ch == 3 {
                ui.add_space(9.0);
                let steps: [(&str, &str, &str); 3] = if s.is_es {
                    [
                        (
                            "1. Arrastrar rango",
                            "1. Arrastrá sobre la onda para marcar un intervalo",
                            "Pintá de principio a fin cualquier pausa o tramo y tocá «Omitir rango» (Supr) o «Solo este rango».",
                        ),
                        (
                            "2. Tijera roja (S)",
                            "2. Mové el cursor en la regla y tocá la tijera roja",
                            "Igual que en Filmora: arrastrá el cabezal arriba para ubicar el instante exacto y hacé clic en la tijera (o apretá S) para cortar.",
                        ),
                        (
                            "3. Doble clic / borde",
                            "3. Doble clic para omitir o incluir · Arrastrá los bordes",
                            "Hacé doble clic sobre cualquier tramo para alternar Transcribir/Omitido, o arrastrá cualquier línea de corte para ajustarla.",
                        ),
                    ]
                } else {
                    [
                        (
                            "1. Drag range",
                            "1. Drag across the waveform to select a range",
                            "Highlight any interval and click «Skip range» (Del) or «Keep only this» in one click.",
                        ),
                        (
                            "2. Red scissors (S)",
                            "2. Scrub the ruler and click the red scissors",
                            "Just like Filmora: drag the red playhead to the exact moment and click its scissors icon (or press S) to cut.",
                        ),
                        (
                            "3. Double-click / trim",
                            "3. Double-click to toggle · Drag cut lines to trim",
                            "Double-click any clip to switch between Transcribe and Skipped, or drag any cut divider to fine-tune.",
                        ),
                    ]
                };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let pw = (MODAL_W - 12.0) / 3.0;
                    for (i, (short, _, _)) in steps.iter().enumerate() {
                        let act = i == active_scene;
                        let (sr, sresp) = ui.allocate_exact_size(vec2(pw, 26.0), Sense::click());
                        let sresp = sresp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        ui.painter().rect(
                            sr,
                            CornerRadius::same(7),
                            if act { p.surface3 } else { p.bg },
                            Stroke::new(1.0, if act { p.border_strong } else { p.border }),
                            egui::StrokeKind::Inside,
                        );
                        ui.painter().text(
                            sr.center(),
                            Align2::CENTER_CENTER,
                            *short,
                            semibold(11.0),
                            if act { p.text } else { p.text3 },
                        );
                        if sresp.clicked() {
                            *started_at = now - (i as f64 * SCENE_SECS);
                        }
                    }
                });
                ui.add_space(8.0);
                let (_, ct, cb) = steps[active_scene];
                Frame::new()
                    .fill(p.bg)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(9))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(ct).font(semibold(12.5)).color(p.text));
                        ui.label(RichText::new(cb).size(12.0).color(p.text2));
                    });
            }

            ui.add_space(14.0);

            // Footer controls
            ui.horizontal(|ui| {
                if ghost_button(ui, None, s.dictation_intro_got_it, p, false).clicked() {
                    keep_open = false;
                    action = IntroAction::Dismiss;
                }
                if cur_ch > 0 && ghost_button(ui, None, s.back, p, false).clicked() {
                    *chapter = cur_ch - 1;
                    *started_at = now;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    // The floating HUD only exists on Windows.
                    if cur_ch == 0 && cfg!(windows) {
                        if solid_button(ui, s.dictation_intro_try_now, p.accent, Color32::WHITE)
                            .clicked()
                        {
                            keep_open = false;
                            action = IntroAction::TryFloating;
                        }
                    }
                    if cur_ch + 1 < 5 {
                        if ghost_button(ui, None, s.next, p, false).clicked() {
                            *chapter = cur_ch + 1;
                            *started_at = now;
                        }
                    } else if solid_button(ui, s.done, p.text, p.bg).clicked() {
                        keep_open = false;
                        action = IntroAction::Dismiss;
                    }
                });
            });
        });

    *open = keep_open;
    action
}
