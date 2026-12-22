//! Pitch-preserving time stretch (WSOLA) for interleaved stereo `f32`:
//! sped-up speech sounds faster, not higher. Overlapping windows are taken
//! from the input `speed` times further apart than they are laid down, each
//! nudged (within a few milliseconds) to where it lines up best with what
//! came before, so the waveform continues smoothly.

/// Window and search sizes, in seconds.
const WINDOW: f64 = 0.04;
const TOLERANCE: f64 = 0.01;
/// Correlation is measured on every Nth frame: plenty to line up, cheaper.
const CORRELATION_STEP: usize = 4;

pub struct Stretch {
    speed: f64,
    window: usize,
    hop: usize,
    tolerance: usize,
    hann: Vec<f32>,
    /// Buffered input, interleaved stereo; frame 0 is `dropped` frames in.
    input: Vec<f32>,
    /// Where the next window ideally starts, in buffer frames.
    ideal: f64,
    /// Where the last window's natural continuation starts, in buffer frames.
    natural: Option<usize>,
    /// The second half of the last window, to overlap-add with the next.
    overlap: Vec<f32>,
    /// Output frames still to drop: the half window of lead-in.
    skip: usize,
    finished: bool,
}

impl Stretch {
    pub fn new(speed: f64, rate: u32) -> Self {
        let window = ((rate as f64 * WINDOW) as usize).max(64) & !1;
        let hop = window / 2;
        // A periodic Hann window: at half overlap the windows sum to one.
        let hann = (0..window)
            .map(|n| {
                0.5 - 0.5 * (2.0 * std::f32::consts::PI * n as f32 / window as f32).cos()
            })
            .collect();
        Self {
            speed,
            window,
            hop,
            tolerance: (rate as f64 * TOLERANCE) as usize,
            hann,
            // Half a window of silence first, so the first window fades in
            // over nothing; its output is dropped.
            input: vec![0.0; hop * 2],
            ideal: 0.0,
            natural: None,
            overlap: vec![0.0; hop * 2],
            skip: hop,
            finished: false,
        }
    }

    fn frames(&self) -> usize {
        self.input.len() / 2
    }

    pub fn push(&mut self, samples: &[f32]) {
        self.input.extend_from_slice(samples);
    }

    /// Lays down every window the buffered input allows, into `out`.
    pub fn pull(&mut self, out: &mut Vec<f32>) {
        while self.ideal.round() as usize + self.tolerance + self.window <= self.frames() {
            self.step(out);
        }
        self.trim();
    }

    /// Flushes what's left once the input is over.
    pub fn finish(&mut self, out: &mut Vec<f32>) {
        if self.finished {
            return;
        }
        self.finished = true;
        let padding = (self.tolerance + self.window) * 2;
        self.input.extend(std::iter::repeat_n(0.0, padding));
        self.pull(out);
        out.extend_from_slice(&self.overlap);
    }

    fn step(&mut self, out: &mut Vec<f32>) {
        let ideal = self.ideal.round() as usize;
        let chosen = match self.natural {
            None => ideal,
            Some(natural) => self.best_match(ideal, natural),
        };
        for n in 0..self.window {
            let weight = self.hann[n];
            let (left, right) = (self.input[(chosen + n) * 2], self.input[(chosen + n) * 2 + 1]);
            if n < self.hop {
                let (l, r) = (self.overlap[n * 2] + left * weight, self.overlap[n * 2 + 1] + right * weight);
                if self.skip > 0 {
                    self.skip -= 1;
                } else {
                    out.push(l);
                    out.push(r);
                }
            } else {
                let i = (n - self.hop) * 2;
                self.overlap[i] = left * weight;
                self.overlap[i + 1] = right * weight;
            }
        }
        self.natural = Some(chosen + self.hop);
        self.ideal += self.hop as f64 * self.speed;
    }

