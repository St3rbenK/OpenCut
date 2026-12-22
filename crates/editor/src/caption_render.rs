//! Draws captions, texts and shapes into frames, for the preview and the
//! export alike: sizes relative to the frame, wrapping, looks, animations
//! and the spoken word.
//!
//! An item is laid out and drawn once into sprites, which are kept; a frame
//! then only puts them where they are at that moment.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use ab_glyph::{Font as _, FontVec, GlyphId, PxScale, ScaleFont, point};

use crate::captions::{
    Caption, CaptionPosition, CaptionStyle, FontFamily, Highlight, MAX_TEXT_SCALE, MIN_TEXT_SCALE,
    MIN_WRAP_WIDTH, Shape, TextAlign, TextAnimation, TextMotion,
};
use crate::fonts::{self, Face};
use crate::raster::{self, Mask, Place, Sprite};
use crate::shape;
use crate::text_animation::{Grain, PiecePose, Pose};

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

/// The layout, in a 360-pixel-high frame; scaled to the output.
const PREVIEW_HEIGHT: f32 = 360.;
const FRAME_PADDING: f32 = 16.;
const BOX_PADDING_X: f32 = 8.;
const BOX_PADDING_Y: f32 = 2.;
const GAP: f32 = 4.;
/// How much the spoken word grows.
const POP_GROWTH: f32 = 0.1;
/// How far the strongest blur reaches, in text sizes.
const BLUR_REACH: f32 = 0.6;

pub struct CaptionPainter {
    /// Drawn items are kept from frame to frame, so one that doesn't change
    /// is only copied onto the picture.
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    faces: HashMap<(FontFamily, bool, bool), Option<Arc<Face>>>,
    entries: Vec<Entry>,
    /// Counts calls, to know which entries went unused for longest.
    calls: u64,
}

/// Memory drawn items may take before the oldest go.
const CACHE_BYTES: usize = 96 << 20;
/// Calls an item's layout is kept for without being used.
const CACHE_CALLS: u64 = 300;
/// Faces kept open; some fonts take tens of megabytes.
const CACHE_FACES: usize = 16;

/// A box around an item as it rests (without its animation), in pixels of
/// the frame it was asked for, turned around its center.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemBox {
    pub center: (f32, f32),
    pub width: f32,
    pub height: f32,
    /// Degrees clockwise.
    pub rotation: f32,
}

impl ItemBox {
    /// Top left, top right, bottom right, bottom left, before turning.
    pub fn corners(&self) -> [(f32, f32); 4] {
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        let (w, h) = (self.width / 2.0, self.height / 2.0);
        [(-w, -h), (w, -h), (w, h), (-w, h)]
            .map(|(x, y)| (self.center.0 + x * cos - y * sin, self.center.1 + x * sin + y * cos))
    }

    /// Whether a point is on the item, or within `slop` pixels of it (thin
    /// lines are hard to hit).
    pub fn contains(&self, x: f32, y: f32, slop: f32) -> bool {
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        let (x, y) = (x - self.center.0, y - self.center.1);
        (x * cos + y * sin).abs() <= self.width / 2.0 + slop
            && (y * cos - x * sin).abs() <= self.height / 2.0 + slop
    }
}

/// A laid out text or shape, and its drawing once one was needed.
struct Entry {
    text: String,
    style: CaptionStyle,
    shape: Option<Shape>,
    frame: (u32, u32),
    used: u64,
    layout: Layout,
    raster: Option<Raster>,
}

struct Glyph {
    face: usize,
    id: GlyphId,
    /// From the top left of the item's box.
    x: f32,
    baseline: f32,
    word: usize,
}

struct Font {
    face: Arc<Face>,
    scale: PxScale,
    /// Shear for a synthetic italic, and extra strokes for a synthetic bold.
    shear: f32,
    embolden: i32,
}

struct Layout {
    /// The family's face, then the default's for letters it lacks.
    fonts: Vec<Font>,
    em: f32,
    /// Pixels per preview pixel, and per frame height.
    k: f32,
    /// How much smaller than wanted it is drawn: 1 unless it would take an
    /// absurd amount of memory.
    reduced: f32,
    width: f32,
    height: f32,
    glyphs: Vec<Glyph>,
    /// Left, top, right, bottom of each word.
    words: Vec<[f32; 4]>,
}

/// A word or letter (or the whole text), one sprite per layer so that no
/// letter's outline covers its neighbour.
struct Piece {
    word: usize,
    shadow: Option<Sprite>,
    stroke: Option<Sprite>,
    fill: Sprite,
    /// The fill in the highlight color.
    lit: Option<Sprite>,
}

struct Raster {
    /// The part of a pixel the item was drawn off the grid by.
    offset: (f32, f32),
    canvas: [i32; 4],
    /// The background box, or the shape and its shadow.
    backing: Vec<Sprite>,
    pieces: Vec<Piece>,
    /// The highlight box of each word.
    boxes: Vec<Sprite>,
    whole: Sprite,
    /// The last frame of an animation, for when the next is the same.
    posed: Option<(Vec<Look>, Sprite)>,
    /// For which step of the blur, and whether of `posed` or of `whole`; the
    /// picture, and how much smaller it is.
    blurred: Option<((u8, bool), Sprite, i32)>,
}

/// How one piece is drawn at one moment.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    pose: PiecePose,
    lit: bool,
    boxed: bool,
}

struct Placed<'a> {
    caption: &'a Caption,
    entry: usize,
    x: f32,
    y: f32,
}

impl Default for CaptionPainter {
    fn default() -> Self {
        Self::new()
    }
}

