//! Icons drawn as vector shapes. Unicode symbols (▶ ● ⏮ ↶ ✕ …) come from
//! fallback fonts with their own sizes and baselines, so they sat off-centre
//! or filled the whole button, and some (✕) were missing entirely. These are
//! always centred in the button with the same padding.

use std::f32::consts::PI;

use eframe::egui::{
    self, Color32, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, Widget,
    WidgetText, pos2, vec2,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Play,
    Pause,
    Stop,
    Record,
    ToStart,
    Undo,
    Redo,
    Refresh,
    Rotate,
    Close,
    Diamond,
    DiamondFilled,
    Scissors,
    Snowflake,
}

impl Icon {
    /// Paints the icon to fill `rect` (a square works best).
    pub fn paint(self, p: &egui::Painter, rect: Rect, color: Color32) {
        p.extend(self.shapes(rect, color));
    }

    /// The icon's shapes, fitted into `rect`.
    pub fn shapes(self, rect: Rect, color: Color32) -> Vec<Shape> {
        let mut out = Vec::new();
        let p = &mut out;
        let c = rect.center();
        let h = rect.width().min(rect.height()) / 2.0;
        // Unit coordinates: -1..1 maps onto the square.
        let at = |x: f32, y: f32| pos2(c.x + x * h, c.y + y * h);
        let line = Stroke::new((h * 0.24).max(1.3), color);
        match self {
            Icon::Play => {
                // Shifted right so it looks centred (a triangle's mass sits left).
                p.push(Shape::convex_polygon(
                    vec![at(-0.55, -0.8), at(0.85, 0.0), at(-0.55, 0.8)],
                    color,
                    Stroke::NONE,
                ));
            }
            Icon::Pause => {
                let r = h * 0.12;
                p.push(Shape::rect_filled(Rect::from_min_max(at(-0.65, -0.8), at(-0.2, 0.8)), r, color));
                p.push(Shape::rect_filled(Rect::from_min_max(at(0.2, -0.8), at(0.65, 0.8)), r, color));
            }
            Icon::Stop => {
                p.push(Shape::rect_filled(Rect::from_min_max(at(-0.68, -0.68), at(0.68, 0.68)), h * 0.16, color));
            }
            Icon::Record => {
                p.push(Shape::circle_filled(c, h * 0.72, color));
            }
            Icon::ToStart => {
                p.push(Shape::rect_filled(Rect::from_min_max(at(-0.8, -0.75), at(-0.5, 0.75)), h * 0.06, color));
                p.push(Shape::convex_polygon(
                    vec![at(0.8, -0.75), at(0.8, 0.75), at(-0.42, 0.0)],
                    color,
                    Stroke::NONE,
                ));
            }
            Icon::Undo | Icon::Redo => {
                // A half-turn arrow over the top, ending in a head pointing down.
                let flip = if self == Icon::Undo { 1.0 } else { -1.0 };
                let centre = at(0.12 * flip, 0.2);
                let (a0, a1) = if self == Icon::Undo {
                    (0.35 * PI, -PI)
                } else {
                    (0.65 * PI, 2.0 * PI)
                };
                arrow_arc(p, centre, h * 0.62, a0, a1, line, color, h);
            }
            Icon::Refresh | Icon::Rotate => {
                let (a0, a1) = if self == Icon::Refresh {
                    (-0.2 * PI, 1.45 * PI)
                } else {
                    (0.55 * PI, 1.95 * PI)
                };
                arrow_arc(p, c, h * 0.62, a0, a1, line, color, h);
            }
            Icon::Close => {
                let s = 0.58;
                p.push(Shape::line_segment([at(-s, -s), at(s, s)], line));
                p.push(Shape::line_segment([at(-s, s), at(s, -s)], line));
            }
            Icon::Diamond | Icon::DiamondFilled => {
                let pts = vec![at(0.0, -0.78), at(0.78, 0.0), at(0.0, 0.78), at(-0.78, 0.0)];
                if self == Icon::DiamondFilled {
                    p.push(Shape::convex_polygon(pts, color, Stroke::NONE));
                } else {
                    p.push(Shape::closed_line(pts, Stroke::new(line.width * 0.8, color)));
                }
            }
            Icon::Scissors => {
                let thin = Stroke::new(line.width * 0.8, color);
                p.push(Shape::circle_stroke(at(-0.48, 0.5), h * 0.3, thin));
                p.push(Shape::circle_stroke(at(0.48, 0.5), h * 0.3, thin));
                p.push(Shape::line_segment([at(-0.28, 0.27), at(0.55, -0.85)], thin));
                p.push(Shape::line_segment([at(0.28, 0.27), at(-0.55, -0.85)], thin));
            }
            Icon::Snowflake => {
                let thin = Stroke::new(line.width * 0.75, color);
                for k in 0..3 {
                    let a = PI / 2.0 + k as f32 * PI / 3.0;
                    let d = vec2(a.cos(), a.sin()) * h * 0.85;
                    p.push(Shape::line_segment([c - d, c + d], thin));
                    // Small branches near both ends.
                    for end in [d, -d] {
                        let base = c + end * 0.62;
                        let dir = end.normalized();
                        for side in [-1.0f32, 1.0] {
                            let rot = side * PI / 4.0;
                            let b = vec2(
                                dir.x * rot.cos() - dir.y * rot.sin(),
                                dir.x * rot.sin() + dir.y * rot.cos(),
                            );
                            p.push(Shape::line_segment([base, base + b * h * 0.28], thin));
                        }
                    }
                }
            }
        }
        out
    }
}

