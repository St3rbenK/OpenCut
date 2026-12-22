//! Builds a timeline frame from decoded video: each source fit and
//! centered on black, and during a transition the two blended. The preview
//! and the export both use this, so they show the same picture.

use std::collections::HashMap;
use std::path::PathBuf;

use media::{VideoDecoder, VideoFrame};

use crate::look::{Look, apply, for_rows};
use crate::video_track::{FramePlan, FrameSource, Overlay, TransitionKind};

/// Open decoders, one per file and side of a transition (so a transition
/// within one file doesn't seek back and forth).
pub struct Decoders {
    size: (u32, u32),
    upscale: bool,
    open: HashMap<(PathBuf, u8, bool), VideoDecoder>,
}

impl Decoders {
    pub fn new(size: (u32, u32), upscale: bool) -> Self {
        Self {
            size,
            upscale,
            open: HashMap::new(),
        }
    }

    pub fn size(&self) -> (u32, u32) {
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
        let mut frame = self.open.get_mut(&key)?.frame_at(source.time).ok().flatten()?;
        apply(&source.look, &mut frame.bgra, frame.width as usize);
        Some(frame)
    }

    /// The finished frame: `plan` for the main track, then each overlay
    /// on top in order. BGRA at the decoders' size.
    pub fn render_with(&mut self, plan: &FramePlan, overlays: &[Overlay]) -> Vec<u8> {
        let mut canvas = self.render(plan);
        let (width, height) = self.size;
        for (index, overlay) in overlays.iter().enumerate() {
            let side = 2 + index.min(200) as u8;
            if let Some(frame) = self.frame(&overlay.source, side) {
                paste(&mut canvas, width, height, &frame, overlay_box(&frame, width, height, overlay), &overlay.source.look);
            }
        }
        canvas
    }

    /// The main track's frame for `plan`, BGRA at the decoders' size.
    pub fn render(&mut self, plan: &FramePlan) -> Vec<u8> {
        let (width, height) = self.size;
        match plan {
            FramePlan::Black => layer(width, height, None),
            FramePlan::Single(source) => {
                let frame = self.frame(source, 0);
                placed(width, height, Some(source), frame.as_ref())
            }
            FramePlan::Blend {
                from,
                to,
                kind,
                progress,
            } => {
                let from_frame = from.as_ref().and_then(|source| self.frame(source, 0));
                let to_frame = to.as_ref().and_then(|source| self.frame(source, 1));
                let a = placed(width, height, from.as_ref(), from_frame.as_ref());
                let b = placed(width, height, to.as_ref(), to_frame.as_ref());
                blend(*kind, *progress, &a, &b, width, height)
            }
        }
    }
}

/// Black with `frame` on it, placed the way its look says.
fn placed(width: u32, height: u32, source: Option<&FrameSource>, frame: Option<&VideoFrame>) -> Vec<u8> {
    let (Some(source), Some(frame)) = (source, frame) else {
        return layer(width, height, None);
    };
    let look = &source.look;
    // The common case: nothing to turn, resize or blend.
    if look.in_place() && look.key.is_none() && !media::is_still(&source.path) {
        return layer(width, height, Some(frame));
    }
    let mut canvas = layer(width, height, None);
    let target = Target {
        center: (
            width as f32 * (0.5 + look.offset.0),
            height as f32 * (0.5 + look.offset.1),
        ),
        size: (frame.width as f32 * look.zoom, frame.height as f32 * look.zoom),
    };
    paste(&mut canvas, width, height, frame, target, look);
    canvas
}

/// Black with `frame` centered on it; a frame bigger than the canvas
/// (filling it) is cropped around its center.
pub fn layer(width: u32, height: u32, frame: Option<&VideoFrame>) -> Vec<u8> {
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
        let out = &mut canvas[start..start + w * 4];
        out.copy_from_slice(src);
        // Premultiplied colors over black are the colors themselves.
        for pixel in out.chunks_exact_mut(4) {
            pixel[3] = 255;
        }
    }
    canvas
}

