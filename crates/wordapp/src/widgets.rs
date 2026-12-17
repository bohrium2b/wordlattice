//! Custom-drawn controls and cards shared across screens.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Frame, Margin, Pos2, Rect, Response, RichText, Sense,
    Shape, Stroke, StrokeKind, Ui, Vec2,
};
use wordcore::wordle::Cell;

use crate::theme::{medium, semibold, Palette};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

pub fn card<R>(ui: &mut Ui, p: &Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    let margin = if ui.available_width() < 380.0 { 12 } else { 20 };
    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(18)
        .inner_margin(Margin::same(margin))
        .show(ui, add)
        .inner
}

pub fn button(ui: &mut Ui, p: &Palette, kind: ButtonKind, label: &str, enabled: bool) -> Response {
    let (fill, hover, active, fg, border, border_hover) = if !enabled {
        (
            p.surface_alt,
            p.surface_alt,
            p.surface_alt,
            p.faint,
            p.border,
            p.border,
        )
    } else {
        match kind {
            ButtonKind::Primary => (
                p.accent,
                p.accent_hover,
                p.accent_hover,
                p.on_accent,
                p.accent,
                p.accent_hover,
            ),
            ButtonKind::Secondary => (
                p.surface_alt,
                p.surface_strong,
                p.surface_strong,
                p.text,
                p.border_strong,
                p.border_strong,
            ),
            ButtonKind::Ghost => (
                Color32::TRANSPARENT,
                p.surface_alt,
                p.surface_strong,
                p.muted,
                Color32::TRANSPARENT,
                p.border,
            ),
            ButtonKind::Danger => (
                p.danger_soft,
                p.danger_soft,
                p.danger_soft,
                p.danger,
                p.danger_soft,
                p.danger,
            ),
        }
    };

    ui.scope(|ui| {
        let visuals = ui.visuals_mut();
        visuals.widgets.inactive.weak_bg_fill = fill;
        visuals.widgets.inactive.bg_fill = fill;
        visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, border);
        visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, fg);
        visuals.widgets.hovered.weak_bg_fill = hover;
        visuals.widgets.hovered.bg_fill = hover;
        visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, border_hover);
        visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, fg);
        visuals.widgets.active.weak_bg_fill = active;
        visuals.widgets.active.bg_fill = active;
        visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, border_hover);
        visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, fg);

        let button = egui::Button::new(RichText::new(label).font(medium(13.5)).color(fg))
            .min_size(Vec2::new(0.0, 34.0))
            .corner_radius(9);
        ui.add_enabled(enabled, button)
    })
    .inner
}

pub fn brand_mark(ui: &mut Ui, p: &Palette) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(12), p.accent);

    let cells = [
        (0, 0, true),
        (1, 0, false),
        (2, 0, true),
        (0, 1, false),
        (1, 1, true),
        (2, 1, false),
        (0, 2, true),
        (1, 2, true),
        (2, 2, true),
    ];
    let inner = rect.shrink(9.0);
    let gap = 3.0;
    let cell = (inner.width() - gap * 2.0) / 3.0;
    for (column, row, lit) in cells {
        let min = Pos2::new(
            inner.left() + column as f32 * (cell + gap),
            inner.top() + row as f32 * (cell + gap),
        );
        let tile = Rect::from_min_size(min, Vec2::splat(cell));
        let fill = if !lit {
            with_alpha(p.on_accent, 48)
        } else if column == 1 && row == 1 {
            p.yellow_fill
        } else {
            p.on_accent
        };
        painter.rect_filled(tile, CornerRadius::same(2), fill);
    }
    response
}

fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

fn radius(size: f32) -> CornerRadius {
    CornerRadius::same((size * 0.22).round().clamp(4.0, 14.0) as u8)
}

