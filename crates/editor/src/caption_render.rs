//! Draws captions into exported frames, laid out like the preview: the
//! same size relative to the frame, wrapping, background box and position.

use ab_glyph::{Font, FontVec, PxScale, ScaleFont, point};

use crate::captions::{Caption, CaptionPosition};

/// Font files to try, per face: regular, bold, italic, bold italic.
const FONT_FILES: [&[&str]; 4] = [
    &[
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/Library/Fonts/Arial.ttf",
        "C:\\Windows\\Fonts\\arial.ttf",
        "/usr/share/fonts/liberation-sans-fonts/LiberationSans-Regular.ttf",
        "/usr/share/fonts/liberation-sans/LiberationSans-Regular.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
        "/usr/share/fonts/liberation/LiberationSans-Regular.ttf",
        "/usr/share/fonts/TTF/LiberationSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/system/fonts/Roboto-Regular.ttf",
    ],
    &[
        "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        "/Library/Fonts/Arial Bold.ttf",
        "C:\\Windows\\Fonts\\arialbd.ttf",
        "/usr/share/fonts/liberation-sans-fonts/LiberationSans-Bold.ttf",
        "/usr/share/fonts/liberation-sans/LiberationSans-Bold.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
        "/usr/share/fonts/liberation/LiberationSans-Bold.ttf",
        "/usr/share/fonts/TTF/LiberationSans-Bold.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
        "/system/fonts/Roboto-Bold.ttf",
    ],
    &[
        "/System/Library/Fonts/Supplemental/Arial Italic.ttf",
        "/Library/Fonts/Arial Italic.ttf",
        "C:\\Windows\\Fonts\\ariali.ttf",
        "/usr/share/fonts/liberation-sans-fonts/LiberationSans-Italic.ttf",
        "/usr/share/fonts/liberation-sans/LiberationSans-Italic.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Italic.ttf",
        "/usr/share/fonts/liberation/LiberationSans-Italic.ttf",
        "/usr/share/fonts/TTF/LiberationSans-Italic.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Oblique.ttf",
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Oblique.ttf",
        "/usr/share/fonts/TTF/DejaVuSans-Oblique.ttf",
    ],
    &[
        "/System/Library/Fonts/Supplemental/Arial Bold Italic.ttf",
        "/Library/Fonts/Arial Bold Italic.ttf",
        "C:\\Windows\\Fonts\\arialbi.ttf",
        "/usr/share/fonts/liberation-sans-fonts/LiberationSans-BoldItalic.ttf",
        "/usr/share/fonts/liberation-sans/LiberationSans-BoldItalic.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-BoldItalic.ttf",
        "/usr/share/fonts/liberation/LiberationSans-BoldItalic.ttf",
        "/usr/share/fonts/TTF/LiberationSans-BoldItalic.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-BoldOblique.ttf",
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-BoldOblique.ttf",
        "/usr/share/fonts/TTF/DejaVuSans-BoldOblique.ttf",
    ],
];

/// The preview's layout, in its 360-pixel-high frame; scaled to the output.
const PREVIEW_HEIGHT: f32 = 360.;
const FRAME_PADDING: f32 = 16.;
const BOX_PADDING_X: f32 = 8.;
const BOX_PADDING_Y: f32 = 2.;
const GAP: f32 = 4.;
const BACKGROUND_ALPHA: f32 = 0.7;

pub struct CaptionPainter {
    /// Regular, bold, italic, bold italic; any may be missing.
    faces: [Option<FontVec>; 4],
}

struct Block<'a> {
    caption: &'a Caption,
    font: &'a FontVec,
    scale: PxScale,
    /// Shear for a synthetic italic, and extra strokes for a synthetic bold.
    shear: f32,
    embolden: i32,
    lines: Vec<String>,
    line_height: f32,
    ascent: f32,
    width: f32,
    height: f32,
}

impl CaptionPainter {
    pub fn new() -> Self {
        let faces = FONT_FILES.map(|candidates| {
            candidates.iter().find_map(|path| {
                let data = std::fs::read(path).ok()?;
                FontVec::try_from_vec(data).ok()
            })
        });
        Self { faces }
    }

    #[cfg(test)]
    pub fn has_font(&self) -> bool {
        self.faces[0].is_some()
    }

