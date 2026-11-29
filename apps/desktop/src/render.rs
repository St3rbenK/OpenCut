//! Builds a timeline frame from decoded video: each source fit and
//! centered on black, and during a transition the two blended. The preview
//! and the export both use this, so they show the same picture.

use std::collections::HashMap;
use std::path::PathBuf;

use media::{VideoDecoder, VideoFrame};

use crate::video_track::{FramePlan, FrameSource, Overlay, TransitionKind};

/// Open decoders, one per file and side of a transition (so a transition
/// within one file doesn't seek back and forth).
pub(crate) struct Decoders {
    size: (u32, u32),
    upscale: bool,
    open: HashMap<(PathBuf, u8, bool), VideoDecoder>,
}

impl Decoders {
    pub(crate) fn new(size: (u32, u32), upscale: bool) -> Self {
        Self {
            size,
            upscale,
            open: HashMap::new(),
        }
    }

    pub(crate) fn size(&self) -> (u32, u32) {
        self.size
    }

    fn frame(&mut self, source: &FrameSource, side: u8) -> Option<VideoFrame> {
        let key = (source.path.clone(), side, source.fill);
        if !self.open.contains_key(&key) {
            if self.open.len() >= 8 {
                self.open.clear();
            }
            let decoder = VideoDecoder::open(&source.path, self.size.0, self.size.1).ok()?;
            let decoder = if source.fill {
                decoder.with_cover()
            } else if self.upscale {
                decoder.with_upscale()
            } else {
                decoder
            };
            self.open.insert(key.clone(), decoder);
        }
        self.open.get_mut(&key)?.frame_at(source.time).ok().flatten()
    }

    /// The finished frame: `plan` for the main track, then each overlay
    /// on top in order. BGRA at the decoders' size.
    pub(crate) fn render_with(&mut self, plan: &FramePlan, overlays: &[Overlay]) -> Vec<u8> {
        let mut canvas = self.render(plan);
        let (width, height) = self.size;
        for (index, overlay) in overlays.iter().enumerate() {
            let side = 2 + index.min(200) as u8;
            if let Some(frame) = self.frame(&overlay.source, side) {
                paste_scaled(&mut canvas, width, height, &frame, overlay.scale, overlay.position);
            }
        }
        canvas
    }

    /// The main track's frame for `plan`, BGRA at the decoders' size.
    pub(crate) fn render(&mut self, plan: &FramePlan) -> Vec<u8> {
        let (width, height) = self.size;
        match plan {
            FramePlan::Black => layer(width, height, None),
            FramePlan::Single(source) => {
                let frame = self.frame(source, 0);
                layer(width, height, frame.as_ref())
            }
            FramePlan::Blend {
                from,
                to,
                kind,
                progress,
            } => {
                let from = from.as_ref().and_then(|source| self.frame(source, 0));
                let to = to.as_ref().and_then(|source| self.frame(source, 1));
                let a = layer(width, height, from.as_ref());
                let b = layer(width, height, to.as_ref());
                blend(*kind, *progress, &a, &b, width, height)
            }
        }
    }
}

/// Black with `frame` centered on it; a frame bigger than the canvas
/// (filling it) is cropped around its center.
pub(crate) fn layer(width: u32, height: u32, frame: Option<&VideoFrame>) -> Vec<u8> {
    let mut canvas = [0u8, 0, 0, 255].repeat(width as usize * height as usize);
    let Some(frame) = frame else {
        return canvas;
    };
    let w = frame.width.min(width) as usize;
    let h = frame.height.min(height) as usize;
    let left = (width as usize - w) / 2;
    let top = (height as usize - h) / 2;
    let crop_x = (frame.width as usize - w) / 2;
    let crop_y = (frame.height as usize - h) / 2;
    let source_row = frame.width as usize * 4;
    for y in 0..h {
        let row = (crop_y + y) * source_row + crop_x * 4;
        let src = &frame.bgra[row..row + w * 4];
        let start = ((top + y) * width as usize + left) * 4;
        canvas[start..start + w * 4].copy_from_slice(src);
    }
    canvas
}

/// Pastes `frame` scaled by `scale`, centered on `position` (0..1 of the
/// canvas) and kept inside it. Bilinear sampling.
pub(crate) fn paste_scaled(
    canvas: &mut [u8],
    width: u32,
    height: u32,
    frame: &VideoFrame,
    scale: f32,
    position: (f32, f32),
) {
    let target_w = ((frame.width as f32 * scale).round() as usize).clamp(1, width as usize);
    let target_h = ((frame.height as f32 * scale).round() as usize).clamp(1, height as usize);
    let (w, h) = (width as usize, height as usize);
    let left = ((position.0 * w as f32 - target_w as f32 / 2.0).round() as isize)
        .clamp(0, (w - target_w) as isize) as usize;
    let top = ((position.1 * h as f32 - target_h as f32 / 2.0).round() as isize)
        .clamp(0, (h - target_h) as isize) as usize;
    let (sw, sh) = (frame.width as usize, frame.height as usize);
    let sample = |x: usize, y: usize, channel: usize| frame.bgra[(y * sw + x) * 4 + channel] as f32;
    for ty in 0..target_h {
        let fy = ((ty as f32 + 0.5) * sh as f32 / target_h as f32 - 0.5).clamp(0.0, (sh - 1) as f32);
        let (y0, wy) = (fy.floor() as usize, fy.fract());
        let y1 = (y0 + 1).min(sh - 1);
        for tx in 0..target_w {
            let fx = ((tx as f32 + 0.5) * sw as f32 / target_w as f32 - 0.5).clamp(0.0, (sw - 1) as f32);
            let (x0, wx) = (fx.floor() as usize, fx.fract());
            let x1 = (x0 + 1).min(sw - 1);
            let out = ((top + ty) * w + left + tx) * 4;
            for channel in 0..3 {
                let top_row = sample(x0, y0, channel) * (1.0 - wx) + sample(x1, y0, channel) * wx;
                let bottom_row = sample(x0, y1, channel) * (1.0 - wx) + sample(x1, y1, channel) * wx;
                canvas[out + channel] = (top_row * (1.0 - wy) + bottom_row * wy).round() as u8;
            }
            canvas[out + 3] = 255;
        }
    }
}

