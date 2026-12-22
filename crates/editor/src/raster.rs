//! The pictures text is made of: coverage masks (letters, shapes, their
//! outlines and shadows), colored into sprites, and drawing a sprite onto a
//! frame moved, turned, scaled and faded. Masks may use floats, they are
//! made once; drawing happens every frame and is all integers.

use crate::look::for_rows;

/// Below this many pixels, starting threads costs more than it saves.
const WORTH_THREADS: usize = 256 * 256;

fn div255(value: u32) -> u32 {
    (value + 128 + ((value + 128) >> 8)) >> 8
}

/// How much of each pixel is covered, over a rectangle placed at
/// (`left`, `top`).
#[derive(Clone)]
pub(crate) struct Mask {
    pub left: i32,
    pub top: i32,
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

impl Mask {
    pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        let (width, height) = ((right - left).max(0) as usize, (bottom - top).max(0) as usize);
        Self { left, top, width, height, data: vec![0; width * height] }
    }

    /// Covers the points for which `distance` to the edge is negative. When
    /// it never says more than the true distance (`exact`), all pixels that
    /// near are known to look the same, and most needn't be asked for.
    pub fn from_distance(
        [left, top, right, bottom]: [f32; 4],
        exact: bool,
        distance: impl Fn(f32, f32) -> f32 + Sync,
    ) -> Self {
        let mut mask =
            Self::new(left.floor() as i32, top.floor() as i32, right.ceil() as i32, bottom.ceil() as i32);
        let (x0, y0) = (mask.left as f32 + 0.5, mask.top as f32 + 0.5);
        for_rows(&mut mask.data, mask.width.max(1), |y, row| {
            let mut x = 0;
            while x < row.len() {
                let far = distance(x0 + x as f32, y0 + y as f32);
                let same = if exact { (far.abs() - 1.0).max(1.0) as usize } else { 1 };
                let end = x.saturating_add(same).min(row.len());
                row[x..end].fill(((0.5 - far).clamp(0.0, 1.0) * 255.0).round() as u8);
                x = end;
            }
        });
        mask
    }

    /// Lays more coverage over what is there.
    pub fn add(&mut self, x: i32, y: i32, cover: f32) {
        let (x, y) = (x - self.left, y - self.top);
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let cell = &mut self.data[y as usize * self.width + x as usize];
        let cover = (cover.clamp(0.0, 1.0) * 255.0).round() as u32;
        *cell = 255 - div255((255 - *cell as u32) * (255 - cover)) as u8;
    }

    fn padded(&self, by: usize) -> Self {
        let pad = by as i32;
        let mut out = Self::new(
            self.left - pad,
            self.top - pad,
            self.left + self.width as i32 + pad,
            self.top + self.height as i32 + pad,
        );
        for y in 0..self.height {
            let to = (y + by) * out.width + by;
            out.data[to..to + self.width].copy_from_slice(&self.data[y * self.width..(y + 1) * self.width]);
        }
        out
    }

    /// The mask grown by `radius` pixels all around.
    pub fn grown(&self, radius: f32) -> Self {
        let mut out = self.padded(radius.ceil() as usize + 1);
        if out.data.is_empty() {
            return out;
        }
        // Squared distance to the nearest covered pixel, first along the
        // columns and then the rows; edge pixels count by how covered they are.
        let far = 1e12;
        let mut grid: Vec<f32> = out
            .data
            .iter()
            .map(|&cover| match cover {
                0 => far,
                cover => (0.5 - cover as f32 / 255.0).max(0.0).powi(2),
            })
            .collect();
        let mut line = Vec::new();
        for x in 0..out.width {
            line.clear();
            line.extend((0..out.height).map(|y| grid[y * out.width + x]));
            for (y, value) in nearest_squared(&line).into_iter().enumerate() {
                grid[y * out.width + x] = value;
            }
        }
        let grid = &grid;
        let width = out.width;
        for_rows(&mut out.data, width, |y, row| {
            let line = nearest_squared(&grid[y * width..(y + 1) * width]);
            for (cover, value) in row.iter_mut().zip(line) {
                *cover = (*cover).max(((radius + 0.5 - value.sqrt()).clamp(0.0, 1.0) * 255.0) as u8);
            }
        });
        out
    }