impl CaptionPainter {
    pub fn new() -> Self {
        Self { state: Mutex::default() }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[cfg(test)]
    pub fn has_font(&self) -> bool {
        self.state().face(FontFamily::DEFAULT, false, false).is_some()
    }

    /// Draws `captions` onto a BGRA frame as they rest: no animation, and no
    /// word highlighted.
    pub fn draw<'a>(
        &self,
        bgra: &mut [u8],
        width: u32,
        height: u32,
        captions: impl Iterator<Item = &'a Caption>,
    ) {
        self.state().draw(bgra, width, height, captions, None);
    }

    /// Draws `captions` as they are at `time` on the timeline, animated and
    /// with the spoken word highlighted. On a frame of zeros this leaves a
    /// see-through layer with premultiplied alpha.
    pub fn draw_at<'a>(
        &self,
        bgra: &mut [u8],
        width: u32,
        height: u32,
        captions: impl Iterator<Item = &'a Caption>,
        time: f64,
    ) {
        self.state().draw(bgra, width, height, captions, Some(time));
    }

    /// The box of each item in a frame of this size, in the order given;
    /// `None` for one with nothing to draw. Give it the same items as the
    /// draw call: captions in the same place stack up.
    pub fn boxes<'a>(
        &self,
        width: u32,
        height: u32,
        captions: impl Iterator<Item = &'a Caption>,
    ) -> Vec<Option<ItemBox>> {
        let captions: Vec<&Caption> = captions.collect();
        let mut state = self.state();
        let mut boxes = vec![None; captions.len()];
        for placed in state.place(width, height, &captions, None) {
            let layout = &state.entries[placed.entry].layout;
            let (w, h) = layout.size();
            let index = captions.iter().position(|caption| std::ptr::eq(*caption, placed.caption));
            boxes[index.expect("placed captions were given")] = Some(ItemBox {
                center: (placed.x + w / 2.0, placed.y + h / 2.0),
                width: w,
                height: h,
                rotation: placed.caption.style.rotation,
            });
        }
        state.forget_old();
        boxes
    }
}

impl State {
    /// The closest face there is, with what it lacks to be synthesized.
    fn face(&mut self, family: FontFamily, bold: bool, italic: bool) -> Option<Arc<Face>> {
        if let Some(face) = self.faces.get(&(family, bold, italic)) {
            return face.clone();
        }
        let face = if family == FontFamily::DEFAULT {
            let wanted = (bold as usize) | ((italic as usize) << 1);
            [wanted, wanted & 1, wanted & 2, 0]
                .into_iter()
                .find_map(|index| {
                    let font = FONT_FILES[index].iter().find_map(|path| {
                        FontVec::try_from_vec(std::fs::read(path).ok()?).ok()
                    })?;
                    Some(Face { font, bold: index & 1 != 0, italic: index & 2 != 0 })
                })
                .or_else(|| fonts::load(family, bold, italic))
        } else {
            fonts::load(family, bold, italic)
        };
        let face = face.map(Arc::new);
        self.faces.insert((family, bold, italic), face.clone());
        face
    }

    /// Finds the item's layout, or makes it. `None` when it shows nothing.
    fn entry(&mut self, caption: &Caption, text: &str, width: u32, height: u32) -> Option<usize> {
        if text.trim().is_empty() && caption.shape.is_none() {
            return None;
        }
        // What the drawing doesn't depend on mustn't redo it.
        let style = CaptionStyle {
            position: CaptionPosition::Bottom,
            opacity: 1.0,
            rotation: 0.0,
            animation: TextAnimation {
                enter: caption.style.animation.enter,
                exit: caption.style.animation.exit,
                repeat: caption.style.animation.repeat,
                ..TextAnimation::default()
            },
            ..caption.style
        };
        let found = self.entries.iter().position(|entry| {
            entry.frame == (width, height)
                && entry.style == style
                && entry.shape == caption.shape
                && entry.text == text
        });
        if let Some(index) = found {
            self.entries[index].used = self.calls;
            return Some(index);
        }
        let layout = self.layout(text, &style, caption.shape, width, height)?;
        self.entries.push(Entry {
            text: text.to_string(),
            style,
            shape: caption.shape,
            frame: (width, height),
            used: self.calls,
            layout,
            raster: None,
        });
        Some(self.entries.len() - 1)
    }

    /// Where each item goes, in the order they are drawn.
    fn place<'a>(
        &mut self,
        width: u32,
        height: u32,
        captions: &[&'a Caption],
        time: Option<f64>,
    ) -> Vec<Placed<'a>> {
        self.calls += 1;
        let k = height as f32 / PREVIEW_HEIGHT;
        let mut placed = Vec::new();
        let mut slots: [Vec<Placed>; 3] = Default::default();
        for &caption in captions {
            let mut text = caption.text.as_str();
            if let (Highlight::OneWord, Some(time)) = (caption.style.highlight, time) {
                text = match caption.word_at(time - caption.start) {
                    Some((word, _)) => text.split_whitespace().nth(word).unwrap_or(text),
                    // A shape is there before its first word is said.
                    None if caption.shape.is_some() => "",
                    None => continue,
                };
            }
            let Some(entry) = self.entry(caption, text, width, height) else { continue };
            let (w, h) = self.entries[entry].layout.size();
            let mut item = Placed { caption, entry, x: 0.0, y: 0.0 };
            // Text items sit centered on their own point.
            if let Some((ax, ay)) = caption.anchor {
                item.x = ax * width as f32 - w / 2.0;
                item.y = ay * height as f32 - h / 2.0;
                // Plain text stays inside the frame; what is scaled, turned
                // or a shape may well reach past it.
                let style = &caption.style;
                if caption.shape.is_none() && style.scale == 1.0 && style.rotation == 0.0 {
                    item.x = item.x.clamp(0.0, (width as f32 - w).max(0.0));
                    item.y = item.y.clamp(0.0, (height as f32 - h).max(0.0));
                }
                placed.push(item);
                continue;
            }
            let slot = match caption.style.position {
                CaptionPosition::Top => 0,
                CaptionPosition::Middle => 1,
                CaptionPosition::Bottom => 2,
            };
            slots[slot].push(item);
        }