/// A cell in a letter's clue row. Lit cells contain the letter; dark cells contain only a dot.
/// Fixed cells are known to contain the letter from guess feedback.
pub fn clue_cell(
    ui: &mut Ui,
    p: &Palette,
    letter: char,
    allowed: bool,
    fixed: bool,
    interactive: bool,
    size: f32,
) -> Response {
    let sense = if interactive {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), sense);
    let hovered = interactive && response.hovered();
    let painter = ui.painter_at(rect);

    let (fill, stroke) = if fixed {
        (p.green_fill, Stroke::new(1.2_f32, p.green_fill))
    } else if allowed {
        let fill = if hovered {
            Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 46)
        } else {
            p.accent_soft
        };
        (fill, Stroke::new(1.6_f32, p.accent))
    } else if hovered {
        (p.surface_strong, Stroke::new(1.2_f32, p.border_strong))
    } else {
        (Color32::TRANSPARENT, Stroke::new(1.0_f32, p.border))
    };

    painter.rect(rect, radius(size), fill, stroke, StrokeKind::Inside);
    if fixed {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            letter.to_ascii_uppercase().to_string(),
            semibold(size * 0.45),
            p.on_green,
        );
    } else if allowed {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            letter.to_ascii_uppercase().to_string(),
            semibold(size * 0.45),
            p.accent,
        );
    } else {
        painter.circle_filled(rect.center(), (size * 0.045).max(1.5), p.faint);
    }

    if !interactive {
        if fixed {
            return response.on_hover_text("Fixed here by guess feedback.");
        }
        return response;
    }
    let tip = if allowed {
        "Allowed here. Click to rule this cell out."
    } else {
        "Not allowed here. Click to allow it."
    };
    response.on_hover_text(tip)
}

/// A tile in the Wordle feedback editor. Grey is the default state.
pub fn feedback_tile(ui: &mut Ui, p: &Palette, letter: char, state: Cell, size: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter_at(rect);
    let corner = radius(size);

    let (fill, text_color) = match state {
        Cell::Green => (p.green_fill, p.on_green),
        Cell::Yellow => (p.yellow_fill, p.on_yellow),
        Cell::Gray => (p.gray_fill, p.on_gray),
    };

    painter.rect(
        rect,
        corner,
        fill,
        Stroke::new(1.0_f32, fill),
        StrokeKind::Inside,
    );
    if hovered {
        painter.rect_stroke(
            rect.shrink(1.0),
            corner,
            Stroke::new(1.5_f32, p.accent),
            StrokeKind::Inside,
        );
    }

    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        letter.to_ascii_uppercase().to_string(),
        semibold(size * 0.44),
        text_color,
    );

    let mark_center = Pos2::new(rect.right() - size * 0.2, rect.top() + size * 0.2);
    let mark_color = match state {
        Cell::Green => with_alpha(p.on_green, 210),
        Cell::Yellow => with_alpha(p.on_yellow, 210),
        Cell::Gray => with_alpha(p.on_gray, 210),
    };
    match state {
        Cell::Green => {
            let r = size * 0.055;
            let stroke = Stroke::new(1.5_f32, mark_color);
            painter.line_segment(
                [
                    Pos2::new(mark_center.x - r * 1.3, mark_center.y),
                    Pos2::new(mark_center.x - r * 0.25, mark_center.y + r * 0.95),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(mark_center.x - r * 0.25, mark_center.y + r * 0.95),
                    Pos2::new(mark_center.x + r * 1.45, mark_center.y - r * 0.9),
                ],
                stroke,
            );
        }
        Cell::Yellow => {
            let r = size * 0.065;
            let points = vec![
                Pos2::new(mark_center.x, mark_center.y - r),
                Pos2::new(mark_center.x + r, mark_center.y),
                Pos2::new(mark_center.x, mark_center.y + r),
                Pos2::new(mark_center.x - r, mark_center.y),
            ];
            painter.add(Shape::convex_polygon(points, mark_color, Stroke::NONE));
        }
        Cell::Gray => {
            let r = size * 0.05;
            let stroke = Stroke::new(1.5_f32, mark_color);
            painter.line_segment(
                [
                    Pos2::new(mark_center.x - r, mark_center.y - r),
                    Pos2::new(mark_center.x + r, mark_center.y + r),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    Pos2::new(mark_center.x + r, mark_center.y - r),
                    Pos2::new(mark_center.x - r, mark_center.y + r),
                ],
                stroke,
            );
        }
    }

    let tip = match state {
        Cell::Gray => {
            "Grey: not in the word (or no copies left). Click for yellow. Right-click to pick a colour."
        }
        Cell::Yellow => {
            "Yellow: in the word, wrong cell. Click for green. Right-click to pick a colour."
        }
        Cell::Green => {
            "Green: right letter, right cell. Click for grey. Right-click to pick a colour."
        }
    };
    response.on_hover_text(tip)
}

