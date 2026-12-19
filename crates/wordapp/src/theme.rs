//! Visual system for Word Lattice: bundled fonts, two palettes, and egui styling.
//!
//! Palette: cool off-white paper (#F4F4F9), white cards, a soft teal tint (#B8DBD9)
//! for the ranked next guesses panel, deep green (#04724D) for primary actions and
//! slate (#393D3F) for text. Tiles keep Wordle's green / yellow / grey meanings.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Visuals,
};

use crate::state::ThemeMode;

pub const FAMILY_MEDIUM: &str = "inter-medium";
pub const FAMILY_SEMIBOLD: &str = "inter-semibold";
pub const FAMILY_BOLD: &str = "inter-bold";
pub const FAMILY_DISPLAY: &str = "fraunces-semibold";
pub const FAMILY_DISPLAY_BOLD: &str = "fraunces-bold";
pub const FAMILY_MONO: &str = "jetbrains-mono";
pub const FAMILY_MONO_BOLD: &str = "jetbrains-mono-bold";

#[derive(Copy, Clone, Debug)]
pub struct Palette {
    pub background: Color32,
    pub surface: Color32,
    pub surface_alt: Color32,
    pub surface_strong: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub on_accent: Color32,
    pub page_grid: Color32,
    /// Soft tinted panel that carries the ranked next guesses and the answer card.
    pub panel: Color32,
    pub panel_row: Color32,
    pub panel_border: Color32,
    pub on_panel: Color32,
    pub on_panel_muted: Color32,
    pub on_panel_faint: Color32,
    pub lattice_line: Color32,
    /// Highlight colour for the best next guess on the panel.
    pub signal: Color32,
    pub on_signal: Color32,
    pub green_fill: Color32,
    pub on_green: Color32,
    pub green_soft: Color32,
    pub green_text: Color32,
    pub yellow_fill: Color32,
    pub on_yellow: Color32,
    pub yellow_soft: Color32,
    pub yellow_text: Color32,
    pub blue_fill: Color32,
    pub gray_fill: Color32,
    pub on_gray: Color32,
    pub gray_soft: Color32,
    pub gray_text: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub overlay: Color32,
}

fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

impl Palette {
    pub fn light() -> Self {
        Self {
            background: rgb(0xF4F4F9),
            surface: rgb(0xFFFFFF),
            surface_alt: rgb(0xF1F5F5),
            surface_strong: rgb(0xE3ECEC),
            border: rgb(0xDCE3E4),
            border_strong: rgb(0xBFCBCB),
            text: rgb(0x393D3F),
            muted: rgb(0x5E6668),
            faint: rgb(0x687174),
            accent: rgb(0x04724D),
            accent_hover: rgb(0x035C3E),
            accent_soft: rgb(0xD9EFE9),
            on_accent: rgb(0xFFFFFF),
            page_grid: Color32::from_rgba_unmultiplied(0x39, 0x3D, 0x3F, 12),
            panel: rgb(0xB8DBD9),
            panel_row: rgb(0xFFFFFF),
            panel_border: rgb(0x8FC4C1),
            on_panel: rgb(0x393D3F),
            on_panel_muted: rgb(0x3A5B59),
            on_panel_faint: rgb(0x3F5F5D),
            lattice_line: Color32::from_rgba_unmultiplied(0x39, 0x3D, 0x3F, 22),
            signal: rgb(0x035C3E),
            on_signal: rgb(0xFFFFFF),
            green_fill: rgb(0x1E7F53),
            on_green: rgb(0xFFFFFF),
            green_soft: rgb(0xDDF1E6),
            green_text: rgb(0x15603F),
            yellow_fill: rgb(0xE0A72B),
            on_yellow: rgb(0x2A1C00),
            yellow_soft: rgb(0xFBF0D5),
            yellow_text: rgb(0x6C4A05),
            blue_fill: rgb(0x2F6FBE),
            gray_fill: rgb(0x6F7476),
            on_gray: rgb(0xFFFFFF),
            gray_soft: rgb(0xE8EAEB),
            gray_text: rgb(0x4F5456),
            danger: rgb(0xB04E3F),
            danger_soft: rgb(0xFDF1EE),
            overlay: Color32::from_black_alpha(110),
        }
    }