    /// Draws `captions` onto a BGRA frame.
    pub fn draw<'a>(
        &self,
        bgra: &mut [u8],
        width: u32,
        height: u32,
        captions: impl Iterator<Item = &'a Caption>,
    ) {
        let k = height as f32 / PREVIEW_HEIGHT;
        let max_text_width = width as f32 - 2.0 * (FRAME_PADDING + BOX_PADDING_X) * k;

        let mut slots: [Vec<Block>; 3] = Default::default();
        for caption in captions {
            if let Some(block) = self.layout(caption, k, max_text_width) {
                // Text items sit centered on their own point.
                if let Some((ax, ay)) = caption.anchor {
                    let x = (ax * width as f32 - block.width / 2.0)
                        .clamp(0.0, (width as f32 - block.width).max(0.0));
                    let y = (ay * height as f32 - block.height / 2.0)
                        .clamp(0.0, (height as f32 - block.height).max(0.0));
                    self.paint(bgra, width, height, &block, x, y, k);
                    continue;
                }
                let slot = match caption.style.position {
                    CaptionPosition::Top => 0,
                    CaptionPosition::Middle => 1,
                    CaptionPosition::Bottom => 2,
                };
                slots[slot].push(block);
            }
        }

        let gap = GAP * k;
        let stack_height =
            |blocks: &[Block]| blocks.iter().map(|b| b.height).sum::<f32>() + gap * blocks.len().saturating_sub(1) as f32;
        for (slot, blocks) in slots.iter().enumerate() {
            let total = stack_height(blocks);
            let mut y = match slot {
                0 => FRAME_PADDING * k,
                1 => (height as f32 - total) / 2.0,
                _ => height as f32 - FRAME_PADDING * k - total,
            };
            for block in blocks {
                let x = (width as f32 - block.width) / 2.0;
                self.paint(bgra, width, height, block, x, y, k);
                y += block.height + gap;
            }
        }
    }

    fn layout<'a>(&'a self, caption: &'a Caption, k: f32, max_width: f32) -> Option<Block<'a>> {
        let style = caption.style;
        let wanted = (style.bold as usize) | ((style.italic as usize) << 1);
        let (font, has_bold, has_italic) = match &self.faces[wanted] {
            Some(font) => (font, style.bold, style.italic),
            None => {
                // Fall back to a face we have and synthesize what is missing.
                let fallback = [wanted & 1, wanted & 2, 0]
                    .into_iter()
                    .find_map(|index| self.faces[index].as_ref().map(|font| (font, index)))?;
                (fallback.0, fallback.1 & 1 != 0, fallback.1 & 2 != 0)
            }
        };
        // GPUI's text size is the em size; the preview shows font_size * 2/3
        // pixels in its 360-pixel frame.
        let em = (style.font_size * 2.0 / 3.0).max(10.0) * k;
        let units = font.units_per_em().unwrap_or(1000.0);
        let scale = PxScale::from(em * font.height_unscaled() / units);
        let scaled = font.as_scaled(scale);
        let line_height = scaled.height() + scaled.line_gap();

        let measure = |text: &str| {
            let mut width = 0.0;
            let mut previous = None;
            for c in text.chars() {
                let id = scaled.glyph_id(c);
                if let Some(previous) = previous {
                    width += scaled.kern(previous, id);
                }
                width += scaled.h_advance(id);
                previous = Some(id);
            }
            width
        };
        let mut lines = Vec::new();
        for paragraph in caption.text.lines() {
            let mut line = String::new();
            for word in paragraph.split_whitespace() {
                let candidate = if line.is_empty() {
                    word.to_string()
                } else {
                    format!("{line} {word}")
                };
                if !line.is_empty() && measure(&candidate) > max_width {
                    lines.push(std::mem::replace(&mut line, word.to_string()));
                } else {
                    line = candidate;
                }
            }
            lines.push(line);
        }
        if lines.iter().all(|line| line.is_empty()) {
            return None;
        }
        let text_width = lines.iter().map(|line| measure(line)).fold(0.0, f32::max);
        Some(Block {
            caption,
            font,
            scale,
            shear: if style.italic && !has_italic { 0.2 } else { 0.0 },
            embolden: if style.bold && !has_bold {
                (em / 24.0).ceil() as i32
            } else {
                0
            },
            line_height,
            ascent: scaled.ascent(),
            width: text_width + 2.0 * BOX_PADDING_X * k,
            height: line_height * lines.len() as f32 + 2.0 * BOX_PADDING_Y * k,
            lines,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn paint(&self, bgra: &mut [u8], width: u32, height: u32, block: &Block, x: f32, y: f32, k: f32) {
        let style = block.caption.style;
        let mut blend = |px: i32, py: i32, color: [f32; 3], alpha: f32| {
            if px < 0 || py < 0 || px >= width as i32 || py >= height as i32 || alpha <= 0.0 {
                return;
            }
            let index = (py as usize * width as usize + px as usize) * 4;
            let alpha = alpha.min(1.0);
            // BGRA order.
            for (offset, value) in [color[2], color[1], color[0]].into_iter().enumerate() {
                let dst = bgra[index + offset] as f32;
                bgra[index + offset] = (dst + (value - dst) * alpha).round() as u8;
            }
            bgra[index + 3] = 255;
        };

        if style.background {
            for py in y.round() as i32..(y + block.height).round() as i32 {
                for px in x.round() as i32..(x + block.width).round() as i32 {
                    blend(px, py, [0.0, 0.0, 0.0], BACKGROUND_ALPHA);
                }
            }
        }

        let color = [
            ((style.color >> 16) & 0xFF) as f32,
            ((style.color >> 8) & 0xFF) as f32,
            (style.color & 0xFF) as f32,
        ];
        let scaled = block.font.as_scaled(block.scale);
        let measure = |text: &str| {
            text.chars()
                .map(|c| scaled.h_advance(scaled.glyph_id(c)))
                .sum::<f32>()
        };
        let text_left = x + BOX_PADDING_X * k;
        let text_width = block.width - 2.0 * BOX_PADDING_X * k;
        for (index, line) in block.lines.iter().enumerate() {
            let baseline = y + BOX_PADDING_Y * k + block.ascent + block.line_height * index as f32;
            // Centered lines, like the preview's text_center.
            let mut caret = text_left + (text_width - measure(line)) / 2.0;
            let mut previous = None;
            for c in line.chars() {
                let id = scaled.glyph_id(c);
                if let Some(previous) = previous {
                    caret += scaled.kern(previous, id);
                }
                let glyph = id.with_scale_and_position(block.scale, point(caret, baseline));
                caret += scaled.h_advance(id);
                previous = Some(id);
                let Some(outline) = block.font.outline_glyph(glyph) else {
                    continue;
                };
                let bounds = outline.px_bounds();
                outline.draw(|gx, gy, coverage| {
                    let py = bounds.min.y as i32 + gy as i32;
                    let lean = (baseline - py as f32) * block.shear;
                    let px = bounds.min.x as i32 + gx as i32 + lean.round() as i32;
                    for stroke in 0..=block.embolden {
                        blend(px + stroke, py, color, coverage);
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::captions::{CaptionStyle, CaptionTrack};

    #[test]
    fn draws_text_and_background_where_the_style_says() {
        let painter = CaptionPainter::new();
        if !painter.has_font() {
            return; // No system font to draw with on this machine.
        }
        let mut track = CaptionTrack::default();
        track.replace_all(vec![(0.0, 1.0, "Hello".into())]);
        let caption = &mut track.captions().to_vec()[0];
        caption.style = CaptionStyle {
            color: 0xFF0000,
            ..CaptionStyle::default()
        };

        let (width, height) = (640, 360);
        let mut frame = vec![0u8; width * height * 4];
        painter.draw(&mut frame, width as u32, height as u32, std::iter::once(&*caption));

        let red = |row: std::ops::Range<usize>| {
            row.flat_map(|y| (0..width).map(move |x| (y * width + x) * 4))
                .filter(|&i| frame[i + 2] > 200 && frame[i + 1] < 80)
                .count()
        };
        // Bottom by default: red text in the lower part, none at the top.
        assert!(red(height * 3 / 4..height) > 50);
        assert_eq!(red(0..height / 2), 0);

        let mut top = vec![0u8; width * height * 4];
        caption.style.position = CaptionPosition::Top;
        painter.draw(&mut top, width as u32, height as u32, std::iter::once(&*caption));
        assert!(top.chunks(4).take(width * height / 4).any(|p| p[2] > 200));
    }
}
