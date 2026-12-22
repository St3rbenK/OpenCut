//! How a clip looks: its placement (turn, zoom, mirror, opacity), its
//! colors, and removing a green or blue background.

use serde::{Deserialize, Serialize};

pub const MIN_ZOOM: f32 = 0.1;
pub const MAX_ZOOM: f32 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    /// Size relative to how the clip sits in the frame. Overlays also have
    /// their own scale.
    pub zoom: f32,
    /// How far the center moved from where the clip sits (the middle, or an
    /// overlay's position), in frame widths and heights.
    pub offset: (f32, f32),
    /// Degrees clockwise.
    pub rotation: f32,
    pub flip_h: bool,
    pub flip_v: bool,
    /// 0 (invisible) to 1.
    pub opacity: f32,
    pub color: ColorAdjust,
    pub key: Option<ChromaKey>,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            offset: (0.0, 0.0),
            rotation: 0.0,
            flip_h: false,
            flip_v: false,
            opacity: 1.0,
            color: ColorAdjust::default(),
            key: None,
        }
    }
}

impl Look {
    pub fn clamped(self) -> Self {
        Self {
            zoom: self.zoom.clamp(MIN_ZOOM, MAX_ZOOM),
            offset: (self.offset.0.clamp(-1.5, 1.5), self.offset.1.clamp(-1.5, 1.5)),
            // Kept in -180..180, so a full turn is no turn.
            rotation: (self.rotation + 180.0).rem_euclid(360.0) - 180.0,
            opacity: self.opacity.clamp(0.0, 1.0),
            color: self.color.clamped(),
            key: self.key.map(|key| ChromaKey { strength: key.strength.clamp(0.0, 1.0), ..key }),
            ..self
        }
    }

    /// The clip sits as it would without any of the placement settings.
    pub fn in_place(&self) -> bool {
        Self { color: ColorAdjust::default(), key: None, ..*self } == Self::default()
    }
}

/// Color settings, each -1 to 1 (0 leaves the picture alone), but for
/// `fade` and `vignette`, which go from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorAdjust {
    pub brightness: f32,
    pub contrast: f32,
    pub saturation: f32,
    /// Cold (blue) to warm (orange).
    pub temperature: f32,
    /// Washed-out blacks, like old film.
    pub fade: f32,
    /// Darker corners.
    pub vignette: f32,
}

impl ColorAdjust {
    fn clamped(self) -> Self {
        Self {
            brightness: self.brightness.clamp(-1.0, 1.0),
            contrast: self.contrast.clamp(-1.0, 1.0),
            saturation: self.saturation.clamp(-1.0, 1.0),
            temperature: self.temperature.clamp(-1.0, 1.0),
            fade: self.fade.clamp(0.0, 1.0),
            vignette: self.vignette.clamp(0.0, 1.0),
        }
    }
}

/// Ready-made color settings.
pub const FILTERS: [(&str, ColorAdjust); 9] = {
    const fn color(
        brightness: f32,
        contrast: f32,
        saturation: f32,
        temperature: f32,
        fade: f32,
        vignette: f32,
    ) -> ColorAdjust {
        ColorAdjust { brightness, contrast, saturation, temperature, fade, vignette }
    }
    [
        ("None", color(0.0, 0.0, 0.0, 0.0, 0.0, 0.0)),
        ("Vivid", color(0.05, 0.15, 0.35, 0.0, 0.0, 0.0)),
        ("Warm", color(0.05, 0.05, 0.1, 0.4, 0.0, 0.0)),
        ("Cool", color(0.0, 0.08, 0.0, -0.4, 0.0, 0.0)),
        ("Cinema", color(-0.05, 0.25, -0.15, 0.15, 0.1, 0.35)),
        ("Vintage", color(0.05, -0.1, -0.35, 0.35, 0.35, 0.3)),
        ("Soft", color(0.12, -0.2, -0.1, 0.1, 0.15, 0.0)),
        ("B&W", color(0.0, 0.1, -1.0, 0.0, 0.0, 0.0)),
        ("Noir", color(-0.1, 0.45, -1.0, 0.0, 0.0, 0.5)),
    ]
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum KeyColor {
    Green,
    Blue,
}

/// Makes a green or blue background see-through.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChromaKey {
    pub color: KeyColor,
    /// How much counts as background, 0 to 1.
    pub strength: f32,
}