    pub fn dark() -> Self {
        Self {
            background: rgb(0x2B2F31),
            surface: rgb(0x33383A),
            surface_alt: rgb(0x3B4143),
            surface_strong: rgb(0x464D4F),
            border: rgb(0x4E5658),
            border_strong: rgb(0x667072),
            text: rgb(0xF1F4F4),
            muted: rgb(0xB9C4C4),
            faint: rgb(0xA6B3B3),
            accent: rgb(0x5CC49A),
            accent_hover: rgb(0x7AD3AE),
            accent_soft: rgb(0x1F3A33),
            on_accent: rgb(0x0B2A20),
            page_grid: Color32::from_white_alpha(5),
            panel: rgb(0x1E3B37),
            panel_row: rgb(0x274743),
            panel_border: rgb(0x35615C),
            on_panel: rgb(0xF1F4F4),
            on_panel_muted: rgb(0xC3D6D4),
            on_panel_faint: rgb(0xA9C0BD),
            lattice_line: Color32::from_white_alpha(14),
            signal: rgb(0x7FD6B0),
            on_signal: rgb(0x0B2A20),
            green_fill: rgb(0x1B7F53),
            on_green: rgb(0xFFFFFF),
            green_soft: rgb(0x1C3A2C),
            green_text: rgb(0x8FDCB1),
            yellow_fill: rgb(0xE3AC33),
            on_yellow: rgb(0x201600),
            yellow_soft: rgb(0x3C3119),
            yellow_text: rgb(0xF3CC78),
            blue_fill: rgb(0x6FA8F5),
            gray_fill: rgb(0x5F686A),
            on_gray: rgb(0xF1F4F4),
            gray_soft: rgb(0x2B2634),
            gray_text: rgb(0xC9BFD6),
            danger: rgb(0xE08A7B),
            danger_soft: rgb(0x3E2A26),
            overlay: Color32::from_black_alpha(150),
        }
    }
}

pub fn palette(mode: ThemeMode) -> Palette {
    match mode {
        ThemeMode::Light => Palette::light(),
        ThemeMode::Dark => Palette::dark(),
    }
}

pub fn family(name: &'static str) -> FontFamily {
    FontFamily::Name(Arc::from(name))
}

pub fn regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, family(FAMILY_MEDIUM))
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, family(FAMILY_SEMIBOLD))
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, family(FAMILY_BOLD))
}

pub fn mono(size: f32) -> FontId {
    FontId::new(size, family(FAMILY_MONO))
}

/// Counts, ranks and tile letters: JetBrains Mono Bold.
pub fn mono_bold(size: f32) -> FontId {
    FontId::new(size, family(FAMILY_MONO_BOLD))
}

/// Section headings: Fraunces SemiBold.
pub fn display_semibold(size: f32) -> FontId {
    FontId::new(size, family(FAMILY_DISPLAY))
}

