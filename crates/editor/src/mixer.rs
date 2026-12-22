//! Mixes every sound on the timeline: each source decoded from its place in
//! time, at its speed (pitch kept), with its effects, shaped by its fades,
//! volume and pan, with auto-duck, and summed. Used for playback, export
//! and auto captions.

use std::collections::VecDeque;

use crate::video_track::AudioSource;
use crate::voice::Chain;

/// Frames (stereo sample pairs) mixed per chunk.
const CHUNK_FRAMES: u64 = 2048;

/// One source while mixing: where it sits, in frames, and its decoder.
struct Voice {
    source: AudioSource,
    start: u64,
    end: u64,
    decoder: Option<media::AudioDecoder>,
    opened: bool,
    /// Decoded samples not mixed yet (interleaved stereo).
    pending: VecDeque<f32>,
    /// For clips not played as recorded: speed, tone and effects.
    chain: Option<Chain>,
}

impl Voice {
    /// Opens the file where `skip` timeline seconds into the source are.
    fn open(&mut self, skip: f64, rate: u32) {
        let source = &self.source;
        // Echoes and the like start a little earlier, unheard, so joining
        // a clip midway sounds as if it had played from its start.
        let warm_up = crate::voice::warm_up(&AudioSource {
            clip_offset: source.clip_offset + skip,
            ..source.clone()
        });
        let start = source.source_start + (skip - warm_up) * source.speed;
        self.decoder = media::AudioDecoder::open(&source.path, rate).ok().and_then(|mut decoder| {
            decoder.seek(start).ok()?;
            Some(decoder)
        });
        self.chain = Chain::new(source, rate);
        let unheard = (warm_up * rate as f64).round() as usize * 2;
        if unheard > 0 {
            self.fill(unheard);
            self.pending.drain(..unheard);
        }
    }

    /// Fills `pending` to at least `wanted` samples: decoded, stretched to
    /// the clip's speed, and silence once the file runs out.
    fn fill(&mut self, wanted: usize) {
        while self.pending.len() < wanted {
            match self.decoder.as_mut().map(|decoder| decoder.next_samples()) {
                Some(Ok(Some(samples))) => match &mut self.chain {
                    Some(chain) => self.pending.extend(chain.push(samples)),
                    None => self.pending.extend(samples),
                },
                // The file ended early or can't be read.
                _ => {
                    self.decoder = None;
                    if let Some(mut chain) = self.chain.take() {
                        self.pending.extend(chain.finish());
                    }
                    if self.pending.len() < wanted {
                        self.pending.resize(wanted, 0.0);
                    }
                }
            }
        }
    }

    /// Level at `frame` (timeline frames from playback start): the volume
    /// shaped by the fades.
    fn gain(&self, frame: u64, rate: u32) -> f32 {
        let source = &self.source;
        let into_clip = source.clip_offset + (frame - self.start) as f64 / rate as f64;
        let mut gain = 1.0f64;
        if source.fade_in > 0.0 {
            gain = gain.min(into_clip / source.fade_in);
        }
        if source.fade_out > 0.0 {
            gain = gain.min((source.clip_length - into_clip) / source.fade_out);
        }
        // An even-power curve sounds smoother than a straight line.
        let gain = gain.clamp(0.0, 1.0);
        (gain * gain) as f32 * source.volume
    }
}

/// Auto-duck: how low a ducked track goes, how loud the rest must be to
/// trigger it, and how fast it dips and recovers (seconds).
const DUCK_LEVEL: f32 = 0.3;
const DUCK_THRESHOLD: f32 = 0.02;
const DUCK_ATTACK: f32 = 0.05;
const DUCK_RELEASE: f32 = 0.4;

/// Mixes every sound on the timeline: each source decoded from its place
/// in time, scaled by its volume, and summed. Silence where nothing plays.
pub struct TrackAudio {
    rate: u32,
    voices: Vec<Voice>,
    /// Frames mixed so far.
    position: u64,
    end: u64,
    /// The ducked tracks' current level, eased toward its target.
    duck_gain: f32,
}

