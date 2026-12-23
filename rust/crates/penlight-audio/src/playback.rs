use crate::dsp::{from_pcm16, loudness, meter, Resampler};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

const LONGEST_S: usize = 90;
/// Collected before a sentence starts, so an uneven network does not chop it up.
const CUSHION_MS: usize = 70;

#[derive(Default)]
struct Queue {
    samples: VecDeque<f32>,
    rate: u32,
    resampler: Option<(u32, Resampler)>,
    input: Vec<f32>,
    output: Vec<f32>,
    flowing: bool,
    waited: u32,
}

/// The queue between the network and the sound card. The sound card's thread never waits for it.
#[derive(Clone, Default)]
pub struct Speaker {
    queue: Arc<Mutex<Queue>>,
    level: Arc<AtomicU32>,
}

impl Speaker {
    pub(crate) fn set_rate(&self, rate: u32) {
        *self.queue.lock().unwrap() = Queue { rate, ..Queue::default() };
    }

    /// Adds PCM16 audio recorded at `rate`. Without an open sound card it is discarded.
    pub fn push(&self, pcm: &[u8], rate: u32) {
        let mut q = self.queue.lock().unwrap();
        let q = &mut *q;
        if q.rate == 0 {
            return;
        }
        if !matches!(&q.resampler, Some((r, _)) if *r == rate) {
            q.resampler = Some((rate, Resampler::new(rate, q.rate)));
        }
        q.input.clear();
        q.input.extend(from_pcm16(pcm));
        q.output.clear();
        if let Some((_, r)) = &mut q.resampler {
            r.run(&q.input, &mut q.output);
        }
        q.samples.extend(&q.output);
        let extra = q.samples.len().saturating_sub(LONGEST_S * q.rate as usize);
        q.samples.drain(..extra);
    }

    /// Silence, now.
    pub fn flush(&self) {
        let mut q = self.queue.lock().unwrap();
        q.samples.clear();
        q.flowing = false;
        if let Some((_, r)) = &mut q.resampler {
            r.reset();
        }
        self.level.store(0, Ordering::Relaxed);
    }

    /// Milliseconds still to be played.
    pub fn left_ms(&self) -> u32 {
        let q = self.queue.lock().unwrap();
        (q.samples.len() * 1000 / q.rate.max(1) as usize) as u32
    }

    /// 0..=1, what is being heard right now.
    pub fn level(&self) -> f32 {
        f32::from_bits(self.level.load(Ordering::Relaxed))
    }

    /// Called by the sound card for its next block.
    pub(crate) fn fill(&self, out: &mut [f32]) {
        out.fill(0.0);
        let Ok(mut q) = self.queue.try_lock() else { return };
        if !q.flowing && !q.samples.is_empty() {
            q.waited += 1;
            let cushion = q.rate as usize * CUSHION_MS / 1000;
            q.flowing = q.samples.len() >= cushion || q.waited > 12;
        }
        let mut n = 0;
        if q.flowing {
            n = out.len().min(q.samples.len());
            out.iter_mut().zip(q.samples.drain(..n)).for_each(|(o, s)| *o = s);
            if q.samples.is_empty() {
                q.flowing = false;
                q.waited = 0;
            }
        }
        drop(q);
        let now = if n > 0 { meter(loudness(&out[..n])) } else { 0.0 };
        let was = self.level();
        self.level.store((was + (now - was) * 0.45).to_bits(), Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::push_pcm16;

    fn sound(ms: usize) -> Vec<u8> {
        let mut b = vec![];
        (0..24 * ms).for_each(|_| push_pcm16(0.25, &mut b));
        b
    }

    #[test]
    fn waits_for_a_cushion_then_plays_at_the_card_rate() {
        let s = Speaker::default();
        s.set_rate(48_000);
        s.push(&sound(40), 24_000);
        let mut out = [1.0; 480];
        s.fill(&mut out);
        assert!(out.iter().all(|v| *v == 0.0), "still collecting");
        s.push(&sound(60), 24_000);
        assert!((95..=100).contains(&s.left_ms()));
        s.fill(&mut out);
        assert!(out.iter().all(|v| (*v - 0.25).abs() < 0.01));
        assert!(s.level() > 0.0);
    }

    #[test]
    fn a_short_word_is_not_held_back_forever() {
        let s = Speaker::default();
        s.set_rate(24_000);
        s.push(&sound(10), 24_000);
        let mut out = [0.0; 240];
        for _ in 0..13 {
            s.fill(&mut out);
        }
        assert!(out[0] > 0.2);
        assert_eq!(s.left_ms(), 0);
    }

    #[test]
    fn flush_is_immediate_and_a_missing_card_is_harmless() {
        let s = Speaker::default();
        s.push(&sound(100), 24_000);
        assert_eq!(s.left_ms(), 0);
        s.set_rate(24_000);
        s.push(&sound(500), 24_000);
        s.flush();
        let mut out = [1.0; 64];
        s.fill(&mut out);
        assert!(out.iter().all(|v| *v == 0.0) && s.level() == 0.0);
    }
}