/// `a` giving way to `b` at `progress` (0 → 1).
pub(crate) fn blend(
    kind: TransitionKind,
    progress: f32,
    a: &[u8],
    b: &[u8],
    width: u32,
    height: u32,
) -> Vec<u8> {
    let p = progress.clamp(0.0, 1.0);
    let (w, h) = (width as usize, height as usize);
    match kind {
        TransitionKind::Dissolve => mix(a, b, p),
        TransitionKind::FadeBlack => {
            let black = [0u8, 0, 0, 255].repeat(w * h);
            if p < 0.5 {
                mix(a, &black, p * 2.0)
            } else {
                mix(&black, b, p * 2.0 - 1.0)
            }
        }
        TransitionKind::WipeLeft => {
            // `b` is revealed from the left edge.
            let edge = (p * w as f32).round() as usize;
            let mut out = a.to_vec();
            for y in 0..h {
                let row = y * w * 4;
                out[row..row + edge * 4].copy_from_slice(&b[row..row + edge * 4]);
            }
            out
        }
        TransitionKind::SlideLeft => {
            // `a` slides out to the left as `b` pushes in from the right.
            let shift = (p * w as f32).round() as usize;
            let mut out = vec![0u8; w * h * 4];
            for y in 0..h {
                let row = y * w * 4;
                let keep = w - shift;
                out[row..row + keep * 4].copy_from_slice(&a[row + shift * 4..row + w * 4]);
                out[row + keep * 4..row + w * 4].copy_from_slice(&b[row..row + shift * 4]);
            }
            out
        }
    }
}

fn mix(a: &[u8], b: &[u8], t: f32) -> Vec<u8> {
    let t = (t.clamp(0.0, 1.0) * 256.0) as u32;
    a.iter()
        .zip(b)
        .map(|(&a, &b)| ((a as u32 * (256 - t) + b as u32 * t) >> 8) as u8)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(value: u8, w: usize, h: usize) -> Vec<u8> {
        [value, value, value, 255].repeat(w * h)
    }

    #[test]
    fn blends_match_their_names() {
        let (w, h) = (10, 2);
        let a = solid(0, w, h);
        let b = solid(200, w, h);
        let at = |out: &[u8], x: usize| out[x * 4];

        let half = blend(TransitionKind::Dissolve, 0.5, &a, &b, w as u32, h as u32);
        assert_eq!(at(&half, 5), 100);

        let fade = blend(TransitionKind::FadeBlack, 0.5, &b, &b, w as u32, h as u32);
        assert_eq!(at(&fade, 5), 0, "black in the middle");

        let wipe = blend(TransitionKind::WipeLeft, 0.3, &a, &b, w as u32, h as u32);
        assert_eq!((at(&wipe, 2), at(&wipe, 3)), (200, 0));

        let mut ramp = vec![0u8; w * h * 4];
        for x in 0..w {
            ramp[x * 4] = x as u8;
        }
        let slide = blend(TransitionKind::SlideLeft, 0.2, &ramp, &b, w as u32, 1);
        assert_eq!((at(&slide, 0), at(&slide, 7), at(&slide, 8)), (2, 9, 200));
    }

    #[test]
    fn layer_centers_the_frame() {
        let frame = VideoFrame {
            width: 2,
            height: 2,
            bgra: [9u8, 9, 9, 255].repeat(4),
            time: 0.0,
        };
        let out = layer(4, 2, Some(&frame));
        let px = |x: usize| out[x * 4];
        assert_eq!((px(0), px(1), px(2), px(3)), (0, 9, 9, 0));
    }

    #[test]
    fn overlays_paste_scaled_and_placed() {
        let frame = VideoFrame {
            width: 4,
            height: 4,
            bgra: [200u8, 200, 200, 255].repeat(16),
            time: 0.0,
        };
        let mut canvas = [0u8, 0, 0, 255].repeat(8 * 8);
        // Half size in the top-right corner (pushed inside the frame).
        paste_scaled(&mut canvas, 8, 8, &frame, 0.5, (1.0, 0.0));
        let px = |x: usize, y: usize| canvas[(y * 8 + x) * 4];
        assert_eq!((px(6, 0), px(7, 1)), (200, 200));
        assert_eq!((px(5, 0), px(6, 2)), (0, 0));
    }

    #[test]
    fn a_filling_frame_is_cropped_around_its_center() {
        // 6 wide, 2 high: columns 0..6 hold their own index.
        let mut bgra = Vec::new();
        for _ in 0..2 {
            for x in 0..6u8 {
                bgra.extend_from_slice(&[x, x, x, 255]);
            }
        }
        let frame = VideoFrame { width: 6, height: 2, bgra, time: 0.0 };
        let out = layer(2, 2, Some(&frame));
        assert_eq!((out[0], out[4]), (2, 3), "the middle two columns");
    }
}