impl TrackAudio {
    pub fn new(plan: Vec<AudioSource>, rate: u32) -> Self {
        let frames = |seconds: f64| (seconds.max(0.0) * rate as f64).round() as u64;
        let voices: Vec<Voice> = plan
            .into_iter()
            .map(|source| {
                let start = frames(source.start);
                let end = start + frames(source.duration);
                Voice {
                    source,
                    start,
                    end,
                    decoder: None,
                    opened: false,
                    pending: VecDeque::new(),
                    chain: None,
                }
            })
            .collect();
        let end = voices.iter().map(|voice| voice.end).max().unwrap_or(0);
        Self {
            rate,
            voices,
            position: 0,
            end,
            duck_gain: 1.0,
        }
    }

    /// The next stretch of interleaved stereo samples, or `None` at the end.
    pub fn next_chunk(&mut self) -> Option<Vec<f32>> {
        if self.position >= self.end {
            return None;
        }
        let from = self.position;
        let to = (from + CHUNK_FRAMES).min(self.end);
        let mut mix = vec![0.0f32; ((to - from) * 2) as usize];
        let rate = self.rate;
        // Everything else first, so the ducked tracks know how loud it is.
        let mut ducked = vec![0.0f32; mix.len()];
        for voice in &mut self.voices {
            if voice.end <= from || voice.start >= to || !voice.source.has_audio {
                continue;
            }
            let begin = voice.start.max(from);
            let finish = voice.end.min(to);
            if !voice.opened {
                voice.opened = true;
                // Joining partway (playback started inside this clip).
                voice.open((begin - voice.start) as f64 / rate as f64, rate);
            }
            let wanted = ((finish - begin) * 2) as usize;
            voice.fill(wanted);
            let offset = ((begin - from) * 2) as usize;
            let target = if voice.source.duck { &mut ducked } else { &mut mix };
            let samples: Vec<f32> = voice.pending.drain(..wanted).collect();
            let (left, right) = voice.source.sound.gains();
            for (index, pair) in samples.chunks_exact(2).enumerate() {
                let gain = voice.gain(begin + index as u64, rate);
                target[offset + index * 2] += pair[0] * gain * left;
                target[offset + index * 2 + 1] += pair[1] * gain * right;
            }
            if voice.end <= to {
                voice.decoder = None;
                voice.chain = None;
                voice.pending = VecDeque::new();
            }
        }

        // Duck: dip the ducked tracks while the rest is audible.
        let loudness = (mix.iter().map(|s| s * s).sum::<f32>() / mix.len().max(1) as f32).sqrt();
        let target_gain = if loudness > DUCK_THRESHOLD { DUCK_LEVEL } else { 1.0 };
        let step_down = (1.0 - DUCK_LEVEL) / (DUCK_ATTACK * rate as f32);
        let step_up = (1.0 - DUCK_LEVEL) / (DUCK_RELEASE * rate as f32);
        for (pair, ducked) in mix.chunks_exact_mut(2).zip(ducked.chunks_exact(2)) {
            if self.duck_gain > target_gain {
                self.duck_gain = (self.duck_gain - step_down).max(target_gain);
            } else {
                self.duck_gain = (self.duck_gain + step_up).min(target_gain);
            }
            pair[0] += ducked[0] * self.duck_gain;
            pair[1] += ducked[1] * self.duck_gain;
        }
        for sample in &mut mix {
            *sample = sample.clamp(-1.0, 1.0);
        }
        self.position = to;
        Some(mix)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../media/tests/fixtures/rgb-3s.mp4")
    }

    fn source(start: f64, duration: f64) -> AudioSource {
        AudioSource {
            path: fixture(),
            has_audio: true,
            start,
            source_start: 0.0,
            duration,
            volume: 1.0,
            speed: 1.0,
            fade_in: 0.0,
            fade_out: 0.0,
            clip_offset: 0.0,
            clip_length: duration,
            duck: false,
            sound: Default::default(),
        }
    }

