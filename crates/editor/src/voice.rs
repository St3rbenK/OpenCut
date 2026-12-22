//! What happens to one clip's sound between its file and the mix: noise
//! reduction, speed, pitch, tone and effects, in that order.

use crate::denoise::{Denoise, noise_profile};
use crate::sound::{Equalizer, VoiceEffect};
use crate::stretch::Stretch;
use crate::video_track::AudioSource;

/// Seconds an echo, a reverb or the noise reduction needs before it sounds
/// as it would had the clip played from its start.
const WARM_UP: f64 = 2.0;

/// How long before a source to start, when playback joins its clip midway.
pub(crate) fn warm_up(source: &AudioSource) -> f64 {
    let lingers = source.sound.denoise > 0.0
        || !matches!(source.sound.voice, VoiceEffect::None | VoiceEffect::Telephone);
    if lingers { source.clip_offset.min(WARM_UP) } else { 0.0 }
}

pub(crate) struct Chain {
    denoise: Option<Denoise>,
    stretch: Option<Stretch>,
    pitch: Option<Pitch>,
    filters: Vec<Biquad>,
    effect: Option<Effect>,
}

impl Chain {
    /// `None` when the sound plays as it is.
    pub fn new(source: &AudioSource, rate: u32) -> Option<Self> {
        let sound = &source.sound;
        let pitch = sound.voice.pitch();
        // The pitch shifter shortens the sound; stretching makes up for it.
        let pace = source.speed / pitch;
        let chain = Self {
            denoise: (sound.denoise > 0.0)
                .then(|| noise_profile(source, rate))
                .flatten()
                .map(|noise| Denoise::new(noise, sound.denoise)),
            stretch: ((pace - 1.0).abs() > 1e-3).then(|| Stretch::new(pace, rate)),
            pitch: (pitch != 1.0).then(|| Pitch::new(pitch, rate)),
            filters: equalizer(sound.equalizer, rate),
            effect: Effect::new(sound.voice, rate),
        };
        let used = chain.denoise.is_some()
            || chain.stretch.is_some()
            || chain.pitch.is_some()
            || !chain.filters.is_empty()
            || chain.effect.is_some();
        used.then_some(chain)
    }

    /// Takes decoded samples in, gives finished ones out as they are ready.
    pub fn push(&mut self, mut samples: Vec<f32>) -> Vec<f32> {
        if let Some(denoise) = &mut self.denoise {
            let mut out = Vec::with_capacity(samples.len());
            denoise.push(&samples, &mut out);
            samples = out;
        }
        self.after_denoise(samples, false)
    }

    /// What is still inside once the file is over.
    pub fn finish(&mut self) -> Vec<f32> {
        let mut rest = Vec::new();
        if let Some(mut denoise) = self.denoise.take() {
            denoise.finish(&mut rest);
        }
        self.after_denoise(rest, true)
    }

    fn after_denoise(&mut self, mut samples: Vec<f32>, last: bool) -> Vec<f32> {
        if let Some(stretch) = &mut self.stretch {
            let mut out = Vec::new();
            stretch.push(&samples);
            stretch.pull(&mut out);
            if last {
                stretch.finish(&mut out);
            }
            samples = out;
        }
        if let Some(pitch) = &mut self.pitch {
            samples = pitch.run(samples);
        }
        for filter in &mut self.filters {
            filter.run(&mut samples);
        }
        if let Some(effect) = &mut self.effect {
            effect.run(&mut samples);
        }
        samples
    }
}

/// Plays the sound `ratio` times faster and higher, like a tape.
struct Pitch {
    ratio: f64,
    /// Interleaved stereo; the first frame is the one before `position`.
    input: Vec<f32>,
    position: f64,
    /// Going up, the highest sounds would fold back down as noise.
    lowpass: Vec<Biquad>,
}

impl Pitch {
    fn new(ratio: f64, rate: u32) -> Self {
        let cut = f64::from(rate) * 0.45 / ratio;
        let lowpass = if ratio > 1.0 { vec![Biquad::lowpass(cut, rate); 2] } else { Vec::new() };
        Self { ratio, input: vec![0.0; 2], position: 1.0, lowpass }
    }