    /// Softened over about `radius` pixels.
    pub fn blurred(&self, radius: f32) -> Self {
        let step = (radius / 2.0).round() as usize;
        if step == 0 || self.data.is_empty() {
            return self.clone();
        }
        let mut out = self.padded(step * 2);
        out.data = blur::<1>(std::mem::take(&mut out.data), out.width, step);
        out
    }
}

/// For each place, the least of `(distance to another place)² + its value`
/// (Felzenszwalb and Huttenlocher's lower envelope of parabolas).
fn nearest_squared(values: &[f32]) -> Vec<f32> {
    let mut places = vec![0usize; values.len()];
    let mut from = vec![0f32; values.len() + 1];
    let mut last = 0;
    from[0] = f32::NEG_INFINITY;
    let lifted = |q: usize| values[q] as f64 + (q * q) as f64;
    for q in 1..values.len() {
        loop {
            let v = places[last];
            let meet = ((lifted(q) - lifted(v)) / (2.0 * (q - v) as f64)) as f32;
            if meet > from[last] {
                last += 1;
                places[last] = q;
                from[last] = meet;
                break;
            }
            // The first parabola starts at minus infinity, so it stays.
            last -= 1;
        }
    }
    let mut current = 0;
    (0..values.len())
        .map(|q| {
            while current < last && from[current + 1] < q as f32 {
                current += 1;
            }
            let v = places[current];
            (q as f32 - v as f32).powi(2) + values[v]
        })
        .collect()
}

/// Two rounds of averaging over `2 * radius + 1` pixels each way, close to
/// a gaussian. `N` is the bytes per pixel.
fn blur<const N: usize>(mut data: Vec<u8>, width: usize, radius: usize) -> Vec<u8> {
    let height = data.len() / (width * N);
    let (mut across, mut down) = (width, height);
    for _ in 0..4 {
        // Each pass averages along the columns and turns the picture over,
        // so the next one does the other direction.
        let mut turned = vec![0u8; data.len()];
        let source = &data;
        let scale = (1u64 << 32) / (2 * radius as u64 + 1) + 1;
        for_rows(&mut turned, down * N, |x, row| {
            let at = |y: usize, c: usize| source[(y * across + x) * N + c] as u64;
            let mut sums: [u64; N] = std::array::from_fn(|c| (0..radius.min(down)).map(|y| at(y, c)).sum());
            for (y, pixel) in row.chunks_exact_mut(N).enumerate() {
                for c in 0..N {
                    if y + radius < down {
                        sums[c] += at(y + radius, c);
                    }
                    if y > radius {
                        sums[c] -= at(y - radius - 1, c);
                    }
                    pixel[c] = ((sums[c] * scale + (1 << 31)) >> 32).min(255) as u8;
                }
            }
        });
        data = turned;
        (across, down) = (down, across);
    }
    data
}

/// A BGRA picture with premultiplied alpha, placed at (`left`, `top`).
#[derive(Clone)]
pub(crate) struct Sprite {
    pub left: i32,
    pub top: i32,
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

impl Sprite {
    pub fn new([left, top, right, bottom]: [i32; 4]) -> Self {
        let (width, height) = ((right - left).max(0) as usize, (bottom - top).max(0) as usize);
        Self { left, top, width, height, data: vec![0; width * height * 4] }
    }

    pub fn from_mask(mask: &Mask, color: u32, opacity: f32) -> Self {
        let strength = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
        let channels = [color & 0xFF, (color >> 8) & 0xFF, (color >> 16) & 0xFF, 255];
        let pixels: [[u8; 4]; 256] = std::array::from_fn(|cover| {
            let alpha = div255(cover as u32 * strength);
            channels.map(|value| div255(value * alpha) as u8)
        });
        let mut data = vec![0; mask.data.len() * 4];
        for_rows(&mut data, (mask.width * 4).max(1), |y, row| {
            for (pixel, &cover) in row.chunks_exact_mut(4).zip(&mask.data[y * mask.width..]) {
                pixel.copy_from_slice(&pixels[cover as usize]);
            }
        });
        Self { left: mask.left, top: mask.top, width: mask.width, height: mask.height, data }
    }

