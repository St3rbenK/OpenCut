use std::{f32::consts::PI, sync::{OnceLock, atomic::{AtomicU8, Ordering}}};

use gpui::{rems, Hsla, Rems, Rgba, Window, WindowAppearance};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SemanticColors {
    pub background: Hsla,
    pub foreground: Hsla,
    pub card: Hsla,
    pub card_foreground: Hsla,
    pub popover: Hsla,
    pub popover_foreground: Hsla,
    pub primary: Hsla,
    pub primary_foreground: Hsla,
    pub secondary: Hsla,
    pub secondary_foreground: Hsla,
    pub muted: Hsla,
    pub muted_foreground: Hsla,
    pub accent: Hsla,
    pub accent_foreground: Hsla,
    pub destructive: Hsla,
    pub border: Hsla,
    pub input: Hsla,
    pub ring: Hsla,
    pub chart_1: Hsla,
    pub chart_2: Hsla,
    pub chart_3: Hsla,
    pub chart_4: Hsla,
    pub chart_5: Hsla,
    pub sidebar: Hsla,
    pub sidebar_foreground: Hsla,
    pub sidebar_primary: Hsla,
    pub sidebar_primary_foreground: Hsla,
    pub sidebar_accent: Hsla,
    pub sidebar_accent_foreground: Hsla,
    pub sidebar_border: Hsla,
    pub sidebar_ring: Hsla,
    /// The space around the panels.
    pub gutter: Hsla,
    /// One color per kind of track, for its clips and its icon.
    pub track_video: Hsla,
    pub track_overlay: Hsla,
    pub track_audio: Hsla,
    pub track_text: Hsla,
    pub track_caption: Hsla,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub colors: SemanticColors,
    pub radius: Rems,
}

static LIGHT_THEME: OnceLock<Theme> = OnceLock::new();
static DARK_THEME: OnceLock<Theme> = OnceLock::new();

impl Theme {
    pub fn for_appearance(appearance: WindowAppearance) -> &'static Self {
        match appearance {
            WindowAppearance::Light | WindowAppearance::VibrantLight => {
                LIGHT_THEME.get_or_init(Self::light)
            }
            WindowAppearance::Dark | WindowAppearance::VibrantDark => {
                DARK_THEME.get_or_init(Self::dark)
            }
        }
    }

    fn light() -> Self {
        Self {
            colors: SemanticColors {
                background: oklch(1.0, 0.0, 0.0),
                foreground: oklch(0.22, 0.02, 300.0),
                card: oklch(1.0, 0.0, 0.0),
                card_foreground: oklch(0.22, 0.02, 300.0),
                popover: oklch(1.0, 0.0, 0.0),
                popover_foreground: oklch(0.22, 0.02, 300.0),
                primary: oklch(0.6, 0.19, 38.0),
                primary_foreground: oklch(1.0, 0.0, 0.0),
                secondary: oklch(0.955, 0.006, 300.0),
                secondary_foreground: oklch(0.22, 0.02, 300.0),
                muted: oklch(0.955, 0.006, 300.0),
                muted_foreground: oklch(0.52, 0.018, 300.0),
                accent: oklch(0.93, 0.012, 300.0),
                accent_foreground: oklch(0.22, 0.02, 300.0),
                destructive: oklch(0.56, 0.22, 20.0),
                border: oklch(0.9, 0.008, 300.0),
                input: oklch(0.88, 0.01, 300.0),
                ring: oklch(0.6, 0.19, 38.0),
                chart_1: oklch(0.62, 0.1, 285.0),
                chart_2: oklch(0.6, 0.13, 255.0),
                chart_3: oklch(0.62, 0.11, 165.0),
                chart_4: oklch(0.66, 0.15, 55.0),
                chart_5: oklch(0.6, 0.15, 345.0),
                sidebar: oklch(1.0, 0.0, 0.0),
                sidebar_foreground: oklch(0.22, 0.02, 300.0),
                sidebar_primary: oklch(0.6, 0.19, 38.0),
                sidebar_primary_foreground: oklch(1.0, 0.0, 0.0),
                sidebar_accent: oklch(0.955, 0.006, 300.0),
                sidebar_accent_foreground: oklch(0.22, 0.02, 300.0),
                sidebar_border: oklch(0.9, 0.008, 300.0),
                sidebar_ring: oklch(0.6, 0.19, 38.0),
                gutter: oklch(0.92, 0.008, 300.0),
                track_video: oklch(0.57, 0.1, 285.0),
                track_overlay: oklch(0.55, 0.13, 255.0),
                track_audio: oklch(0.55, 0.11, 165.0),
                track_text: oklch(0.6, 0.15, 55.0),
                track_caption: oklch(0.56, 0.15, 345.0),
            },
            radius: rems(0.375),
        }
    }

    fn dark() -> Self {
        Self {
            colors: SemanticColors {
                background: oklch(0.185, 0.012, 300.0),
                foreground: oklch(0.95, 0.006, 300.0),
                card: oklch(0.225, 0.013, 300.0),
                card_foreground: oklch(0.95, 0.006, 300.0),
                popover: oklch(0.27, 0.016, 300.0),
                popover_foreground: oklch(0.95, 0.006, 300.0),
                primary: oklch(0.72, 0.17, 40.0),
                primary_foreground: oklch(0.18, 0.03, 40.0),
                secondary: oklch(0.3, 0.016, 300.0),
                secondary_foreground: oklch(0.95, 0.006, 300.0),
                muted: oklch(0.3, 0.016, 300.0),
                muted_foreground: oklch(0.7, 0.018, 300.0),
                accent: oklch(0.34, 0.02, 300.0),
                accent_foreground: oklch(0.95, 0.006, 300.0),
                destructive: oklch(0.7, 0.19, 22.0),
                border: oklch_with_alpha(1.0, 0.0, 0.0, 0.1),
                input: oklch_with_alpha(1.0, 0.0, 0.0, 0.15),
                ring: oklch(0.72, 0.17, 40.0),
                chart_1: oklch(0.5, 0.09, 285.0),
                chart_2: oklch(0.5, 0.11, 255.0),
                chart_3: oklch(0.5, 0.085, 165.0),
                chart_4: oklch(0.56, 0.13, 50.0),
                chart_5: oklch(0.52, 0.13, 345.0),
                sidebar: oklch(0.225, 0.013, 300.0),
                sidebar_foreground: oklch(0.95, 0.006, 300.0),
                sidebar_primary: oklch(0.72, 0.17, 40.0),
                sidebar_primary_foreground: oklch(0.18, 0.03, 40.0),
                sidebar_accent: oklch(0.3, 0.016, 300.0),
                sidebar_accent_foreground: oklch(0.95, 0.006, 300.0),
                sidebar_border: oklch_with_alpha(1.0, 0.0, 0.0, 0.1),
                sidebar_ring: oklch(0.72, 0.17, 40.0),
                gutter: oklch(0.16, 0.01, 300.0),
                track_video: oklch(0.5, 0.09, 285.0),
                track_overlay: oklch(0.5, 0.11, 255.0),
                track_audio: oklch(0.5, 0.085, 165.0),
                track_text: oklch(0.56, 0.13, 50.0),
                track_caption: oklch(0.52, 0.13, 345.0),
            },
            radius: rems(0.375),
        }
    }
}