        let gap = GAP * k;
        for (slot, items) in slots.into_iter().enumerate() {
            let heights: Vec<f32> =
                items.iter().map(|item| self.entries[item.entry].layout.size().1).collect();
            let total = heights.iter().sum::<f32>() + gap * heights.len().saturating_sub(1) as f32;
            let mut y = match slot {
                0 => FRAME_PADDING * k,
                1 => (height as f32 - total) / 2.0,
                _ => height as f32 - FRAME_PADDING * k - total,
            };
            for (item, h) in items.into_iter().zip(heights) {
                let x = (width as f32 - self.entries[item.entry].layout.size().0) / 2.0;
                placed.push(Placed { x, y, ..item });
                y += h + gap;
            }
        }
        placed
    }

    fn draw<'a>(
        &mut self,
        bgra: &mut [u8],
        width: u32,
        height: u32,
        captions: impl Iterator<Item = &'a Caption>,
        time: Option<f64>,
    ) {
        let captions: Vec<&Caption> = captions.collect();
        if captions.is_empty() {
            return;
        }
        for item in self.place(width, height, &captions, time) {
            self.entries[item.entry].draw(bgra, width, height, &item, time);
        }
        self.forget_old();
    }

    fn forget_old(&mut self) {
        let now = self.calls;
        self.entries.retain(|entry| entry.used + CACHE_CALLS > now);
        if self.faces.len() > CACHE_FACES {
            // The ones a kept layout uses stay.
            self.faces.retain(|_, face| face.as_ref().is_none_or(|face| Arc::strong_count(face) > 1));
        }
        let mut total: usize = self.entries.iter().map(Entry::bytes).sum();
        while total > CACHE_BYTES {
            let oldest = (0..self.entries.len()).min_by_key(|&index| self.entries[index].used);
            let Some(oldest) = oldest.filter(|&index| self.entries[index].used < now) else { break };
            total -= self.entries.swap_remove(oldest).bytes();
        }
    }

    fn layout(
        &mut self,
        text: &str,
        style: &CaptionStyle,
        shape: Option<Shape>,
        width: u32,
        height: u32,
    ) -> Option<Layout> {
        let layout = self.layout_at(text, style, shape, width, height, 1.0)?;
        let budget = 4.0 * width as f32 * height as f32 + 1e6;
        let area = layout.width * layout.height;
        if area <= budget {
            return Some(layout);
        }
        self.layout_at(text, style, shape, width, height, (budget / area).sqrt())
    }

    fn layout_at(
        &mut self,
        text: &str,
        style: &CaptionStyle,
        shape: Option<Shape>,
        width: u32,
        height: u32,
        reduced: f32,
    ) -> Option<Layout> {
        let zoom = style.scale.clamp(MIN_TEXT_SCALE, MAX_TEXT_SCALE) * reduced;
        let k = height as f32 / PREVIEW_HEIGHT * zoom;
        // GPUI's text size is the em size; the preview shows font_size * 2/3
        // pixels in its 360-pixel frame.
        let em = (style.font_size * 2.0 / 3.0).max(10.0) * k;
        let mut fonts = Vec::new();
        let families = [style.font_family, FontFamily::DEFAULT];
        for family in &families[..if families[0] == families[1] { 1 } else { 2 }] {
            if let Some(face) = self.face(*family, style.bold, style.italic) {
                let units = face.font.units_per_em().unwrap_or(1000.0);
                fonts.push(Font {
                    scale: PxScale::from(em * face.font.height_unscaled() / units),
                    shear: if style.italic && !face.italic { 0.2 } else { 0.0 },
                    embolden: if style.bold && !face.bold { (em / 24.0).ceil() as i32 } else { 0 },
                    face,
                });
            }
        }
        if fonts.is_empty() && shape.is_none() {
            return None;
        }

        let spacing = style.letter_spacing * em;
        let pick = |c: char| {
            let found = fonts.iter().position(|font| font.face.font.glyph_id(c).0 != 0).unwrap_or(0);
            (found, fonts[found].face.font.glyph_id(c))
        };
        // Walks along a line, giving each letter and where it starts and ends.
        let walk = |text: &str, kerned: bool, visit: &mut dyn FnMut(char, usize, GlyphId, f32, f32)| {
            let mut caret = 0.0;
            let mut previous: Option<(usize, GlyphId)> = None;
            for c in text.chars() {
                let (face, id) = pick(c);
                let scaled = fonts[face].face.font.as_scaled(fonts[face].scale);
                if let Some((before, previous)) = previous {
                    caret += spacing;
                    if kerned && before == face {
                        caret += scaled.kern(previous, id);
                    }
                }
                let start = caret;
                caret += scaled.h_advance(id);
                visit(c, face, id, start, caret);
                previous = Some((face, id));
            }
            caret
        };
        let measure = |text: &str| walk(text, true, &mut |_, _, _, _, _| {});

        // Around the text: the box's edges, or the rest of the shape.
        let padding = style.background_padding * em;
        let (pad_x, pad_y) = (BOX_PADDING_X * k + padding, BOX_PADDING_Y * k + padding);
        let inside = shape.map(|shape| {
            let unit = height as f32 * zoom;
            (shape.width * unit, shape.height * unit)
        });
        let max_width = match inside {
            Some((w, _)) => w - 2.0 * pad_x,
            None => {
                (width as f32 * zoom - 2.0 * (FRAME_PADDING + BOX_PADDING_X) * k)
                    * style.wrap_width.clamp(MIN_WRAP_WIDTH, 1.0)
            }
        };
        let upper = style.uppercase.then(|| text.to_uppercase());
        let text = if fonts.is_empty() { "" } else { upper.as_deref().unwrap_or(text) };
        let mut lines = Vec::new();
        for paragraph in text.lines() {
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

        let (ascent, line_height) = fonts.first().map_or((0.0, 0.0), |font| {
            let scaled = font.face.font.as_scaled(font.scale);
            (scaled.ascent(), scaled.height() + scaled.line_gap())
        });
        let step = line_height * style.line_spacing;
        let text_width = lines.iter().map(|line| measure(line)).fold(0.0, f32::max);
        let text_height = line_height + step * lines.len().saturating_sub(1) as f32;
        let (box_width, box_height, left, top) = match (shape, inside) {
            (Some(shape), Some((w, h))) => {
                (w, h, (w - text_width) / 2.0, (h * shape.body() - text_height) / 2.0)
            }
            _ => (text_width + 2.0 * pad_x, text_height + 2.0 * pad_y, pad_x, pad_y),
        };

        let mut glyphs = Vec::new();
        let mut words: Vec<[f32; 4]> = Vec::new();
        for (index, line) in lines.iter().enumerate() {
            let line_top = top + step * index as f32;
            let start = left
                + match style.align {
                    TextAlign::Left => 0.0,
                    // Measured without kerning, as captions always were.
                    TextAlign::Center => (text_width - walk(line, false, &mut |_, _, _, _, _| {})) / 2.0,
                    TextAlign::Right => text_width - measure(line),
                };
            let mut between = true;
            walk(line, true, &mut |c, face, id, from, to| {
                if c.is_whitespace() {
                    between = true;
                    return;
                }
                if std::mem::take(&mut between) {
                    words.push([start + from, line_top, start + to, line_top + line_height]);
                }
                let word = words.len() - 1;
                words[word][2] = start + to;
                glyphs.push(Glyph { face, id, x: start + from, baseline: line_top + ascent, word });
            });
        }
        Some(Layout { fonts, em, k, reduced, width: box_width, height: box_height, glyphs, words })
    }
}

