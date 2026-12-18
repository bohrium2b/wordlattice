//! Small subset of Lucide icons drawn as vector strokes (24×24 viewBox).
//!
//! Geometry follows the Lucide icon set (ISC licence): round numbers, 2 px strokes
//! and 24×24 coordinates. Drawing them here keeps the web bundle free of icon fonts.

use eframe::egui::{
    Color32, CornerRadius, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui,
    Vec2,
};

use crate::theme::Palette;

#[derive(Copy, Clone, Debug)]
pub enum Icon {
    X,
    Info,
    ArrowDownToLine,
    Sun,
    Moon,
    Help,
}

struct IconDef {
    circles: &'static [(f32, f32, f32)],
    paths: &'static [&'static str],
}

fn icon_def(icon: Icon) -> IconDef {
    match icon {
        Icon::X => IconDef {
            circles: &[],
            paths: &["M18 6 6 18", "m6 6 12 12"],
        },
        Icon::Info => IconDef {
            circles: &[(12.0, 12.0, 10.0)],
            paths: &["M12 16v-4", "M12 8h.01"],
        },
        Icon::ArrowDownToLine => IconDef {
            circles: &[],
            paths: &["M12 17V3", "m6 11 6 6 6-6", "M19 21H5"],
        },
        Icon::Sun => IconDef {
            circles: &[(12.0, 12.0, 4.0)],
            paths: &[
                "M12 2v2",
                "M12 20v2",
                "m4.93 4.93 1.41 1.41",
                "m17.66 17.66 1.41 1.41",
                "M2 12h2",
                "M20 12h2",
                "m6.34 17.66-1.41 1.41",
                "m19.07 4.93-1.41 1.41",
            ],
        },
        Icon::Moon => IconDef {
            circles: &[],
            paths: &["M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"],
        },
        Icon::Help => IconDef {
            circles: &[(12.0, 12.0, 10.0)],
            paths: &["M9.09 9a3 3 0 0 1 5.83 1c0 2-3 3-3 3", "M12 17h.01"],
        },
    }
}

/// An icon-only button with the app's hover surface.
pub fn icon_button(ui: &mut Ui, p: &Palette, icon: Icon, tooltip: &str) -> Response {
    icon_button_sized(ui, p, icon, tooltip, 30.0)
}

pub fn icon_button_sized(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    tooltip: &str,
    size: f32,
) -> Response {
    icon_button_tinted(
        ui,
        icon,
        tooltip,
        size,
        IconColors {
            idle: p.muted,
            active: p.text,
            hover_fill: p.surface_strong,
            hover_border: p.border,
        },
    )
}

struct IconColors {
    idle: Color32,
    active: Color32,
    hover_fill: Color32,
    hover_border: Color32,
}

fn icon_button_tinted(
    ui: &mut Ui,
    icon: Icon,
    tooltip: &str,
    size: f32,
    colors: IconColors,
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter_at(rect);
    let corner = CornerRadius::same((size * 0.28).round().clamp(4.0, 12.0) as u8);
    if hovered {
        painter.rect_filled(rect, corner, colors.hover_fill);
        painter.rect_stroke(
            rect,
            corner,
            Stroke::new(1.0_f32, colors.hover_border),
            StrokeKind::Inside,
        );
    }
    let icon_size = (size * 0.56).max(14.0);
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(icon_size));
    paint_icon(
        &painter,
        icon,
        icon_rect,
        if hovered { colors.active } else { colors.idle },
    );
    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

/// An icon button drawn for the tinted lattice panel.
pub fn panel_icon_button(
    ui: &mut Ui,
    p: &Palette,
    icon: Icon,
    tooltip: &str,
    size: f32,
    highlight: bool,
) -> Response {
    let idle = if highlight {
        p.signal
    } else {
        p.on_panel_muted
    };
    icon_button_tinted(
        ui,
        icon,
        tooltip,
        size,
        IconColors {
            idle,
            active: p.accent,
            hover_fill: p.panel_row,
            hover_border: p.accent,
        },
    )
}

