//! Floating gamepad overlay drawn entirely with egui's painter.
//!
//! Three shapes are supported: Xbox (Series style), DualSense (light shell,
//! dark core) and DualShock 4 (dark body, top light bar). When no controller is
//! connected only a compact waiting note is painted; no placeholder controller
//! shape is shown.

use std::sync::OnceLock;

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Shape, Stroke, Vec2};

use crate::config::{self, Config};
use crate::theme;
use crate::tools_input::{GamepadBattery, GamepadModel, GamepadState};

pub const BASE_W: f32 = 520.0;
pub const BASE_H: f32 = 360.0;

const FACE_NEUTRAL: Color32 = Color32::from_rgb(0xa9, 0xb4, 0xc4);

/// How a face button (Xbox X/Y/B/A or PlayStation □/△/○/✕) is coloured.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FaceTint {
    #[default]
    Standard,
    Uncolored,
    Custom(Color32),
}

/// Visual customization read from [`Config`] and applied to the controller art.
#[derive(Clone, Debug, PartialEq)]
pub struct GamepadStyle {
    /// Opacity of the body fill, 0.0..=1.0. Controls never fade.
    pub body_opacity: f32,
    /// Horizontal / vertical stick travel multipliers, 0.0..=2.0.
    pub stick_x: f32,
    pub stick_y: f32,
    pub body: Option<Color32>,
    pub contour: Option<Color32>,
    pub bumper: Option<Color32>,
    pub trigger: Option<Color32>,
    pub stick: Option<Color32>,
    pub dpad: Option<Color32>,
    pub face_x: FaceTint,
    pub face_y: FaceTint,
    pub face_b: FaceTint,
    pub face_a: FaceTint,
}

impl Default for GamepadStyle {
    fn default() -> Self {
        Self {
            body_opacity: 1.0,
            stick_x: 1.0,
            stick_y: 1.0,
            body: None,
            contour: None,
            bumper: None,
            trigger: None,
            stick: None,
            dpad: None,
            face_x: FaceTint::Standard,
            face_y: FaceTint::Standard,
            face_b: FaceTint::Standard,
            face_a: FaceTint::Standard,
        }
    }
}

impl GamepadStyle {
    pub fn from_config(cfg: &Config) -> Self {
        Self {
            body_opacity: cfg.gamepad_overlay_body_opacity.clamp(0, 100) as f32 / 100.0,
            stick_x: cfg.gamepad_overlay_stick_x.clamp(0, 200) as f32 / 100.0,
            stick_y: cfg.gamepad_overlay_stick_y.clamp(0, 200) as f32 / 100.0,
            body: parse_swatch(&cfg.gamepad_overlay_body_color),
            contour: parse_swatch(&cfg.gamepad_overlay_contour_color),
            bumper: parse_swatch(&cfg.gamepad_overlay_bumper_color),
            trigger: parse_swatch(&cfg.gamepad_overlay_trigger_color),
            stick: parse_swatch(&cfg.gamepad_overlay_stick_color),
            dpad: parse_swatch(&cfg.gamepad_overlay_dpad_color),
            face_x: parse_face_tint(&cfg.gamepad_overlay_face_x),
            face_y: parse_face_tint(&cfg.gamepad_overlay_face_y),
            face_b: parse_face_tint(&cfg.gamepad_overlay_face_b),
            face_a: parse_face_tint(&cfg.gamepad_overlay_face_a),
        }
    }

    pub fn axis_scale(&self) -> (f32, f32) {
        (self.stick_x.clamp(0.0, 2.0), self.stick_y.clamp(0.0, 2.0))
    }
}

fn parse_swatch(value: &str) -> Option<Color32> {
    let normalized = config::normalize_hex_color(value)?;
    let (r, g, b) = config::hex_to_rgb(&normalized);
    Some(rgb(r, g, b))
}

fn parse_face_tint(value: &str) -> FaceTint {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        FaceTint::Standard
    } else if trimmed.eq_ignore_ascii_case("none") {
        FaceTint::Uncolored
    } else {
        parse_swatch(trimmed)
            .map(FaceTint::Custom)
            .unwrap_or(FaceTint::Standard)
    }
}

fn resolve_face_tint(tint: FaceTint, standard: Color32) -> Color32 {
    match tint {
        FaceTint::Standard => standard,
        FaceTint::Uncolored => FACE_NEUTRAL,
        FaceTint::Custom(color) => color,
    }
}

fn alpha_scale(alpha: u8, factor: f32) -> u8 {
    (alpha as f32 * factor.clamp(0.0, 1.0)).round() as u8
}

/// Multiplies a colour's alpha channel by `factor`, keeping its RGB intact.
fn fade(color: Color32, factor: f32) -> Color32 {
    if factor >= 0.999 {
        return color;
    }
    theme::with_alpha(color, alpha_scale(color.a(), factor))
}

/// Stick marker offset in base canvas units: ±9 at 100%, scaled per axis.
fn stick_offset(stick: (f32, f32), axis_scale: (f32, f32)) -> (f32, f32) {
    let x = stick.0.clamp(-1.0, 1.0) * 9.0 * axis_scale.0.clamp(0.0, 2.0);
    let y = -stick.1.clamp(-1.0, 1.0) * 9.0 * axis_scale.1.clamp(0.0, 2.0);
    (x, y)
}

pub fn overlay_size(scale: f32) -> Vec2 {
    Vec2::new(BASE_W * scale, BASE_H * scale)
}

fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

fn dimmed(color: Color32, waiting: bool) -> Color32 {
    if waiting {
        theme::mix(color, rgb(0x0d, 0x11, 0x17), 0.68)
    } else {
        color
    }
}

#[derive(Clone, Copy)]
enum CenterIcon {
    View,
    Menu,
    Share,
}

#[derive(Clone, Copy)]
enum PillIcon {
    Create,
    Options,
}

#[derive(Clone, Copy)]
enum PsFace {
    Triangle,
    Circle,
    Cross,
    Square,
}

struct Art<'a> {
    painter: &'a egui::Painter,
    rect: Rect,
}

impl<'a> Art<'a> {
    fn s(&self) -> f32 {
        ((self.rect.width() / BASE_W) + (self.rect.height() / BASE_H)) * 0.5
    }

    fn pt(&self, x: f32, y: f32) -> Pos2 {
        Pos2::new(
            self.rect.left() + x * self.rect.width() / BASE_W,
            self.rect.top() + y * self.rect.height() / BASE_H,
        )
    }

    fn pts(&self, list: &[(f32, f32)]) -> Vec<Pos2> {
        list.iter().map(|&(x, y)| self.pt(x, y)).collect()
    }

    /// Filled convex polygon with optional outline (width in base units).
    fn convex(&self, points: &[(f32, f32)], fill: Color32, stroke_w: f32, stroke: Color32) {
        let stroke = if stroke_w > 0.0 {
            Stroke::new(stroke_w * self.s(), stroke)
        } else {
            Stroke::NONE
        };
        self.painter
            .add(Shape::convex_polygon(self.pts(points), fill, stroke));
    }

    /// Closed polyline outline; works for concave silhouettes.
    fn outline(&self, points: &[(f32, f32)], stroke_w: f32, stroke: Color32) {
        self.painter
            .add(Shape::Path(egui::epaint::PathShape::closed_line(
                self.pts(points),
                Stroke::new(stroke_w * self.s(), stroke),
            )));
    }

    fn line(&self, points: &[(f32, f32)], stroke_w: f32, stroke: Color32) {
        self.painter.add(Shape::line(
            self.pts(points),
            Stroke::new(stroke_w * self.s(), stroke),
        ));
    }

    /// Fills an arbitrary simple polygon (concave-safe) with thin horizontal
    /// strips. Used for the smooth Xbox shell whose outline curves inward
    /// between the grips, where a single convex polygon would not fit.
    fn fill_polygon(&self, points: &[(f32, f32)], fill: Color32) {
        if points.len() < 3 || fill.a() == 0 {
            return;
        }
        let min_y = points.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
        let max_y = points.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
        let step = 1.0;
        let mut y0 = min_y;
        while y0 < max_y {
            let y1 = (y0 + step).min(max_y);
            let ym = (y0 + y1) * 0.5;
            let mut xs: Vec<f32> = Vec::new();
            for i in 0..points.len() {
                let (ax, ay) = points[i];
                let (bx, by) = points[(i + 1) % points.len()];
                if (ay <= ym && by > ym) || (by <= ym && ay > ym) {
                    let t = (ym - ay) / (by - ay);
                    xs.push(ax + t * (bx - ax));
                }
            }
            xs.sort_by(|a, b| a.total_cmp(b));
            let mut i = 0;
            while i + 1 < xs.len() {
                let left = xs[i];
                let right = xs[i + 1];
                if right - left > 0.02 {
                    let top = (y0 - 0.06).max(min_y);
                    let bottom = (y1 + 0.06).min(max_y);
                    self.convex(
                        &[(left, top), (right, top), (right, bottom), (left, bottom)],
                        fill,
                        0.0,
                        fill,
                    );
                }
                i += 2;
            }
            y0 = y1;
        }
    }

