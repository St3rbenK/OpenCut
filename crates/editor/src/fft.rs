//! A small in-place FFT, for noise reduction and beat detection.

pub(crate) type Complex = (f32, f32);

pub(crate) struct Fft {
    /// e^(-2πik/size) for the first half of the circle.
    twiddles: Vec<Complex>,
    size: usize,
}

impl Fft {
    /// `size` must be a power of two.
    pub fn new(size: usize) -> Self {
        assert!(size.is_power_of_two() && size > 1);
        let twiddles = (0..size / 2)
            .map(|k| {
                let angle = -2.0 * std::f64::consts::PI * k as f64 / size as f64;
                (angle.cos() as f32, angle.sin() as f32)
            })
            .collect();
        Self { twiddles, size }
    }

    pub fn forward(&self, data: &mut [Complex]) {
        let bits = self.size.trailing_zeros();
        for i in 0..self.size {
            let j = i.reverse_bits() >> (usize::BITS - bits);
            if i < j {
                data.swap(i, j);
            }
        }
        let mut half = 1;
        while half < self.size {
            let step = self.size / (half * 2);
            for block in data.chunks_exact_mut(half * 2) {
                let (low, high) = block.split_at_mut(half);
                for (k, (a, b)) in low.iter_mut().zip(high).enumerate() {
                    let (wr, wi) = self.twiddles[k * step];
                    let (r, i) = (b.0 * wr - b.1 * wi, b.0 * wi + b.1 * wr);
                    *b = (a.0 - r, a.1 - i);
                    *a = (a.0 + r, a.1 + i);
                }
            }
            half *= 2;
        }
    }

    /// Undoes `forward`, scale included.
    pub fn inverse(&self, data: &mut [Complex]) {
        // Swapping the parts before and after turns one into the other.
        data.iter_mut().for_each(|v| *v = (v.1, v.0));
        self.forward(data);
        let scale = 1.0 / self.size as f32;
        data.iter_mut().for_each(|v| *v = (v.1 * scale, v.0 * scale));
    }
}

/// A periodic Hann window.
pub(crate) fn hann(size: usize) -> Vec<f32> {
    (0..size)
        .map(|n| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * n as f32 / size as f32).cos())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_tone_and_comes_back() {
        let fft = Fft::new(256);
        let tone: Vec<Complex> = (0..256)
            .map(|n| ((2.0 * std::f32::consts::PI * 10.0 * n as f32 / 256.0).cos(), 0.0))
            .collect();
        let mut data = tone.clone();
        fft.forward(&mut data);
        let size = |v: Complex| v.0.hypot(v.1);
        assert!((size(data[10]) - 128.0).abs() < 0.01 && size(data[11]) < 0.01);
        fft.inverse(&mut data);
        assert!(data.iter().zip(&tone).all(|(a, b)| (a.0 - b.0).abs() < 1e-5 && a.1.abs() < 1e-5));
    }
}