/// An arc from angle `a0` to `a1` (radians, screen coordinates: y down)
/// with an arrowhead at `a1` pointing along the direction of travel.
#[allow(clippy::too_many_arguments)]
fn arrow_arc(
    p: &mut Vec<Shape>,
    centre: Pos2,
    r: f32,
    a0: f32,
    a1: f32,
    stroke: Stroke,
    color: Color32,
    h: f32,
) {
    let n = 24;
    let pts: Vec<Pos2> = (0..=n)
        .map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            centre + vec2(a.cos(), a.sin()) * r
        })
        .collect();
    let end = *pts.last().expect("arc has points");
    let sign = (a1 - a0).signum();
    let dir = vec2(-a1.sin(), a1.cos()) * sign;
    let normal = vec2(-dir.y, dir.x);
    // Stop the line under the arrowhead so its end doesn't poke out.
    let mut body = pts;
    if let Some(last) = body.last_mut() {
        *last = end - dir * h * 0.1;
    }
    p.push(Shape::line(body, stroke));
    let size = h * 0.42;
    p.push(Shape::convex_polygon(
        vec![end + dir * size, end + normal * size * 0.85, end - normal * size * 0.85],
        color,
        Stroke::NONE,
    ));
}

/// A button showing an icon, optionally followed by text. Works with
/// `ui.add_enabled` like any egui button.
pub struct IconButton {
    icon: Icon,
    text: Option<WidgetText>,
    color: Option<Color32>,
    small: bool,
    min_size: Vec2,
}

impl IconButton {
    pub fn new(icon: Icon) -> Self {
        Self {
            icon,
            text: None,
            color: None,
            small: false,
            min_size: Vec2::ZERO,
        }
    }

    /// Icon then text, e.g. "● Record".
    pub fn with_text(icon: Icon, text: impl Into<WidgetText>) -> Self {
        Self {
            text: Some(text.into()),
            ..Self::new(icon)
        }
    }

    /// Like `small_button`: shorter, for rows of list items.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    /// Colours the icon (and the text, if it has no colour of its own).
    pub fn color(mut self, c: Color32) -> Self {
        self.color = Some(c);
        self
    }

    pub fn min_size(mut self, s: Vec2) -> Self {
        self.min_size = s;
        self
    }

}

impl Widget for IconButton {
    fn ui(self, ui: &mut Ui) -> Response {
        let spacing = ui.spacing();
        let height = if self.small {
            ui.text_style_height(&egui::TextStyle::Body) + 2.0
        } else {
            spacing.interact_size.y.max(ui.text_style_height(&egui::TextStyle::Button) + 2.0 * spacing.button_padding.y)
        };
        let icon = (height * 0.56).round();
        let pad_x = if self.small { (height - icon) / 2.0 } else { spacing.button_padding.x.max((height - icon) / 2.0) };
        let gap = spacing.icon_spacing.max(5.0);
        let galley = self.text.map(|t| {
            t.into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Button)
        });
        let text_w = galley.as_ref().map_or(0.0, |g| g.size().x + gap);
        let size = vec2(pad_x * 2.0 + icon + text_w, height).max(self.min_size);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        if ui.is_rect_visible(rect) {
            let v = ui.style().interact(&resp);
            let fill = v.weak_bg_fill;
            ui.painter()
                .rect(rect.expand(v.expansion), v.corner_radius, fill, v.bg_stroke, StrokeKind::Inside);
            let color = self.color.unwrap_or(v.fg_stroke.color);
            // Icon and text as one block, centred in the button.
            let block = icon + text_w;
            let left = rect.center().x - block / 2.0;
            let icon_rect = Rect::from_center_size(pos2(left + icon / 2.0, rect.center().y), Vec2::splat(icon));
            self.icon.paint(ui.painter(), icon_rect, color);
            if let Some(g) = galley {
                let pos = pos2(left + icon + gap, rect.center().y - g.size().y / 2.0);
                ui.painter().galley(pos, g, color);
            }
        }
        resp
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every icon stays inside its square (with a little room for line width).
    #[test]
    fn icons_stay_inside_their_box() {
        let rect = Rect::from_min_size(pos2(100.0, 100.0), Vec2::splat(20.0));
        let all = [
            Icon::Play, Icon::Pause, Icon::Stop, Icon::Record, Icon::ToStart, Icon::Undo,
            Icon::Redo, Icon::Refresh, Icon::Rotate, Icon::Close, Icon::Diamond,
            Icon::DiamondFilled, Icon::Scissors, Icon::Snowflake,
        ];
        for icon in all {
            let bounds = icon
                .shapes(rect, Color32::WHITE)
                .iter()
                .fold(Rect::NOTHING, |b, s| b.union(s.visual_bounding_rect()));
            assert!(rect.expand(1.5).contains_rect(bounds), "{icon:?} spills out: {bounds:?}");
            let off = bounds.center() - rect.center();
            assert!(off.x.abs() < 2.5 && off.y.abs() < 2.5, "{icon:?} off-centre by {off:?}");
        }
    }
}