impl Layout {
    /// The size in the frame.
    fn size(&self) -> (f32, f32) {
        (self.width / self.reduced, self.height / self.reduced)
    }

    /// The coverage of some of the letters.
    fn mask(&self, glyphs: &[Glyph], (dx, dy): (f32, f32)) -> Mask {
        let mut outlines = Vec::new();
        let mut bounds = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        for glyph in glyphs {
            let font = &self.fonts[glyph.face];
            let baseline = dy + glyph.baseline;
            let placed = glyph.id.with_scale_and_position(font.scale, point(dx + glyph.x, baseline));
            let Some(outline) = font.face.font.outline_glyph(placed) else { continue };
            let area = outline.px_bounds();
            let lean = |y: f32| ((baseline - y) * font.shear).round() as i32;
            let (top, bottom) = (area.min.y as i32, area.max.y.ceil() as i32);
            bounds[0] = bounds[0].min(area.min.x as i32 + lean(area.max.y).min(0) - 1);
            bounds[1] = bounds[1].min(top);
            bounds[2] = bounds[2].max(area.max.x.ceil() as i32 + lean(area.min.y).max(0) + font.embolden + 1);
            bounds[3] = bounds[3].max(bottom);
            outlines.push((outline, font, baseline));
        }
        if outlines.is_empty() {
            return Mask::new(0, 0, 0, 0);
        }
        let mut mask = Mask::new(bounds[0], bounds[1], bounds[2], bounds[3]);
        for (outline, font, baseline) in outlines {
            let area = outline.px_bounds();
            outline.draw(|gx, gy, coverage| {
                let y = area.min.y as i32 + gy as i32;
                let lean = (baseline - y as f32) * font.shear;
                let x = area.min.x as i32 + gx as i32 + lean.round() as i32;
                for stroke in 0..=font.embolden {
                    mask.add(x + stroke, y, coverage);
                }
            });
        }
        mask
    }
}

impl Entry {
    fn bytes(&self) -> usize {
        let Some(raster) = &self.raster else { return 0 };
        let pieces = raster.pieces.iter().flat_map(|piece| {
            [piece.shadow.as_ref(), piece.stroke.as_ref(), Some(&piece.fill), piece.lit.as_ref()]
        });
        let last = [raster.posed.as_ref().map(|posed| &posed.1), raster.blurred.as_ref().map(|blurred| &blurred.1)];
        pieces
            .chain(last)
            .flatten()
            .chain(raster.backing.iter().chain(&raster.boxes))
            .chain([&raster.whole])
            .map(|sprite| sprite.data.len())
            .sum()
    }

