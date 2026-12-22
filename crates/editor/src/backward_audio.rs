//! Sound played backwards, for reversed clips: decoded a stretch at a time
//! from the end, each turned around.

use std::path::Path;

/// Seconds decoded at once.
const STRETCH: f64 = 1.0;

/// Gives a file's sound from a moment back to its start, as interleaved
/// stereo, like `media::AudioDecoder` gives it forward.
pub struct BackwardAudio {
    decoder: media::AudioDecoder,
    rate: u32,
    /// What comes next ends here, in frames from the start of the file.
    end: u64,
}

impl BackwardAudio {
    /// Starts `time` seconds into the file.
    pub fn open(path: &Path, rate: u32, time: f64) -> Result<Self, media::Error> {
        let decoder = media::AudioDecoder::open(path, rate)?;
        Ok(Self { decoder, rate, end: (time.max(0.0) * rate as f64).round() as u64 })
    }

    /// The next stretch, or `None` once the start of the file was reached.
    pub fn next_samples(&mut self) -> Result<Option<Vec<f32>>, media::Error> {
        if self.end == 0 {
            return Ok(None);
        }
        let start = self.end.saturating_sub((STRETCH * self.rate as f64) as u64);
        let wanted = (self.end - start) as usize * 2;
        self.decoder.seek(start as f64 / self.rate as f64)?;
        let mut samples = Vec::with_capacity(wanted + 8192);
        while samples.len() < wanted {
            match self.decoder.next_samples()? {
                Some(more) => samples.extend(more),
                None => break,
            }
        }
        // Past the end of the file there is silence.
        samples.resize(wanted, 0.0);
        let backward = samples.chunks_exact(2).rev().flatten().copied().collect();
        self.end = start;
        Ok(Some(backward))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_the_sound_turned_around() {
        const RATE: u32 = 48_000;
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../media/tests/fixtures/rgb-3s.mp4");
        let mut decoder = media::AudioDecoder::open(&path, RATE).unwrap();
        decoder.seek(0.0).unwrap();
        let mut forward = Vec::new();
        while let Some(samples) = decoder.next_samples().unwrap() {
            forward.extend(samples);
        }
        let mut turned = BackwardAudio::open(&path, RATE, 2.5).unwrap();
        let mut backward = Vec::new();
        while let Some(samples) = turned.next_samples().unwrap() {
            backward.extend(samples);
        }
        assert_eq!(backward.len(), 5 * RATE as usize);
        let expected = forward[..backward.len()].chunks_exact(2).rev().flatten();
        // The coder starts up a little differently after a seek.
        let off = backward.iter().zip(expected).skip(4000).fold(0f32, |most, (a, b)| most.max((a - b).abs()));
        assert!(backward.iter().any(|s| s.abs() > 0.05) && off < 0.05, "{off}");
    }
}