    /// The window start near `ideal` that best continues the waveform that
    /// would have followed at `natural`.
    fn best_match(&self, ideal: usize, natural: usize) -> usize {
        let mono = |from: usize| {
            let pairs = self.input[from * 2..(from + self.hop) * 2].chunks_exact(2);
            pairs.step_by(CORRELATION_STEP).map(|pair| pair[0] + pair[1])
        };
        let wanted: Vec<f32> = mono(natural).collect();
        let from = ideal.saturating_sub(self.tolerance);
        let to = ideal + self.tolerance;
        let mut best = (f32::MIN, ideal);
        for candidate in from..=to {
            let mut score = 0.0;
            let mut energy = 1e-9;
            for (a, b) in mono(candidate).zip(&wanted) {
                score += a * b;
                energy += a * a;
            }
            let normalized = score / energy.sqrt();
            if normalized > best.0 {
                best = (normalized, candidate);
            }
        }
        best.1
    }

    /// Drops input no future window can reach.
    fn trim(&mut self) {
        let keep_from = (self.ideal as usize)
            .saturating_sub(self.tolerance)
            .min(self.natural.unwrap_or(usize::MAX));
        if keep_from > self.window * 4 {
            self.input.drain(..keep_from * 2);
            self.ideal -= keep_from as f64;
            self.natural = self.natural.map(|natural| natural - keep_from);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn sine(frequency: f64, seconds: f64) -> Vec<f32> {
        (0..(seconds * RATE as f64) as usize)
            .flat_map(|i| {
                let v = (2.0 * std::f64::consts::PI * frequency * i as f64 / RATE as f64).sin() as f32 * 0.5;
                [v, v]
            })
            .collect()
    }

    fn stretch(input: &[f32], speed: f64) -> Vec<f32> {
        let mut stretch = Stretch::new(speed, RATE);
        let mut out = Vec::new();
        // In uneven pieces, like a decoder delivers.
        for chunk in input.chunks(2 * 1031) {
            stretch.push(chunk);
            stretch.pull(&mut out);
        }
        stretch.finish(&mut out);
        out
    }

    /// Upward zero crossings per second of the left channel.
    fn pitch(samples: &[f32]) -> f64 {
        let left: Vec<f32> = samples.iter().step_by(2).copied().collect();
        let middle = &left[left.len() / 4..left.len() * 3 / 4];
        let crossings = middle.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        crossings as f64 / (middle.len() as f64 / RATE as f64)
    }

    #[test]
    fn length_follows_the_speed_and_pitch_stays() {
        let input = sine(440.0, 2.0);
        for speed in [0.5, 0.75, 1.5, 2.0, 4.0] {
            let out = stretch(&input, speed);
            let seconds = out.len() as f64 / 2.0 / RATE as f64;
            let expected = 2.0 / speed;
            assert!(
                (seconds - expected).abs() < 0.08,
                "{speed}×: {seconds:.3} s, expected {expected:.3}"
            );
            let heard = pitch(&out);
            assert!((heard - 440.0).abs() < 15.0, "{speed}×: pitch {heard:.0} Hz");
        }
    }

    /// Noise slowed so that its best match is the very last place looked
    /// at, arriving one frame at a time: nothing past the input is read.
    #[test]
    fn the_furthest_match_stays_inside_the_input() {
        let mut stretch = Stretch::new(0.49958, RATE);
        let (mut seed, mut out) = (1u32, Vec::new());
        for _ in 0..RATE / 4 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            stretch.push(&[(seed >> 16) as f32 / 65_536.0 - 0.5; 2]);
            stretch.pull(&mut out);
        }
        assert!(!out.is_empty());
    }

    #[test]
    fn a_steady_tone_keeps_its_level() {
        let out = stretch(&sine(440.0, 1.0), 1.5);
        let left: Vec<f32> = out.iter().step_by(2).copied().collect();
        let middle = &left[left.len() / 4..left.len() * 3 / 4];
        let peak = middle.iter().fold(0.0f32, |p, s| p.max(s.abs()));
        assert!((peak - 0.5).abs() < 0.08, "peak {peak}");
    }
}