    fn draw(&mut self, bgra: &mut [u8], width: u32, height: u32, item: &Placed, time: Option<f64>) {
        let style = &item.caption.style;
        let (w, h) = self.layout.size();
        let (mut x, mut y) = (item.x, item.y);
        // Drawn between pixels, text needs redoing for every step it is
        // dragged: fine for plain text, slow for the rest, which sits on
        // whole pixels instead.
        let plain = self.shape.is_none()
            && style.stroke_width <= 0.0
            && !style.shadow
            && style.highlight == Highlight::None
            && style.animation.grain() == Grain::Whole
            && style.rotation == 0.0
            && self.layout.reduced == 1.0;
        if !plain {
            (x, y) = (x.round(), y.round());
        }
        let offset = (x - x.floor(), y - y.floor());
        if self.raster.as_ref().is_none_or(|raster| raster.offset != offset) {
            self.raster = Some(self.rasterize(offset));
        }

        let caption = item.caption;
        let t = time.map(|time| ((time - caption.start) as f32, (caption.end - caption.start) as f32));
        let reduced = self.layout.reduced;
        let pose = t.map(|(t, length)| {
            style.animation.pose(t, caption.phase as f32, length, self.layout.em / reduced, height as f32)
        });
        let pose = pose.unwrap_or(Pose { dx: 0.0, dy: 0.0, scale: 1.0, opacity: 1.0, blur: 0.0 });
        if pose.opacity * style.opacity <= 0.0 {
            return;
        }
        let looks = t.and_then(|(t, length)| self.looks(caption, t, length));
        let posed = looks.is_some();
        let em = self.layout.em;
        let raster = self.raster.as_mut().expect("just drawn");
        let mut sprite = match looks {
            None => &raster.whole,
            Some(looks) => {
                if raster.posed.as_ref().is_none_or(|(last, _)| *last != looks) {
                    let sprite = raster.compose(&self.layout.words, Some(&looks));
                    raster.posed = Some((looks, sprite));
                    raster.blurred = None;
                }
                &raster.posed.as_ref().expect("just made").1
            }
        };
        // Blurring is slow, so it goes in steps, each kept until the next.
        let level = (pose.blur * 12.0).round() as u8;
        let mut smaller = 1.0;
        if level > 0 {
            if raster.blurred.as_ref().is_none_or(|(last, ..)| *last != (level, posed)) {
                let (soft, smaller) = sprite.blurred(level as f32 / 12.0 * em * BLUR_REACH);
                raster.blurred = Some(((level, posed), soft, smaller));
            }
            let (_, soft, by) = raster.blurred.as_ref().expect("just made");
            (sprite, smaller) = (soft, *by as f32);
        }
        let middle = (offset.0 + self.layout.width / 2.0, offset.1 + self.layout.height / 2.0);
        let place = Place {
            from: (middle.0 / smaller, middle.1 / smaller),
            to: (x + w / 2.0 + pose.dx, y + h / 2.0 + pose.dy),
            scale: pose.scale / reduced * smaller,
            rotation: style.rotation,
        };
        debug_assert_eq!(bgra.len(), width as usize * height as usize * 4);
        raster::draw(bgra, width as usize, sprite, place, pose.opacity * style.opacity);
    }

    /// How each piece looks now, or `None` when they are all at rest.
    fn looks(&self, caption: &Caption, t: f32, length: f32) -> Option<Vec<Look>> {
        let style = &caption.style;
        let highlight = match style.highlight {
            Highlight::OneWord => Highlight::None,
            highlight => highlight,
        };
        if highlight == Highlight::None && style.animation.grain() == Grain::Whole {
            return None;
        }
        let spoken = if highlight == Highlight::None { None } else { caption.word_at(t as f64) };
        let pieces = &self.raster.as_ref()?.pieces;
        let looks: Vec<Look> = pieces
            .iter()
            .enumerate()
            .map(|(index, piece)| {
                let mut pose = style.animation.piece_pose(
                    t,
                    caption.phase as f32,
                    length,
                    self.layout.em,
                    (piece.word, self.layout.words.len()),
                    (index, pieces.len()),
                );
                let now = spoken.is_some_and(|(word, _)| word == piece.word);
                let said = spoken.is_some_and(|(word, _)| word >= piece.word);
                match highlight {
                    Highlight::Reveal if !said => pose.opacity = 0.0,
                    Highlight::Pop if now => {
                        let since = t - spoken.map_or(0.0, |(_, word)| word.start as f32);
                        pose.scale *= 1.0 + POP_GROWTH * (since / 0.12).clamp(0.0, 1.0);
                    }
                    _ => {}
                }
                let lit = match highlight {
                    Highlight::Word | Highlight::Pop => now,
                    Highlight::Karaoke => said,
                    _ => false,
                };
                Look { pose, lit, boxed: highlight == Highlight::Box && now }
            })
            .collect();
        let rest = Look { pose: PiecePose::REST, lit: false, boxed: false };
        looks.iter().any(|look| *look != rest).then_some(looks)
    }