    /// Fills the union of several simple polygons as one mesh. Used while the
    /// body is translucent so overlapping primitives blend exactly once
    /// instead of darkening where they overlap.
    fn fill_union(&self, polygons: &[&[(f32, f32)]], fill: Color32) {
        if fill.a() == 0 || polygons.is_empty() {
            return;
        }
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for polygon in polygons {
            for &(_, y) in polygon.iter() {
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
        if !min_y.is_finite() || !max_y.is_finite() || max_y <= min_y {
            return;
        }
        let mut mesh = egui::epaint::Mesh::default();
        let step = 0.75;
        let mut y0 = min_y;
        while y0 < max_y {
            let y1 = (y0 + step).min(max_y);
            let ym = (y0 + y1) * 0.5;
            let mut spans: Vec<(f32, f32)> = Vec::new();
            for polygon in polygons {
                let mut xs: Vec<f32> = Vec::new();
                for i in 0..polygon.len() {
                    let (ax, ay) = polygon[i];
                    let (bx, by) = polygon[(i + 1) % polygon.len()];
                    if (ay <= ym && by > ym) || (by <= ym && ay > ym) {
                        let t = (ym - ay) / (by - ay);
                        xs.push(ax + t * (bx - ax));
                    }
                }
                xs.sort_by(|a, b| a.total_cmp(b));
                let mut i = 0;
                while i + 1 < xs.len() {
                    if xs[i + 1] - xs[i] > 0.001 {
                        spans.push((xs[i], xs[i + 1]));
                    }
                    i += 2;
                }
            }
            spans.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut merged: Vec<(f32, f32)> = Vec::with_capacity(spans.len());
            for (left, right) in spans {
                if let Some(last) = merged.last_mut() {
                    if left <= last.1 + 0.001 {
                        last.1 = last.1.max(right);
                        continue;
                    }
                }
                merged.push((left, right));
            }
            for (left, right) in merged {
                if right - left <= 0.02 {
                    continue;
                }
                let base = mesh.vertices.len() as u32;
                mesh.colored_vertex(self.pt(left, y0), fill);
                mesh.colored_vertex(self.pt(right, y0), fill);
                mesh.colored_vertex(self.pt(right, y1), fill);
                mesh.colored_vertex(self.pt(left, y1), fill);
                mesh.add_triangle(base, base + 1, base + 2);
                mesh.add_triangle(base, base + 2, base + 3);
            }
            y0 = y1;
        }
        if !mesh.indices.is_empty() {
            self.painter.add(Shape::mesh(mesh));
        }
    }

    fn rrect(
        &self,
        cx: f32,
        cy: f32,
        hw: f32,
        hh: f32,
        radius: f32,
        fill: Color32,
        stroke_w: f32,
        stroke: Color32,
    ) {
        let rect = Rect::from_min_max(self.pt(cx - hw, cy - hh), self.pt(cx + hw, cy + hh));
        let corner = CornerRadius::same((radius * self.s()).max(1.0) as u8);
        if stroke_w > 0.0 {
            self.painter.rect(
                rect,
                corner,
                fill,
                Stroke::new(stroke_w * self.s(), stroke),
                egui::StrokeKind::Inside,
            );
        } else {
            self.painter.rect_filled(rect, corner, fill);
        }
    }

    fn circle(&self, cx: f32, cy: f32, radius: f32, fill: Color32, stroke_w: f32, stroke: Color32) {
        let stroke = if stroke_w > 0.0 {
            Stroke::new(stroke_w * self.s(), stroke)
        } else {
            Stroke::NONE
        };
        self.painter
            .circle(self.pt(cx, cy), radius * self.s(), fill, stroke);
    }

    fn text(&self, x: f32, y: f32, text: &str, size: f32, color: Color32, anchor: Align2) {
        self.painter.text(
            self.pt(x, y),
            anchor,
            text,
            FontId::new(size * self.s(), theme::semibold_family()),
            color,
        );
    }

    fn trigger(
        &self,
        cx: f32,
        cy: f32,
        hw: f32,
        hh: f32,
        level: f32,
        label: &str,
        color: Color32,
        well: Color32,
        stroke: Color32,
        waiting: bool,
    ) {
        self.rrect(cx, cy, hw, hh, 10.0, well, 2.0, stroke);
        let level = if waiting { 0.0 } else { level.clamp(0.0, 1.0) };
        if level > 0.01 {
            let max_h = hh - 3.0;
            let fill_h = max_h * level;
            let center_y = cy + hh - 3.0 - fill_h;
            self.rrect(cx, center_y, hw - 3.5, fill_h, 7.0, color, 0.0, color);
        }
        let txt = if level > 0.55 {
            rgb(0x0b, 0x10, 0x16)
        } else if waiting {
            dimmed(theme::MUTED, true)
        } else {
            theme::MUTED
        };
        self.text(cx, cy, label, 8.5, txt, Align2::CENTER_CENTER);
    }

    fn bumper(
        &self,
        cx: f32,
        cy: f32,
        hw: f32,
        hh: f32,
        label: &str,
        pressed: bool,
        normal: Color32,
        active: Color32,
        stroke: Color32,
        waiting: bool,
    ) {
        let fill = if pressed && !waiting { active } else { normal };
        let border = if pressed && !waiting { active } else { stroke };
        self.rrect(cx, cy, hw, hh, 9.0, fill, 2.0, border);
        let text_color = if pressed && !waiting {
            rgb(0x0b, 0x10, 0x16)
        } else if waiting {
            dimmed(rgb(0xd5, 0xdd, 0xe8), true)
        } else {
            rgb(0xd5, 0xdd, 0xe8)
        };
        self.text(cx, cy, label, 8.5, text_color, Align2::CENTER_CENTER);
    }

    #[allow(clippy::too_many_arguments)]
    fn stick(
        &self,
        cx: f32,
        cy: f32,
        stick: (f32, f32),
        pressed: bool,
        axis_scale: (f32, f32),
        well: Color32,
        cap: Color32,
        cap_stroke: Color32,
        active: Color32,
        waiting: bool,
    ) {
        self.circle(cx, cy, 30.0, well, 2.4, cap_stroke);
        self.circle(cx, cy, 24.0, well, 1.0, theme::with_alpha(cap_stroke, 120));
        let (ox, oy) = stick_offset(stick, axis_scale);
        let fill = if pressed && !waiting {
            theme::mix(active, cap, 0.45)
        } else {
            cap
        };
        let border = if pressed && !waiting {
            active
        } else {
            cap_stroke
        };
        self.circle(cx + ox, cy + oy, 18.0, fill, 2.2, border);
        self.circle(
            cx + ox,
            cy + oy,
            8.5,
            fill,
            1.2,
            theme::with_alpha(cap_stroke, 170),
        );
        self.painter.circle_filled(
            self.pt(cx + ox, cy + oy),
            2.6 * self.s(),
            theme::with_alpha(cap_stroke, 150),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn dpad(
        &self,
        cx: f32,
        cy: f32,
        up: bool,
        down: bool,
        left: bool,
        right: bool,
        normal: Color32,
        active: Color32,
        stroke: Color32,
        waiting: bool,
    ) {
        let arm = |pressed: bool| {
            if pressed && !waiting { active } else { normal }
        };
        self.rrect(cx, cy - 11.5, 8.5, 12.0, 3.5, arm(up), 1.6, stroke);
        self.rrect(cx, cy + 11.5, 8.5, 12.0, 3.5, arm(down), 1.6, stroke);
        self.rrect(cx - 11.5, cy, 12.0, 8.5, 3.5, arm(left), 1.6, stroke);
        self.rrect(cx + 11.5, cy, 12.0, 8.5, 3.5, arm(right), 1.6, stroke);
        self.rrect(cx, cy, 8.5, 8.5, 2.5, normal, 0.0, stroke);
        let mark = if waiting {
            dimmed(rgb(0x0e, 0x12, 0x18), true)
        } else {
            rgb(0x0e, 0x12, 0x18)
        };
        self.line(&[(cx - 2.5, cy - 2.5), (cx + 2.5, cy + 2.5)], 1.6, mark);
        self.line(&[(cx + 2.5, cy - 2.5), (cx - 2.5, cy + 2.5)], 1.6, mark);
    }

    /// Xbox Series style round D-pad dish with a highlighted cross.
    #[allow(clippy::too_many_arguments)]
    fn dpad_xbox(
        &self,
        cx: f32,
        cy: f32,
        up: bool,
        down: bool,
        left: bool,
        right: bool,
        normal: Color32,
        active: Color32,
        stroke: Color32,
        well: Color32,
        waiting: bool,
    ) {
        self.circle(cx, cy, 27.0, well, 2.0, stroke);
        self.circle(cx, cy, 22.5, well, 1.0, theme::with_alpha(stroke, 115));
        let arm = |pressed: bool| {
            if pressed && !waiting { active } else { normal }
        };
        self.rrect(cx, cy - 10.5, 6.5, 9.5, 3.0, arm(up), 1.3, stroke);
        self.rrect(cx, cy + 10.5, 6.5, 9.5, 3.0, arm(down), 1.3, stroke);
        self.rrect(cx - 10.5, cy, 9.5, 6.5, 3.0, arm(left), 1.3, stroke);
        self.rrect(cx + 10.5, cy, 9.5, 6.5, 3.0, arm(right), 1.3, stroke);
        self.rrect(cx, cy, 7.2, 7.2, 2.6, normal, 1.2, stroke);
        if waiting {
            return;
        }
        // Subtle directional notches make the four arms readable.
        let notch = rgb(0x16, 0x1b, 0x23);
        self.line(&[(cx, cy - 5.0), (cx, cy - 2.6)], 1.2, notch);
        self.line(&[(cx, cy + 5.0), (cx, cy + 2.6)], 1.2, notch);
        self.line(&[(cx - 5.0, cy), (cx - 2.6, cy)], 1.2, notch);
        self.line(&[(cx + 5.0, cy), (cx + 2.6, cy)], 1.2, notch);
    }

    #[allow(clippy::too_many_arguments)]
    fn center_button(
        &self,
        cx: f32,
        cy: f32,
        radius: f32,
        pressed: bool,
        icon: CenterIcon,
        active: Color32,
        normal: Color32,
        stroke: Color32,
        icon_color: Color32,
        waiting: bool,
    ) {
        let lit = pressed && !waiting;
        let fill = if lit { active } else { normal };
        let border = if lit { active } else { stroke };
        self.circle(cx, cy, radius, fill, 1.8, border);
        let ink = if lit {
            rgb(0x0b, 0x10, 0x16)
        } else if waiting {
            dimmed(icon_color, true)
        } else {
            icon_color
        };
        match icon {
            CenterIcon::View => {
                self.rrect(
                    cx - 2.2,
                    cy - 2.2,
                    3.6,
                    2.6,
                    1.0,
                    Color32::TRANSPARENT,
                    1.3,
                    ink,
                );
                self.rrect(
                    cx + 2.2,
                    cy + 2.2,
                    3.6,
                    2.6,
                    1.0,
                    Color32::TRANSPARENT,
                    1.3,
                    ink,
                );
            }
            CenterIcon::Menu => {
                for dy in [-2.8, 0.0, 2.8] {
                    self.line(&[(cx - 4.2, cy + dy), (cx + 4.2, cy + dy)], 1.5, ink);
                }
            }
            CenterIcon::Share => {
                // Reference Xbox Share glyph: tray with an arrow pointing up.
                self.line(
                    &[
                        (cx - 4.2, cy + 0.4),
                        (cx - 4.2, cy + 3.6),
                        (cx + 4.2, cy + 3.6),
                        (cx + 4.2, cy + 0.4),
                    ],
                    1.4,
                    ink,
                );
                self.line(&[(cx, cy + 1.8), (cx, cy - 4.0)], 1.5, ink);
                self.line(
                    &[(cx - 2.9, cy - 1.1), (cx, cy - 4.0), (cx + 2.9, cy - 1.1)],
                    1.5,
                    ink,
                );
            }
        }
    }

    fn xbox_face(
        &self,
        cx: f32,
        cy: f32,
        radius: f32,
        letter: &str,
        pressed: bool,
        color: Color32,
        waiting: bool,
    ) {
        let color = dimmed(color, waiting);
        let normal_fill = dimmed(rgb(0x1a, 0x1f, 0x27), waiting);
        let lit = pressed && !waiting;
        if lit {
            self.painter.circle_filled(
                self.pt(cx, cy),
                (radius + 6.0) * self.s(),
                theme::with_alpha(color, 55),
            );
        }
        let fill = if lit { color } else { normal_fill };
        let border = if lit {
            theme::mix(color, Color32::WHITE, 0.35)
        } else {
            theme::with_alpha(color, 210)
        };
        self.circle(cx, cy, radius, fill, 2.0, border);
        let ink = if lit { rgb(0x0b, 0x10, 0x16) } else { color };
        self.text(cx, cy - 0.3, letter, 14.0, ink, Align2::CENTER_CENTER);
    }

    #[allow(clippy::too_many_arguments)]
    fn ps_face(
        &self,
        cx: f32,
        cy: f32,
        radius: f32,
        kind: PsFace,
        pressed: bool,
        color: Color32,
        tinted_border: bool,
        waiting: bool,
    ) {
        let color = dimmed(color, waiting);
        let normal_fill = dimmed(rgb(0x17, 0x1b, 0x22), waiting);
        let lit = pressed && !waiting;
        if lit {
            self.painter.circle_filled(
                self.pt(cx, cy),
                (radius + 6.0) * self.s(),
                theme::with_alpha(color, 55),
            );
        }
        let fill = if lit { color } else { normal_fill };
        let border = if lit {
            theme::mix(color, Color32::WHITE, 0.35)
        } else if tinted_border {
            theme::with_alpha(color, 210)
        } else {
            dimmed(rgb(0x4c, 0x56, 0x64), waiting)
        };
        self.circle(cx, cy, radius, fill, 1.8, border);
        let ink = if lit { rgb(0x0b, 0x10, 0x16) } else { color };
        match kind {
            PsFace::Cross => {
                self.line(&[(cx - 5.2, cy - 5.2), (cx + 5.2, cy + 5.2)], 2.3, ink);
                self.line(&[(cx + 5.2, cy - 5.2), (cx - 5.2, cy + 5.2)], 2.3, ink);
            }
            PsFace::Circle => {
                self.circle(cx, cy, 5.4, Color32::TRANSPARENT, 2.1, ink);
            }
            PsFace::Square => {
                self.rrect(cx, cy, 5.0, 5.0, 1.0, Color32::TRANSPARENT, 2.1, ink);
            }
            PsFace::Triangle => {
                self.outline(
                    &[(cx, cy - 6.0), (cx + 6.2, cy + 4.6), (cx - 6.2, cy + 4.6)],
                    2.1,
                    ink,
                );
            }
        }
    }

    fn pill_icon(
        &self,
        cx: f32,
        cy: f32,
        hw: f32,
        hh: f32,
        icon: PillIcon,
        pressed: bool,
        active: Color32,
        normal: Color32,
        icon_color: Color32,
        waiting: bool,
    ) {
        let lit = pressed && !waiting;
        let fill = if lit { active } else { normal };
        self.rrect(
            cx,
            cy,
            hw,
            hh,
            hh,
            fill,
            1.4,
            theme::with_alpha(normal, 230),
        );
        let ink = if lit {
            rgb(0x0b, 0x10, 0x16)
        } else {
            dimmed(icon_color, waiting)
        };
        match icon {
            PillIcon::Create => {
                self.circle(cx, cy, 1.9, ink, 0.0, ink);
            }
            PillIcon::Options => {
                for dy in [-2.2, 0.0, 2.2] {
                    self.line(&[(cx - 4.0, cy + dy), (cx + 4.0, cy + dy)], 1.3, ink);
                }
            }
        }
    }

    fn ps_button(
        &self,
        cx: f32,
        cy: f32,
        radius: f32,
        pressed: bool,
        active: Color32,
        normal: Color32,
        stroke: Color32,
        waiting: bool,
    ) {
        let lit = pressed && !waiting;
        let fill = if lit { active } else { normal };
        let border = if lit { active } else { stroke };
        self.circle(cx, cy, radius, fill, 1.6, border);
        let ink = if lit {
            rgb(0x0b, 0x10, 0x16)
        } else {
            dimmed(rgb(0xb8, 0xc4, 0xd4), waiting)
        };
        self.text(cx, cy - 0.2, "PS", 6.8, ink, Align2::CENTER_CENTER);
    }

    fn mute_button(
        &self,
        cx: f32,
        cy: f32,
        pressed: bool,
        active: Color32,
        normal: Color32,
        stroke: Color32,
        waiting: bool,
    ) {
        let lit = pressed && !waiting;
        let fill = if lit { active } else { normal };
        self.rrect(cx, cy, 13.0, 5.5, 4.0, fill, 1.2, stroke);
        let ink = if lit {
            rgb(0x0b, 0x10, 0x16)
        } else {
            dimmed(rgb(0xb8, 0xc4, 0xd4), waiting)
        };
        self.rrect(cx, cy - 0.8, 2.0, 2.8, 1.8, ink, 0.0, ink);
        self.line(&[(cx, cy + 2.0), (cx, cy + 3.6)], 1.1, ink);
        self.line(&[(cx - 2.2, cy + 3.8), (cx + 2.2, cy + 3.8)], 1.1, ink);
    }
}

pub fn paint(
    painter: &egui::Painter,
    rect: Rect,
    model: GamepadModel,
    state: Option<&GamepadState>,
    russian: bool,
    opacity: f32,
    style: &GamepadStyle,
) {
    let art = Art { painter, rect };
    let opacity = opacity.clamp(0.0, 1.0);
    let Some(state) = state else {
        paint_waiting(&art, russian, opacity);
        return;
    };
    let radius = CornerRadius::same((12.0 * art.s()).clamp(4.0, 32.0) as u8);
    let panel_alpha = (232.0 * opacity).round() as u8;
    if panel_alpha > 0 {
        painter.rect_filled(
            rect,
            radius,
            Color32::from_rgba_unmultiplied(0x0c, 0x11, 0x17, panel_alpha),
        );
        let border_alpha = (190.0 * opacity).round() as u8;
        if border_alpha > 0 {
            painter.rect_stroke(
                rect,
                radius,
                Stroke::new(1.0, theme::with_alpha(theme::BORDER, border_alpha)),
                egui::StrokeKind::Inside,
            );
        }
    }
    match model {
        GamepadModel::Xbox => paint_xbox(&art, Some(state), false, style),
        GamepadModel::DualSense | GamepadModel::DualSenseEdge => {
            paint_playstation(&art, false, Some(state), false, style)
        }
        GamepadModel::DualShock4 => paint_playstation(&art, true, Some(state), false, style),
    }
}

/// No controller is connected: draw only a compact waiting pill instead of a
/// placeholder controller shape. Its background and border follow the overlay
/// background opacity; the dot and label remain visible at 0%.
fn paint_waiting(art: &Art, russian: bool, opacity: f32) {
    let label = if russian {
        "Ожидание контроллера…"
    } else {
        "Waiting for controller…"
    };
    let chars = label.chars().count() as f32;
    let hw = chars * 3.0 + 24.0;
    let cx = BASE_W * 0.5;
    let cy = BASE_H * 0.5;
    let hh = 19.0;
    let panel_alpha = (232.0 * opacity).round() as u8;
    if panel_alpha > 0 {
        art.rrect(
            cx,
            cy,
            hw,
            hh,
            hh,
            Color32::from_rgba_unmultiplied(0x0c, 0x11, 0x17, panel_alpha),
            0.0,
            Color32::TRANSPARENT,
        );
        let border_alpha = (190.0 * opacity).round() as u8;
        if border_alpha > 0 {
            art.rrect(
                cx,
                cy,
                hw,
                hh,
                hh,
                Color32::TRANSPARENT,
                1.0,
                theme::with_alpha(theme::BORDER, border_alpha),
            );
        }
    }
    let left = cx - hw;
    art.circle(left + 19.0, cy, 4.2, theme::accent(), 0.0, theme::accent());
    art.text(
        left + 33.0,
        cy - 0.3,
        label,
        10.5,
        theme::TEXT,
        Align2::LEFT_CENTER,
    );
}

fn cubic_point(
    p0: (f32, f32),
    p1: (f32, f32),
    p2: (f32, f32),
    p3: (f32, f32),
    t: f32,
) -> (f32, f32) {
    let u = 1.0 - t;
    let a = u * u * u;
    let b = 3.0 * u * u * t;
    let c = 3.0 * u * t * t;
    let d = t * t * t;
    (
        a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0,
        a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1,
    )
}

/// Smooth Xbox Series controller silhouette modelled on the reference:
/// wide rounded shoulders, two long grips and a raised centre arch between
/// them. Right half runs top-centre to bottom-centre; the left half mirrors it.
fn xbox_silhouette() -> &'static [(f32, f32)] {
    static SHAPE: OnceLock<Vec<(f32, f32)>> = OnceLock::new();
    SHAPE.get_or_init(|| {
        let segments: [((f32, f32), (f32, f32), (f32, f32), (f32, f32)); 8] = [
            ((260.0, 56.0), (292.0, 54.2), (322.0, 54.8), (350.0, 60.0)),
            ((350.0, 60.0), (377.0, 64.5), (398.0, 73.0), (410.0, 88.0)),
            (
                (410.0, 88.0),
                (424.0, 110.0),
                (438.0, 134.0),
                (445.0, 162.0),
            ),
            (
                (445.0, 162.0),
                (449.5, 190.0),
                (455.0, 220.0),
                (454.0, 250.0),
            ),
            (
                (454.0, 250.0),
                (453.0, 280.0),
                (444.0, 308.0),
                (427.0, 322.0),
            ),
            (
                (427.0, 322.0),
                (420.0, 328.0),
                (409.0, 329.0),
                (399.0, 322.0),
            ),
            (
                (399.0, 322.0),
                (383.0, 308.0),
                (364.0, 283.0),
                (348.0, 261.0),
            ),
            (
                (348.0, 261.0),
                (326.0, 251.0),
                (296.0, 247.0),
                (260.0, 247.0),
            ),
        ];
        let steps = 12usize;
        let mut right = Vec::with_capacity(segments.len() * steps + 1);
        for (segment_index, (p0, p1, p2, p3)) in segments.iter().enumerate() {
            for step in 0..=steps {
                if segment_index > 0 && step == 0 {
                    continue;
                }
                let t = step as f32 / steps as f32;
                right.push(cubic_point(*p0, *p1, *p2, *p3, t));
            }
        }
        let mut outline = Vec::with_capacity(right.len() * 2 - 2);
        outline.extend_from_slice(&right);
        for &(x, y) in right[1..right.len() - 1].iter().rev() {
            outline.push((520.0 - x, y));
        }
        outline
    })
}

const PS_SILHOUETTE: &[(f32, f32)] = &[
    (92.0, 134.0),
    (102.0, 104.0),
    (132.0, 88.0),
    (176.0, 80.0),
    (260.0, 78.0),
    (344.0, 80.0),
    (388.0, 88.0),
    (418.0, 104.0),
    (428.0, 134.0),
    (448.0, 168.0),
    (456.0, 218.0),
    (446.0, 272.0),
    (424.0, 312.0),
    (392.0, 327.0),
    (358.0, 320.0),
    (326.0, 292.0),
    (298.0, 256.0),
    (276.0, 243.0),
    (260.0, 241.0),
    (244.0, 243.0),
    (222.0, 256.0),
    (194.0, 292.0),
    (162.0, 320.0),
    (128.0, 327.0),
    (96.0, 312.0),
    (74.0, 272.0),
    (64.0, 218.0),
    (72.0, 168.0),
];

/// Rounded rectangle outline (clockwise, 10 segments per corner) used when
/// filling translucent parts as one merged mesh.
fn rounded_rect_points(cx: f32, cy: f32, hw: f32, hh: f32, radius: f32) -> Vec<(f32, f32)> {
    let r = radius.clamp(0.0, hw.min(hh));
    let steps = 10usize;
    let corners = [
        (cx + hw - r, cy - hh + r, -std::f32::consts::FRAC_PI_2),
        (cx + hw - r, cy + hh - r, 0.0),
        (cx - hw + r, cy + hh - r, std::f32::consts::FRAC_PI_2),
        (cx - hw + r, cy - hh + r, std::f32::consts::PI),
    ];
    let mut points = Vec::with_capacity(corners.len() * (steps + 1));
    for (ox, oy, start) in corners {
        for step in 0..=steps {
            let angle = start + std::f32::consts::FRAC_PI_2 * (step as f32 / steps as f32);
            points.push((ox + r * angle.cos(), oy + r * angle.sin()));
        }
    }
    points
}

const PS_GRIP_LEFT: &[(f32, f32)] = &[
    (88.0, 146.0),
    (200.0, 168.0),
    (150.0, 270.0),
    (126.0, 322.0),
    (94.0, 306.0),
    (72.0, 258.0),
    (64.0, 196.0),
];
const PS_GRIP_RIGHT: &[(f32, f32)] = &[
    (432.0, 146.0),
    (450.0, 196.0),
    (442.0, 258.0),
    (420.0, 306.0),
    (388.0, 322.0),
    (364.0, 270.0),
    (320.0, 168.0),
];

/// PlayStation body fills the stock shell with. Kept as separate convex
/// pieces for the opaque path; merged when drawn translucent.
fn ps_shell_parts() -> [Vec<(f32, f32)>; 4] {
    [
        rounded_rect_points(260.0, 142.0, 168.0, 58.0, 46.0),
        rounded_rect_points(260.0, 186.0, 124.0, 48.0, 40.0),
        PS_GRIP_LEFT.to_vec(),
        PS_GRIP_RIGHT.to_vec(),
    ]
}

fn paint_body_shell(
    art: &Art,
    silhouette: &[(f32, f32)],
    body: Color32,
    opacity: f32,
    stroke: Color32,
    stroke_w: f32,
) {
    if opacity >= 0.999 {
        art.rrect(260.0, 142.0, 168.0, 58.0, 46.0, body, 0.0, stroke);
        art.rrect(260.0, 186.0, 124.0, 48.0, 40.0, body, 0.0, stroke);
        art.convex(PS_GRIP_LEFT, body, 0.0, stroke);
        art.convex(PS_GRIP_RIGHT, body, 0.0, stroke);
    } else if opacity > 0.0 {
        let parts = ps_shell_parts();
        let polygons: [&[(f32, f32)]; 4] = [&parts[0], &parts[1], &parts[2], &parts[3]];
        art.fill_union(&polygons, fade(body, opacity));
    }
    // The contour is always drawn fully opaque.
    art.outline(silhouette, stroke_w, stroke);
}

/// Charge colour: 100-40% green, below 40% down to 11% yellow (covers the
/// 30-10% warning zone), 10-0% red.
fn battery_color(percent: u8) -> Color32 {
    let percent = percent.min(100);
    if percent >= 40 {
        rgb(0x5e, 0xd1, 0x8b)
    } else if percent > 10 {
        rgb(0xf2, 0xc8, 0x4b)
    } else {
        rgb(0xf0, 0x67, 0x77)
    }
}

/// Battery / USB indicator placed between the D-pad and the right stick.
fn paint_battery(art: &Art, battery: GamepadBattery) {
    let cx = 264.5;
    let cy = 203.0;
    let well = rgb(0x10, 0x14, 0x1a);
    match battery {
        GamepadBattery::Wired => {
            let green = rgb(0x5e, 0xd1, 0x8b);
            art.rrect(cx, cy, 20.0, 9.5, 4.5, green, 0.0, green);
            art.text(
                cx,
                cy - 0.2,
                "USB",
                9.5,
                rgb(0x07, 0x14, 0x0d),
                Align2::CENTER_CENTER,
            );
        }
        GamepadBattery::Percent(percent) => {
            let percent = percent.min(100);
            let color = battery_color(percent);
            let body_cx = cx - 15.0;
            let body_hw = 13.0;
            let body_hh = 9.0;
            art.rrect(body_cx, cy, body_hw, body_hh, 3.5, well, 1.5, color);
            art.rrect(
                body_cx + body_hw + 1.8,
                cy,
                1.8,
                4.2,
                1.2,
                color,
                0.0,
                color,
            );
            let fill_max = (body_hw - 2.5) * 2.0;
            let fill_w = fill_max * percent as f32 / 100.0;
            if fill_w > 0.0 {
                let left = body_cx - body_hw + 2.5;
                art.rrect(
                    left + fill_w * 0.5,
                    cy,
                    fill_w * 0.5,
                    body_hh - 2.5,
                    2.0,
                    color,
                    0.0,
                    color,
                );
            }
            art.text(
                cx + 6.5,
                cy - 0.2,
                &format!("{percent}%"),
                10.0,
                color,
                Align2::LEFT_CENTER,
            );
        }
        GamepadBattery::Unknown => {
            let muted = rgb(0x7c, 0x87, 0x97);
            let body_cx = cx - 15.0;
            art.rrect(body_cx, cy, 13.0, 9.0, 3.5, well, 1.4, muted);
            art.rrect(body_cx + 14.8, cy, 1.8, 4.2, 1.2, muted, 0.0, muted);
            art.text(cx + 6.5, cy - 0.2, "?", 10.0, muted, Align2::LEFT_CENTER);
        }
    }
}

fn paint_xbox(art: &Art, state: Option<&GamepadState>, waiting: bool, style: &GamepadStyle) {
    let st = state.copied().unwrap_or_default();
    let opacity = style.body_opacity.clamp(0.0, 1.0);
    let axis_scale = style.axis_scale();
    let body_base = style.body.unwrap_or(rgb(0x2b, 0x31, 0x3a));
    let body_hi_base = if style.body.is_some() {
        theme::mix(body_base, Color32::WHITE, 0.14)
    } else {
        rgb(0x3d, 0x45, 0x51)
    };
    let body = fade(dimmed(body_base, waiting), opacity);
    let body_hi = dimmed(body_hi_base, waiting);
    let body_stroke = dimmed(rgb(0x07, 0x0a, 0x0e), waiting);
    let contour = dimmed(style.contour.unwrap_or(rgb(0x07, 0x0a, 0x0e)), waiting);
    let well = dimmed(rgb(0x14, 0x18, 0x1f), waiting);
    let trim = dimmed(rgb(0x5c, 0x66, 0x75), waiting);
    let (cap_base, cap_stroke_base) = match style.stick {
        Some(color) => (color, theme::mix(color, Color32::WHITE, 0.35)),
        None => (rgb(0x35, 0x3c, 0x47), rgb(0x5c, 0x66, 0x75)),
    };
    let cap = dimmed(cap_base, waiting);
    let cap_stroke = dimmed(cap_stroke_base, waiting);
    let (dpad_base, dpad_stroke_base) = match style.dpad {
        Some(color) => (color, theme::mix(color, Color32::WHITE, 0.28)),
        None => (rgb(0x3b, 0x42, 0x4e), rgb(0x5c, 0x66, 0x75)),
    };
    let dpad = dimmed(dpad_base, waiting);
    let dpad_stroke = dimmed(dpad_stroke_base, waiting);
    let bumper = dimmed(style.bumper.unwrap_or(rgb(0x45, 0x4e, 0x5b)), waiting);
    let accent = dimmed(theme::accent(), waiting);
    let trigger_col = dimmed(style.trigger.unwrap_or(rgb(0x5e, 0xd1, 0x8b)), waiting);
    let icon_col = dimmed(rgb(0xa9, 0xb4, 0xc4), waiting);

    // LT / RT triggers sit behind the shoulders (reference: side trigger wings).
    art.trigger(
        82.0,
        102.0,
        25.0,
        19.0,
        st.left_trigger,
        "LT",
        trigger_col,
        well,
        body_stroke,
        waiting,
    );
    art.trigger(
        438.0,
        102.0,
        25.0,
        19.0,
        st.right_trigger,
        "RT",
        trigger_col,
        well,
        body_stroke,
        waiting,
    );

    // Smooth Xbox Series shell per the reference: rounded shoulders, long
    // grips, centre arch. Filled by scanline strips, outlined with the sampled
    // contour. Only the shell fill/highlight follow the body opacity; controls
    // stay fully visible.
    let outline = xbox_silhouette();
    if opacity >= 0.999 {
        art.fill_polygon(outline, body);
    } else if opacity > 0.0 {
        art.fill_union(&[outline], body);
    }
    art.outline(outline, 3.0, contour);
    if opacity > 0.0 {
        art.line(
            &[
                (172.0, 64.0),
                (212.0, 59.0),
                (260.0, 57.2),
                (308.0, 59.0),
                (348.0, 64.0),
            ],
            1.8,
            theme::with_alpha(body_hi, alpha_scale(140, opacity)),
        );
    }

    // LB / RB shoulders on the top edge.
    art.bumper(
        184.0,
        67.0,
        27.0,
        9.0,
        "LB",
        st.l1,
        bumper,
        accent,
        body_stroke,
        waiting,
    );
    art.bumper(
        336.0,
        67.0,
        27.0,
        9.0,
        "RB",
        st.r1,
        bumper,
        accent,
        body_stroke,
        waiting,
    );

    // Left stick upper-left, right stick lower-right.
    art.stick(
        160.0,
        142.0,
        st.left_stick,
        st.l3,
        axis_scale,
        well,
        cap,
        cap_stroke,
        accent,
        waiting,
    );
    art.stick(
        336.0,
        198.0,
        st.right_stick,
        st.r3,
        axis_scale,
        well,
        cap,
        cap_stroke,
        accent,
        waiting,
    );

    // Round D-pad dish lower-left, as on the reference.
    art.dpad_xbox(
        196.0,
        207.0,
        st.dpad_up,
        st.dpad_down,
        st.dpad_left,
        st.dpad_right,
        dpad,
        accent,
        dpad_stroke,
        well,
        waiting,
    );

    // Guide button with the Xbox X logo (XInput never reports Guide/Share, so
    // these stay unlit for Xbox controllers).
    let guide_fill = if st.guide && !waiting {
        accent
    } else {
        dimmed(rgb(0x12, 0x16, 0x1c), waiting)
    };
    art.circle(260.0, 106.0, 17.0, guide_fill, 2.2, trim);
    let logo_col = if st.guide && !waiting {
        rgb(0x0b, 0x10, 0x16)
    } else {
        icon_col
    };
    art.line(&[(252.5, 98.5), (267.5, 113.5)], 2.8, logo_col);
    art.line(&[(267.5, 98.5), (252.5, 113.5)], 2.8, logo_col);

    let center_normal = dimmed(rgb(0x1b, 0x20, 0x28), waiting);
    art.center_button(
        226.0,
        146.0,
        8.5,
        st.select,
        CenterIcon::View,
        accent,
        center_normal,
        trim,
        icon_col,
        waiting,
    );
    art.center_button(
        294.0,
        146.0,
        8.5,
        st.start,
        CenterIcon::Menu,
        accent,
        center_normal,
        trim,
        icon_col,
        waiting,
    );
    art.center_button(
        260.0,
        159.0,
        8.0,
        st.share,
        CenterIcon::Share,
        accent,
        center_normal,
        trim,
        icon_col,
        waiting,
    );

    // Face buttons: Y north, X west, B east, A south (reference layout).
    art.xbox_face(
        378.0,
        104.0,
        13.5,
        "Y",
        st.north,
        resolve_face_tint(style.face_y, rgb(0xf2, 0xc8, 0x4b)),
        waiting,
    );
    art.xbox_face(
        378.0,
        156.0,
        13.5,
        "A",
        st.south,
        resolve_face_tint(style.face_a, rgb(0x66, 0xc9, 0x6f)),
        waiting,
    );
    art.xbox_face(
        352.0,
        130.0,
        13.5,
        "X",
        st.west,
        resolve_face_tint(style.face_x, rgb(0x66, 0xa9, 0xff)),
        waiting,
    );
    art.xbox_face(
        404.0,
        130.0,
        13.5,
        "B",
        st.east,
        resolve_face_tint(style.face_b, rgb(0xf0, 0x67, 0x77)),
        waiting,
    );

    paint_battery(art, st.battery);
}

fn paint_playstation(
    art: &Art,
    ds4: bool,
    state: Option<&GamepadState>,
    waiting: bool,
    style: &GamepadStyle,
) {
    let st = state.copied().unwrap_or_default();
    let opacity = style.body_opacity.clamp(0.0, 1.0);
    let axis_scale = style.axis_scale();
    let accent = dimmed(theme::accent(), waiting);
    let blue = dimmed(rgb(0x63, 0xb5, 0xff), waiting);
    let trigger_col = dimmed(style.trigger.unwrap_or(rgb(0x5e, 0xb6, 0xff)), waiting);
    // Position mapping shared with Xbox: north Y/△, west X/□, east B/○, south A/✕.
    let face_triangle = resolve_face_tint(style.face_y, rgb(0x45, 0xd6, 0xc8));
    let face_circle = resolve_face_tint(style.face_b, rgb(0xf0, 0x67, 0x77));
    let face_cross = resolve_face_tint(style.face_a, rgb(0x66, 0xa9, 0xff));
    let face_square = resolve_face_tint(style.face_x, rgb(0xec, 0x8b, 0xd8));
    let face_y_tinted = !matches!(style.face_y, FaceTint::Standard);
    let face_b_tinted = !matches!(style.face_b, FaceTint::Standard);
    let face_a_tinted = !matches!(style.face_a, FaceTint::Standard);
    let face_x_tinted = !matches!(style.face_x, FaceTint::Standard);

    if !ds4 {
        // ---- DualSense: light shell with dark core ----
        let shell_base = style.body.unwrap_or(rgb(0xe2, 0xe7, 0xee));
        let shell_hi_base = if style.body.is_some() {
            theme::mix(shell_base, Color32::WHITE, 0.62)
        } else {
            rgb(0xf5, 0xf7, 0xfa)
        };
        let shell = dimmed(shell_base, waiting);
        let shell_hi = dimmed(shell_hi_base, waiting);
        let shell_stroke = dimmed(rgb(0x38, 0x3f, 0x4a), waiting);
        let contour = dimmed(style.contour.unwrap_or(rgb(0x38, 0x3f, 0x4a)), waiting);
        let (core_base, core_hi_base) = if let Some(body) = style.body {
            let core = theme::mix(body, rgb(0x0b, 0x0e, 0x13), 0.74);
            (core, theme::mix(core, Color32::WHITE, 0.12))
        } else {
            (rgb(0x18, 0x1c, 0x23), rgb(0x2a, 0x31, 0x3c))
        };
        let core = dimmed(core_base, waiting);
        let core_hi = dimmed(core_hi_base, waiting);
        let core_stroke = dimmed(rgb(0x47, 0x51, 0x60), waiting);
        let core_outline = dimmed(rgb(0x0b, 0x0e, 0x13), waiting);
        let (cap_base, cap_stroke_base) = match style.stick {
            Some(color) => (color, theme::mix(color, Color32::WHITE, 0.35)),
            None => (rgb(0x2c, 0x32, 0x3c), rgb(0x55, 0x60, 0x70)),
        };
        let cap = dimmed(cap_base, waiting);
        let cap_stroke = dimmed(cap_stroke_base, waiting);
        let (dpad_base, dpad_stroke_base) = match style.dpad {
            Some(color) => (color, theme::mix(color, Color32::WHITE, 0.28)),
            None => (rgb(0x34, 0x3b, 0x46), rgb(0x55, 0x60, 0x70)),
        };
        let dpad = dimmed(dpad_base, waiting);
        let dpad_stroke = dimmed(dpad_stroke_base, waiting);
        let well = dimmed(rgb(0x12, 0x16, 0x1c), waiting);
        let bumper_normal = dimmed(style.bumper.unwrap_or(rgb(0xbc, 0xc5, 0xd0)), waiting);
        let icon_col = dimmed(rgb(0xb8, 0xc4, 0xd4), waiting);
        let led = dimmed(rgb(0x6f, 0xc8, 0xe6), waiting);

        art.trigger(
            120.0,
            42.0,
            29.0,
            18.0,
            st.left_trigger,
            "L2",
            trigger_col,
            well,
            shell_stroke,
            waiting,
        );
        art.trigger(
            400.0,
            42.0,
            29.0,
            18.0,
            st.right_trigger,
            "R2",
            trigger_col,
            well,
            shell_stroke,
            waiting,
        );
        art.bumper(
            136.0,
            74.0,
            42.0,
            9.0,
            "L1",
            st.l1,
            bumper_normal,
            accent,
            shell_stroke,
            waiting,
        );
        art.bumper(
            384.0,
            74.0,
            42.0,
            9.0,
            "R1",
            st.r1,
            bumper_normal,
            accent,
            shell_stroke,
            waiting,
        );

        // Only the shell and dark core follow the body opacity; the contour,
        // touchpad, buttons and sticks stay fully visible.
        paint_body_shell(art, PS_SILHOUETTE, shell, opacity, contour, 2.6);
        if opacity > 0.0 {
            art.line(
                &[
                    (132.0, 102.0),
                    (180.0, 90.0),
                    (260.0, 88.0),
                    (340.0, 90.0),
                    (388.0, 102.0),
                ],
                2.2,
                theme::with_alpha(shell_hi, alpha_scale(200, opacity)),
            );

            // Dark central core that holds the touchpad and sticks.
            if opacity >= 0.999 {
                art.rrect(260.0, 150.0, 112.0, 62.0, 38.0, core, 2.0, core_outline);
                art.rrect(260.0, 212.0, 74.0, 34.0, 30.0, core, 0.0, core);
            } else {
                // Merge the two rounded rectangles so the translucent fill
                // never blends over itself.
                let upper = rounded_rect_points(260.0, 150.0, 112.0, 62.0, 38.0);
                let lower = rounded_rect_points(260.0, 212.0, 74.0, 34.0, 30.0);
                art.fill_union(&[&upper, &lower], fade(core, opacity));
            }
        }

        // Touchpad with LED bars.
        let tp_lit = st.touchpad && !waiting;
        let tp_fill = if tp_lit {
            theme::mix(core, accent, 0.35)
        } else {
            dimmed(rgb(0x22, 0x28, 0x33), waiting)
        };
        let led_alpha = if waiting {
            110
        } else if tp_lit || st.any_pressed() {
            235
        } else {
            160
        };
        let led_color = theme::with_alpha(led, led_alpha);
        art.rrect(193.0, 124.0, 3.2, 22.0, 2.8, led_color, 0.0, led_color);
        art.rrect(327.0, 124.0, 3.2, 22.0, 2.8, led_color, 0.0, led_color);
        art.rrect(260.0, 124.0, 58.0, 36.0, 13.0, tp_fill, 1.8, core_stroke);
        // Light touchpad divider hint.
        art.line(
            &[(202.0, 124.0), (318.0, 124.0)],
            1.0,
            theme::with_alpha(core_stroke, 120),
        );

        art.pill_icon(
            164.0,
            124.0,
            12.0,
            5.8,
            PillIcon::Create,
            st.select,
            accent,
            core_hi,
            icon_col,
            waiting,
        );
        art.pill_icon(
            356.0,
            124.0,
            12.0,
            5.8,
            PillIcon::Options,
            st.start,
            accent,
            core_hi,
            icon_col,
            waiting,
        );

        art.mute_button(
            260.0,
            177.0,
            st.mute,
            dimmed(rgb(0xff, 0x8a, 0x65), waiting),
            core_hi,
            core_stroke,
            waiting,
        );
        art.ps_button(
            260.0,
            198.0,
            11.5,
            st.guide,
            blue,
            core_hi,
            core_stroke,
            waiting,
        );

        art.stick(
            188.0,
            226.0,
            st.left_stick,
            st.l3,
            axis_scale,
            well,
            cap,
            cap_stroke,
            accent,
            waiting,
        );
        art.stick(
            332.0,
            226.0,
            st.right_stick,
            st.r3,
            axis_scale,
            well,
            cap,
            cap_stroke,
            accent,
            waiting,
        );

        art.dpad(
            120.0,
            136.0,
            st.dpad_up,
            st.dpad_down,
            st.dpad_left,
            st.dpad_right,
            dpad,
            accent,
            dpad_stroke,
            waiting,
        );
        art.ps_face(
            390.0,
            110.0,
            13.5,
            PsFace::Triangle,
            st.north,
            face_triangle,
            face_y_tinted,
            waiting,
        );
        art.ps_face(
            390.0,
            154.0,
            13.5,
            PsFace::Cross,
            st.south,
            face_cross,
            face_a_tinted,
            waiting,
        );
        art.ps_face(
            368.0,
            132.0,
            13.5,
            PsFace::Square,
            st.west,
            face_square,
            face_x_tinted,
            waiting,
        );
        art.ps_face(
            412.0,
            132.0,
            13.5,
            PsFace::Circle,
            st.east,
            face_circle,
            face_b_tinted,
            waiting,
        );
    } else {
        // ---- DualShock 4: dark body with a top light bar ----
        let body_base = style.body.unwrap_or(rgb(0x24, 0x27, 0x2d));
        let body_hi_base = if style.body.is_some() {
            theme::mix(body_base, Color32::WHITE, 0.14)
        } else {
            rgb(0x35, 0x3a, 0x43)
        };
        let body = dimmed(body_base, waiting);
        let body_hi = dimmed(body_hi_base, waiting);
        let body_stroke = dimmed(rgb(0x07, 0x09, 0x0c), waiting);
        let contour = dimmed(style.contour.unwrap_or(rgb(0x07, 0x09, 0x0c)), waiting);
        let well = dimmed(rgb(0x12, 0x15, 0x1b), waiting);
        let trim = dimmed(rgb(0x58, 0x62, 0x71), waiting);
        let (cap_base, cap_stroke_base) = match style.stick {
            Some(color) => (color, theme::mix(color, Color32::WHITE, 0.35)),
            None => (rgb(0x33, 0x3a, 0x45), rgb(0x58, 0x62, 0x71)),
        };
        let cap = dimmed(cap_base, waiting);
        let cap_stroke = dimmed(cap_stroke_base, waiting);
        let (dpad_base, dpad_stroke_base) = match style.dpad {
            Some(color) => (color, theme::mix(color, Color32::WHITE, 0.28)),
            None => (rgb(0x39, 0x40, 0x4b), rgb(0x58, 0x62, 0x71)),
        };
        let dpad = dimmed(dpad_base, waiting);
        let dpad_stroke = dimmed(dpad_stroke_base, waiting);
        let bumper_normal = dimmed(style.bumper.unwrap_or(rgb(0x38, 0x3e, 0x48)), waiting);
        let button_normal = dimmed(rgb(0x31, 0x38, 0x42), waiting);
        let icon_col = dimmed(rgb(0xa9, 0xb4, 0xc4), waiting);
        let led = dimmed(rgb(0x5a, 0xa9, 0xff), waiting);

        art.trigger(
            120.0,
            40.0,
            29.0,
            18.0,
            st.left_trigger,
            "L2",
            trigger_col,
            well,
            body_stroke,
            waiting,
        );
        art.trigger(
            400.0,
            40.0,
            29.0,
            18.0,
            st.right_trigger,
            "R2",
            trigger_col,
            well,
            body_stroke,
            waiting,
        );
        art.bumper(
            136.0,
            72.0,
            42.0,
            9.0,
            "L1",
            st.l1,
            bumper_normal,
            accent,
            body_stroke,
            waiting,
        );
        art.bumper(
            384.0,
            72.0,
            42.0,
            9.0,
            "R1",
            st.r1,
            bumper_normal,
            accent,
            body_stroke,
            waiting,
        );

        paint_body_shell(art, PS_SILHOUETTE, body, opacity, contour, 3.0);
        if opacity > 0.0 {
            art.line(
                &[
                    (132.0, 102.0),
                    (180.0, 90.0),
                    (260.0, 88.0),
                    (340.0, 90.0),
                    (388.0, 102.0),
                ],
                2.0,
                theme::with_alpha(body_hi, alpha_scale(170, opacity)),
            );
        }

        // Top light bar glows while a controller is present.
        let glow_alpha = if waiting {
            40
        } else if st.any_pressed() {
            130
        } else {
            80
        };
        art.rrect(
            260.0,
            79.0,
            70.0,
            9.0,
            9.0,
            theme::with_alpha(led, glow_alpha),
            0.0,
            led,
        );
        art.rrect(
            260.0,
            79.0,
            62.0,
            4.2,
            4.0,
            theme::with_alpha(led, if waiting { 120 } else { 235 }),
            0.0,
            led,
        );

        // Touchpad.
        let tp_lit = st.touchpad && !waiting;
        let tp_fill = if tp_lit {
            theme::mix(body, accent, 0.35)
        } else {
            dimmed(rgb(0x12, 0x15, 0x1b), waiting)
        };
        art.rrect(
            260.0,
            120.0,
            46.0,
            28.0,
            9.0,
            tp_fill,
            1.8,
            dimmed(rgb(0x45, 0x4d, 0x5a), waiting),
        );

        art.pill_icon(
            164.0,
            122.0,
            12.0,
            5.8,
            PillIcon::Create,
            st.select,
            accent,
            button_normal,
            icon_col,
            waiting,
        );
        art.pill_icon(
            356.0,
            122.0,
            12.0,
            5.8,
            PillIcon::Options,
            st.start,
            accent,
            button_normal,
            icon_col,
            waiting,
        );

        art.ps_button(
            260.0,
            162.0,
            10.5,
            st.guide,
            blue,
            button_normal,
            trim,
            waiting,
        );

        art.stick(
            188.0,
            226.0,
            st.left_stick,
            st.l3,
            axis_scale,
            well,
            cap,
            cap_stroke,
            accent,
            waiting,
        );
        art.stick(
            332.0,
            226.0,
            st.right_stick,
            st.r3,
            axis_scale,
            well,
            cap,
            cap_stroke,
            accent,
            waiting,
        );

        art.dpad(
            120.0,
            142.0,
            st.dpad_up,
            st.dpad_down,
            st.dpad_left,
            st.dpad_right,
            dpad,
            accent,
            dpad_stroke,
            waiting,
        );
        art.ps_face(
            392.0,
            120.0,
            13.5,
            PsFace::Triangle,
            st.north,
            face_triangle,
            face_y_tinted,
            waiting,
        );
        art.ps_face(
            392.0,
            164.0,
            13.5,
            PsFace::Cross,
            st.south,
            face_cross,
            face_a_tinted,
            waiting,
        );
        art.ps_face(
            370.0,
            142.0,
            13.5,
            PsFace::Square,
            st.west,
            face_square,
            face_x_tinted,
            waiting,
        );
        art.ps_face(
            414.0,
            142.0,
            13.5,
            PsFace::Circle,
            st.east,
            face_circle,
            face_b_tinted,
            waiting,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_size_matches_canvas_aspect() {
        let size = overlay_size(1.0);
        assert_eq!(size, Vec2::new(520.0, 360.0));
        let big = overlay_size(1.5);
        assert!((big.x / big.y - BASE_W / BASE_H).abs() < 0.001);
        assert!(big.x > size.x);
    }

    #[test]
    fn silhouettes_stay_in_canvas_and_are_symmetric() {
        let xbox = xbox_silhouette();
        assert!(xbox.len() >= 80, "smooth outline needs many samples");
        for shape in [xbox, PS_SILHOUETTE] {
            assert!(shape.len() >= 20);
            for &(x, y) in shape {
                assert!((60.0..=460.0).contains(&x), "x={x}");
                assert!((48.0..=335.0).contains(&y), "y={y}");
            }
            let sum: f32 = shape.iter().map(|(x, _)| x).sum();
            assert!(
                (sum / shape.len() as f32 - 260.0).abs() < 1.5,
                "silhouette should be horizontally centred, got {}",
                sum / shape.len() as f32
            );
        }
        // The Xbox shell has two grips below a raised centre arch.
        let min_y_bottom_quarter: f32 = xbox
            .iter()
            .filter(|(x, _)| *x < 260.0)
            .map(|(_, y)| *y)
            .fold(f32::NEG_INFINITY, f32::max);
        let centre_arch = xbox
            .iter()
            .filter(|(x, _)| (*x - 260.0).abs() < 1.0)
            .map(|(_, y)| *y)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(min_y_bottom_quarter > centre_arch + 50.0);
    }

    #[test]
    fn battery_colour_thresholds_follow_charge() {
        // 100-40% green.
        assert_eq!(battery_color(100), rgb(0x5e, 0xd1, 0x8b));
        assert_eq!(battery_color(40), rgb(0x5e, 0xd1, 0x8b));
        // 39-11% yellow (covers XInput's 33% Low level and the 30% boundary).
        assert_eq!(battery_color(39), rgb(0xf2, 0xc8, 0x4b));
        assert_eq!(battery_color(33), rgb(0xf2, 0xc8, 0x4b));
        assert_eq!(battery_color(30), rgb(0xf2, 0xc8, 0x4b));
        assert_eq!(battery_color(11), rgb(0xf2, 0xc8, 0x4b));
        // 10-0% red, including XInput's empty level.
        assert_eq!(battery_color(10), rgb(0xf0, 0x67, 0x77));
        assert_eq!(battery_color(0), rgb(0xf0, 0x67, 0x77));
    }

    #[test]
    fn dimmed_fades_towards_panel_colour() {
        let lit = rgb(0xe2, 0xe7, 0xee);
        let dim = dimmed(lit, false);
        assert_eq!(dim, lit);
        let waiting = dimmed(lit, true);
        assert!(waiting.r() < lit.r() && waiting.g() < lit.g());
        assert_eq!(dimmed(lit, true), dimmed(lit, true));
    }

    #[test]
    fn default_style_keeps_the_stock_look() {
        let style = GamepadStyle::from_config(&Config::default());
        assert_eq!(style, GamepadStyle::default());
        assert_eq!(style.body_opacity, 1.0);
        assert_eq!(style.axis_scale(), (1.0, 1.0));
        assert!(style.body.is_none());
        assert!(style.contour.is_none());
        assert_eq!(style.face_x, FaceTint::Standard);
        assert_eq!(style.face_y, FaceTint::Standard);
        assert_eq!(style.face_b, FaceTint::Standard);
        assert_eq!(style.face_a, FaceTint::Standard);
    }

    #[test]
    fn style_reads_customization_values_from_config() {
        let mut cfg = Config::default();
        cfg.gamepad_overlay_body_opacity = 35;
        cfg.gamepad_overlay_stick_x = 175;
        cfg.gamepad_overlay_stick_y = 40;
        cfg.gamepad_overlay_body_color = "#112233".to_owned();
        cfg.gamepad_overlay_contour_color = "#445566".to_owned();
        cfg.gamepad_overlay_bumper_color = "#778899".to_owned();
        cfg.gamepad_overlay_trigger_color = "#AABBCC".to_owned();
        cfg.gamepad_overlay_stick_color = "#DDEEFF".to_owned();
        cfg.gamepad_overlay_dpad_color = "#123456".to_owned();
        cfg.gamepad_overlay_face_x = "none".to_owned();
        cfg.gamepad_overlay_face_y = "#ABCDEF".to_owned();
        cfg.gamepad_overlay_face_b = "  NoNe ".to_owned();
        cfg.gamepad_overlay_face_a = "#00ff88".to_owned();

        let style = GamepadStyle::from_config(&cfg);
        assert!((style.body_opacity - 0.35).abs() < f32::EPSILON);
        assert_eq!(style.axis_scale(), (1.75, 0.4));
        assert_eq!(style.body, Some(rgb(0x11, 0x22, 0x33)));
        assert_eq!(style.contour, Some(rgb(0x44, 0x55, 0x66)));
        assert_eq!(style.bumper, Some(rgb(0x77, 0x88, 0x99)));
        assert_eq!(style.trigger, Some(rgb(0xaa, 0xbb, 0xcc)));
        assert_eq!(style.stick, Some(rgb(0xdd, 0xee, 0xff)));
        assert_eq!(style.dpad, Some(rgb(0x12, 0x34, 0x56)));
        assert_eq!(style.face_x, FaceTint::Uncolored);
        assert_eq!(style.face_y, FaceTint::Custom(rgb(0xab, 0xcd, 0xef)));
        assert_eq!(style.face_b, FaceTint::Uncolored);
        assert_eq!(style.face_a, FaceTint::Custom(rgb(0x00, 0xff, 0x88)));
    }

    #[test]
    fn invalid_face_tint_falls_back_to_standard() {
        assert_eq!(parse_face_tint(""), FaceTint::Standard);
        assert_eq!(parse_face_tint("garbage"), FaceTint::Standard);
        assert_eq!(parse_face_tint("none"), FaceTint::Uncolored);
        assert_eq!(
            parse_face_tint("#f0a"),
            FaceTint::Custom(rgb(0xff, 0x00, 0xaa))
        );
        assert_eq!(parse_swatch("not-a-color"), None);
        assert_eq!(parse_swatch(" #112233 "), Some(rgb(0x11, 0x22, 0x33)));
    }

    #[test]
    fn face_tint_resolution_supports_uncolored_buttons() {
        let blue = rgb(0x66, 0xa9, 0xff);
        assert_eq!(resolve_face_tint(FaceTint::Standard, blue), blue);
        assert_eq!(resolve_face_tint(FaceTint::Uncolored, blue), FACE_NEUTRAL);
        assert_eq!(
            resolve_face_tint(FaceTint::Custom(rgb(1, 2, 3)), blue),
            rgb(1, 2, 3)
        );
    }

    #[test]
    fn body_fade_only_touches_the_alpha_channel() {
        let base = rgb(0x2b, 0x31, 0x3a);
        assert_eq!(fade(base, 1.0), base);
        let half = fade(base, 0.5);
        // Color32 is premultiplied; check the logical unmultiplied colour
        // (allowing the one-step rounding of premultiplication).
        let [r, g, b, a] = half.to_srgba_unmultiplied();
        assert!(r.abs_diff(0x2b) <= 1);
        assert!(g.abs_diff(0x31) <= 1);
        assert!(b.abs_diff(0x3a) <= 1);
        assert_eq!(a, 128);
        assert_eq!(fade(base, 0.0).a(), 0);
        assert_eq!(alpha_scale(140, 0.5), 70);
    }

    #[test]
    fn stick_offset_respects_axis_scale() {
        assert_eq!(stick_offset((1.0, 1.0), (1.0, 1.0)), (9.0, -9.0));
        assert_eq!(stick_offset((1.0, 1.0), (2.0, 0.5)), (18.0, -4.5));
        assert_eq!(stick_offset((-1.0, -0.5), (0.0, 1.5)), (0.0, 6.75));
        // Inputs beyond the unit circle are clamped before scaling.
        assert_eq!(stick_offset((5.0, -5.0), (1.5, 2.0)), (13.5, 18.0));
    }
}
