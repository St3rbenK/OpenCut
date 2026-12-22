//! Basic shapes that sit on the text track: what they are, and how far any
//! point is from their edge, which is all it takes to fill and outline them.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShapeKind {
    #[default]
    Rectangle,
    Rounded,
    Circle,
    Line,
    Arrow,
    Star,
    SpeechBubble,
}

impl ShapeKind {
    pub const ALL: [Self; 7] = [
        Self::Rectangle,
        Self::Rounded,
        Self::Circle,
        Self::Line,
        Self::Arrow,
        Self::Star,
        Self::SpeechBubble,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Rectangle => "Rectangle",
            Self::Rounded => "Rounded",
            Self::Circle => "Circle",
            Self::Line => "Line",
            Self::Arrow => "Arrow",
            Self::Star => "Star",
            Self::SpeechBubble => "Speech bubble",
        }
    }
}

pub const MIN_SHAPE_SIDE: f32 = 0.005;
pub const MAX_SHAPE_SIDE: f32 = 4.0;
pub const MAX_SHAPE_STROKE: f32 = 0.1;

/// All sizes are in frame heights, so a square stays square whatever the
/// frame's format.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shape {
    pub kind: ShapeKind,
    pub width: f32,
    /// For a line, its thickness.
    pub height: f32,
    /// 0xRRGGBB; `None` leaves only the outline.
    pub fill: Option<u32>,
    pub stroke_color: u32,
    /// 0 for no outline.
    pub stroke_width: f32,
}

impl Default for Shape {
    fn default() -> Self {
        Self::new(ShapeKind::Rectangle)
    }
}

impl Shape {
    /// A shape at the size it is first added with.
    pub fn new(kind: ShapeKind) -> Self {
        let (width, height) = match kind {
            ShapeKind::Rectangle | ShapeKind::Rounded => (0.5, 0.3),
            ShapeKind::Circle | ShapeKind::Star => (0.35, 0.35),
            ShapeKind::Line => (0.5, 0.012),
            ShapeKind::Arrow => (0.5, 0.18),
            ShapeKind::SpeechBubble => (0.6, 0.35),
        };
        Self { kind, width, height, fill: Some(0xFFD60A), stroke_color: 0xFFFFFF, stroke_width: 0.0 }
    }

    pub(crate) fn sized(self, width: f32, height: f32) -> Self {
        Self {
            width: width.clamp(MIN_SHAPE_SIDE, MAX_SHAPE_SIDE),
            height: height.clamp(MIN_SHAPE_SIDE, MAX_SHAPE_SIDE),
            ..self
        }
    }

    /// How much of its height holds text: a bubble's tail doesn't.
    pub(crate) fn body(self) -> f32 {
        if self.kind == ShapeKind::SpeechBubble { 0.8 } else { 1.0 }
    }

    /// Whether `distance` never says more than the true distance.
    pub(crate) fn is_exact(self) -> bool {
        self.kind != ShapeKind::Circle
    }

    /// Distance from the edge of the shape drawn `w` by `h` to a point given
    /// from its center: negative inside, in the same unit.
    pub(crate) fn distance(self, x: f32, y: f32, w: f32, h: f32) -> f32 {
        let (hw, hh) = (w / 2.0, h / 2.0);
        match self.kind {
            ShapeKind::Rectangle => rounded_box(x, y, hw, hh, 0.0),
            ShapeKind::Rounded => rounded_box(x, y, hw, hh, hw.min(hh) * 0.35),
            ShapeKind::Line => rounded_box(x, y, hw, hh, hw.min(hh)),
            ShapeKind::Circle => ellipse(x, y, hw, hh),
            ShapeKind::Arrow => {
                let neck = hw - (hh * 1.6).min(hw);
                let bar = hh * 0.4;
                polygon(
                    x,
                    y,
                    &[(-hw, -bar), (neck, -bar), (neck, -hh), (hw, 0.0), (neck, hh), (neck, bar), (-hw, bar)],
                )
            }
            ShapeKind::Star => {
                let points: [(f32, f32); 10] = std::array::from_fn(|index| {
                    let reach = if index % 2 == 0 { 1.0 } else { 0.42 };
                    let angle = std::f32::consts::PI * (index as f32 / 5.0 - 0.5);
                    (hw * reach * angle.cos(), hh * reach * angle.sin())
                });
                polygon(x, y, &points)
            }
            ShapeKind::SpeechBubble => {
                let body = hh * self.body();
                let bubble = rounded_box(x, y + hh - body, hw, body, hw.min(body) * 0.45);
                let base = hh * 0.5;
                bubble.min(polygon(x, y, &[(-hw * 0.5, base), (-hw * 0.1, base), (-hw * 0.6, hh)]))
            }
        }
    }
}

pub(crate) fn rounded_box(x: f32, y: f32, hw: f32, hh: f32, radius: f32) -> f32 {
    let (qx, qy) = (x.abs() - hw + radius, y.abs() - hh + radius);
    let (ox, oy) = (qx.max(0.0), qy.max(0.0));
    // `hypot` guards against overflow no picture can reach, slowly.
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - radius
}

/// Close enough near the edge, where it matters.
fn ellipse(x: f32, y: f32, hw: f32, hh: f32) -> f32 {
    let length = |x: f32, y: f32| (x * x + y * y).sqrt();
    let near = length(x / hw, y / hh);
    let slope = length(x / (hw * hw), y / (hh * hh));
    if slope <= 1e-9 { -hw.min(hh) } else { near * (near - 1.0) / slope }
}

fn polygon(x: f32, y: f32, points: &[(f32, f32)]) -> f32 {
    let mut nearest = f32::INFINITY;
    let mut inside = false;
    let mut from = points[points.len() - 1];
    for &to in points {
        let (ex, ey) = (to.0 - from.0, to.1 - from.1);
        let (px, py) = (x - from.0, y - from.1);
        let along = ((px * ex + py * ey) / (ex * ex + ey * ey).max(1e-9)).clamp(0.0, 1.0);
        let (dx, dy) = (px - ex * along, py - ey * along);
        nearest = nearest.min(dx * dx + dy * dy);
        if (from.1 > y) != (to.1 > y) && x < ex * (y - from.1) / ey + from.0 {
            inside = !inside;
        }
        from = to;
    }
    let nearest = nearest.sqrt();
    if inside { -nearest } else { nearest }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_fills_its_middle_and_not_its_corners() {
        for kind in ShapeKind::ALL {
            let shape = Shape::new(kind);
            assert!(shape.distance(0.0, 0.0, 100.0, 80.0) < 0.0, "{kind:?}");
            assert!(shape.distance(60.0, 50.0, 100.0, 80.0) > 5.0, "{kind:?}");
            assert_eq!(shape.distance(49.0, 39.0, 100.0, 80.0) < 0.0, kind == ShapeKind::Rectangle, "{kind:?}");
        }
    }
}