    fn run(&mut self, mut samples: Vec<f32>) -> Vec<f32> {
        for filter in &mut self.lowpass {
            filter.run(&mut samples);
        }
        self.input.append(&mut samples);
        let frames = self.input.len() / 2;
        let mut out = Vec::with_capacity((frames as f64 / self.ratio) as usize * 2 + 2);
        while self.position as usize + 2 < frames {
            let (at, part) = (self.position as usize, self.position.fract() as f32);
            for channel in 0..2 {
                let y = |offset: usize| self.input[(at - 1 + offset) * 2 + channel];
                let (a, b, c, d) = (y(0), y(1), y(2), y(3));
                // A smooth (Catmull-Rom) curve through the four around it.
                let third = 0.5 * (d - a) + 1.5 * (b - c);
                let second = a - 2.5 * b + 2.0 * c - 0.5 * d;
                out.push(((third * part + second) * part + 0.5 * (c - a)) * part + b);
            }
            self.position += self.ratio;
        }
        let used = (self.position as usize - 1).min(frames);
        self.input.drain(..used * 2);
        self.position -= used as f64;
        out
    }
}

/// Zero for what is far too quiet to hear. Processors slow down a lot on
/// the vanishing numbers a filter or an echo would keep alive in silence.
fn settle(value: f32) -> f32 {
    if value.abs() < 1e-10 { 0.0 } else { value }
}

/// A second-order filter on both channels (Bristow-Johnson's cookbook).
#[derive(Clone)]
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    state: [[f32; 2]; 2],
}

impl Biquad {
    fn new(b: [f64; 3], a: [f64; 3]) -> Self {
        Self {
            b: b.map(|v| (v / a[0]) as f32),
            a: [(a[1] / a[0]) as f32, (a[2] / a[0]) as f32],
            state: [[0.0; 2]; 2],
        }
    }

    /// Cosine and "alpha" at a frequency, kept below what `rate` can hold.
    fn angle(frequency: f64, q: f64, rate: u32) -> (f64, f64) {
        let rate = f64::from(rate);
        let angle = std::f64::consts::TAU * frequency.min(rate * 0.45) / rate;
        (angle.cos(), angle.sin() / (2.0 * q))
    }

