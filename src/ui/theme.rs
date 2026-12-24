//! Unified 10-theme "Off-Grid Industrial Telemetry × Tactile Print × 1-Bit Ditherpunk" palette system.
//! Every colorway pairs high-contrast matte surfaces, 1px hairline rules, hardware signal accents,
//! and guaranteed-legible `on_accent` foregrounds.

use egui::{Color32, CornerRadius, Stroke, Style, Visuals};

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub id: &'static str,
    pub is_dark: bool,
    /// Active on all unified Industrial Telemetry / Ditherpunk themes.
    pub is_dither: bool,
    pub bg: Color32,
    pub surface: Color32,
    pub surface2: Color32,
    pub surface3: Color32,
    /// Ultra-crisp 1px architectural hairline rule.
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub text3: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub accent_text: Color32,
    /// High-contrast foreground rendered on top of solid `accent` fills (e.g. black on Acid Volt).
    pub on_accent: Color32,
    pub rec: Color32,
    pub rec_soft: Color32,
    pub rec_text: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub mic: Color32,
    pub mic_bg: Color32,
    pub computer: Color32,
    pub computer_bg: Color32,
    pub mark: Color32,
}

impl ThemePalette {
    pub const fn card_radius(&self) -> u8 {
        if self.is_dither { 3 } else { 18 }
    }

    pub const fn panel_radius(&self) -> u8 {
        if self.is_dither { 2 } else { 12 }
    }

    pub const fn control_radius(&self) -> u8 {
        if self.is_dither { 2 } else { 8 }
    }

    pub const fn pill_radius(&self) -> u8 {
        if self.is_dither { 2 } else { 99 }
    }
}

