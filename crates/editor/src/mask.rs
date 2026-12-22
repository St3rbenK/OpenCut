//! Masks: show only a shape's worth of a clip.

use serde::{Deserialize, Serialize};

use crate::pixels::for_rows;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MaskShape {
    /// Everything above a line.
    Linear,
    /// A band between two lines.
    Mirror,
    Circle,
    Rectangle,
    Heart,
    Star,
}

impl MaskShape {
    pub const ALL: [Self; 6] =
        [Self::Linear, Self::Mirror, Self::Circle, Self::Rectangle, Self::Heart, Self::Star];

    pub fn label(self) -> &'static str {
        match self {
            Self::Linear => "Linear",
            Self::Mirror => "Mirror",
            Self::Circle => "Circle",
            Self::Rectangle => "Rectangle",
            Self::Heart => "Heart",
            Self::Star => "Star",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mask {
    pub shape: MaskShape,
    /// Its middle, in picture widths and heights: (0.5, 0.5) is centered.
    pub center: (f32, f32),
    /// Width and height, as fractions of the picture's shorter side, so
    /// equal numbers make a round circle. Linear has none, Mirror only a
    /// height.
    pub size: (f32, f32),
    /// Degrees clockwise.
    pub rotation: f32,
    /// How soft the edge is, 0 to 1.
    pub feather: f32,
    /// Shows what is outside the shape instead.
    pub invert: bool,
    /// Rectangle only: how round its corners are, 0 to 1.
    pub corner: f32,
}

impl Default for Mask {
    fn default() -> Self {
        Self {
            shape: MaskShape::Circle,
            center: (0.5, 0.5),
            size: (0.6, 0.6),
            rotation: 0.0,
            feather: 0.0,
            invert: false,
            corner: 0.0,
        }
    }
}

impl Mask {
    pub fn new(shape: MaskShape) -> Self {
        Self { shape, ..Self::default() }
    }

    pub(crate) fn clamped(self) -> Self {
        Self {
            center: (self.center.0.clamp(-0.5, 1.5), self.center.1.clamp(-0.5, 1.5)),
            size: (self.size.0.clamp(0.02, 4.0), self.size.1.clamp(0.02, 4.0)),
            rotation: (self.rotation + 180.0).rem_euclid(360.0) - 180.0,
            feather: self.feather.clamp(0.0, 1.0),
            corner: self.corner.clamp(0.0, 1.0),
            ..self
        }
    }

    /// How far a point is outside the shape (negative inside), both
    /// measured from the shape's middle in shorter sides.
    fn distance(&self, x: f32, y: f32) -> f32 {
        let (rx, ry) = (self.size.0 / 2.0, self.size.1 / 2.0);
        match self.shape {
            MaskShape::Linear => y,
            MaskShape::Mirror => y.abs() - ry,
            MaskShape::Circle => {
                let out = (x / rx).hypot(y / ry);
                let slope = (x / (rx * rx)).hypot(y / (ry * ry));
                if slope < 1e-6 { -rx.min(ry) } else { out * (out - 1.0) / slope }
            }
            MaskShape::Rectangle => {
                let round = self.corner * rx.min(ry);
                let (dx, dy) = (x.abs() - rx + round, y.abs() - ry + round);
                dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - round
            }
            // Drawn in a square 2 wide, stretched to the size.
            MaskShape::Heart => heart(x / rx, y / ry) * rx.min(ry),
            MaskShape::Star => star(x / rx, y / ry) * rx.min(ry),
        }
    }

    /// How much of each pixel of a picture shows, 0 to 255.
    pub(crate) fn coverage(&self, width: usize, height: usize) -> Vec<u8> {
        // Worked out in fours, as rows of pixels are.
        let mut out = vec![0u8; width.next_multiple_of(4) * height];
        let row = width.next_multiple_of(4);
        let short = width.min(height) as f32;
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        let middle = (self.center.0 * width as f32, self.center.1 * height as f32);
        // At least a pixel, for a smooth edge.
        let soft = (self.feather * 0.5).max(1.0 / short);
        for_rows(&mut out, row, |y, out| {
            let dy = (y as f32 + 0.5 - middle.1) / short;
            for (x, out) in out[..width].iter_mut().enumerate() {
                let dx = (x as f32 + 0.5 - middle.0) / short;
                let away = self.distance(dx * cos + dy * sin, dy * cos - dx * sin);
                let inside = (0.5 - away / soft).clamp(0.0, 1.0);
                let shown = if self.invert { 1.0 - inside } else { inside };
                *out = (shown * 255.0 + 0.5) as u8;
            }
        });
        if row != width {
            for y in 1..height {
                out.copy_within(y * row..y * row + width, y * width);
            }
        }
        out.truncate(width * height);
        out
    }
}

/// Distance to a heart about 2 wide and high around the origin, point down.
fn heart(x: f32, y: f32) -> f32 {
    // The usual unit heart stands on its point, 1.2 wide and 1.1 high.
    let (x, y) = (x.abs() * 0.604, 0.55 - y * 0.55);
    let distance = if x + y > 1.0 {
        (x - 0.25).hypot(y - 0.75) - std::f32::consts::SQRT_2 / 4.0
    } else {
        let along = (x + y).max(0.0) * 0.5;
        x.hypot(y - 1.0).min((x - along).hypot(y - along)) * (x - y).signum()
    };
    distance / 0.55
}

/// Distance to a five-pointed star reaching 1 from the origin, point up.
fn star(x: f32, y: f32) -> f32 {
    const INNER: f32 = 0.42;
    let fifth = std::f32::consts::TAU / 5.0;
    // Fold onto half a point: from its tip to the notch beside it.
    let angle = x.atan2(-y).rem_euclid(fifth);
    let angle = angle.min(fifth - angle);
    let far = x.hypot(y);
    let (px, py) = (far * angle.cos(), far * angle.sin());
    let notch = (INNER * (fifth / 2.0).cos(), INNER * (fifth / 2.0).sin());
    let edge = (notch.0 - 1.0, notch.1);
    let along = (((px - 1.0) * edge.0 + py * edge.1) / (edge.0 * edge.0 + edge.1 * edge.1)).clamp(0.0, 1.0);
    let distance = (px - 1.0 - edge.0 * along).hypot(py - edge.1 * along);
    let side = edge.0 * py - edge.1 * (px - 1.0);
    if side < 0.0 { distance } else { -distance }
}

/// Hides what `coverage` doesn't show, in rows of `width` BGRA pixels.
pub(crate) fn cut_out(coverage: &[u8], bgra: &mut [u8], width: usize) {
    for_rows(bgra, width * 4, |y, out| {
        for (out, shown) in out.chunks_exact_mut(4).zip(&coverage[y * width..]) {
            match shown {
                255 => {}
                0 => out.fill(0),
                shown => {
                    for value in out {
                        *value = ((*value as u32 * *shown as u32 + 127) / 255) as u8;
                    }
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What shows at a point given in picture widths and heights.
    fn shown(mask: Mask, x: f32, y: f32) -> u8 {
        let coverage = mask.coverage(202, 100);
        assert_eq!(coverage.len(), 20200);
        coverage[(y * 100.0) as usize * 202 + (x * 202.0) as usize]
    }

    #[test]
    fn shapes_hold_their_middle_and_leave_the_corners() {
        for shape in MaskShape::ALL {
            let mask = Mask { size: (0.8, 0.8), ..Mask::new(shape) };
            assert_eq!(shown(mask, 0.5, 0.45), 255, "{shape:?} inside");
            assert_eq!(shown(mask, 0.99, 0.95), 0, "{shape:?} outside");
            let inverted = Mask { invert: true, ..mask };
            assert_eq!((shown(inverted, 0.5, 0.45), shown(inverted, 0.99, 0.95)), (0, 255), "{shape:?} inverted");
        }
    }

    #[test]
    fn hearts_and_stars_fill_their_size_the_right_way_up() {
        for shape in [MaskShape::Heart, MaskShape::Star] {
            let coverage = Mask { size: (1.0, 1.0), ..Mask::new(shape) }.coverage(200, 200);
            let wide = |y: usize| coverage[y * 200..][..200].iter().filter(|v| **v > 127).count();
            let widest = (0..200).map(wide).max().unwrap();
            assert!((176..=200).contains(&widest), "{shape:?} is {widest} wide");
            let used = (0..200).filter(|y| wide(*y) > 0).count();
            assert!((170..=200).contains(&used), "{shape:?} is {used} high");
        }
        let width_at = |shape, y: usize| {
            let coverage = Mask { size: (1.0, 1.0), ..Mask::new(shape) }.coverage(200, 200);
            coverage[y * 200..][..200].iter().filter(|v| **v > 127).count()
        };
        assert!(width_at(MaskShape::Heart, 50) > width_at(MaskShape::Heart, 180) + 100, "point down");
        assert!(width_at(MaskShape::Star, 10) < 30, "point up");
    }

    #[test]
    fn a_feather_softens_and_a_corner_rounds() {
        let band = Mask { size: (0.5, 0.5), ..Mask::new(MaskShape::Mirror) };
        assert_eq!((shown(band, 0.1, 0.3), shown(band, 0.1, 0.2)), (255, 0));
        let soft = shown(Mask { feather: 0.4, ..band }, 0.1, 0.25);
        assert!((100..160).contains(&soft), "{soft}");
        let sharp = Mask { size: (0.8, 0.8), ..Mask::new(MaskShape::Rectangle) };
        let near_corner = (0.5 - 0.38 * 100.0 / 202.0, 0.12);
        assert_eq!(shown(sharp, near_corner.0, near_corner.1), 255);
        assert_eq!(shown(Mask { corner: 1.0, ..sharp }, near_corner.0, near_corner.1), 0);
        // Turned a quarter, a band stands up.
        assert_eq!(shown(Mask { rotation: 90.0, ..band }, 0.5, 0.02), 255);
    }
}