    fn rasterize(&self, offset: (f32, f32)) -> Raster {
        let (style, layout) = (&self.style, &self.layout);
        let em = layout.em;
        let (left, top) = offset;
        let (right, bottom) = (left + layout.width, top + layout.height);
        let shadow_of = |mask: &Mask| {
            style.shadow.then(|| {
                let (sin, cos) = style.shadow_angle.to_radians().sin_cos();
                let mut mask = mask.blurred(style.shadow_blur * em);
                mask.left += (cos * style.shadow_distance * em).round() as i32;
                mask.top += (sin * style.shadow_distance * em).round() as i32;
                Sprite::from_mask(&mask, style.shadow_color, style.shadow_opacity)
            })
        };

        let mut backing = Vec::new();
        if let Some(shape) = self.shape {
            // The preview's height is what shapes are measured against.
            let line = shape.stroke_width * PREVIEW_HEIGHT * layout.k;
            let around = line / 2.0 + 1.0;
            let area = [left - around, top - around, right + around, bottom + around];
            let (cx, cy) = ((left + right) / 2.0, (top + bottom) / 2.0);
            let exact = shape.is_exact();
            let far = |x: f32, y: f32| shape.distance(x - cx, y - cy, layout.width, layout.height);
            let outline = (line > 0.0).then(|| Mask::from_distance(area, exact, |x, y| far(x, y).abs() - line / 2.0));
            let filled = shape.fill.map(|color| (Mask::from_distance(area, exact, far), color));
            let outer = match (&filled, &outline) {
                (Some(_), _) if style.shadow => {
                    Some(Mask::from_distance(area, exact, |x, y| far(x, y) - line / 2.0))
                }
                (Some(_), _) => None,
                (None, outline) => outline.clone(),
            };
            backing.extend(outer.and_then(|mask| shadow_of(&mask)));
            backing.extend(filled.map(|(mask, color)| Sprite::from_mask(&mask, color, 1.0)));
            backing.extend(outline.map(|mask| Sprite::from_mask(&mask, shape.stroke_color, 1.0)));
        } else if style.background {
            let (hw, hh) = (layout.width / 2.0, layout.height / 2.0);
            // Capped at the height of one line, or tall boxes turn into eggs.
            let line = layout.words.first().map_or(layout.height, |word| word[3] - word[1]);
            let radius = style.background_rounding.clamp(0.0, 1.0) * hw.min(hh).min(line * 0.6);
            let mask = if radius < 0.5 {
                let edges = [left, top, right, bottom].map(f32::round);
                Mask::from_distance(edges, true, |_, _| -1.0)
            } else {
                Mask::from_distance([left, top, right, bottom], true, |x, y| {
                    shape::rounded_box(x - left - hw, y - top - hh, hw, hh, radius)
                })
            };
            backing.push(Sprite::from_mask(&mask, style.background_color, style.background_opacity));
        }

        let by_word = !matches!(style.highlight, Highlight::None | Highlight::OneWord);
        let grain = style.animation.grain().max(if by_word { Grain::Words } else { Grain::Whole });
        let groups: Vec<&[Glyph]> = match grain {
            Grain::Whole => vec![&layout.glyphs[..]],
            Grain::Words => layout.glyphs.chunk_by(|a, b| a.word == b.word).collect(),
            Grain::Letters => layout.glyphs.chunks(1).collect(),
        };
        let lights = matches!(style.highlight, Highlight::Word | Highlight::Karaoke | Highlight::Pop);
        let piece = |glyphs: &&[Glyph]| {
            let mask = layout.mask(glyphs, offset);
            let grown = (style.stroke_width > 0.0).then(|| mask.grown(style.stroke_width * em));
            Piece {
                word: glyphs[0].word,
                // A shape casts the shadow for the text on it.
                shadow: if self.shape.is_none() { shadow_of(grown.as_ref().unwrap_or(&mask)) } else { None },
                stroke: grown.map(|mask| Sprite::from_mask(&mask, style.stroke_color, 1.0)),
                fill: Sprite::from_mask(&mask, style.color, 1.0),
                lit: lights.then(|| Sprite::from_mask(&mask, style.highlight_color, 1.0)),
            }
        };
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
        let pieces: Vec<Piece> = if layout.glyphs.is_empty() {
            Vec::new()
        } else if groups.len() < 8 {
            groups.iter().map(piece).collect()
        } else {
            let piece = &piece;
            std::thread::scope(|scope| {
                let parts: Vec<_> = groups
                    .chunks(groups.len().div_ceil(threads))
                    .map(|part| scope.spawn(move || part.iter().map(piece).collect::<Vec<_>>()))
                    .collect();
                parts.into_iter().flat_map(|part| part.join().expect("drawing letters")).collect()
            })
        };
        let boxes: Vec<Sprite> = if style.highlight == Highlight::Box {
            layout
                .words
                .iter()
                .map(|&[l, t, r, b]| {
                    let (l, t, r, b) = (l + left - em * 0.14, t + top, r + left + em * 0.14, b + top);
                    let (hw, hh) = ((r - l) / 2.0, (b - t) / 2.0);
                    let mask = Mask::from_distance([l, t, r, b], true, |x, y| {
                        shape::rounded_box(x - l - hw, y - t - hh, hw, hh, hw.min(hh) * 0.35)
                    });
                    Sprite::from_mask(&mask, style.highlight_color, 1.0)
                })
                .collect()
        } else {
            Vec::new()
        };

        // Room for everything, and for the pieces to move about.
        let mut canvas = [0, 0, right.ceil() as i32, bottom.ceil() as i32];
        let parts = pieces.iter().flat_map(|piece| {
            [piece.shadow.as_ref(), piece.stroke.as_ref(), Some(&piece.fill)].into_iter().flatten()
        });
        for sprite in parts.chain(&backing).chain(&boxes).filter(|sprite| !sprite.is_empty()) {
            let [l, t, r, b] = sprite.bounds();
            canvas = [canvas[0].min(l), canvas[1].min(t), canvas[2].max(r), canvas[3].max(b)];
        }
        let mut room = 0.0;
        if grain != Grain::Whole {
            let widest = layout.words.iter().map(|word| word[2] - word[0]).fold(0.0, f32::max);
            room = em * 0.45 + if style.highlight == Highlight::Pop { widest * POP_GROWTH / 2.0 } else { 0.0 };
        }
        if style.animation.uses(TextMotion::Blur) {
            room += em * BLUR_REACH + 2.0;
        }
        let room = room.ceil() as i32;
        let canvas = [canvas[0] - room, canvas[1] - room, canvas[2] + room, canvas[3] + room];

        let whole = Sprite::new([0; 4]);
        let mut raster = Raster { offset, canvas, backing, pieces, boxes, whole, posed: None, blurred: None };
        raster.whole = raster.compose(&layout.words, None);
        if grain == Grain::Whole {
            // Never put together any other way, and as big as the whole.
            raster.backing = Vec::new();
            raster.pieces = Vec::new();
        }
        raster
    }
}