/// Where a picture goes on the canvas, in canvas pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub center: (f32, f32),
    /// Before turning.
    pub size: (f32, f32),
}

/// Where an overlay goes: its scale and position (0..1 of the canvas),
/// kept inside the frame, then moved and zoomed as its look says.
fn overlay_box(frame: &VideoFrame, width: u32, height: u32, overlay: &Overlay) -> Target {
    let look = &overlay.source.look;
    let along = |size: u32, canvas: u32, position: f32, offset: f32| {
        let size = (size as f32 * overlay.scale).round().clamp(1.0, canvas as f32);
        let start = (position * canvas as f32 - size / 2.0).round().clamp(0.0, canvas as f32 - size);
        (start + size / 2.0 + offset * canvas as f32, size * look.zoom)
    };
    let (cx, w) = along(frame.width, width, overlay.position.0, look.offset.0);
    let (cy, h) = along(frame.height, height, overlay.position.1, look.offset.1);
    Target { center: (cx, cy), size: (w, h) }
}

/// Draws `frame` over the canvas at `target`, turned, mirrored and blended
/// as `look` says. Bilinear sampling; alpha is premultiplied.
pub fn paste(canvas: &mut [u8], width: u32, height: u32, frame: &VideoFrame, target: Target, look: &Look) {
    let (tw, th) = target.size;
    let opacity = look.opacity.clamp(0.0, 1.0);
    if tw < 1.0 || th < 1.0 || opacity <= 0.0 {
        return;
    }
    let (sin, cos) = look.rotation.to_radians().sin_cos();
    let (sw, sh) = (frame.width as usize, frame.height as usize);
    let (cx, cy) = target.center;
    // Source pixels per canvas pixel; negative mirrors.
    let step_x = sw as f32 / tw * if look.flip_h { -1.0 } else { 1.0 };
    let step_y = sh as f32 / th * if look.flip_v { -1.0 } else { 1.0 };
    // The canvas area the turned picture can touch.
    let reach = |a: f32, b: f32| (a.abs() + b.abs()) / 2.0 + 1.0;
    let (rx, ry) = (reach(tw * cos, th * sin), reach(tw * sin, th * cos));
    let span = |center: f32, reach: f32, size: u32| {
        let from = (center - reach).floor().clamp(0.0, size as f32) as usize;
        let to = (center + reach).ceil().clamp(0.0, size as f32) as usize;
        from..to
    };
    let (columns, lines) = (span(cx, rx, width), span(cy, ry, height));
    let alpha = (opacity * 256.0).round() as u32;
    let row = width as usize * 4;
    let pixel = |x: usize, y: usize| {
        let at = (y * sw + x) * 4;
        u32::from_le_bytes([frame.bgra[at], frame.bgra[at + 1], frame.bgra[at + 2], frame.bgra[at + 3]])
    };
    // Upright at its own size, on whole pixels: no sampling needed.
    let start = (cx - sw as f32 / 2.0, cy - sh as f32 / 2.0);
    let exact = look.rotation == 0.0
        && (step_x.abs() - 1.0).abs() < 1e-6
        && (step_y.abs() - 1.0).abs() < 1e-6
        && start.0.fract() == 0.0
        && start.1.fract() == 0.0;
    for_rows(&mut canvas[lines.start * row..lines.end * row], row, |line, out| {
        let y = lines.start + line;
        let out = out[columns.start * 4..columns.end * 4].chunks_exact_mut(4);
        if exact {
            let from = y as i64 - start.1 as i64;
            if from < 0 || from >= sh as i64 {
                return;
            }
            let from = if look.flip_v { sh - 1 - from as usize } else { from as usize };
            for (x, out) in columns.clone().zip(out) {
                let at = x as i64 - start.0 as i64;
                if at >= 0 && at < sw as i64 {
                    let at = if look.flip_h { sw - 1 - at as usize } else { at as usize };
                    lay_over(out, pixel(at, from), alpha);
                }
            }
            return;
        }
        let dy = y as f32 + 0.5 - cy;
        for (x, out) in columns.clone().zip(out) {
            let dx = x as f32 + 0.5 - cx;
            // Back from the canvas to the picture.
            let u = (dx * cos + dy * sin) * step_x + sw as f32 / 2.0;
            let v = (dy * cos - dx * sin) * step_y + sh as f32 / 2.0;
            if u < 0.0 || v < 0.0 || u >= sw as f32 || v >= sh as f32 {
                continue;
            }
            // In 256ths of a pixel, measured between pixel centers.
            let fx = ((u - 0.5).max(0.0) * 256.0 + 0.5) as usize;
            let fy = ((v - 0.5).max(0.0) * 256.0 + 0.5) as usize;
            let (x0, y0) = ((fx >> 8).min(sw - 1), (fy >> 8).min(sh - 1));
            let (x1, y1) = ((x0 + 1).min(sw - 1), (y0 + 1).min(sh - 1));
            let (wx, wy) = ((fx & 255) as u32, (fy & 255) as u32);
            let top = lerp(pixel(x0, y0), pixel(x1, y0), wx);
            let bottom = lerp(pixel(x0, y1), pixel(x1, y1), wx);
            lay_over(out, lerp(top, bottom, wy), alpha);
        }
    });
}