    fn mix(plan: Vec<AudioSource>) -> Vec<f32> {
        let mut track = TrackAudio::new(plan, 48_000);
        let mut out = Vec::new();
        while let Some(chunk) = track.next_chunk() {
            out.extend(chunk);
        }
        out
    }

    /// Peak level of the left channel between two times.
    fn peak(samples: &[f32], from: f64, to: f64) -> f32 {
        let (a, b) = ((from * 48_000.0) as usize * 2, (to * 48_000.0) as usize * 2);
        samples[a..b.min(samples.len())].iter().step_by(2).fold(0.0, |p, s| p.max(s.abs()))
    }

    #[test]
    fn pan_and_loudness_set_each_side() {
        use crate::sound::Sound;
        let right = |samples: &[f32]| samples.iter().skip(1).step_by(2).fold(0f32, |p, s| p.max(s.abs()));
        let plain = mix(vec![source(0.0, 1.0)]);
        let mut panned = source(0.0, 1.0);
        panned.sound = Sound { pan: -0.5, normalize: true, normalize_gain: 2.0, ..Sound::default() };
        let out = mix(vec![panned]);
        assert!((peak(&out, 0.2, 0.8) / peak(&plain, 0.2, 0.8) - 2.0).abs() < 0.01);
        assert!((right(&out) / right(&plain) - 1.0).abs() < 0.01);
    }

    /// Playback from the middle of a clip matches the same moment of an
    /// export, which plays it from the start.
    #[test]
    fn joining_midway_sounds_the_same() {
        use crate::sound::{Equalizer, Sound, VoiceEffect};
        for voice in [VoiceEffect::Echo, VoiceEffect::Reverb, VoiceEffect::Megaphone] {
            let mut whole = source(0.0, 3.0);
            whole.sound = Sound { voice, equalizer: Equalizer::Warm, ..Sound::default() };
            let mut joined = whole.clone();
            (joined.source_start, joined.clip_offset, joined.duration) = (2.5, 2.5, 0.5);
            let (whole, joined) = (mix(vec![whole]), mix(vec![joined]));
            // The coder's own start-up differs a little after a seek.
            let off = whole[240_000..].iter().zip(&joined).fold(0f32, |p, (a, b)| p.max((a - b).abs()));
            assert!(off < 0.02, "{voice:?}: {off}");
        }
    }

    #[test]
    fn fades_ramp_the_sound() {
        let mut tone = source(0.0, 2.0);
        tone.fade_in = 0.5;
        tone.fade_out = 0.5;
        let out = mix(vec![tone]);
        let full = peak(&out, 0.8, 1.2);
        assert!(peak(&out, 0.0, 0.05) < full * 0.05, "silent at the very start");
        assert!(peak(&out, 0.2, 0.3) < full * 0.5, "still fading in");
        assert!(peak(&out, 1.95, 2.0) < full * 0.05, "silent at the very end");
    }

    #[test]
    fn a_faster_clip_takes_less_time() {
        let mut fast = source(0.0, 1.0);
        fast.speed = 2.0;
        let out = mix(vec![fast]);
        assert_eq!(out.len(), 48_000 * 2);
        assert!(peak(&out, 0.3, 0.7) > 0.05, "the tone is there at 2×");
    }

    #[test]
    fn ducked_tracks_dip_under_the_others() {
        let mut music = source(0.0, 3.0);
        music.duck = true;
        let alone = mix(vec![music.clone()]);
        // A "voice" over the middle second.
        let with_voice = mix(vec![music, source(1.0, 1.0)]);
        let music_level = peak(&alone, 1.3, 1.7);
        let under_voice = peak(&with_voice, 1.3, 1.7);
        // The voice is the same tone at full level, so with the music
        // at 30% the sum is about 1.3× the tone.
        assert!(under_voice < music_level * 1.5, "{under_voice} vs {music_level}");
        assert!((peak(&with_voice, 2.6, 2.9) - music_level).abs() < 0.03, "recovers after");
    }
}
