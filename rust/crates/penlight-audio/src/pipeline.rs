use crate::dsp::{loudness, push_pcm16, Resampler};
use penlight_core::MIC_RATE;

/// 40 ms per message: quick to react, and only 25 messages a second.
pub const CHUNK_MS: u32 = 40;
const CHUNK: usize = (MIC_RATE * CHUNK_MS / 1000) as usize;

#[derive(Debug, Clone, PartialEq)]
pub struct MicChunk {
    /// 16 kHz mono PCM16, little-endian.
    pub pcm: Vec<u8>,
    /// dBFS.
    pub level: f32,
    /// The same before the app's own voice was taken out.
    pub raw: f32,
}

/// Turns whatever a microphone delivers into the chunks Gemini expects.
pub struct MicPipeline {
    channels: usize,
    resampler: Resampler,
    mono: Vec<f32>,
    ready: Vec<f32>,
}

impl MicPipeline {
    pub fn new(rate: u32, channels: u16) -> Self {
        Self {
            channels: usize::from(channels.max(1)),
            resampler: Resampler::new(rate, MIC_RATE),
            mono: vec![],
            ready: Vec::with_capacity(CHUNK * 2),
        }
    }

    /// `clean` may improve each piece before it is measured and packed.
    pub fn feed(
        &mut self,
        interleaved: impl Iterator<Item = f32>,
        mut clean: impl FnMut(&mut [f32]),
        mut emit: impl FnMut(MicChunk),
    ) {
        self.mono.clear();
        let (mut sum, mut seen) = (0.0, 0);
        for s in interleaved {
            sum += s;
            seen += 1;
            if seen == self.channels {
                self.mono.push(sum / self.channels as f32);
                (sum, seen) = (0.0, 0);
            }
        }
        self.resampler.run(&self.mono, &mut self.ready);
        while self.ready.len() >= CHUNK {
            let raw = loudness(&self.ready[..CHUNK]);
            clean(&mut self.ready[..CHUNK]);
            let level = loudness(&self.ready[..CHUNK]);
            let mut pcm = Vec::with_capacity(CHUNK * 2);
            self.ready.drain(..CHUNK).for_each(|s| push_pcm16(s, &mut pcm));
            emit(MicChunk { pcm, level, raw });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_second_of_stereo_becomes_25_chunks() {
        let mut p = MicPipeline::new(48_000, 2);
        let mut chunks = vec![];
        let sound: Vec<f32> = (0..48_000)
            .flat_map(|i| {
                let v = 0.5 * (i as f32 * 0.0576).sin();
                [v, v]
            })
            .collect();
        for block in sound.chunks(882) {
            p.feed(block.iter().copied(), |_| {}, |c| chunks.push(c));
        }
        assert!((24..=25).contains(&chunks.len()));
        assert!(chunks.iter().all(|c| c.pcm.len() == 1280));
        assert!((-11.0..-7.0).contains(&chunks[9].level), "{}", chunks[9].level);
    }

    #[test]
    fn keeps_a_partial_chunk_for_later() {
        let mut p = MicPipeline::new(16_000, 1);
        let mut n = 0;
        p.feed([0.1; 600].into_iter(), |_| {}, |_| n += 1);
        assert_eq!(n, 0);
        // And what is measured is the cleaned sound.
        let silent = |c: MicChunk| n += usize::from(c.level < -100.0 && c.raw > -21.0);
        p.feed([0.1; 60].into_iter(), |s| s.fill(0.0), silent);
        assert_eq!(n, 1);
    }
}
