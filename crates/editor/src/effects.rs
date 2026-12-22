//! Effects laid on a clip's picture, each with its own strength. Sizes are
//! fractions of the picture, and what moves depends only on the time into
//! the clip, so the preview and the export match frame by frame.

use serde::{Deserialize, Serialize};

use media::VideoFrame;

use crate::pixels::{Pixels, blur, for_rows, lerp, pixel, resample, shrink};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EffectKind {
    Blur,
    ZoomBlur,
    Sharpen,
    Pixelate,
    Grain,
    Glitch,
    RgbSplit,
    EdgeGlow,
    MirrorTile,
    OldFilm,
    Shake,
    Flash,
    VignettePulse,
}

impl EffectKind {
    pub const ALL: [Self; 13] = [
        Self::Blur,
        Self::ZoomBlur,
        Self::Sharpen,
        Self::Pixelate,
        Self::Grain,
        Self::Glitch,
        Self::RgbSplit,
        Self::EdgeGlow,
        Self::MirrorTile,
        Self::OldFilm,
        Self::Shake,
        Self::Flash,
        Self::VignettePulse,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Blur => "Blur",
            Self::ZoomBlur => "Zoom blur",
            Self::Sharpen => "Sharpen",
            Self::Pixelate => "Pixelate",
            Self::Grain => "Grain",
            Self::Glitch => "Glitch",
            Self::RgbSplit => "RGB split",
            Self::EdgeGlow => "Edge glow",
            Self::MirrorTile => "Mirror tile",
            Self::OldFilm => "Old film",
            Self::Shake => "Shake",
            Self::Flash => "Flash",
            Self::VignettePulse => "Vignette pulse",
        }
    }

    /// Whether it changes from frame to frame on a still picture.
    pub fn moves(self) -> bool {
        matches!(
            self,
            Self::Grain | Self::Glitch | Self::OldFilm | Self::Shake | Self::Flash | Self::VignettePulse
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Effect {
    pub kind: EffectKind,
    /// 0 (nothing) to 1.
    pub intensity: f32,
}

impl Effect {
    /// The effect at a strength that shows without overdoing it.
    pub fn new(kind: EffectKind) -> Self {
        Self { kind, intensity: 0.5 }
    }
}

/// Lays `effects` on the picture in order, `time` seconds into its clip.
pub fn apply(effects: &[Effect], time: f64, frame: &mut VideoFrame) {
    if frame.width == 0 || frame.height == 0 {
        return;
    }
    for effect in effects {
        let strength = effect.intensity.clamp(0.0, 1.0);
        if strength > 0.0 {
            lay(effect.kind, strength, time, frame);
        }
    }
}

fn lay(kind: EffectKind, strength: f32, time: f64, frame: &mut VideoFrame) {
    let (width, height) = (frame.width as usize, frame.height as usize);
    let short = width.min(height) as f32;
    let bgra = &mut frame.bgra;
    match kind {
        EffectKind::Blur => blur(bgra, width, height, strength * short * 0.04),
        EffectKind::ZoomBlur => zoom_blur(bgra, width, height, strength),
        EffectKind::Sharpen => sharpen(bgra, width, height, strength),
        EffectKind::Pixelate => pixelate(bgra, width, height, strength),
        EffectKind::Grain => grain(bgra, width, height, strength * 0.35, time),
        EffectKind::Glitch => glitch(bgra, width, height, strength, time),
        EffectKind::RgbSplit => {
            let shift = (strength * width as f32 * 0.025).round() as isize;
            let from = bgra.clone();
            for_rows(bgra, width * 4, |y, out| {
                split_row(&from[y * width * 4..][..width * 4], out, 0, shift);
            });
        }
        EffectKind::EdgeGlow => edge_glow(bgra, width, height, strength),
        EffectKind::MirrorTile => mirror_tile(bgra, width, height, strength),
        EffectKind::OldFilm => old_film(bgra, width, height, strength, time),
        EffectKind::Shake => {
            // Two swings out of step in each direction never look regular.
            let swing = |a: f64, b: f64| ((time * a).sin() * 0.6 + (time * b).sin() * 0.4) as f32;
            let reach = strength * 0.04 * short;
            // Grown just enough that the edges stay out of view.
            let step = (1.0 - 2.0 * reach / width as f32, 1.0 - 2.0 * reach / height as f32);
            let origin = (reach * (1.0 + swing(41.0, 67.0)), reach * (1.0 + swing(53.0, 37.0)));
            let from = bgra.clone();
            resample(Pixels { bgra: &from, width, height }, bgra, width, origin, step);
        }
        EffectKind::Flash => {
            // Twice a second: sudden, then fading.
            let fading = 1.0 - (time * 2.0).rem_euclid(1.0) as f32;
            let light = (strength * fading.powi(3) * 230.0).round() as u32;
            if light > 0 {
                for_rows(bgra, width * 4, |_, out| {
                    for out in out.chunks_exact_mut(4) {
                        let white = u32::from(out[3]) * 0x0101_0101;
                        out.copy_from_slice(&lerp(pixel(out, 0), white, light).to_le_bytes());
                    }
                });
            }
        }
        EffectKind::VignettePulse => {
            let pulse = 0.6 - 0.4 * (time * std::f64::consts::TAU).cos() as f32;
            vignette(bgra, width, height, strength * pulse);
        }
    }
}

/// A number that looks random but is the same every time.
fn hash(a: u32, b: u32, c: u32) -> u32 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77) ^ c.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

/// Which of `per_second` moments `time` is in.
fn slot(time: f64, per_second: f64) -> u32 {
    (time * per_second + 1e-6).floor() as i64 as u32
}

/// Averages 16 points on the way to the middle: four, then four of those.
fn zoom_blur(bgra: &mut Vec<u8>, width: usize, height: usize, strength: f32) {
    const EVEN: u32 = 0x00FF_00FF;
    let step = (1.0 - strength * 0.22).powf(1.0 / 15.0);
    let mut from = bgra.clone();
    for points in [[0, 4, 8, 12], [0, 1, 2, 3]] {
        // The columns and lines each point takes from.
        let toward = |size: usize| {
            let middle = size as f32 / 2.0;
            points.map(|point| -> Vec<u32> {
                let scale = step.powi(point);
                (0..size).map(|at| (middle + (at as f32 + 0.5 - middle) * scale) as u32).collect()
            })
        };
        let ([a, b, c, d], lines) = (toward(width), toward(height));
        for_rows(bgra, width * 4, |y, out| {
            let line = |point: usize| &from[lines[point][y] as usize * width * 4..][..width * 4];
            let (first, second, third, fourth) = (line(0), line(1), line(2), line(3));
            for (x, out) in out.chunks_exact_mut(4).enumerate() {
                let four = [
                    pixel(first, a[x] as usize),
                    pixel(second, b[x] as usize),
                    pixel(third, c[x] as usize),
                    pixel(fourth, d[x] as usize),
                ];
                // Two channels to a number, with room to add.
                let low: u32 = four.iter().map(|value| value & EVEN).sum();
                let high: u32 = four.iter().map(|value| (value >> 8) & EVEN).sum();
                let value = (((low + 0x0002_0002) >> 2) & EVEN) | ((((high + 0x0002_0002) >> 2) & EVEN) << 8);
                out.copy_from_slice(&value.to_le_bytes());
            }
        });
        from.copy_from_slice(bgra);
    }
}

/// How far apart neighbors are for effects that look at edges: a pixel at
/// 720p, and as much of the picture at any size.
fn reach(width: usize, height: usize) -> usize {
    ((width.min(height) as f32 / 720.0).round() as usize).max(1)
}

/// Each pixel with its neighbors to the left, right, above and below.
fn with_neighbors(bgra: &mut Vec<u8>, width: usize, height: usize, work: impl Fn(&mut [u8], [&[u8]; 4]) + Sync) {
    let from = bgra.clone();
    let reach = reach(width, height);
    for_rows(bgra, width * 4, |y, out| {
        let line = |y: usize| &from[y * width * 4..][..width * 4];
        let (above, here, below) = (line(y.saturating_sub(reach)), line(y), line((y + reach).min(height - 1)));
        for (x, out) in out.chunks_exact_mut(4).enumerate() {
            let at = |line, x: usize| -> &[u8] {
                let line: &[u8] = line;
                &line[x * 4..x * 4 + 4]
            };
            let sides = [
                at(here, x.saturating_sub(reach)),
                at(here, (x + reach).min(width - 1)),
                at(above, x),
                at(below, x),
            ];
            work(out, sides);
        }
    });
}

fn sharpen(bgra: &mut Vec<u8>, width: usize, height: usize, strength: f32) {
    let much = (strength * 400.0) as i32;
    with_neighbors(bgra, width, height, |out, sides| {
        let alpha = out[3] as i32;
        for c in 0..3 {
            let value = out[c] as i32;
            let around: i32 = sides.iter().map(|side| side[c] as i32).sum();
            out[c] = (value + (((value * 4 - around) * much) >> 10)).clamp(0, alpha) as u8;
        }
    });
}

/// Outlines light up in their own color while the rest dims.
fn edge_glow(bgra: &mut Vec<u8>, width: usize, height: usize, strength: f32) {
    let glow = (strength * 640.0) as i32;
    let keep = 256 - (strength * 170.0) as i32;
    // Bluish, so outlines of gray things glow too.
    const TINT: [i32; 3] = [255, 150, 200];
    with_neighbors(bgra, width, height, |out, [left, right, above, below]| {
        let alpha = out[3] as i32;
        let luma = |p: &[u8]| (p[0] as i32 * 29 + p[1] as i32 * 150 + p[2] as i32 * 77) >> 8;
        let edge = ((luma(left) - luma(right)).abs() + (luma(above) - luma(below)).abs()).min(255);
        let light = (edge * glow) >> 8;
        for c in 0..3 {
            let value = out[c] as i32;
            out[c] = (((value * keep) >> 8) + ((light * (TINT[c] + value)) >> 8)).clamp(0, alpha) as u8;
        }
    });
}

fn pixelate(bgra: &mut Vec<u8>, width: usize, height: usize, strength: f32) {
    // Counted in blocks, so every size of the picture gets the same ones.
    let short = width.min(height);
    let blocks = 1.0 / (0.008 + 0.09 * strength);
    let across = |size: usize| ((blocks * size as f32 / short as f32).round() as usize).clamp(1, size);
    let (columns, lines) = (across(width), across(height));
    let small = shrink(Pixels { bgra, width, height }, columns, lines);
    for_rows(bgra, width * 4, |y, out| {
        let line = &small[y * lines / height * columns * 4..][..columns * 4];
        for (x, out) in out.chunks_exact_mut(4).enumerate() {
            let at = x * columns / width * 4;
            out.copy_from_slice(&line[at..at + 4]);
        }
    });
}

fn grain(bgra: &mut [u8], width: usize, height: usize, strength: f32, time: f64) {
    let moment = slot(time, 24.0);
    // Grains are a fixed part of the picture; small pictures have pixels
    // bigger than that.
    let short = width.min(height).max(1);
    let grains = short.min(720);
    let columns: Vec<u32> = (0..width).map(|x| (x * grains / short) as u32).collect();
    let much = (strength * 256.0) as i32;
    for_rows(bgra, width * 4, |y, out| {
        let line = (y * grains / short) as u32;
        for (out, column) in out.chunks_exact_mut(4).zip(&columns) {
            let noise = (((hash(*column, line, moment) & 255) as i32 - 128) * much) >> 8;
            let alpha = out[3] as i32;
            for value in &mut out[..3] {
                *value = (*value as i32 + noise).clamp(0, alpha) as u8;
            }
        }
    });
}

/// One row moved sideways by `shift`, red and blue pulled `split` apart to
/// either side. What leaves on one side holds the edge.
fn split_row(from: &[u8], out: &mut [u8], shift: isize, split: isize) {
    let last = (from.len() / 4) as isize - 1;
    let at = |x: isize| x.clamp(0, last) as usize * 4;
    for (x, out) in out.chunks_exact_mut(4).enumerate() {
        let x = x as isize - shift;
        let (blue, here, red) = (at(x - split), at(x), at(x + split));
        let alpha = from[here + 3];
        out[0] = from[blue].min(alpha);
        out[1] = from[here + 1];
        out[2] = from[red + 2].min(alpha);
        out[3] = alpha;
    }
}

/// Bands of the picture jump sideways with their colors apart, in bursts.
fn glitch(bgra: &mut Vec<u8>, width: usize, height: usize, strength: f32, time: f64) {
    const BANDS: usize = 30;
    let moment = slot(time, 12.0);
    let split = (strength * width as f32 * 0.012).round() as isize;
    let from = bgra.clone();
    for_rows(bgra, width * 4, |y, out| {
        // Neighboring bands often move together.
        let band = (y * BANDS / height) as u32;
        let dice = hash(band / (1 + hash(band / 5, 3, moment) % 4), 7, moment);
        let from = &from[y * width * 4..][..width * 4];
        if dice % 100 < 15 + (strength * 35.0) as u32 {
            let far = ((dice >> 8) & 255) as f32 / 127.5 - 1.0;
            let shift = (far * strength * width as f32 * 0.12).round() as isize;
            split_row(from, out, shift, split * 2);
        } else {
            split_row(from, out, 0, split);
        }
    });
}

/// Repeats the picture smaller in every direction, each copy mirroring the
/// one beside it.
fn mirror_tile(bgra: &mut Vec<u8>, width: usize, height: usize, strength: f32) {
    let scale = 1.0 + strength * 2.0;
    let small = |size: usize| ((size as f32 / scale).round() as usize).clamp(1, size);
    let (w, h) = (small(width), small(height));
    let tile = shrink(Pixels { bgra, width, height }, w, h);
    // Where each pixel falls in the tile, one of them in the middle.
    let place = |size: usize, tile: usize| -> Vec<usize> {
        let start = (size - tile) as isize / 2;
        (0..size as isize)
            .map(|at| {
                let at = (at - start).rem_euclid(2 * tile as isize) as usize;
                if at < tile { at } else { 2 * tile - 1 - at }
            })
            .collect()
    };
    let (columns, lines) = (place(width, w), place(height, h));
    for_rows(bgra, width * 4, |y, out| {
        let line = &tile[lines[y] * w * 4..][..w * 4];
        for (out, x) in out.chunks_exact_mut(4).zip(&columns) {
            out.copy_from_slice(&line[x * 4..x * 4 + 4]);
        }
    });
}

/// Darkens toward the corners.
fn vignette(bgra: &mut [u8], width: usize, height: usize, strength: f32) {
    // Distance from the middle, squared: 128 at each edge, 256 in a corner.
    let far = |size: usize| -> Vec<usize> {
        (0..size)
            .map(|at| {
                let d = (at as f32 + 0.5) / size as f32 * 2.0 - 1.0;
                (d * d * 128.0) as usize
            })
            .collect()
    };
    let (columns, lines) = (far(width), far(height));
    let shade: Vec<u32> = (0..=256)
        .map(|d| 256 - (strength * 0.95 * (d as f32 / 256.0).powf(1.3) * 256.0) as u32)
        .collect();
    for_rows(bgra, width * 4, |y, out| {
        for (out, x) in out.chunks_exact_mut(4).zip(&columns) {
            let shade = shade[x + lines[y]];
            for value in &mut out[..3] {
                *value = ((*value as u32 * shade) >> 8) as u8;
            }
        }
    });
}

/// Yellowed, flickering, scratched and grainy.
fn old_film(bgra: &mut [u8], width: usize, height: usize, strength: f32, time: f64) {
    let moment = slot(time, 12.0);
    let much = (strength * 256.0) as i32;
    let flicker = 256 + (((hash(moment, 1, 1) & 63) as i32 - 40) * much >> 8);
    // Up to three scratches, each in place for a moment.
    let thick = (width as f32 / 900.0).ceil() as usize;
    let scratches: Vec<usize> = (0..3)
        .filter(|n| hash(moment / 3, *n, 2) % 100 < 45)
        .map(|n| hash(moment / 3, n, 3) as usize % 1000 * width / 1000)
        .collect();
    for_rows(bgra, width * 4, |_, out| {
        for out in out.chunks_exact_mut(4) {
            let alpha = out[3] as i32;
            let luma = (out[0] as i32 * 29 + out[1] as i32 * 150 + out[2] as i32 * 77) >> 8;
            for (value, warm) in out.iter_mut().zip([185, 235, 268]) {
                let old = (luma * warm) >> 8;
                let mixed = *value as i32 + (((old - *value as i32) * much) >> 8);
                *value = ((mixed * flicker) >> 8).clamp(0, alpha) as u8;
            }
        }
        for start in &scratches {
            for out in out[start * 4..].chunks_exact_mut(4).take(thick) {
                let white = u32::from(out[3]) * 0x0101_0101;
                out.copy_from_slice(&lerp(pixel(out, 0), white, much as u32 * 100 >> 8).to_le_bytes());
            }
        }
    });
    grain(bgra, width, height, strength * 0.25, time);
    vignette(bgra, width, height, strength * 0.6);
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (usize, usize) = (320, 180);

    /// A colorful picture with a see-through left edge.
    fn picture((width, height): (usize, usize)) -> VideoFrame {
        let bgra = (0..height)
            .flat_map(|y| {
                (0..width).flat_map(move |x| {
                    if x * 20 < width {
                        return [0; 4];
                    }
                    let square = (x * 16 / width + y * 9 / height) % 2;
                    [(x * 255 / width) as u8, (y * 255 / height) as u8, (square * 200) as u8, 255]
                })
            })
            .collect();
        VideoFrame { width: width as u32, height: height as u32, bgra, time: 0.0 }
    }

    fn after(kind: EffectKind, intensity: f32, time: f64, size: (usize, usize)) -> VideoFrame {
        let mut frame = picture(size);
        apply(&[Effect { kind, intensity }], time, &mut frame);
        frame
    }

    fn difference(a: &[u8], b: &[u8]) -> f64 {
        assert_eq!(a.len(), b.len());
        a.iter().zip(b).map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / a.len() as f64
    }

    #[test]
    fn every_effect_shows_and_repeats_exactly() {
        let plain = picture(SIZE);
        for kind in EffectKind::ALL {
            let first = after(kind, 1.0, 0.3, SIZE);
            assert!(difference(&first.bgra, &plain.bgra) > 0.4, "{kind:?} does nothing");
            assert_eq!(first.bgra, after(kind, 1.0, 0.3, SIZE).bgra, "{kind:?} isn't steady");
            assert_eq!(after(kind, 0.0, 0.3, SIZE).bgra, plain.bgra, "{kind:?} at nothing");
            let later = after(kind, 1.0, 0.8 + 1.0 / 7.0, SIZE);
            assert_eq!(later.bgra != first.bgra, kind.moves(), "{kind:?} over time");
            assert!(
                first.bgra.chunks_exact(4).all(|p| p[..3].iter().all(|c| *c <= p[3])),
                "{kind:?} breaks premultiplied alpha"
            );
        }
    }

    #[test]
    fn preview_and_export_sizes_match() {
        let big = (SIZE.0 * 4, SIZE.1 * 4);
        for kind in EffectKind::ALL {
            // These work on details finer than the small picture has.
            if matches!(kind, EffectKind::Grain | EffectKind::Sharpen | EffectKind::EdgeGlow) {
                continue;
            }
            let small = after(kind, 0.6, 0.35, SIZE);
            let large = after(kind, 0.6, 0.35, big);
            let shrunk = shrink(Pixels { bgra: &large.bgra, width: big.0, height: big.1 }, SIZE.0, SIZE.1);
            let off = difference(&small.bgra, &shrunk);
            assert!(off < 9.0, "{kind:?} is {off} off");
        }
    }

    #[test]
    fn tiny_pictures_are_fine() {
        for kind in EffectKind::ALL {
            for size in [(1, 1), (2, 5), (7, 2)] {
                after(kind, 1.0, 0.1, size);
            }
        }
    }
}
