//! Ready-made looks for text and captions, and the ways a caption marks the
//! word being spoken.

use serde::{Deserialize, Serialize};

use crate::captions::CaptionStyle;
use crate::fonts::FontFamily;

/// Where lines sit against each other in a text of several lines.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextAlign {
    Left,
    #[default]
    Center,
    Right,
}

impl TextAlign {
    pub const ALL: [Self; 3] = [Self::Left, Self::Center, Self::Right];

    pub fn label(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Center => "Center",
            Self::Right => "Right",
        }
    }
}

/// How a caption marks the word being spoken.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Highlight {
    #[default]
    None,
    /// The spoken word changes color.
    Word,
    /// Words change color as they are said, and keep it.
    Karaoke,
    /// A colored box behind the spoken word.
    Box,
    /// The spoken word changes color and grows.
    Pop,
    /// Words appear as they are said.
    Reveal,
    /// Only the spoken word shows.
    OneWord,
}

impl Highlight {
    pub const ALL: [Self; 7] = [
        Self::None,
        Self::Word,
        Self::Karaoke,
        Self::Box,
        Self::Pop,
        Self::Reveal,
        Self::OneWord,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Word => "Spoken word",
            Self::Karaoke => "Karaoke",
            Self::Box => "Word box",
            Self::Pop => "Pop",
            Self::Reveal => "Reveal",
            Self::OneWord => "One word",
        }
    }
}

fn plain() -> CaptionStyle {
    CaptionStyle { background: false, ..CaptionStyle::default() }
}

/// A complete look for a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextPreset {
    Clean,
    SubtitleBar,
    Outline,
    Neon,
    Pop,
    Handwritten,
    Cinematic,
    News,
    StickerLabel,
    Typewriter,
    Elegant,
    Comic,
    SoftShadow,
    Glow,
    Retro,
    Headline,
}

impl TextPreset {
    pub const ALL: [Self; 16] = [
        Self::Clean,
        Self::SubtitleBar,
        Self::Outline,
        Self::Neon,
        Self::Pop,
        Self::Handwritten,
        Self::Cinematic,
        Self::News,
        Self::StickerLabel,
        Self::Typewriter,
        Self::Elegant,
        Self::Comic,
        Self::SoftShadow,
        Self::Glow,
        Self::Retro,
        Self::Headline,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Clean => "Clean",
            Self::SubtitleBar => "Subtitle bar",
            Self::Outline => "Outline",
            Self::Neon => "Neon",
            Self::Pop => "Pop",
            Self::Handwritten => "Handwritten",
            Self::Cinematic => "Cinematic",
            Self::News => "News",
            Self::StickerLabel => "Sticker label",
            Self::Typewriter => "Typewriter",
            Self::Elegant => "Elegant",
            Self::Comic => "Comic",
            Self::SoftShadow => "Soft shadow",
            Self::Glow => "Glow",
            Self::Retro => "Retro",
            Self::Headline => "Headline",
        }
    }

    /// The look, with the size a new text starts with.
    pub fn style(self) -> CaptionStyle {
        let base = CaptionStyle { font_size: 48.0, ..plain() };
        match self {
            Self::Clean => base,
            Self::SubtitleBar => CaptionStyle {
                font_size: 32.0,
                background: true,
                background_opacity: 0.75,
                background_rounding: 0.3,
                background_padding: 0.15,
                ..base
            },
            Self::Outline => CaptionStyle { bold: true, stroke_width: 0.09, ..base },
            Self::Neon => CaptionStyle {
                bold: true,
                color: 0xFFE6FB,
                stroke_width: 0.03,
                stroke_color: 0xFF2FD0,
                shadow: true,
                shadow_color: 0xFF2FD0,
                shadow_distance: 0.0,
                shadow_blur: 0.35,
                shadow_opacity: 1.0,
                letter_spacing: 0.04,
                ..base
            },
            Self::Pop => CaptionStyle {
                font_size: 60.0,
                bold: true,
                uppercase: true,
                color: 0xFFD60A,
                stroke_width: 0.12,
                shadow: true,
                shadow_distance: 0.1,
                shadow_blur: 0.0,
                shadow_opacity: 1.0,
                ..base
            },
            Self::Handwritten => CaptionStyle {
                font_family: FontFamily::HANDWRITTEN,
                shadow: true,
                shadow_distance: 0.04,
                shadow_blur: 0.08,
                line_spacing: 0.95,
                ..base
            },
            Self::Cinematic => CaptionStyle {
                font_family: FontFamily::SERIF,
                font_size: 44.0,
                color: 0xF2E9D8,
                uppercase: true,
                letter_spacing: 0.3,
                line_spacing: 1.3,
                shadow: true,
                shadow_distance: 0.0,
                shadow_blur: 0.25,
                shadow_opacity: 0.6,
                ..base
            },
            Self::News => CaptionStyle {
                font_size: 36.0,
                bold: true,
                background: true,
                background_color: 0xC8102E,
                background_opacity: 1.0,
                background_padding: 0.2,
                align: TextAlign::Left,
                ..base
            },
            Self::StickerLabel => CaptionStyle {
                font_size: 36.0,
                bold: true,
                color: 0x1C1C1E,
                background: true,
                background_color: 0xFFFFFF,
                background_opacity: 1.0,
                background_rounding: 1.0,
                background_padding: 0.25,
                ..base
            },
            Self::Typewriter => CaptionStyle {
                font_family: FontFamily::MONO,
                font_size: 36.0,
                color: 0x1C1C1E,
                background: true,
                background_color: 0xF5EFDF,
                background_opacity: 1.0,
                background_padding: 0.2,
                align: TextAlign::Left,
                ..base
            },
            Self::Elegant => CaptionStyle {
                font_family: FontFamily::SERIF,
                italic: true,
                letter_spacing: 0.05,
                ..base
            },
            Self::Comic => CaptionStyle {
                font_family: FontFamily::HANDWRITTEN,
                font_size: 56.0,
                bold: true,
                color: 0xFFFFFF,
                stroke_width: 0.12,
                stroke_color: 0x0A84FF,
                rotation: -4.0,
                ..base
            },
            Self::SoftShadow => CaptionStyle {
                bold: true,
                shadow: true,
                shadow_distance: 0.08,
                shadow_blur: 0.2,
                shadow_opacity: 0.8,
                ..base
            },
            Self::Glow => CaptionStyle {
                bold: true,
                color: 0xFFFFFF,
                shadow: true,
                shadow_color: 0xFFC94D,
                shadow_distance: 0.0,
                shadow_blur: 0.4,
                shadow_opacity: 1.0,
                ..base
            },
            Self::Retro => CaptionStyle {
                font_size: 56.0,
                bold: true,
                color: 0xFFE8C2,
                stroke_width: 0.05,
                stroke_color: 0x7A2E1D,
                shadow: true,
                shadow_color: 0xE8743B,
                shadow_distance: 0.14,
                shadow_blur: 0.0,
                shadow_opacity: 1.0,
                ..base
            },
            Self::Headline => CaptionStyle {
                font_family: FontFamily::HEADLINE,
                font_size: 72.0,
                bold: true,
                uppercase: true,
                line_spacing: 0.9,
                ..base
            },
        }
    }
}