/// `a` to `b` by `weight` 256ths, on all four channels at once.
#[inline(always)]
fn lerp(a: u32, b: u32, weight: u32) -> u32 {
    const EVEN: u32 = 0x00FF_00FF;
    let mix = |a: u32, b: u32| ((a * (256 - weight) + b * weight + 0x0080_0080) >> 8) & EVEN;
    mix(a & EVEN, b & EVEN) | (mix((a >> 8) & EVEN, (b >> 8) & EVEN) << 8)
}

/// One premultiplied BGRA pixel over an opaque one, at `alpha` 256ths.
#[inline(always)]
fn lay_over(under: &mut [u8], pixel: u32, alpha: u32) {
    let pixel = if alpha == 256 { pixel } else { lerp(0, pixel, alpha) };
    let covered = pixel >> 24;
    if covered == 0 {
        return;
    }
    let over = pixel.to_le_bytes();
    if covered == 255 {
        under[..4].copy_from_slice(&over);
        return;
    }
    let left = 255 - covered;
    for (under, over) in under.iter_mut().zip(over).take(3) {
        *under = (over as u32 + (*under as u32 * left + 127) / 255).min(255) as u8;
    }
    under[3] = 255;
}

/// `a` giving way to `b` at `progress` (0 → 1).
pub fn blend(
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
        TransitionKind::FadeBlack | TransitionKind::FadeWhite => {
            let value = if kind == TransitionKind::FadeWhite { 255 } else { 0 };
            let plain = [value, value, value, 255].repeat(w * h);
            if p < 0.5 {
                mix(a, &plain, p * 2.0)
            } else {
                mix(&plain, b, p * 2.0 - 1.0)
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
        TransitionKind::WipeRight => {
            // `b` is revealed from the right edge.
            let edge = w - (p * w as f32).round() as usize;
            let mut out = a.to_vec();
            for y in 0..h {
                let row = y * w * 4;
                out[row + edge * 4..row + w * 4].copy_from_slice(&b[row + edge * 4..row + w * 4]);
            }
            out
        }
        // Sliding right is sliding left backwards, with the sides swapped.
        TransitionKind::SlideRight => {
            blend(TransitionKind::SlideLeft, 1.0 - p, b, a, width, height)
        }
        TransitionKind::SlideUp => {
            let shift = (p * h as f32).round() as usize * w * 4;
            [&a[shift..], &b[..shift]].concat()
        }
        TransitionKind::SlideDown => blend(TransitionKind::SlideUp, 1.0 - p, b, a, width, height),
        TransitionKind::Zoom => {
            // `a` rushes past the viewer while `b` shows through.
            let picture = VideoFrame { width, height, bgra: a.to_vec(), time: 0.0 };
            let grown = 1.0 + p * p * 1.5;
            let target = Target {
                center: (width as f32 / 2.0, height as f32 / 2.0),
                size: (width as f32 * grown, height as f32 * grown),
            };
            let mut out = b.to_vec();
            let look = Look { opacity: 1.0 - p, ..Look::default() };
            paste(&mut out, width, height, &picture, target, &look);
            out
        }
        TransitionKind::Circle => {
            // `b` opens from the center.
            let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
            let radius = p * (cx * cx + cy * cy).sqrt();
            let mut out = a.to_vec();
            for y in 0..h {
                let dy = y as f32 + 0.5 - cy;
                let half = (radius * radius - dy * dy).max(0.0).sqrt();
                let from = (cx - half).round().max(0.0) as usize;
                let to = ((cx + half).round() as usize).min(w);
                let row = y * w * 4;
                out[row + from * 4..row + to * 4].copy_from_slice(&b[row + from * 4..row + to * 4]);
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
    fn a_see_through_frame_sits_on_black() {
        let frame = VideoFrame { width: 2, height: 2, bgra: [127u8; 16].to_vec(), time: 0.0 };
        assert_eq!(layer(2, 2, Some(&frame)), [127u8, 127, 127, 255].repeat(4));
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
        let overlay = Overlay {
            source: FrameSource { path: "a.mp4".into(), time: 0.0, fill: false, look: Look::default() },
            scale: 0.5,
            position: (1.0, 0.0),
        };
        let target = overlay_box(&frame, 8, 8, &overlay);
        paste(&mut canvas, 8, 8, &frame, target, &overlay.source.look);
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

    /// A 4x2 picture, columns 10, 20, 30, 40, on an 8x8 canvas.
    fn pasted(look: Look, center: (f32, f32)) -> impl Fn(usize, usize) -> u8 {
        let row: Vec<u8> = [10u8, 20, 30, 40].iter().flat_map(|&v| [v, v, v, 255]).collect();
        let frame = VideoFrame { width: 4, height: 2, bgra: row.repeat(2), time: 0.0 };
        let mut canvas = [0u8, 0, 0, 255].repeat(64);
        paste(&mut canvas, 8, 8, &frame, Target { center, size: (4.0, 2.0) }, &look);
        move |x, y| canvas[(y * 8 + x) * 4]
    }

    #[test]
    fn pictures_turn_mirror_and_fade() {
        let center = (4.0, 4.0);
        let plain = pasted(Look::default(), center);
        assert_eq!([2, 3, 4, 5].map(|x| plain(x, 3)), [10, 20, 30, 40]);
        assert_eq!((plain(1, 3), plain(2, 2)), (0, 0));

        let mirrored = pasted(Look { flip_h: true, ..Look::default() }, center);
        assert_eq!([2, 3, 4, 5].map(|x| mirrored(x, 3)), [40, 30, 20, 10]);

        // Clockwise: what was on the left is on top.
        let turned = pasted(Look { rotation: 90.0, ..Look::default() }, center);
        assert_eq!([2, 3, 4, 5].map(|y| turned(3, y)), [10, 20, 30, 40]);
        assert_eq!(turned(2, 3), 0);

        let faded = pasted(Look { opacity: 0.5, ..Look::default() }, center);
        assert_eq!(faded(5, 3), 20);

        // Partly or wholly outside is fine.
        assert_eq!(pasted(Look::default(), (0.0, 0.0))(1, 0), 40);
        assert_eq!(pasted(Look::default(), (-50.0, 90.0))(0, 0), 0);
    }

    #[test]
    fn every_transition_starts_at_a_and_ends_at_b() {
        let (w, h) = (12, 8);
        let (a, b) = (solid(40, w, h), solid(200, w, h));
        for kind in TransitionKind::ALL {
            let at = |p| blend(kind, p, &a, &b, w as u32, h as u32);
            assert_eq!(at(0.0), a, "{kind:?} starts");
            assert_eq!(at(1.0), b, "{kind:?} ends");
            assert_eq!(at(0.4).len(), a.len(), "{kind:?}");
        }
    }
}