pub fn paint_icon(painter: &Painter, icon: Icon, rect: Rect, color: Color32) {
    let def = icon_def(icon);
    let scale = rect.width().min(rect.height()) / 24.0;
    let origin = rect.center() - Vec2::splat(12.0 * scale);
    let map = |x: f32, y: f32| Pos2::new(origin.x + x * scale, origin.y + y * scale);
    let stroke_width = (2.0 * scale).clamp(1.2, 2.4);
    let stroke = Stroke::new(stroke_width, color);

    for &(cx, cy, radius) in def.circles {
        let points: Vec<Pos2> = (0..=48)
            .map(|step| {
                let angle = step as f32 / 48.0 * std::f32::consts::TAU;
                map(cx + radius * angle.cos(), cy + radius * angle.sin())
            })
            .collect();
        painter.add(Shape::line(points, stroke));
    }

    for data in def.paths {
        for points in svg_path_points(data) {
            let is_dot = points.len() <= 1
                || points.iter().all(|point| {
                    (point.0 - points[0].0).abs() < 0.2 && (point.1 - points[0].1).abs() < 0.2
                });
            if is_dot {
                painter.circle_filled(map(points[0].0, points[0].1), stroke_width * 0.6, color);
            } else {
                let mapped: Vec<Pos2> = points.iter().map(|&(x, y)| map(x, y)).collect();
                painter.add(Shape::line(mapped, stroke));
            }
        }
    }
}

#[derive(Copy, Clone, Debug)]
enum Token {
    Cmd(char),
    Num(f32),
}

struct Lexer<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Lexer<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn tokens(mut self) -> Vec<Token> {
        let mut tokens = Vec::new();
        while let Some(token) = self.next() {
            tokens.push(token);
        }
        tokens
    }

    fn next(&mut self) -> Option<Token> {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b',' | b'\t' | b'\n' | b'\r')
        {
            self.pos += 1;
        }
        if self.pos >= self.bytes.len() {
            return None;
        }
        let byte = self.bytes[self.pos];
        if byte.is_ascii_alphabetic() {
            self.pos += 1;
            return Some(Token::Cmd(byte as char));
        }
        let start = self.pos;
        if matches!(byte, b'+' | b'-') {
            self.pos += 1;
        }
        let mut seen_dot = false;
        while self.pos < self.bytes.len() {
            let current = self.bytes[self.pos];
            if current.is_ascii_digit() {
                self.pos += 1;
            } else if current == b'.' && !seen_dot {
                seen_dot = true;
                self.pos += 1;
            } else {
                break;
            }
        }
        let text = std::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        text.parse::<f32>().ok().map(Token::Num)
    }
}

fn next_number(tokens: &[Token], index: &mut usize) -> f32 {
    while *index < tokens.len() {
        if let Token::Num(value) = tokens[*index] {
            *index += 1;
            return value;
        }
        *index += 1;
    }
    0.0
}

fn svg_path_points(data: &str) -> Vec<Vec<(f32, f32)>> {
    let tokens = Lexer::new(data).tokens();
    let mut subpaths = Vec::new();
    let mut current_path: Vec<(f32, f32)> = Vec::new();
    let mut current = (0.0f32, 0.0f32);
    let mut start = (0.0f32, 0.0f32);
    let mut command = ' ';
    let mut index = 0;

    while index < tokens.len() {
        if let Token::Cmd(cmd) = tokens[index] {
            command = cmd;
            index += 1;
        }
        match command {
            'M' | 'm' => {
                let x = next_number(&tokens, &mut index);
                let y = next_number(&tokens, &mut index);
                let next = if command == 'm' {
                    (current.0 + x, current.1 + y)
                } else {
                    (x, y)
                };
                if !current_path.is_empty() {
                    subpaths.push(std::mem::take(&mut current_path));
                }
                current = next;
                start = next;
                current_path.push(next);
                command = if command == 'm' { 'l' } else { 'L' };
            }
            'L' | 'l' => {
                let x = next_number(&tokens, &mut index);
                let y = next_number(&tokens, &mut index);
                current = if command == 'l' {
                    (current.0 + x, current.1 + y)
                } else {
                    (x, y)
                };
                current_path.push(current);
            }
            'H' | 'h' => {
                let x = next_number(&tokens, &mut index);
                current.0 = if command == 'h' { current.0 + x } else { x };
                current_path.push(current);
            }
            'V' | 'v' => {
                let y = next_number(&tokens, &mut index);
                current.1 = if command == 'v' { current.1 + y } else { y };
                current_path.push(current);
            }
            'A' | 'a' => {
                let rx = next_number(&tokens, &mut index);
                let ry = next_number(&tokens, &mut index);
                let rotation = next_number(&tokens, &mut index);
                let large_arc = next_number(&tokens, &mut index) != 0.0;
                let sweep = next_number(&tokens, &mut index) != 0.0;
                let x = next_number(&tokens, &mut index);
                let y = next_number(&tokens, &mut index);
                let dest = if command == 'a' {
                    (current.0 + x, current.1 + y)
                } else {
                    (x, y)
                };
                let points = arc_points(current, dest, rx, ry, rotation, large_arc, sweep);
                current_path.extend(points.into_iter().skip(1));
                current = dest;
            }
            'Z' | 'z' => {
                if !current_path.is_empty() {
                    current_path.push(start);
                    subpaths.push(std::mem::take(&mut current_path));
                }
                current = start;
                command = ' ';
            }
            _ => break,
        }
    }
    if !current_path.is_empty() {
        subpaths.push(current_path);
    }
    subpaths
}