    pub fn bounds(&self) -> [i32; 4] {
        [self.left, self.top, self.left + self.width as i32, self.top + self.height as i32]
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    /// The picture blurred, and how many times smaller it is: detail that a
    /// wide blur wipes out needn't be worked on. Needs room around the
    /// picture for the blur to spread into.
    pub fn blurred(&self, radius: f32) -> (Self, i32) {
        let mut out = self.clone();
        let (mut radius, mut smaller) = (radius, 1);
        while radius >= 8.0 {
            out = out.halved();
            radius /= 2.0;
            smaller *= 2;
        }
        let step = (radius / 2.0).round() as usize;
        if step > 0 && !out.is_empty() {
            out.data = blur::<4>(out.data, out.width, step);
        }
        (out, smaller)
    }

    /// Half the size, each pixel the average of four.
    fn halved(&self) -> Self {
        let [left, top, right, bottom] = self.bounds();
        let mut out = Self::new([
            left.div_euclid(2),
            top.div_euclid(2),
            (right + 1).div_euclid(2),
            (bottom + 1).div_euclid(2),
        ]);
        let (left, top) = (out.left * 2 - self.left, out.top * 2 - self.top);
        for_rows(&mut out.data, (out.width * 4).max(1), |y, row| {
            for (x, pixel) in row.chunks_exact_mut(4).enumerate() {
                let mut sums = [2u32; 4];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (x, y) = (x as i32 * 2 + left + dx, y as i32 * 2 + top + dy);
                    if x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height {
                        let at = (y as usize * self.width + x as usize) * 4;
                        for (sum, &value) in sums.iter_mut().zip(&self.data[at..at + 4]) {
                            *sum += value as u32;
                        }
                    }
                }
                for (value, sum) in pixel.iter_mut().zip(sums) {
                    *value = (sum / 4) as u8;
                }
            }
        });
        out
    }

    /// Lays many sprites over an empty picture, in order. Each thread takes
    /// a band of the picture and draws what falls in it, so a hundred small
    /// letters are shared out as well as one big box.
    pub fn assembled([left, top, right, bottom]: [i32; 4], parts: &[(&Sprite, Place, f32)]) -> Self {
        const BAND: i32 = 32;
        let bands = ((bottom - top).max(0) + BAND - 1) / BAND;
        let mut out = Self::new([left, top, right, top + bands * BAND]);
        let width = out.width;
        if width == 0 {
            return out;
        }
        for_rows(&mut out.data, width * 4 * BAND as usize, |band, pixels| {
            let origin = (left as f32, (top + band as i32 * BAND) as f32);
            for &(sprite, place, opacity) in parts {
                let place = Place { to: (place.to.0 - origin.0, place.to.1 - origin.1), ..place };
                draw_with(pixels, width, sprite, place, opacity, false);
            }
        });
        out
    }
}

/// Where a sprite goes: its point `from` lands on `to`, scaled and turned
/// around it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place {
    pub from: (f32, f32),
    pub to: (f32, f32),
    pub scale: f32,
    /// Degrees clockwise.
    pub rotation: f32,
}

impl Place {
    /// Where the sprite says it is.
    pub const HERE: Self = Self { from: (0.0, 0.0), to: (0.0, 0.0), scale: 1.0, rotation: 0.0 };
}

/// Draws a sprite onto a BGRA frame with premultiplied alpha (an opaque
/// frame stays opaque).
pub(crate) fn draw(frame: &mut [u8], frame_width: usize, sprite: &Sprite, place: Place, opacity: f32) {
    draw_with(frame, frame_width, sprite, place, opacity, true);
}

fn draw_with(
    frame: &mut [u8],
    frame_width: usize,
    sprite: &Sprite,
    place: Place,
    opacity: f32,
    threads: bool,
) {
    let strength = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
    if strength == 0 || sprite.is_empty() || frame.is_empty() || place.scale < 0.005 {
        return;
    }
    let from = (place.from.0 - sprite.left as f32, place.from.1 - sprite.top as f32);
    let (dx, dy) = (place.to.0 - from.0, place.to.1 - from.1);
    let whole = |value: f32| (value - value.round()).abs() < 0.01;
    if (place.scale - 1.0).abs() < 1e-4 && place.rotation == 0.0 && whole(dx) && whole(dy) {
        let corner = (dx.round() as i32, dy.round() as i32);
        draw_as_is(frame, frame_width, sprite, corner, strength, threads);
    } else {
        draw_turned(frame, frame_width, sprite, Place { from, ..place }, strength, threads);
    }
}

