//! Measures how loud a clip sounds (ITU-R BS.1770, as streaming services
//! do) to find the gain that makes clips about equally loud.

use std::path::Path;

/// The loudness aimed at, in LUFS: what YouTube and the like play at.
pub const TARGET: f64 = -14.0;
/// The gain never pushes the loudest sample past this (-1 dB).
const PEAK: f32 = 0.891;
/// ±20 dB: a nearly silent recording is left mostly alone.
pub const MIN_GAIN: f32 = 0.1;
pub const MAX_GAIN: f32 = 10.0;

const RATE: u32 = 48_000;
/// Loudness is averaged over 0.4 s blocks, one every 0.1 s.
const STEP: usize = RATE as usize / 10;

/// The standard's two filters at 48 kHz: the head's effect on highs, then
/// a cut of the lows the ear barely hears.
const FILTERS: [[f64; 5]; 2] = [
    [1.53512485958697, -2.69169618940638, 1.19839281085285, -1.69065929318241, 0.73248077421585],
    [1.0, -2.0, 1.0, -1.99004745483398, 0.99007225036621],
];

/// The gain that brings `seconds` of the file from `start` (both in the
/// file's own time) to the target loudness, for `Sound::normalize_gain`.
/// Decodes that whole stretch, so call it off the UI thread.
pub fn normalize_gain(path: &Path, start: f64, seconds: f64) -> Result<f32, String> {
    let read = |error| format!("Could not read the sound: {error}");
    let mut decoder = media::AudioDecoder::open(path, RATE).map_err(read)?;
    decoder.seek(start).map_err(read)?;
    let mut left = (seconds.max(0.0) * f64::from(RATE)) as usize;
    let mut meter = Meter::default();
    while left > 0 {
        let Some(samples) = decoder.next_samples().map_err(read)? else {
            break;
        };
        let count = left.min(samples.len() / 2);
        meter.push(&samples[..count * 2]);
        left -= count;
    }
    let loudness = meter.loudness().ok_or("This clip has no sound to measure")?;
    let gain = 10f64.powf((TARGET - loudness) / 20.0) as f32;
    Ok(gain.min(PEAK / meter.peak).clamp(MIN_GAIN, MAX_GAIN))
}

#[derive(Default)]
struct Meter {
    state: [[[f64; 2]; 2]; 2],
    /// Mean square of every 0.1 s, both channels summed.
    steps: Vec<f64>,
    sum: f64,
    count: usize,
    peak: f32,
}

impl Meter {
    fn push(&mut self, samples: &[f32]) {
        for pair in samples.chunks_exact(2) {
            for (&sample, state) in pair.iter().zip(&mut self.state) {
                self.peak = self.peak.max(sample.abs());
                let mut value = f64::from(sample);
                for (&[b0, b1, b2, a1, a2], z) in FILTERS.iter().zip(state) {
                    let out = b0 * value + z[0];
                    z[0] = b1 * value - a1 * out + z[1];
                    z[1] = b2 * value - a2 * out;
                    value = out;
                }
                self.sum += value * value;
            }
            self.count += 1;
            if self.count == STEP {
                self.steps.push(self.sum / STEP as f64);
                (self.sum, self.count) = (0.0, 0);
            }
        }
        // In silence the filters would go on with ever smaller numbers,
        // which processors are slow at.
        for value in self.state.as_flattened_mut().as_flattened_mut() {
            if value.abs() < 1e-30 {
                *value = 0.0;
            }
        }
    }

    /// In LUFS, ignoring the silent and the much quieter parts; `None`
    /// for silence.
    fn loudness(&self) -> Option<f64> {
        let blocks: Vec<f64> = if self.steps.len() >= 4 {
            self.steps.windows(4).map(|four| four.iter().sum::<f64>() / 4.0).collect()
        } else {
            // Shorter than one block: all there is.
            let frames = self.steps.len() * STEP + self.count;
            let total = self.steps.iter().sum::<f64>() * STEP as f64 + self.sum;
            vec![total / frames.max(1) as f64]
        };
        let lufs = |power: f64| -0.691 + 10.0 * power.log10();
        let mean_above = |gate: f64| {
            let loud: Vec<f64> = blocks.iter().copied().filter(|&power| lufs(power) > gate).collect();
            (!loud.is_empty()).then(|| lufs(loud.iter().sum::<f64>() / loud.len() as f64))
        };
        mean_above(mean_above(-70.0)? - 10.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(level: f32, seconds: usize) -> Vec<f32> {
        (0..RATE as usize * seconds)
            .flat_map(|n| [(n as f32 * 997.0 * std::f32::consts::TAU / RATE as f32).sin() * level; 2])
            .collect()
    }

    /// The standard's own check: a full-scale 997 Hz sine in one channel
    /// reads -3.01, so in both it reads 0.
    #[test]
    fn reads_the_reference_tone() {
        let mut meter = Meter::default();
        meter.push(&tone(1.0, 2));
        assert!(meter.loudness().unwrap().abs() < 0.1, "{:?}", meter.loudness());
        // Silence after it doesn't make it quieter.
        meter.push(&vec![0.0; RATE as usize * 2 * 10]);
        assert!(meter.loudness().unwrap().abs() < 0.7, "{:?}", meter.loudness());
        assert_eq!(Meter::default().loudness(), None);
    }

    #[test]
    fn gives_a_gain_for_a_file() {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../media/tests/fixtures/rgb-3s.mp4");
        let gain = normalize_gain(&path, 0.5, 2.0).unwrap();
        let mut decoder = media::AudioDecoder::open(&path, RATE).unwrap();
        let mut meter = Meter::default();
        while let Some(samples) = decoder.next_samples().unwrap() {
            meter.push(&samples.iter().map(|s| s * gain).collect::<Vec<_>>());
        }
        assert!((meter.loudness().unwrap() - TARGET).abs() < 0.7, "{gain} {:?}", meter.loudness());
    }
}