impl Raster {
    /// Puts the item together, its pieces at rest or as they look now.
    fn compose(&self, words: &[[f32; 4]], looks: Option<&[Look]>) -> Sprite {
        let mut parts: Vec<(&Sprite, Place, f32)> =
            self.backing.iter().map(|sprite| (sprite, Place::HERE, 1.0)).collect();
        let look = |index: usize| {
            looks.map_or(Look { pose: PiecePose::REST, lit: false, boxed: false }, |looks| looks[index])
        };
        let boxed = (0..self.pieces.len()).find(|&index| look(index).boxed);
        if let Some(index) = boxed {
            parts.push((&self.boxes[self.pieces[index].word], Place::HERE, look(index).pose.opacity));
        }
        for layer in 0..3 {
            for (index, piece) in self.pieces.iter().enumerate() {
                let Look { pose, lit, .. } = look(index);
                let sprite = match layer {
                    0 => piece.shadow.as_ref(),
                    1 => piece.stroke.as_ref(),
                    _ => piece.lit.as_ref().filter(|_| lit).or(Some(&piece.fill)),
                };
                let Some(sprite) = sprite else { continue };
                // A word grows around its middle, whatever it is cut into.
                let [l, t, r, b] = words[piece.word];
                let center = ((l + r) / 2.0 + self.offset.0, (t + b) / 2.0 + self.offset.1);
                // Nobody sees a shadow move by less than a pixel.
                let dy = if layer == 0 { pose.dy.round() } else { pose.dy };
                let place = Place {
                    from: center,
                    to: (center.0, center.1 + dy),
                    scale: pose.scale,
                    rotation: 0.0,
                };
                parts.push((sprite, place, pose.opacity));
            }
        }
        Sprite::assembled(self.canvas, &parts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::captions::{CaptionTemplate, CaptionTrack, ShapeKind, StyleChange, TextPreset};

    #[test]
    fn draws_text_and_background_where_the_style_says() {
        let painter = CaptionPainter::new();
        if !painter.has_font() {
            return; // No system font to draw with on this machine.
        }
        let mut track = CaptionTrack::default();
        track.replace_all(vec![(0.0, 1.0, "Hello".to_string())]);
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

    const SIZE: (usize, usize) = (640, 360);

    fn text(style: CaptionStyle) -> Caption {
        let mut track = CaptionTrack::default();
        track.add_text(0.0, 4.0, "one two three".into(), style, (0.5, 0.5));
        track.captions()[0].clone()
    }

    fn drawn(painter: &CaptionPainter, caption: &Caption, (width, height): (usize, usize), time: f64) -> Vec<u8> {
        let mut layer = vec![0u8; width * height * 4];
        painter.draw_at(&mut layer, width as u32, height as u32, std::iter::once(caption), time);
        layer
    }

    /// Left, top, right and bottom of what was drawn on an empty layer.
    fn covered(layer: &[u8], width: usize) -> [usize; 4] {
        let points = || (0..layer.len() / 4).filter(|&i| layer[i * 4 + 3] > 40);
        [
            points().map(|i| i % width).min().unwrap(),
            points().map(|i| i / width).min().unwrap(),
            points().map(|i| i % width).max().unwrap(),
            points().map(|i| i / width).max().unwrap(),
        ]
    }

    #[test]
    fn nothing_about_time_changes_a_still_caption() {
        let painter = CaptionPainter::new();
        let caption = text(CaptionStyle::default());
        let mut still = vec![0u8; SIZE.0 * SIZE.1 * 4];
        painter.draw(&mut still, 640, 360, std::iter::once(&caption));
        assert_eq!(drawn(&painter, &caption, SIZE, 0.0), still);
        assert_eq!(drawn(&painter, &caption, SIZE, 3.0), still);
        if painter.has_font() {
            assert_eq!(painter.state().entries.len(), 1, "drawn once and kept");
        }
    }

    #[test]
    fn the_box_is_where_the_item_is_at_any_size() {
        let painter = CaptionPainter::new();
        let mut track = CaptionTrack::default();
        let shape = Shape { width: 0.4, height: 0.2, ..Shape::new(ShapeKind::Rectangle) };
        track.add_shape(0.0, 4.0, shape, (0.25, 0.5));
        track.apply_style(StyleChange::Rotation(90.0));
        track.apply_style(StyleChange::Scale(1.5));
        for (width, height) in [SIZE, (1920, 1080)] {
            let k = height as f32;
            let boxes = painter.boxes(width as u32, height as u32, track.captions().iter());
            let item = boxes[0].unwrap();
            assert_eq!(item.center, (width as f32 / 4.0, k / 2.0));
            assert!((item.width - 0.6 * k).abs() < 0.1 && (item.height - 0.3 * k).abs() < 0.1);
            assert!(item.contains(item.center.0, item.center.1 + 0.29 * k, 0.0));
            assert!(!item.contains(item.center.0 + 0.2 * k, item.center.1, 0.0));
            let [left, top, right, bottom] = covered(&drawn(&painter, &track.captions()[0], (width, height), 1.0), width);
            let corners = item.corners();
            let near = |a: usize, b: f32| (a as f32 - b).abs() < 2.5;
            assert!(near(left, corners[3].0) && near(top, corners[0].1), "{corners:?}");
            assert!(near(right, corners[0].0) && near(bottom, corners[2].1), "{corners:?}");
        }
    }

    #[test]
    fn every_look_draws_and_every_motion_settles() {
        let painter = CaptionPainter::new();
        if !painter.has_font() {
            return;
        }
        let looks = TextPreset::ALL.map(TextPreset::style).into_iter();
        for style in looks.chain(CaptionTemplate::ALL.map(CaptionTemplate::style)) {
            let layer = drawn(&painter, &text(style), SIZE, 2.0);
            assert!(layer.chunks_exact(4).filter(|pixel| pixel[3] > 0).count() > 200);
            assert!(layer.chunks_exact(4).all(|pixel| pixel[..3].iter().all(|value| *value <= pixel[3])));
        }
        for enter in TextMotion::ALL.into_iter().skip(1) {
            let mut style = TextPreset::Outline.style();
            let still = drawn(&painter, &text(style), SIZE, 2.0);
            style.animation.enter = enter;
            let moving = text(style);
            assert_ne!(drawn(&painter, &moving, SIZE, 0.2), still, "{enter:?}");
            let settled = drawn(&painter, &moving, SIZE, 2.0);
            let off = settled.iter().zip(&still).map(|(a, b)| a.abs_diff(*b)).max();
            // Letters drawn one by one meet a little differently.
            let close = settled.iter().zip(&still).filter(|(a, b)| a.abs_diff(**b) > 60).count();
            assert!(close < 200, "{enter:?} {off:?}");
        }
    }

    #[test]
    fn the_highlight_follows_the_voice() {
        let painter = CaptionPainter::new();
        if !painter.has_font() {
            return;
        }
        let style = CaptionStyle { highlight: Highlight::Word, highlight_color: 0xFF0000, ..CaptionStyle::default() };
        let mut track = CaptionTrack::default();
        let id = track.add_text(0.0, 4.0, "one two three".into(), style, (0.5, 0.5));
        let word = |start: f64| crate::captions::WordTiming { start, end: start + 0.5 };
        track.set_words(id, vec![word(1.0), word(2.0), word(3.0)]);
        let middle = |time: f64| {
            let layer = drawn(&painter, &track.captions()[0], SIZE, time);
            let red: Vec<usize> = (0..layer.len() / 4)
                .filter(|&i| layer[i * 4 + 2] > 200 && layer[i * 4 + 1] < 60)
                .map(|i| i % SIZE.0)
                .collect();
            red.iter().sum::<usize>().checked_div(red.len())
        };
        assert_eq!(middle(0.5), None);
        assert!(middle(1.1) < middle(2.1) && middle(2.7) < middle(3.1));
        assert_eq!(middle(2.1), middle(2.7), "stays through the pause");
    }

    #[test]
    fn narrower_wrapping_makes_it_taller_and_scale_doesnt_rewrap() {
        let painter = CaptionPainter::new();
        if !painter.has_font() {
            return;
        }
        let size = |style| {
            let item = painter.boxes(640, 360, std::iter::once(&text(style)))[0].unwrap();
            (item.width, item.height)
        };
        let base = CaptionStyle::default();
        let (wide, low) = size(base);
        let (narrow, tall) = size(CaptionStyle { wrap_width: 0.1, ..base });
        assert!(narrow < wide && tall > low * 2.5);
        let (scaled, _) = size(CaptionStyle { scale: 5.0, ..base });
        assert!((scaled / wide - 5.0).abs() < 0.05);
        assert!(size(CaptionStyle { letter_spacing: 0.5, ..base }).0 > wide);
    }

    #[test]
    fn an_absurdly_big_text_stays_within_memory() {
        let painter = CaptionPainter::new();
        let mut caption = text(CaptionStyle { font_size: 96.0, scale: 5.0, ..CaptionStyle::default() });
        caption.text = "many words ".repeat(400);
        drawn(&painter, &caption, SIZE, 1.0);
        assert!(painter.state().entries.iter().all(|entry| entry.bytes() < 16 << 20));
    }

    #[test]
    fn a_shape_stays_whatever_its_words_do() {
        let painter = CaptionPainter::new();
        let mut track = CaptionTrack::default();
        let id = track.add_shape(0.0, 4.0, Shape::new(ShapeKind::Rectangle), (0.5, 0.5));
        track.apply_style(StyleChange::Template(CaptionTemplate::OneWord));
        let shown = |track: &CaptionTrack| {
            drawn(&painter, &track.captions()[0], SIZE, 0.1).iter().any(|value| *value > 0)
        };
        assert!(shown(&track), "without text");
        track.set_text(id, "late".into());
        track.set_words(id, vec![crate::captions::WordTiming { start: 2.0, end: 3.0 }]);
        assert!(shown(&track), "before its first word");
    }

    #[test]
    fn jumping_about_shows_what_playing_does() {
        let style = CaptionStyle {
            highlight: Highlight::Word,
            animation: TextAnimation { enter: TextMotion::Blur, exit: TextMotion::Blur, ..Default::default() },
            ..CaptionStyle::default()
        };
        let mut caption = text(style);
        // Nothing is lit coming in, the last word is going out, equally blurred.
        caption.words = [1.0, 2.0, 3.0].map(|start| crate::captions::WordTiming { start, end: start + 1.0 }).into();
        let kept = CaptionPainter::new();
        for time in [0.25, 3.75, 0.25, 3.75] {
            assert!(
                drawn(&kept, &caption, SIZE, time) == drawn(&CaptionPainter::new(), &caption, SIZE, time),
                "at {time}"
            );
        }
    }
}