/// A compact sequence of neutral tiles for a whole word.
pub fn mini_tiles(
    ui: &mut Ui,
    p: &Palette,
    word: &str,
    cell: f32,
    gap: f32,
    fixed_mask: u32,
    interactive: bool,
) -> Response {
    let width =
        word.chars().count() as f32 * cell + word.chars().count().saturating_sub(1) as f32 * gap;
    let sense = if interactive {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, cell), sense);
    let painter = ui.painter_at(rect.expand(8.0));

    if interactive && response.hovered() {
        painter.rect_filled(
            rect.expand2(Vec2::new(6.0, 3.0)),
            CornerRadius::same(8),
            p.surface_strong,
        );
    }

    for (index, character) in word.chars().enumerate() {
        let min = Pos2::new(rect.left() + index as f32 * (cell + gap), rect.top());
        let tile = Rect::from_min_size(min, Vec2::splat(cell));
        let highlighted = fixed_mask & (1 << index) != 0;
        let fill = if highlighted {
            p.green_soft
        } else {
            p.surface_alt
        };
        let border = if highlighted { p.green_fill } else { p.border };
        let text_color = if highlighted { p.green_text } else { p.text };
        painter.rect(
            tile,
            CornerRadius::same((cell * 0.20).round() as u8),
            fill,
            Stroke::new(1.0_f32, border),
            StrokeKind::Inside,
        );
        painter.text(
            tile.center(),
            Align2::CENTER_CENTER,
            character.to_ascii_uppercase().to_string(),
            semibold(cell * 0.46),
            text_color,
        );
    }

    response
}

/// A compact, non-interactive preview of a scored guess.
pub fn pattern_row(
    ui: &mut Ui,
    p: &Palette,
    guess: &str,
    pattern: wordcore::wordle::Pattern,
    cell: f32,
) -> Response {
    let gap = 2.0;
    let width = pattern.len() as f32 * cell + pattern.len().saturating_sub(1) as f32 * gap;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, cell), Sense::hover());
    let painter = ui.painter_at(rect.expand(4.0));

    for (index, character) in guess.chars().take(pattern.len()).enumerate() {
        let min = Pos2::new(rect.left() + index as f32 * (cell + gap), rect.top());
        let tile = Rect::from_min_size(min, Vec2::splat(cell));
        let (fill, text_color) = match pattern.get(index) {
            Cell::Green => (p.green_fill, p.on_green),
            Cell::Yellow => (p.yellow_fill, p.on_yellow),
            Cell::Gray => (p.gray_fill, p.on_gray),
        };
        painter.rect_filled(
            tile,
            CornerRadius::same((cell * 0.22).round().clamp(2.0, 7.0) as u8),
            fill,
        );
        painter.text(
            tile.center(),
            Align2::CENTER_CENTER,
            character.to_ascii_uppercase().to_string(),
            semibold(cell * 0.5),
            text_color,
        );
    }
    response
}

/// A compact bar for estimated expected guesses.
pub fn expected_guesses_bar(
    ui: &mut Ui,
    p: &Palette,
    value: f64,
    max: f64,
    width: f32,
    height: f32,
) -> Response {
    let fraction = if max > 0.0 {
        (value / max).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    let corner = CornerRadius::same((height * 0.5).round().clamp(1.0, 4.0) as u8);
    painter.rect_filled(rect, corner, p.surface_strong);
    if fraction > 0.0 {
        let color = if fraction <= 0.62 {
            p.green_fill
        } else if fraction <= 0.78 {
            p.yellow_fill
        } else {
            p.danger
        };
        let filled =
            Rect::from_min_size(rect.min, Vec2::new(rect.width() * fraction, rect.height()));
        painter.rect_filled(filled, corner, color);
    }
    response.on_hover_text(format!("{value:.2} expected guesses (scale 0–{max:.0})"))
}

pub fn progress_bar(ui: &mut Ui, p: &Palette, fraction: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 5.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let corner = CornerRadius::same(3);
    painter.rect_filled(rect, corner, p.surface_strong);
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction > 0.0 {
        let filled =
            Rect::from_min_size(rect.min, Vec2::new(rect.width() * fraction, rect.height()));
        painter.rect_filled(filled, corner, p.accent);
    }
}

pub fn fixed_mask(letter_at: impl Fn(usize) -> Option<u8>, len: usize) -> u32 {
    (0..len).fold(0u32, |mask, position| {
        if letter_at(position).is_some() {
            mask | (1 << position)
        } else {
            mask
        }
    })
}

pub fn divider(ui: &mut Ui, p: &Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0, p.border);
}