/// Removes the background and applies the colors to a BGRA picture with
/// premultiplied alpha.
pub fn apply(look: &Look, bgra: &mut [u8], width: usize) {
    let row = width.max(1) * 4;
    let height = bgra.len() / row;
    if let Some(key) = look.key {
        for_rows(bgra, row, |_, pixels| remove_background(key, pixels));
    }
    let color = look.color;
    if color == ColorAdjust::default() {
        return;
    }
    // Brightness, contrast, temperature and fade are per channel: a table.
    let table = |warmth: f32| -> [f32; 256] {
        std::array::from_fn(|value| {
            let mut v = value as f32 / 255.0;
            v += color.brightness * 0.35;
            let gain = if color.contrast >= 0.0 { 1.0 + color.contrast * 1.2 } else { 1.0 + color.contrast * 0.7 };
            v = (v - 0.5) * gain + 0.5;
            v *= 1.0 + color.temperature * warmth;
            v = v.clamp(0.0, 1.0);
            (v * (1.0 - color.fade * 0.35) + color.fade * 0.18).clamp(0.0, 1.0) * 255.0
        })
    };
    let tables = [table(-0.3), table(0.04), table(0.25)];
    let saturation = 1.0 + color.saturation * if color.saturation > 0.0 { 1.2 } else { 1.0 };
    let (cx, cy) = (width as f32 / 2.0, height as f32 / 2.0);
    for_rows(bgra, row, |y, pixels| {
        let dy = (y as f32 + 0.5 - cy) / cy;
        for (x, pixel) in pixels.chunks_exact_mut(4).enumerate() {
            let alpha = pixel[3];
            if alpha == 0 {
                continue;
            }
            let straight = |value: u8| {
                if alpha == 255 { value as usize } else { (value as usize * 255 / alpha as usize).min(255) }
            };
            let [b, g, r] = [0, 1, 2].map(|c| tables[c][straight(pixel[c])]);
            let luma = 0.114 * b + 0.587 * g + 0.299 * r;
            let mut shade = alpha as f32 / 255.0;
            if color.vignette > 0.0 {
                let dx = (x as f32 + 0.5 - cx) / cx;
                let far = ((dx * dx + dy * dy) / 2.0).clamp(0.0, 1.0);
                shade *= 1.0 - color.vignette * 0.85 * far * far.sqrt();
            }
            for (out, value) in pixel.iter_mut().zip([b, g, r]) {
                *out = ((luma + (value - luma) * saturation).clamp(0.0, 255.0) * shade).round() as u8;
            }
        }
    });
}

fn remove_background(key: ChromaKey, pixels: &mut [u8]) {
    // How far the screen color must stand above the others to be cut:
    // fully past `cut`, softly from half of it for clean hair and edges.
    let cut = 110.0 - key.strength * 90.0;
    for pixel in pixels.chunks_exact_mut(4) {
        let (b, g, r) = (pixel[0] as f32, pixel[1] as f32, pixel[2] as f32);
        let (screen, others, channel) = match key.color {
            KeyColor::Green => (g, b.max(r), 1),
            KeyColor::Blue => (b, g.max(r), 0),
        };
        let excess = screen - others;
        if excess <= 0.0 {
            continue;
        }
        let keep = 1.0 - ((excess - cut * 0.5) / (cut * 0.5)).clamp(0.0, 1.0);
        // The screen's glow on the subject goes with it.
        if excess > cut * 0.25 {
            pixel[channel] = others as u8;
        }
        if keep < 1.0 {
            for value in pixel.iter_mut() {
                *value = (*value as f32 * keep).round() as u8;
            }
        }
    }
}

/// Runs `work` on every `row` bytes of `data`, spread over a few threads.
pub fn for_rows(data: &mut [u8], row: usize, work: impl Fn(usize, &mut [u8]) + Sync) {
    let rows = data.len() / row;
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    // Small pictures aren't worth starting threads for.
    if threads == 1 || data.len() < 256 * 256 * 4 {
        for (y, line) in data.chunks_exact_mut(row).enumerate() {
            work(y, line);
        }
        return;
    }
    let share = rows.div_ceil(threads);
    std::thread::scope(|scope| {
        for (index, part) in data.chunks_mut(share * row).enumerate() {
            let work = &work;
            scope.spawn(move || {
                for (y, line) in part.chunks_exact_mut(row).enumerate() {
                    work(index * share + y, line);
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(look: Look, pixel: [u8; 4]) -> [u8; 4] {
        let mut data = pixel.to_vec();
        apply(&look, &mut data, 1);
        data.try_into().unwrap()
    }

    fn colored(color: ColorAdjust) -> Look {
        Look { color, ..Look::default() }
    }

    #[test]
    fn no_settings_change_nothing() {
        assert_eq!(after(Look::default(), [12, 34, 56, 255]), [12, 34, 56, 255]);
        assert!(Look { rotation: 360.0, ..Look::default() }.clamped().in_place());
    }

    #[test]
    fn colors_move_the_way_their_names_say() {
        let pixel = [100, 120, 160, 255];
        let gray = after(colored(ColorAdjust { saturation: -1.0, ..Default::default() }), pixel);
        assert!(gray[0] == gray[1] && gray[1] == gray[2], "{gray:?}");
        let bright = after(colored(ColorAdjust { brightness: 0.5, ..Default::default() }), pixel);
        assert!((0..3).all(|c| bright[c] > pixel[c]));
        let warm = after(colored(ColorAdjust { temperature: 0.8, ..Default::default() }), pixel);
        assert!(warm[2] > pixel[2] && warm[0] < pixel[0]);
        let contrast = ColorAdjust { contrast: 0.8, ..Default::default() };
        assert!(after(colored(contrast), [40, 40, 40, 255])[0] < 40);
        assert!(after(colored(contrast), [210, 210, 210, 255])[0] > 210);
    }

    #[test]
    fn a_green_screen_goes_and_the_subject_stays() {
        let look = Look { key: Some(ChromaKey { color: KeyColor::Green, strength: 0.5 }), ..Look::default() };
        assert_eq!(after(look, [40, 220, 40, 255]), [0, 0, 0, 0]);
        let skin = [120, 150, 210, 255];
        assert_eq!(after(look, skin), skin);
        assert_eq!(after(look, [255, 255, 255, 255]), [255; 4]);
        assert_eq!(after(look, [220, 60, 40, 255]), [220, 60, 40, 255], "blue isn't green");
    }

    #[test]
    fn a_vignette_darkens_the_corners_only() {
        let look = colored(ColorAdjust { vignette: 1.0, ..Default::default() });
        let mut data = [200u8, 200, 200, 255].repeat(300 * 300);
        apply(&look, &mut data, 300);
        assert!(data[0] < 80);
        assert!(data[(150 * 300 + 150) * 4] >= 199);
    }
}
