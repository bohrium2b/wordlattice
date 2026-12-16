//! Visual system for Word Lattice: bundled fonts, two palettes, and egui styling.

use std::sync::Arc;

use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle, Visuals,
};

use crate::state::ThemeMode;

pub const FAMILY_MEDIUM: &str = "inter-medium";
pub const FAMILY_SEMIBOLD: &str = "inter-semibold";
pub const FAMILY_BOLD: &str = "inter-bold";
pub const FAMILY_MONO: &str = "jetbrains-mono";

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
    pub green_fill: Color32,
    pub on_green: Color32,
    pub green_soft: Color32,
    pub green_text: Color32,
    pub yellow_fill: Color32,
    pub on_yellow: Color32,
    pub yellow_soft: Color32,
    pub yellow_text: Color32,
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
            background: rgb(0xF4F0E8),
            surface: rgb(0xFFFDF9),
            surface_alt: rgb(0xF7F3EB),
            surface_strong: rgb(0xEDE7DB),
            border: rgb(0xE3DACE),
            border_strong: rgb(0xCFC4B3),
            text: rgb(0x211F1C),
            muted: rgb(0x6D655B),
            faint: rgb(0x988E81),
            accent: rgb(0x3157C4),
            accent_hover: rgb(0x2748A8),
            accent_soft: rgb(0xE8EDFA),
            on_accent: rgb(0xFFFFFF),
            green_fill: rgb(0x2E7D52),
            on_green: rgb(0xFFFFFF),
            green_soft: rgb(0xE2F2E8),
            green_text: rgb(0x1F6140),
            yellow_fill: rgb(0xE3A21D),
            on_yellow: rgb(0x2A1C00),
            yellow_soft: rgb(0xFBF0D5),
            yellow_text: rgb(0x76520A),
            gray_fill: rgb(0x7A7368),
            on_gray: rgb(0xFFFFFF),
            gray_soft: rgb(0xECE7DD),
            gray_text: rgb(0x655E55),
            danger: rgb(0xB23B2C),
            danger_soft: rgb(0xFAE8E4),
            overlay: Color32::from_black_alpha(110),
        }
    }

    pub fn dark() -> Self {
        Self {
            background: rgb(0x141412),
            surface: rgb(0x1D1D19),
            surface_alt: rgb(0x25241F),
            surface_strong: rgb(0x302E28),
            border: rgb(0x37342D),
            border_strong: rgb(0x4D483E),
            text: rgb(0xF4EFE5),
            muted: rgb(0xB3AA9C),
            faint: rgb(0x81796D),
            accent: rgb(0x9AB0FF),
            accent_hover: rgb(0xB4C3FF),
            accent_soft: rgb(0x283252),
            on_accent: rgb(0x101A36),
            green_fill: rgb(0x2F8F5B),
            on_green: rgb(0xFFFFFF),
            green_soft: rgb(0x1F3A2C),
            green_text: rgb(0x8CD9AE),
            yellow_fill: rgb(0xD99C24),
            on_yellow: rgb(0x201600),
            yellow_soft: rgb(0x3E3219),
            yellow_text: rgb(0xF5CD74),
            gray_fill: rgb(0x5C574E),
            on_gray: rgb(0xF4EFE5),
            gray_soft: rgb(0x2D2B26),
            gray_text: rgb(0xC8C0B4),
            danger: rgb(0xF08A7B),
            danger_soft: rgb(0x3A2420),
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

    let assets: [(&str, &[u8]); 6] = [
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

    let mut mono_family = vec!["jetbrains-mono".to_owned()];
    mono_family.extend(monospace_fallback);
    fonts
        .families
        .insert(FontFamily::Monospace, mono_family.clone());
    fonts.families.insert(family(FAMILY_MONO), mono_family);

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
    visuals.window_stroke = Stroke::new(1.0_f32, p.border);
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