/// Blends foreground RGB over background RGB by alpha `0..=100` into an opaque `Color32`.
const fn mix(bg: (u8, u8, u8), fg: (u8, u8, u8), alpha_pct: u16) -> Color32 {
    let inv = 100 - alpha_pct;
    let r = ((bg.0 as u16 * inv + fg.0 as u16 * alpha_pct) / 100) as u8;
    let g = ((bg.1 as u16 * inv + fg.1 as u16 * alpha_pct) / 100) as u8;
    let b = ((bg.2 as u16 * inv + fg.2 as u16 * alpha_pct) / 100) as u8;
    Color32::from_rgb(r, g, b)
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

pub fn palette_for(id: &str, system_dark: bool) -> ThemePalette {
    // 1. Orion Carbon (Default Dark) — Matte carbon graphite + safety signal orange + industrial mint
    let orion_carbon = ThemePalette {
        id: "dark",
        is_dark: true,
        is_dither: true,
        bg: rgb(0x10, 0x11, 0x11),
        surface: rgb(0x16, 0x18, 0x18),
        surface2: rgb(0x1d, 0x20, 0x20),
        surface3: rgb(0x27, 0x2b, 0x2b),
        border: rgb(0x2b, 0x30, 0x2f),
        border_strong: rgb(0x47, 0x4f, 0x4d),
        text: rgb(0xec, 0xf0, 0xed),
        text2: rgb(0xa3, 0xad, 0xa7),
        text3: rgb(0x6c, 0x75, 0x70),
        accent: rgb(0xf2, 0x5c, 0x2a),
        accent_soft: mix((0x16, 0x18, 0x18), (0xf2, 0x5c, 0x2a), 15),
        accent_text: rgb(0xff, 0x82, 0x56),
        on_accent: rgb(0x0c, 0x0d, 0x0d),
        rec: rgb(0xf2, 0x4b, 0x2a),
        rec_soft: mix((0x16, 0x18, 0x18), (0xf2, 0x4b, 0x2a), 16),
        rec_text: rgb(0xff, 0x7e, 0x62),
        danger: rgb(0xff, 0x61, 0x59),
        danger_soft: mix((0x16, 0x18, 0x18), (0xff, 0x52, 0x4a), 15),
        ok: rgb(0x8e, 0xd6, 0xb2),
        warn: rgb(0xf0, 0xb8, 0x4c),
        mic: rgb(0xff, 0x82, 0x56),
        mic_bg: mix((0x16, 0x18, 0x18), (0xf2, 0x5c, 0x2a), 15),
        computer: rgb(0x9a, 0xd4, 0xc0),
        computer_bg: mix((0x16, 0x18, 0x18), (0x8e, 0xd6, 0xb2), 14),
        mark: mix((0x1d, 0x20, 0x20), (0xf2, 0x5c, 0x2a), 32),
    };

    // 2. Off-Grid Lab (Default Light) — "Severed from the cloud": pure lab paper + concrete + safety orange
    let offgrid_lab = ThemePalette {
        id: "light",
        is_dark: false,
        is_dither: true,
        bg: rgb(0xf2, 0xf1, 0xec),
        surface: rgb(0xfa, 0xf9, 0xf6),
        surface2: rgb(0xe7, 0xe6, 0xe0),
        surface3: rgb(0xdb, 0xda, 0xd3),
        border: rgb(0xcf, 0xce, 0xc7),
        border_strong: rgb(0x8e, 0x8d, 0x86),
        text: rgb(0x11, 0x12, 0x12),
        text2: rgb(0x4e, 0x50, 0x4e),
        text3: rgb(0x7c, 0x7d, 0x79),
        accent: rgb(0xee, 0x4b, 0x1e),
        accent_soft: mix((0xfa, 0xf9, 0xf6), (0xee, 0x4b, 0x1e), 11),
        accent_text: rgb(0xc9, 0x35, 0x0e),
        on_accent: Color32::WHITE,
        rec: rgb(0xe0, 0x34, 0x1c),
        rec_soft: mix((0xfa, 0xf9, 0xf6), (0xe0, 0x34, 0x1c), 12),
        rec_text: rgb(0xc4, 0x26, 0x12),
        danger: rgb(0xc4, 0x26, 0x1c),
        danger_soft: mix((0xfa, 0xf9, 0xf6), (0xe0, 0x34, 0x1c), 12),
        ok: rgb(0x1a, 0x7f, 0x4b),
        warn: rgb(0xbd, 0x77, 0x0d),
        mic: rgb(0xc9, 0x35, 0x0e),
        mic_bg: mix((0xfa, 0xf9, 0xf6), (0xee, 0x4b, 0x1e), 12),
        computer: rgb(0x1e, 0x54, 0xb3),
        computer_bg: mix((0xfa, 0xf9, 0xf6), (0x1e, 0x54, 0xb3), 11),
        mark: mix((0xe7, 0xe6, 0xe0), (0xff, 0xc4, 0x00), 38),
    };

    // 3. Mars Expedition — Orion N5 sage-mint steel + signal orange telemetry
    let mars_ops = ThemePalette {
        id: "mars_ops",
        bg: rgb(0x13, 0x18, 0x16),
        surface: rgb(0x1a, 0x21, 0x1e),
        surface2: rgb(0x22, 0x2c, 0x28),
        surface3: rgb(0x2b, 0x38, 0x32),
        border: rgb(0x31, 0x40, 0x39),
        border_strong: rgb(0x52, 0x6b, 0x5f),
        text: rgb(0xd9, 0xec, 0xe0),
        text2: rgb(0x98, 0xb3, 0xa3),
        text3: rgb(0x64, 0x7d, 0x6f),
        accent: rgb(0xf4, 0x65, 0x35),
        accent_soft: mix((0x1a, 0x21, 0x1e), (0xf4, 0x65, 0x35), 16),
        accent_text: rgb(0xff, 0x89, 0x61),
        on_accent: rgb(0x0f, 0x13, 0x11),
        rec: rgb(0xf4, 0x55, 0x32),
        rec_soft: mix((0x1a, 0x21, 0x1e), (0xf4, 0x55, 0x32), 16),
        rec_text: rgb(0xff, 0x82, 0x64),
        ok: rgb(0x88, 0xdf, 0xb0),
        mic: rgb(0xff, 0x89, 0x61),
        mic_bg: mix((0x1a, 0x21, 0x1e), (0xf4, 0x65, 0x35), 16),
        computer: rgb(0xa8, 0xe0, 0xc2),
        computer_bg: mix((0x1a, 0x21, 0x1e), (0x88, 0xdf, 0xb0), 15),
        ..orion_carbon
    };

    // 4. Blood Ink — Obsidian ink canvas + warm bone paper + vermilion crimson stamp
    let dither_ink = ThemePalette {
        id: "dither_ink",
        bg: rgb(0x09, 0x09, 0x0b),
        surface: rgb(0x0f, 0x0f, 0x13),
        surface2: rgb(0x16, 0x16, 0x1c),
        surface3: rgb(0x20, 0x20, 0x29),
        border: rgb(0x27, 0x27, 0x31),
        border_strong: rgb(0x43, 0x43, 0x52),
        text: rgb(0xf3, 0xf1, 0xea),
        text2: rgb(0xa4, 0xa1, 0x99),
        text3: rgb(0x6e, 0x6c, 0x66),
        accent: rgb(0xe5, 0x2e, 0x45),
        accent_soft: mix((0x0f, 0x0f, 0x13), (0xe5, 0x2e, 0x45), 15),
        accent_text: rgb(0xff, 0x6b, 0x7b),
        on_accent: Color32::WHITE,
        rec: rgb(0xe5, 0x2e, 0x45),
        rec_soft: mix((0x0f, 0x0f, 0x13), (0xe5, 0x2e, 0x45), 16),
        rec_text: rgb(0xff, 0x6b, 0x7b),
        danger: rgb(0xff, 0x63, 0x70),
        danger_soft: mix((0x0f, 0x0f, 0x13), (0xe5, 0x2e, 0x45), 15),
        ok: rgb(0x4b, 0xd1, 0x8a),
        warn: rgb(0xe8, 0xb2, 0x4a),
        mic: rgb(0xff, 0x6b, 0x7b),
        mic_bg: mix((0x0f, 0x0f, 0x13), (0xe5, 0x2e, 0x45), 15),
        computer: rgb(0x79, 0xb4, 0xff),
        computer_bg: mix((0x0f, 0x0f, 0x13), (0x4a, 0x90, 0xf2), 16),
        mark: mix((0x16, 0x16, 0x1c), (0xe8, 0xb2, 0x4a), 30),
        ..orion_carbon
    };

    // 5. Risograph Paper — Warm newsprint stock + carbon ink + vermilion & indigo print inks
    let riso_paper = ThemePalette {
        id: "riso_paper",
        bg: rgb(0xed, 0xe6, 0xd8),
        surface: rgb(0xf6, 0xf1, 0xe6),
        surface2: rgb(0xe4, 0xdc, 0xcc),
        surface3: rgb(0xd9, 0xcf, 0xbc),
        border: rgb(0xc9, 0xbe, 0xaa),
        border_strong: rgb(0x91, 0x86, 0x74),
        text: rgb(0x16, 0x15, 0x13),
        text2: rgb(0x52, 0x4c, 0x43),
        text3: rgb(0x7b, 0x74, 0x67),
        accent: rgb(0xcf, 0x23, 0x38),
        accent_soft: mix((0xf6, 0xf1, 0xe6), (0xcf, 0x23, 0x38), 11),
        accent_text: rgb(0xb0, 0x19, 0x2d),
        on_accent: Color32::WHITE,
        rec: rgb(0xcf, 0x23, 0x38),
        rec_soft: mix((0xf6, 0xf1, 0xe6), (0xcf, 0x23, 0x38), 12),
        rec_text: rgb(0xb0, 0x19, 0x2d),
        danger: rgb(0xb0, 0x19, 0x2d),
        danger_soft: mix((0xf6, 0xf1, 0xe6), (0xcf, 0x23, 0x38), 12),
        ok: rgb(0x1d, 0x7a, 0x4a),
        warn: rgb(0xb5, 0x74, 0x10),
        mic: rgb(0xb0, 0x19, 0x2d),
        mic_bg: mix((0xf6, 0xf1, 0xe6), (0xcf, 0x23, 0x38), 12),
        computer: rgb(0x1f, 0x54, 0xa8),
        computer_bg: mix((0xf6, 0xf1, 0xe6), (0x1f, 0x54, 0xa8), 11),
        mark: mix((0xe4, 0xdc, 0xcc), (0xe8, 0xb2, 0x4a), 36),
        ..offgrid_lab
    };

    // 6. Acid Volt 023 — Matte anodized carbon + high-voltage acid lime #C8FF1A + cyan telemetry
    let acid_plate = ThemePalette {
        id: "acid_plate",
        bg: rgb(0x0e, 0x10, 0x0f),
        surface: rgb(0x15, 0x18, 0x16),
        surface2: rgb(0x1c, 0x20, 0x1d),
        surface3: rgb(0x25, 0x2b, 0x27),
        border: rgb(0x2b, 0x33, 0x2d),
        border_strong: rgb(0x4b, 0x59, 0x4f),
        text: rgb(0xf0, 0xf4, 0xec),
        text2: rgb(0xa2, 0xad, 0xa3),
        text3: rgb(0x6b, 0x75, 0x6c),
        accent: rgb(0xc8, 0xff, 0x1a),
        accent_soft: mix((0x15, 0x18, 0x16), (0xc8, 0xff, 0x1a), 14),
        accent_text: rgb(0xc8, 0xff, 0x1a),
        on_accent: rgb(0x0d, 0x0f, 0x0c),
        rec: rgb(0xff, 0x3b, 0x4e),
        rec_soft: mix((0x15, 0x18, 0x16), (0xff, 0x3b, 0x4e), 16),
        rec_text: rgb(0xff, 0x75, 0x82),
        danger: rgb(0xff, 0x5c, 0x6c),
        danger_soft: mix((0x15, 0x18, 0x16), (0xff, 0x3b, 0x4e), 15),
        ok: rgb(0xc8, 0xff, 0x1a),
        warn: rgb(0xf5, 0xc2, 0x42),
        mic: rgb(0xc8, 0xff, 0x1a),
        mic_bg: mix((0x15, 0x18, 0x16), (0xc8, 0xff, 0x1a), 13),
        computer: rgb(0x64, 0xe3, 0xee),
        computer_bg: mix((0x15, 0x18, 0x16), (0x64, 0xe3, 0xee), 14),
        mark: mix((0x1c, 0x20, 0x1d), (0xc8, 0xff, 0x1a), 26),
        ..orion_carbon
    };

    // 7. Concrete K.S.A.R. — Brutalist raw architectural concrete + jet black + safety orange
    let concrete = ThemePalette {
        id: "concrete",
        bg: rgb(0xd9, 0xdb, 0xd6),
        surface: rgb(0xe8, 0xea, 0xe5),
        surface2: rgb(0xce, 0xd1, 0xcb),
        surface3: rgb(0xc1, 0xc5, 0xbe),
        border: rgb(0xb3, 0xb7, 0xb0),
        border_strong: rgb(0x6e, 0x73, 0x6c),
        text: rgb(0x0f, 0x10, 0x0f),
        text2: rgb(0x41, 0x45, 0x40),
        text3: rgb(0x68, 0x6d, 0x66),
        accent: rgb(0xff, 0x50, 0x00),
        accent_soft: mix((0xe8, 0xea, 0xe5), (0xff, 0x50, 0x00), 13),
        accent_text: rgb(0xd6, 0x3e, 0x00),
        on_accent: Color32::WHITE,
        rec: rgb(0xe6, 0x32, 0x14),
        rec_soft: mix((0xe8, 0xea, 0xe5), (0xe6, 0x32, 0x14), 13),
        rec_text: rgb(0xc4, 0x24, 0x0a),
        ok: rgb(0x1b, 0x75, 0x46),
        mic: rgb(0xd6, 0x3e, 0x00),
        mic_bg: mix((0xe8, 0xea, 0xe5), (0xff, 0x50, 0x00), 13),
        computer: rgb(0x1d, 0x4e, 0x9e),
        computer_bg: mix((0xe8, 0xea, 0xe5), (0x1d, 0x4e, 0x9e), 12),
        ..offgrid_lab
    };

    // 8. Orbital Radar (keeps "midnight" ID for backward compatibility & tests)
    let midnight = ThemePalette {
        id: "midnight",
        bg: rgb(0x09, 0x0d, 0x16),
        surface: rgb(0x10, 0x16, 0x24),
        surface2: rgb(0x17, 0x20, 0x33),
        surface3: rgb(0x1f, 0x2b, 0x42),
        border: rgb(0x25, 0x33, 0x4d),
        border_strong: rgb(0x42, 0x59, 0x82),
        text: rgb(0xe6, 0xee, 0xff),
        text2: rgb(0x96, 0xa8, 0xc9),
        text3: rgb(0x61, 0x72, 0x91),
        accent: rgb(0x38, 0xbd, 0xf8),
        accent_soft: mix((0x10, 0x16, 0x24), (0x38, 0xbd, 0xf8), 16),
        accent_text: rgb(0x7d, 0xd3, 0xfc),
        on_accent: rgb(0x07, 0x10, 0x1c),
        rec: rgb(0xff, 0x4d, 0x5a),
        rec_soft: mix((0x10, 0x16, 0x24), (0xff, 0x4d, 0x5a), 16),
        rec_text: rgb(0xff, 0x85, 0x8e),
        ok: rgb(0x4a, 0xde, 0x80),
        mic: rgb(0xff, 0x8a, 0x8a),
        mic_bg: mix((0x10, 0x16, 0x24), (0xff, 0x5c, 0x6a), 15),
        computer: rgb(0x7d, 0xd3, 0xfc),
        computer_bg: mix((0x10, 0x16, 0x24), (0x38, 0xbd, 0xf8), 16),
        ..orion_carbon
    };

    // 9. 1-Bit Monochrome — Pure high-contrast hardware + amber phosphor accent
    let contrast = ThemePalette {
        id: "contrast",
        bg: Color32::BLACK,
        surface: rgb(0x07, 0x07, 0x07),
        surface2: rgb(0x11, 0x11, 0x11),
        surface3: rgb(0x1e, 0x1e, 0x1e),
        border: rgb(0x52, 0x52, 0x52),
        border_strong: Color32::WHITE,
        text: Color32::WHITE,
        text2: rgb(0xe5, 0xe5, 0xe5),
        text3: rgb(0xb8, 0xb8, 0xb8),
        accent: rgb(0xff, 0xd6, 0x0a),
        accent_soft: mix((0x07, 0x07, 0x07), (0xff, 0xd6, 0x0a), 20),
        accent_text: rgb(0xff, 0xe4, 0x5c),
        on_accent: Color32::BLACK,
        rec: rgb(0xff, 0x3b, 0x4e),
        rec_soft: mix((0x07, 0x07, 0x07), (0xff, 0x3b, 0x4e), 22),
        rec_text: rgb(0xff, 0x7a, 0x86),
        mic: rgb(0xff, 0xd6, 0x0a),
        mic_bg: mix((0x07, 0x07, 0x07), (0xff, 0xd6, 0x0a), 18),
        computer: rgb(0x7c, 0xf0, 0xff),
        computer_bg: mix((0x07, 0x07, 0x07), (0x7c, 0xf0, 0xff), 18),
        mark: mix((0x11, 0x11, 0x11), (0xff, 0xd6, 0x0a), 45),
        ..orion_carbon
    };

    match id {
        "system" => {
            if system_dark {
                ThemePalette { id: "system", ..orion_carbon }
            } else {
                ThemePalette { id: "system", ..offgrid_lab }
            }
        }
        "dark" | "sunset" => orion_carbon,
        "light" => offgrid_lab,
        "mars_ops" | "forest" => mars_ops,
        "dither_ink" | "grape" => dither_ink,
        "riso_paper" | "paper" => riso_paper,
        "acid_plate" => acid_plate,
        "concrete" => concrete,
        "midnight" | "ocean" => midnight,
        "contrast" => contrast,
        _ => orion_carbon,
    }
}

pub fn apply_to_egui(ctx: &egui::Context, p: &ThemePalette) {
    let mut visuals = if p.is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.panel_fill = p.bg;
    visuals.window_fill = p.surface;
    visuals.extreme_bg_color = p.surface2;
    visuals.faint_bg_color = p.surface2;

    let win_r = CornerRadius::same(if p.is_dither { 3 } else { 14 });
    let w_r = CornerRadius::same(p.control_radius());

    visuals.window_stroke = Stroke::new(1.0_f32, p.border_strong);
    visuals.window_corner_radius = win_r;
    visuals.window_shadow = if p.is_dither {
        egui::epaint::Shadow {
            offset: [5, 5],
            blur: 0,
            spread: 0,
            color: Color32::from_black_alpha(if p.is_dark { 185 } else { 48 }),
        }
    } else {
        egui::epaint::Shadow {
            offset: [0, 14],
            blur: 32,
            spread: 0,
            color: Color32::from_black_alpha(if p.is_dark { 120 } else { 32 }),
        }
    };
    visuals.popup_shadow = visuals.window_shadow;
    visuals.override_text_color = Some(p.text);

    visuals.widgets.noninteractive.bg_fill = p.surface;
    visuals.widgets.noninteractive.weak_bg_fill = p.surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text2);
    visuals.widgets.noninteractive.corner_radius = w_r;

    visuals.widgets.inactive.bg_fill = p.surface2;
    visuals.widgets.inactive.weak_bg_fill = p.surface2;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.inactive.corner_radius = w_r;

    visuals.widgets.hovered.bg_fill = p.surface3;
    visuals.widgets.hovered.weak_bg_fill = p.surface3;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.hovered.corner_radius = w_r;

    visuals.widgets.active.bg_fill = p.surface3;
    visuals.widgets.active.weak_bg_fill = p.surface3;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.active.corner_radius = w_r;

    visuals.widgets.open.bg_fill = p.surface3;
    visuals.widgets.open.weak_bg_fill = p.surface3;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.open.corner_radius = w_r;

    visuals.selection.bg_fill = p.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);

    let mut style = Style {
        visuals,
        ..Default::default()
    };
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.spacing.combo_height = 240.0;
    style.spacing.scroll = egui::style::ScrollStyle {
        bar_width: 6.0,
        floating: true,
        ..egui::style::ScrollStyle::thin()
    };
    ctx.set_global_style(style);
}