/// A caption look that follows the voice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptionTemplate {
    Karaoke,
    Spotlight,
    Marker,
    Bounce,
    Reveal,
    OneWord,
    NeonSing,
    Creator,
}

impl CaptionTemplate {
    pub const ALL: [Self; 8] = [
        Self::Karaoke,
        Self::Spotlight,
        Self::Marker,
        Self::Bounce,
        Self::Reveal,
        Self::OneWord,
        Self::NeonSing,
        Self::Creator,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Karaoke => "Karaoke",
            Self::Spotlight => "Spotlight",
            Self::Marker => "Marker",
            Self::Bounce => "Bounce",
            Self::Reveal => "Reveal",
            Self::OneWord => "One word",
            Self::NeonSing => "Neon sing-along",
            Self::Creator => "Creator",
        }
    }

    pub fn style(self) -> CaptionStyle {
        let base = CaptionStyle { font_size: 40.0, bold: true, stroke_width: 0.08, ..plain() };
        match self {
            Self::Karaoke => CaptionStyle { highlight: Highlight::Karaoke, highlight_color: 0xFFD60A, ..base },
            Self::Spotlight => CaptionStyle {
                stroke_width: 0.0,
                background: true,
                background_rounding: 0.3,
                background_padding: 0.15,
                highlight: Highlight::Word,
                highlight_color: 0x32D74B,
                ..base
            },
            Self::Marker => CaptionStyle {
                stroke_width: 0.0,
                shadow: true,
                shadow_blur: 0.12,
                highlight: Highlight::Box,
                highlight_color: 0x7B3FF2,
                ..base
            },
            Self::Bounce => CaptionStyle {
                uppercase: true,
                highlight: Highlight::Pop,
                highlight_color: 0xFFD60A,
                ..base
            },
            Self::Reveal => CaptionStyle { highlight: Highlight::Reveal, ..base },
            Self::OneWord => CaptionStyle {
                font_size: 64.0,
                uppercase: true,
                stroke_width: 0.1,
                highlight: Highlight::OneWord,
                ..base
            },
            Self::NeonSing => CaptionStyle {
                highlight: Highlight::Karaoke,
                highlight_color: 0x5CF2FF,
                ..TextPreset::Neon.style()
            },
            Self::Creator => CaptionStyle {
                font_family: FontFamily::HEADLINE,
                font_size: 52.0,
                uppercase: true,
                stroke_width: 0.12,
                highlight: Highlight::Pop,
                highlight_color: 0x32D74B,
                ..base
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ready_made_look_is_its_own() {
        let looks: Vec<CaptionStyle> = TextPreset::ALL
            .map(TextPreset::style)
            .into_iter()
            .chain(CaptionTemplate::ALL.map(CaptionTemplate::style))
            .collect();
        for (index, look) in looks.iter().enumerate() {
            assert!(!looks[..index].contains(look), "{index}");
        }
        assert!(CaptionTemplate::ALL.iter().all(|t| t.style().highlight != Highlight::None));
    }
}
