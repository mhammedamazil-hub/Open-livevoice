/// Little-endian PCM16 bytes to samples in -1..=1. A dangling last byte is ignored.
pub fn from_pcm16(bytes: &[u8]) -> impl Iterator<Item = f32> + '_ {
    bytes.chunks_exact(2).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0)
}

pub fn push_pcm16(sample: f32, out: &mut Vec<u8>) {
    out.extend_from_slice(&((sample.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
}

/// Loudness in dBFS, -120 for silence.
pub fn loudness(samples: &[f32]) -> f32 {
    let mean = samples.iter().map(|s| s * s).sum::<f32>() / samples.len().max(1) as f32;
    10.0 * mean.max(1e-12).log10()
}

/// dBFS to a 0..=1 meter reading. Speech at arm's length lands around the middle.
pub fn meter(db: f32) -> f32 {
    ((db + 56.0) / 44.0).clamp(0.0, 1.0)
}

/// Streaming mono resampler. Going down averages over each output sample, which also removes
/// what the lower rate cannot carry. Going up interpolates. Plenty for speech.
#[derive(Debug, Clone)]
pub struct Resampler {
    step: f64,
    held: Vec<f32>,
    pos: f64,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        Self { step: f64::from(from.max(1)) / f64::from(to.max(1)), held: vec![], pos: 0.0 }
    }

    pub fn reset(&mut self) {
        self.held.clear();
        self.pos = 0.0;
    }

    pub fn run(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if self.step == 1.0 {
            out.extend_from_slice(input);
            return;
        }
        self.held.extend_from_slice(input);
        let len = self.held.len() as f64;
        if self.step < 1.0 {
            while self.pos + 1.0 < len {
                let i = self.pos as usize;
                let f = (self.pos - i as f64) as f32;
                out.push(self.held[i] * (1.0 - f) + self.held[i + 1] * f);
                self.pos += self.step;
            }
        } else {
            while self.pos + self.step <= len {
                let (from, to) = (self.pos, self.pos + self.step);
                let (first, last) = (from as usize, (to.ceil() as usize).min(self.held.len()));
                let sum: f64 = self.held[first..last]
                    .iter()
                    .enumerate()
                    .map(|(k, s)| {
                        let at = (first + k) as f64;
                        f64::from(*s) * (to.min(at + 1.0) - from.max(at))
                    })
                    .sum();
                out.push((sum / self.step) as f32);
                self.pos = to;
            }
        }
        let used = (self.pos as usize).min(self.held.len());
        self.held.drain(..used);
        self.pos -= used as f64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(freq: f32, rate: u32, n: usize) -> Vec<f32> {
        let w = std::f32::consts::TAU * freq / rate as f32;
        (0..n).map(|i| 0.5 * (w * i as f32).sin()).collect()
    }

    fn convert(from: u32, to: u32, input: &[f32], block: usize) -> Vec<f32> {
        let (mut r, mut out) = (Resampler::new(from, to), vec![]);
        input.chunks(block).for_each(|c| r.run(c, &mut out));
        out
    }

    #[test]
    fn pcm_round_trip() {
        let mut bytes = vec![];
        [0.25, -1.5, 0.0].iter().for_each(|s| push_pcm16(*s, &mut bytes));
        bytes.push(9);
        let back: Vec<f32> = from_pcm16(&bytes).collect();
        assert_eq!(back.len(), 3);
        assert!((back[0] - 0.25).abs() < 1e-3 && (back[1] + 1.0).abs() < 1e-3);
    }

    #[test]
    fn lengths_levels_and_block_size_independence() {
        let speech = tone(300.0, 48_000, 9600);
        let whole = convert(48_000, 16_000, &speech, 9600);
        assert!(whole.len().abs_diff(3200) <= 1);
        assert!((loudness(&whole) - loudness(&speech)).abs() < 0.3);
        let odd = convert(44_100, 16_000, &speech, 333);
        for (a, b) in convert(44_100, 16_000, &speech, 9600).iter().zip(&odd) {
            assert!((a - b).abs() < 1e-4);
        }
        assert!(convert(24_000, 48_000, &speech, 512).len().abs_diff(19_200) <= 2);
    }

    #[test]
    fn removes_what_16_khz_cannot_carry() {
        let high = tone(21_000.0, 48_000, 9600);
        assert!(loudness(&convert(48_000, 16_000, &high, 480)) < loudness(&high) - 10.0);
    }

    #[test]
    fn meter_range() {
        assert_eq!(meter(loudness(&[0.0; 64])), 0.0);
        assert_eq!(meter(0.0), 1.0);
        assert!(loudness(&[]) <= -100.0);
    }
}