/// Wordmark: Fraunces Bold.
pub fn display(size: f32) -> FontId {
    FontId::new(size, family(FAMILY_DISPLAY_BOLD))
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let proportional_fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let monospace_fallback = fonts
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    let assets: [(&str, &[u8]); 9] = [
        (
            "fraunces-semibold",
            include_bytes!("../../../assets/fonts/Fraunces-SemiBold.ttf"),
        ),
        (
            "fraunces-bold",
            include_bytes!("../../../assets/fonts/Fraunces-Bold.ttf"),
        ),
        (
            "inter-regular",
            include_bytes!("../../../assets/fonts/Inter-Regular.ttf"),
        ),
        (
            "inter-medium",
            include_bytes!("../../../assets/fonts/Inter-Medium.ttf"),
        ),
        (
            "inter-semibold",
            include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf"),
        ),
        (
            "inter-bold",
            include_bytes!("../../../assets/fonts/Inter-Bold.ttf"),
        ),
        (
            "jetbrains-mono",
            include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf"),
        ),
        (
            "jetbrains-mono-medium",
            include_bytes!("../../../assets/fonts/JetBrainsMono-Medium.ttf"),
        ),
        (
            "jetbrains-mono-bold",
            include_bytes!("../../../assets/fonts/JetBrainsMono-Bold.ttf"),
        ),
    ];
    for (name, bytes) in assets {
        fonts
            .font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    }

    let with_fallback = |name: &str| {
        let mut family = vec![name.to_owned()];
        family.extend(proportional_fallback.iter().cloned());
        family
    };
    fonts
        .families
        .insert(FontFamily::Proportional, with_fallback("inter-regular"));
    fonts
        .families
        .insert(family(FAMILY_MEDIUM), with_fallback("inter-medium"));
    fonts
        .families
        .insert(family(FAMILY_SEMIBOLD), with_fallback("inter-semibold"));
    fonts
        .families
        .insert(family(FAMILY_BOLD), with_fallback("inter-bold"));
    fonts
        .families
        .insert(family(FAMILY_DISPLAY), with_fallback("fraunces-semibold"));
    fonts
        .families
        .insert(family(FAMILY_DISPLAY_BOLD), with_fallback("fraunces-bold"));

    let mut mono_family = vec!["jetbrains-mono".to_owned()];
    mono_family.extend(monospace_fallback.clone());
    fonts
        .families
        .insert(FontFamily::Monospace, mono_family.clone());
    fonts.families.insert(family(FAMILY_MONO), mono_family);
    let mut mono_bold_family = vec!["jetbrains-mono-bold".to_owned()];
    mono_bold_family.extend(monospace_fallback);
    fonts
        .families
        .insert(family(FAMILY_MONO_BOLD), mono_bold_family);

    ctx.set_fonts(fonts);
}

pub fn apply(ctx: &egui::Context, mode: ThemeMode) -> Palette {
    let p = palette(mode);
    let mut visuals = match mode {
        ThemeMode::Light => Visuals::light(),
        ThemeMode::Dark => Visuals::dark(),
    };

    visuals.override_text_color = Some(p.text);
    visuals.panel_fill = p.background;
    visuals.window_fill = p.surface;
    visuals.window_stroke = Stroke::new(1.0_f32, p.border_strong);
    visuals.window_corner_radius = 16.into();
    visuals.menu_corner_radius = 12.into();
    visuals.extreme_bg_color = p.surface;
    visuals.faint_bg_color = p.surface_alt;
    visuals.code_bg_color = p.surface_alt;
    visuals.selection.bg_fill = p.accent.gamma_multiply(0.35);
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);
    visuals.hyperlink_color = p.accent;
    visuals.warn_fg_color = p.yellow_text;
    visuals.error_fg_color = p.danger;

    visuals.widgets.noninteractive.bg_fill = p.surface;
    visuals.widgets.noninteractive.weak_bg_fill = p.surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.noninteractive.corner_radius = 10.into();

    visuals.widgets.inactive.bg_fill = p.surface_alt;
    visuals.widgets.inactive.weak_bg_fill = p.surface_alt;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, p.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.inactive.corner_radius = 10.into();
    visuals.widgets.inactive.expansion = 0.0;

    visuals.widgets.hovered.bg_fill = p.surface_strong;
    visuals.widgets.hovered.weak_bg_fill = p.surface_strong;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.hovered.corner_radius = 10.into();
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = p.accent_soft;
    visuals.widgets.active.weak_bg_fill = p.accent_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.active.corner_radius = 10.into();
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.bg_fill = p.surface_alt;
    visuals.widgets.open.weak_bg_fill = p.surface_alt;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, p.border_strong);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, p.text);
    visuals.widgets.open.corner_radius = 10.into();

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 7.0);
    style.spacing.interact_size = egui::vec2(32.0, 32.0);
    style.spacing.scroll.bar_width = 7.0;
    style.spacing.scroll.floating = true;
    style.text_styles = [
        (TextStyle::Small, regular(12.0)),
        (TextStyle::Body, regular(14.5)),
        (TextStyle::Button, medium(14.0)),
        (TextStyle::Heading, semibold(28.0)),
        (TextStyle::Monospace, mono(13.0)),
    ]
    .into();
    ctx.set_style(style);
    p
}
