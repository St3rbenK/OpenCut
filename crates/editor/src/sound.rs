//! How a clip sounds, beyond its volume, speed and fades: left or right,
//! noise reduction, even loudness, tone and voice effects. The mixer plays
//! all of it live, so playback and export sound the same.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sound {
    /// -1 (left) to 1 (right).
    pub pan: f32,
    /// Noise reduction: 0 (off) to 1.
    pub denoise: f32,
    /// Play at `normalize_gain`, so clips are about equally loud.
    pub normalize: bool,
    /// What `loudness::normalize_gain` measured for this clip.
    pub normalize_gain: f32,
    pub equalizer: Equalizer,
    pub voice: VoiceEffect,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            pan: 0.0,
            denoise: 0.0,
            normalize: false,
            normalize_gain: 1.0,
            equalizer: Equalizer::Flat,
            voice: VoiceEffect::None,
        }
    }
}

impl Sound {
    pub fn clamped(self) -> Self {
        use crate::loudness::{MAX_GAIN, MIN_GAIN};
        Self {
            pan: self.pan.clamp(-1.0, 1.0),
            denoise: self.denoise.clamp(0.0, 1.0),
            normalize_gain: self.normalize_gain.clamp(MIN_GAIN, MAX_GAIN),
            ..self
        }
    }

    /// The left and right levels. The middle leaves both as they are.
    pub fn gains(&self) -> (f32, f32) {
        let gain = if self.normalize { self.normalize_gain } else { 1.0 };
        (gain * (1.0 - self.pan.max(0.0)), gain * (1.0 + self.pan.min(0.0)))
    }

    /// The same clip for speech recognition: cleaned up, but without
    /// effects that make words harder to tell apart.
    pub fn plain_speech(self) -> Self {
        Self { pan: 0.0, equalizer: Equalizer::Flat, voice: VoiceEffect::None, ..self }
    }
}

/// Tone presets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Equalizer {
    #[default]
    Flat,
    VoiceClarity,
    Bass,
    Treble,
    Warm,
}

impl Equalizer {
    pub const ALL: [Self; 5] = [Self::Flat, Self::VoiceClarity, Self::Bass, Self::Treble, Self::Warm];

    pub fn label(self) -> &'static str {
        match self {
            Self::Flat => "None",
            Self::VoiceClarity => "Voice clarity",
            Self::Bass => "Bass",
            Self::Treble => "Treble",
            Self::Warm => "Warm",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoiceEffect {
    #[default]
    None,
    Deep,
    High,
    Chipmunk,
    Robot,
    Echo,
    Reverb,
    Telephone,
    Megaphone,
}

impl VoiceEffect {
    pub const ALL: [Self; 9] = [
        Self::None,
        Self::Deep,
        Self::High,
        Self::Chipmunk,
        Self::Robot,
        Self::Echo,
        Self::Reverb,
        Self::Telephone,
        Self::Megaphone,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Deep => "Deep",
            Self::High => "High",
            Self::Chipmunk => "Chipmunk",
            Self::Robot => "Robot",
            Self::Echo => "Echo",
            Self::Reverb => "Reverb",
            Self::Telephone => "Telephone",
            Self::Megaphone => "Megaphone",
        }
    }

    /// How much higher the voice gets: 2.0 is an octave up.
    pub(crate) fn pitch(self) -> f64 {
        match self {
            Self::Deep => 0.76,
            Self::High => 1.25,
            Self::Chipmunk => 1.65,
            _ => 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_and_partial_files_load_as_untouched_sound() {
        assert_eq!(serde_json::from_str::<Sound>("{}").unwrap(), Sound::default());
        assert_eq!(Sound::default().gains(), (1.0, 1.0));
        let some: Sound = serde_json::from_str(r#"{"pan":-1.0,"voice":"Robot"}"#).unwrap();
        assert_eq!(some.voice, VoiceEffect::Robot);
        assert_eq!(some.gains(), (1.0, 0.0));
    }

    #[test]
    fn the_measured_gain_only_counts_when_switched_on() {
        let sound = Sound { normalize_gain: 2.0, ..Sound::default() };
        assert_eq!(sound.gains(), (1.0, 1.0));
        assert_eq!(Sound { normalize: true, ..sound }.gains(), (2.0, 2.0));
    }
}