/// Sample an SVG elliptical arc from `from` to `to` (coordinates on a 24×24 grid).
fn arc_points(
    from: (f32, f32),
    to: (f32, f32),
    rx: f32,
    ry: f32,
    rotation_deg: f32,
    large_arc: bool,
    sweep: bool,
) -> Vec<(f32, f32)> {
    let mut rx = rx.abs();
    let mut ry = ry.abs();
    if rx < f32::EPSILON || ry < f32::EPSILON {
        return vec![from, to];
    }
    let phi = rotation_deg.to_radians();
    let (sin_phi, cos_phi) = phi.sin_cos();
    let dx = (from.0 - to.0) / 2.0;
    let dy = (from.1 - to.1) / 2.0;
    let x1 = cos_phi * dx + sin_phi * dy;
    let y1 = -sin_phi * dx + cos_phi * dy;

    let lambda = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
    if lambda > 1.0 {
        let scale = lambda.sqrt();
        rx *= scale;
        ry *= scale;
    }

    let numerator = (rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1).max(0.0);
    let denominator = rx * rx * y1 * y1 + ry * ry * x1 * x1;
    let coefficient = if denominator > 0.0 {
        let sign = if large_arc == sweep { -1.0 } else { 1.0 };
        sign * (numerator / denominator).sqrt()
    } else {
        0.0
    };
    let cx1 = coefficient * rx * y1 / ry;
    let cy1 = -coefficient * ry * x1 / rx;
    let cx = cos_phi * cx1 - sin_phi * cy1 + (from.0 + to.0) / 2.0;
    let cy = sin_phi * cx1 + cos_phi * cy1 + (from.1 + to.1) / 2.0;

    let ux = (x1 - cx1) / rx;
    let uy = (y1 - cy1) / ry;
    let vx = (-x1 - cx1) / rx;
    let vy = (-y1 - cy1) / ry;
    let angle = |ax: f32, ay: f32, bx: f32, by: f32| (ax * by - ay * bx).atan2(ax * bx + ay * by);
    let theta_start = angle(1.0, 0.0, ux, uy);
    let mut delta = angle(ux, uy, vx, vy);
    if !sweep && delta > 0.0 {
        delta -= std::f32::consts::TAU;
    } else if sweep && delta < 0.0 {
        delta += std::f32::consts::TAU;
    }

    let steps = ((delta.abs() / (std::f32::consts::PI / 18.0)).ceil() as usize).max(4);
    let mut points = vec![from];
    for step in 1..=steps {
        let theta = theta_start + delta * step as f32 / steps as f32;
        let (sin_theta, cos_theta) = theta.sin_cos();
        let x = cos_phi * rx * cos_theta - sin_phi * ry * sin_theta + cx;
        let y = sin_phi * rx * cos_theta + cos_phi * ry * sin_theta + cy;
        points.push((x, y));
    }
    let last = points.len() - 1;
    points[last] = to;
    points
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lucide_paths_produce_strokes() {
        assert_eq!(svg_path_points("M18 6 6 18").len(), 1);
        assert_eq!(svg_path_points("M12 8h.01")[0].len(), 2);
        let moon = svg_path_points("M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z");
        assert_eq!(moon.len(), 1);
        assert!(moon[0].len() > 8);
        let (first, last) = (moon[0][0], moon[0][moon[0].len() - 1]);
        assert!((first.0 - last.0).abs() < 0.01 && (first.1 - last.1).abs() < 0.01);
    }
}