pub trait ActiveTheme {
    fn theme(&self) -> &Theme;
}

impl ActiveTheme for Window {
    fn theme(&self) -> &Theme {
        match ThemeChoice::current() {
            ThemeChoice::Dark => Theme::for_appearance(WindowAppearance::Dark),
            ThemeChoice::Light => Theme::for_appearance(WindowAppearance::Light),
            ThemeChoice::System => Theme::for_appearance(self.appearance()),
        }
    }
}

/// The look the person picked. Dark at first: pictures are judged better
/// with nothing bright around them.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ThemeChoice {
    Dark,
    Light,
    System,
}

static CHOICE: AtomicU8 = AtomicU8::new(u8::MAX);

impl ThemeChoice {
    pub const ALL: [Self; 3] = [Self::Dark, Self::Light, Self::System];

    pub fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Light => "Light",
            Self::System => "Same as the system",
        }
    }

    fn file() -> std::path::PathBuf {
        crate::paths::app_data_dir().join("theme.txt")
    }

    pub fn current() -> Self {
        let stored = CHOICE.load(Ordering::Relaxed);
        if let Some(choice) = Self::ALL.get(stored as usize) {
            return *choice;
        }
        let saved = std::fs::read_to_string(Self::file()).unwrap_or_default();
        let choice = Self::ALL.into_iter().find(|choice| choice.label() == saved.trim()).unwrap_or(Self::Dark);
        CHOICE.store(choice as u8, Ordering::Relaxed);
        choice
    }

    pub fn set(self) {
        CHOICE.store(self as u8, Ordering::Relaxed);
        let file = Self::file();
        let _ = file.parent().map(std::fs::create_dir_all);
        // Not saved, it still holds until the app closes.
        let _ = std::fs::write(file, self.label());
    }
}

fn oklch(lightness: f32, chroma: f32, hue_degrees: f32) -> Hsla {
    oklch_with_alpha(lightness, chroma, hue_degrees, 1.0)
}

fn oklch_with_alpha(lightness: f32, chroma: f32, hue_degrees: f32, alpha: f32) -> Hsla {
    let hue_radians = hue_degrees * PI / 180.0;
    let a = chroma * hue_radians.cos();
    let b = chroma * hue_radians.sin();

    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);

    let red = linear_srgb_to_srgb(4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s);
    let green = linear_srgb_to_srgb(-1.268_438 * l + 2.609_757_4 * m - 0.341_319_4 * s);
    let blue = linear_srgb_to_srgb(-0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s);

    Hsla::from(Rgba {
        r: red.clamp(0.0, 1.0),
        g: green.clamp(0.0, 1.0),
        b: blue.clamp(0.0, 1.0),
        a: alpha.clamp(0.0, 1.0),
    })
}

fn linear_srgb_to_srgb(channel: f32) -> f32 {
    if channel >= 0.003_130_8 {
        1.055 * channel.powf(1.0 / 2.4) - 0.055
    } else {
        12.92 * channel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_neutral_oklch_endpoints() {
        let black = Rgba::from(oklch(0.0, 0.0, 0.0));
        let white = Rgba::from(oklch(1.0, 0.0, 0.0));

        assert_eq!(
            black,
            Rgba {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 1.0,
            }
        );
        assert!((white.r - 1.0).abs() < f32::EPSILON);
        assert!((white.g - 1.0).abs() < f32::EPSILON);
        assert!((white.b - 1.0).abs() < f32::EPSILON);
        assert!((white.a - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn keeps_translucent_tokens_translucent() {
        assert_eq!(Theme::dark().colors.border.a, 0.1);
        assert_eq!(Theme::dark().colors.input.a, 0.15);
    }

    #[test]
    fn selects_theme_for_system_appearance() {
        let light = Theme::for_appearance(WindowAppearance::Light);
        let dark = Theme::for_appearance(WindowAppearance::Dark);

        assert!(std::ptr::eq(light, Theme::for_appearance(WindowAppearance::VibrantLight)));
        assert!(std::ptr::eq(dark, Theme::for_appearance(WindowAppearance::VibrantDark)));
        assert_ne!(light.colors.background, dark.colors.background);
    }
}