fn over(under: &mut [u8], pixel: [u32; 4]) {
    let left = 255 - pixel[3];
    for (value, add) in under.iter_mut().zip(pixel) {
        *value = (add + div255(*value as u32 * left)).min(255) as u8;
    }
}

/// Runs `work` on the rows `from..to` of the frame.
fn rows(
    frame: &mut [u8],
    frame_width: usize,
    (from, to): (usize, usize),
    threads: bool,
    work: impl Fn(usize, &mut [u8]) + Sync,
) {
    let row = frame_width * 4;
    let part = &mut frame[from * row..to * row];
    if !threads {
        for (y, line) in part.chunks_exact_mut(row).enumerate() {
            work(from + y, line);
        }
    } else {
        for_rows(part, row, |y, line| work(from + y, line));
    }
}

fn draw_as_is(
    frame: &mut [u8],
    frame_width: usize,
    sprite: &Sprite,
    (dx, dy): (i32, i32),
    strength: u32,
    threads: bool,
) {
    let frame_height = frame.len() / (frame_width * 4);
    let clip = |start: i32, length: usize, limit: usize| {
        let from = start.clamp(0, limit as i32) as usize;
        (from, (start.saturating_add(length as i32)).clamp(from as i32, limit as i32) as usize)
    };
    let (x0, x1) = clip(dx, sprite.width, frame_width);
    let (y0, y1) = clip(dy, sprite.height, frame_height);
    if x0 == x1 {
        return;
    }
    let threads = threads && (y1 - y0) * (x1 - x0) >= WORTH_THREADS;
    rows(frame, frame_width, (y0, y1), threads, |y, line| {
        let start = ((y as i32 - dy) as usize * sprite.width + (x0 as i32 - dx) as usize) * 4;
        let source = &sprite.data[start..start + (x1 - x0) * 4];
        for (under, pixel) in line[x0 * 4..x1 * 4].chunks_exact_mut(4).zip(source.chunks_exact(4)) {
            match pixel[3] {
                0 => {}
                255 if strength == 255 => under.copy_from_slice(pixel),
                _ if strength == 255 => over(under, std::array::from_fn(|c| pixel[c] as u32)),
                _ => over(under, std::array::from_fn(|c| div255(pixel[c] as u32 * strength))),
            }
        }
    });
}