    fn lowpass(frequency: f64, rate: u32) -> Self {
        let (cos, alpha) = Self::angle(frequency, 0.707, rate);
        let side = (1.0 - cos) / 2.0;
        Self::new([side, 1.0 - cos, side], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
    }

    fn highpass(frequency: f64, rate: u32) -> Self {
        let (cos, alpha) = Self::angle(frequency, 0.707, rate);
        let side = (1.0 + cos) / 2.0;
        Self::new([side, -1.0 - cos, side], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
    }

    fn peak(frequency: f64, decibels: f64, rate: u32) -> Self {
        let (cos, alpha) = Self::angle(frequency, 0.9, rate);
        let a = 10f64.powf(decibels / 40.0);
        Self::new(
            [1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a],
            [1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a],
        )
    }

    /// Raises (or lowers) everything below the frequency, or above it.
    fn shelf(high: bool, frequency: f64, decibels: f64, rate: u32) -> Self {
        let (cos, alpha) = Self::angle(frequency, 0.707, rate);
        let a = 10f64.powf(decibels / 40.0);
        let cos = if high { -cos } else { cos };
        let turn = if high { -1.0 } else { 1.0 };
        let bend = 2.0 * a.sqrt() * alpha;
        Self::new(
            [
                a * ((a + 1.0) - (a - 1.0) * cos + bend),
                turn * 2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                a * ((a + 1.0) - (a - 1.0) * cos - bend),
            ],
            [
                (a + 1.0) + (a - 1.0) * cos + bend,
                turn * -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                (a + 1.0) + (a - 1.0) * cos - bend,
            ],
        )
    }

    fn run(&mut self, samples: &mut [f32]) {
        for pair in samples.chunks_exact_mut(2) {
            for (sample, z) in pair.iter_mut().zip(&mut self.state) {
                let out = self.b[0] * *sample + z[0];
                z[0] = self.b[1] * *sample - self.a[0] * out + z[1];
                z[1] = self.b[2] * *sample - self.a[1] * out;
                *sample = out;
            }
        }
        self.state = self.state.map(|z| z.map(settle));
    }
}

fn equalizer(preset: Equalizer, rate: u32) -> Vec<Biquad> {
    let low = |frequency, decibels| Biquad::shelf(false, frequency, decibels, rate);
    let high = |frequency, decibels| Biquad::shelf(true, frequency, decibels, rate);
    match preset {
        Equalizer::Flat => Vec::new(),
        Equalizer::VoiceClarity => vec![
            Biquad::highpass(90.0, rate),
            Biquad::peak(300.0, -3.0, rate),
            Biquad::peak(3_500.0, 5.0, rate),
            high(9_000.0, 2.0),
        ],
        Equalizer::Bass => vec![low(120.0, 7.0)],
        Equalizer::Treble => vec![high(5_000.0, 6.0)],
        Equalizer::Warm => vec![low(220.0, 3.5), high(5_000.0, -4.0)],
    }
}

/// A delay line for both channels, `length` frames long.
struct Delay {
    buffer: Vec<[f32; 2]>,
    at: usize,
}

impl Delay {
    fn new(seconds: f64, rate: u32) -> Self {
        Self { buffer: vec![[0.0; 2]; ((seconds * f64::from(rate)) as usize).max(1)], at: 0 }
    }

    fn oldest(&self) -> [f32; 2] {
        self.buffer[self.at]
    }

    fn put(&mut self, frame: [f32; 2]) {
        self.buffer[self.at] = frame.map(settle);
        self.at = (self.at + 1) % self.buffer.len();
    }
}

enum Effect {
    /// A buzzing tone under a short, metallic resonance.
    Robot { delay: Delay, phase: f32, step: f32 },
    Echo(Delay),
    /// Many overlapping echoes (Schroeder): ringing ones side by side,
    /// each with its last level smoothed, then two that blur them.
    Reverb { rings: Vec<(Delay, [f32; 2])>, blurs: Vec<Delay> },
    /// A small speaker: only the middle frequencies, pushed too hard.
    Speaker { filters: Vec<Biquad>, drive: f32, level: f32, slap: Option<Delay> },
}

impl Effect {
    fn new(voice: VoiceEffect, rate: u32) -> Option<Self> {
        Some(match voice {
            VoiceEffect::None | VoiceEffect::Deep | VoiceEffect::High | VoiceEffect::Chipmunk => return None,
            VoiceEffect::Robot => Self::Robot {
                delay: Delay::new(0.009, rate),
                phase: 0.0,
                step: 55.0 / rate as f32,
            },
            VoiceEffect::Echo => Self::Echo(Delay::new(0.28, rate)),
            VoiceEffect::Reverb => Self::Reverb {
                rings: [0.0297, 0.0371, 0.0411, 0.0437]
                    .map(|seconds| (Delay::new(seconds, rate), [0.0; 2]))
                    .into(),
                blurs: [0.005, 0.0017].map(|seconds| Delay::new(seconds, rate)).into(),
            },
            VoiceEffect::Telephone => Self::Speaker {
                filters: vec![
                    Biquad::highpass(350.0, rate),
                    Biquad::highpass(350.0, rate),
                    Biquad::lowpass(3_200.0, rate),
                    Biquad::lowpass(3_200.0, rate),
                ],
                drive: 2.0,
                level: 0.75,
                slap: None,
            },
            VoiceEffect::Megaphone => Self::Speaker {
                filters: vec![
                    Biquad::highpass(500.0, rate),
                    Biquad::peak(1_800.0, 8.0, rate),
                    Biquad::lowpass(4_500.0, rate),
                ],
                drive: 6.0,
                level: 0.5,
                slap: Some(Delay::new(0.09, rate)),
            },
        })
    }

    fn run(&mut self, samples: &mut [f32]) {
        match self {
            Self::Robot { delay, phase, step } => {
                for pair in samples.chunks_exact_mut(2) {
                    let buzz = (*phase * std::f32::consts::TAU).sin();
                    *phase = (*phase + *step).fract();
                    let ring = delay.oldest();
                    let frame = [0, 1].map(|c| pair[c] * (0.35 + 0.65 * buzz) + ring[c] * 0.55);
                    delay.put(frame);
                    (pair[0], pair[1]) = (frame[0] * 0.8, frame[1] * 0.8);
                }
            }
            Self::Echo(delay) => {
                for pair in samples.chunks_exact_mut(2) {
                    let echo = delay.oldest();
                    delay.put([pair[0] + echo[0] * 0.4, pair[1] + echo[1] * 0.4]);
                    pair[0] += echo[0] * 0.5;
                    pair[1] += echo[1] * 0.5;
                }
            }
            Self::Reverb { rings, blurs } => {
                for pair in samples.chunks_exact_mut(2) {
                    let mut wet = [0.0; 2];
                    for (index, (delay, smooth)) in rings.iter_mut().enumerate() {
                        let old = delay.oldest();
                        for c in 0..2 {
                            // Highs die first, as in a real room.
                            smooth[c] = settle(smooth[c] + (old[c] - smooth[c]) * 0.7);
                            // Opposite signs per side make it sound wide.
                            let side = if c == 1 && index % 2 == 1 { -1.0 } else { 1.0 };
                            wet[c] += old[c] * side * 0.25;
                        }
                        delay.put([pair[0] + smooth[0] * 0.82, pair[1] + smooth[1] * 0.82]);
                    }
                    for delay in blurs.iter_mut() {
                        let old = delay.oldest();
                        let fed = [0, 1].map(|c| wet[c] + old[c] * 0.6);
                        delay.put(fed);
                        wet = [0, 1].map(|c| old[c] - fed[c] * 0.6);
                    }
                    pair[0] = pair[0] * 0.8 + wet[0] * 0.6;
                    pair[1] = pair[1] * 0.8 + wet[1] * 0.6;
                }
            }
            Self::Speaker { filters, drive, level, slap } => {
                for filter in filters {
                    filter.run(samples);
                }
                for sample in samples.iter_mut() {
                    *sample = (*sample * *drive).tanh() * *level;
                }
                if let Some(delay) = slap {
                    for pair in samples.chunks_exact_mut(2) {
                        let old = delay.oldest();
                        delay.put([pair[0], pair[1]]);
                        pair[0] += old[0] * 0.3;
                        pair[1] += old[1] * 0.3;
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::Sound;

    const RATE: u32 = 48_000;

    fn source(sound: Sound, speed: f64) -> AudioSource {
        AudioSource {
            path: "none".into(),
            has_audio: true,
            start: 0.0,
            source_start: 0.0,
            duration: 2.0 / speed,
            volume: 1.0,
            volume_keys: Default::default(),
            master: 1.0,
            speed,
            reversed: false,
            fade_in: 0.0,
            fade_out: 0.0,
            clip_offset: 0.0,
            clip_length: 2.0 / speed,
            duck: false,
            sound,
        }
    }

    fn tone(frequency: f32) -> Vec<f32> {
        (0..RATE * 2)
            .flat_map(|n| [(n as f32 * frequency * std::f32::consts::TAU / RATE as f32).sin() * 0.2; 2])
            .collect()
    }

    fn run(input: &[f32], sound: Sound, speed: f64) -> Vec<f32> {
        let mut chain = Chain::new(&source(sound, speed), RATE).unwrap();
        let mut out = Vec::new();
        for chunk in input.chunks(2 * 1031) {
            out.extend(chain.push(chunk.to_vec()));
        }
        out.extend(chain.finish());
        out
    }

    fn voice(voice: VoiceEffect) -> Sound {
        Sound { voice, ..Sound::default() }
    }

    /// The left channel's level in the middle second.
    fn level(samples: &[f32]) -> f32 {
        let middle = &samples[samples.len() / 4..samples.len() * 3 / 4];
        (middle.iter().step_by(2).map(|s| s * s).sum::<f32>() / (middle.len() / 2) as f32).sqrt()
    }

    #[test]
    fn untouched_sound_costs_nothing() {
        assert!(Chain::new(&source(Sound::default(), 1.0), RATE).is_none());
    }

    #[test]
    fn pitch_moves_and_the_length_stays() {
        let input = tone(400.0);
        for (effect, speed) in [
            (VoiceEffect::Deep, 1.0),
            (VoiceEffect::High, 1.0),
            (VoiceEffect::Chipmunk, 1.0),
            (VoiceEffect::Chipmunk, 2.0),
        ] {
            let out = run(&input, voice(effect), speed);
            let seconds = out.len() as f64 / 2.0 / f64::from(RATE);
            assert!((seconds - 2.0 / speed).abs() < 0.08, "{effect:?}: {seconds}");
            let left: Vec<f32> = out.iter().step_by(2).copied().collect();
            let middle = &left[left.len() / 4..left.len() * 3 / 4];
            let crossings = middle.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
            let heard = crossings as f64 * f64::from(RATE) / middle.len() as f64;
            let expected = 400.0 * effect.pitch();
            assert!((heard - expected).abs() < 15.0, "{effect:?}: {heard} Hz, not {expected}");
        }
    }

    #[test]
    fn tone_presets_shape_the_right_frequencies() {
        let gain = |equalizer, frequency| {
            let input = tone(frequency);
            level(&run(&input, Sound { equalizer, ..Sound::default() }, 1.0)) / level(&input)
        };
        assert!(gain(Equalizer::Bass, 50.0) > 2.0 && (gain(Equalizer::Bass, 2_000.0) - 1.0).abs() < 0.05);
        assert!(gain(Equalizer::Treble, 12_000.0) > 1.8 && (gain(Equalizer::Treble, 200.0) - 1.0).abs() < 0.05);
        assert!(gain(Equalizer::Warm, 80.0) > 1.3 && gain(Equalizer::Warm, 12_000.0) < 0.75);
        assert!(gain(Equalizer::VoiceClarity, 3_500.0) > 1.5 && gain(Equalizer::VoiceClarity, 40.0) < 0.4);
        let phone = |frequency| level(&run(&tone(frequency), voice(VoiceEffect::Telephone), 1.0));
        assert!(phone(1_000.0) > phone(100.0) * 8.0 && phone(1_000.0) > phone(9_000.0) * 5.0);
    }

    /// Long after the last sound every filter and echo is truly silent,
    /// not busy with numbers so small that they slow the processor down.
    #[test]
    fn silence_ends_in_exact_zeros() {
        let mut click = vec![0.0; RATE as usize * 2 * 10];
        click[0..200].fill(0.8);
        let effects = VoiceEffect::ALL.into_iter().skip(4).map(voice);
        let presets = Equalizer::ALL.into_iter().skip(1).map(|equalizer| Sound { equalizer, ..Sound::default() });
        for sound in effects.chain(presets) {
            let out = run(&click, sound, 1.0);
            assert!(out[out.len() - RATE as usize..].iter().all(|&s| s == 0.0), "{sound:?}");
        }
    }

    /// A click, then silence: the echo and the reverb go on, and die out.
    #[test]
    fn effects_ring_out_and_stay_in_range() {
        let mut click = vec![0.0; RATE as usize * 2 * 4];
        click[0..200].fill(0.8);
        for effect in VoiceEffect::ALL.into_iter().skip(4) {
            let out = run(&click, voice(effect), 1.0);
            assert!(out.iter().all(|s| s.is_finite() && s.abs() < 2.0), "{effect:?}");
            let peak = |from: f64, to: f64| {
                out[(from * 96_000.0) as usize..(to * 96_000.0) as usize].iter().fold(0f32, |p, s| p.max(s.abs()))
            };
            if matches!(effect, VoiceEffect::Echo | VoiceEffect::Reverb) {
                assert!(peak(0.27, 0.3) > 0.01, "{effect:?} rings");
            }
            assert!(peak(3.5, 3.9) < 0.01, "{effect:?} dies out");
        }
    }
}