fn draw_turned(
    frame: &mut [u8],
    frame_width: usize,
    sprite: &Sprite,
    place: Place,
    strength: u32,
    threads: bool,
) {
    let from = place.from;
    let frame_height = frame.len() / (frame_width * 4);
    let (sin, cos) = place.rotation.to_radians().sin_cos();
    let (width, height) = (sprite.width as f32, sprite.height as f32);
    let corners = [(0.0, 0.0), (width, 0.0), (0.0, height), (width, height)].map(|(x, y)| {
        let (x, y) = ((x - from.0) * place.scale, (y - from.1) * place.scale);
        (place.to.0 + x * cos - y * sin, place.to.1 + x * sin + y * cos)
    });
    let span = |values: [f32; 4], limit: usize| {
        let low = values.iter().copied().fold(f32::INFINITY, f32::min).floor() - 1.0;
        let high = values.iter().copied().fold(f32::NEG_INFINITY, f32::max).ceil() + 1.0;
        (low.clamp(0.0, limit as f32) as usize, high.clamp(0.0, limit as f32) as usize)
    };
    let (x0, x1) = span(corners.map(|corner| corner.0), frame_width);
    let (y0, y1) = span(corners.map(|corner| corner.1), frame_height);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    // Walk the frame and look back into the sprite, in 1/65536 pixels.
    let fixed = |value: f32| (value as f64 * 65536.0) as i64;
    let (step_x, step_y) = (fixed(cos / place.scale), fixed(-sin / place.scale));
    let (sprite_width, sprite_height) = (sprite.width as i64, sprite.height as i64);
    let threads = threads && (y1 - y0) * (x1 - x0) >= WORTH_THREADS;
    rows(frame, frame_width, (y0, y1), threads, |y, line| {
        let (x, y) = (x0 as f32 + 0.5 - place.to.0, y as f32 + 0.5 - place.to.1);
        let mut u = fixed((x * cos + y * sin) / place.scale + from.0 - 0.5);
        let mut v = fixed((y * cos - x * sin) / place.scale + from.1 - 0.5);
        for under in line[x0 * 4..x1 * 4].chunks_exact_mut(4) {
            let (column, row) = (u >> 16, v >> 16);
            let (right, below) = (((u >> 8) & 255) as u32, ((v >> 8) & 255) as u32);
            u += step_x;
            v += step_y;
            if column < -1 || row < -1 || column >= sprite_width || row >= sprite_height {
                continue;
            }
            let mut mixed = [32768u32; 4];
            for (x, y, weight) in [
                (column, row, (256 - right) * (256 - below)),
                (column + 1, row, right * (256 - below)),
                (column, row + 1, (256 - right) * below),
                (column + 1, row + 1, right * below),
            ] {
                if weight > 0 && x >= 0 && y >= 0 && x < sprite_width && y < sprite_height {
                    let at = (y * sprite_width + x) as usize * 4;
                    for (sum, &value) in mixed.iter_mut().zip(&sprite.data[at..at + 4]) {
                        *sum += value as u32 * weight;
                    }
                }
            }
            if mixed[3] >= 65536 {
                over(under, mixed.map(|sum| div255((sum >> 16) * strength)));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::{Shape, ShapeKind};

    fn dot() -> Mask {
        let mut mask = Mask::new(10, 10, 11, 11);
        mask.add(10, 10, 1.0);
        mask
    }

    #[test]
    fn growing_makes_a_disc() {
        let grown = dot().grown(5.0);
        let at = |x: i32, y: i32| grown.data[(y - grown.top) as usize * grown.width + (x - grown.left) as usize];
        assert_eq!((at(10, 10), at(14, 10), at(10, 6)), (255, 255, 255));
        assert_eq!((at(14, 14), at(16, 10)), (0, 0));
    }

    #[test]
    fn blurring_spreads_without_losing_any() {
        let mask = Mask::from_distance([0.0, 0.0, 40.0, 40.0], true, |_, _| -1.0);
        let total = |mask: &Mask| mask.data.iter().map(|&v| v as f64).sum::<f64>();
        let soft = mask.blurred(8.0);
        assert!((total(&soft) / total(&mask) - 1.0).abs() < 0.01);
        assert!(soft.data[(soft.height / 2) * soft.width + 8] < 200);
    }

    #[test]
    fn turning_a_quarter_moves_right_to_down() {
        let sprite = Sprite::from_mask(&Mask::from_distance([0.0, 0.0, 20.0, 4.0], true, |_, _| -1.0), 0xFF0000, 1.0);
        let mut frame = vec![0u8; 64 * 64 * 4];
        let place = Place { from: (0.0, 2.0), to: (32.0, 32.0), scale: 1.0, rotation: 90.0 };
        draw(&mut frame, 64, &sprite, place, 1.0);
        let red = |x: usize, y: usize| frame[(y * 64 + x) * 4 + 2];
        assert_eq!((red(32, 45), red(45, 32), red(32, 20)), (255, 0, 0));
    }

    #[test]
    fn half_opacity_is_half_way() {
        let sprite = Sprite::from_mask(&dot(), 0xFFFFFF, 1.0);
        let mut frame = [0u8, 0, 0, 255].repeat(32 * 32);
        draw(&mut frame, 32, &sprite, Place::HERE, 0.5);
        assert_eq!(frame[(10 * 32 + 10) * 4..][..4], [128, 128, 128, 255]);
    }

    #[test]
    fn skipping_ahead_changes_no_pixel() {
        for kind in ShapeKind::ALL {
            let shape = Shape::new(kind);
            for line in [0.0, 9.0] {
                let far = |x: f32, y: f32| {
                    let far = shape.distance(x - 70.3, y - 45.6, 130.0, 81.0);
                    if line > 0.0 { far.abs() - line / 2.0 } else { far }
                };
                let area = [0.0, 0.0, 141.0, 92.0];
                let (quick, slow) =
                    (Mask::from_distance(area, shape.is_exact(), far), Mask::from_distance(area, false, far));
                assert!(quick.data == slow.data, "{kind:?}");
            }
        }
    }
}
