use crate::dsp::{from_pcm16, loudness, meter, Resampler};
use crate::echo::Played;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

const LONGEST_S: usize = 90;
/// Collected before a sentence starts, so an uneven network does not chop it up. Grows when that
/// was not enough.
const CUSHION_MS: usize = 120;
const LARGEST_CUSHION_MS: usize = 720;

struct Queue {
    samples: VecDeque<f32>,
    rate: u32,
    flowing: bool,
    /// What the card has asked for since something is waiting, in samples.
    waited: usize,
    cushion_ms: usize,
    /// An answer has begun, and nobody has said yet that it is over.
    answering: bool,
    ran_dry: bool,
}

impl Default for Queue {
    fn default() -> Self {
        Self {
            samples: VecDeque::new(),
            rate: 0,
            flowing: false,
            waited: 0,
            cushion_ms: CUSHION_MS,
            answering: false,
            ran_dry: false,
        }
    }
}

/// The queue between the network and the sound card. Its lock is only ever held for a moment, so
/// the sound card's thread can wait for it: a skipped block would be a hole in a word.
#[derive(Clone, Default)]
pub struct Speaker {
    queue: Arc<Mutex<Queue>>,
    /// From one rate to another. Apart from the queue, because this takes longer.
    converter: Arc<Mutex<Option<(u32, u32, Resampler)>>>,
    level: Arc<AtomicU32>,
    played: Played,
}

impl Speaker {
    /// A sound card has opened. Whatever was still to be said is said there.
    pub(crate) fn set_rate(&self, rate: u32) {
        let mut q = self.queue.lock().unwrap();
        if q.rate != rate && !q.samples.is_empty() {
            let old: Vec<f32> = q.samples.drain(..).collect();
            let mut new = vec![];
            Resampler::new(q.rate, rate).run(&old, &mut new);
            q.samples.extend(new);
        }
        q.rate = rate;
        q.flowing = false;
        q.waited = 0;
        self.played.set_rate(rate);
    }

    /// For the echo canceller: everything that goes to the card.
    pub(crate) fn played(&self) -> Played {
        self.played.clone()
    }

    /// Adds PCM16 audio recorded at `rate`. Without an open sound card it is discarded.
    pub fn push(&self, pcm: &[u8], rate: u32) {
        let card = self.queue.lock().unwrap().rate;
        if card == 0 {
            return;
        }
        let input: Vec<f32> = from_pcm16(pcm).collect();
        let mut output = vec![];
        {
            let mut c = self.converter.lock().unwrap();
            if !matches!(&*c, Some((from, to, _)) if (*from, *to) == (rate, card)) {
                *c = Some((rate, card, Resampler::new(rate, card)));
            }
            if let Some((_, _, r)) = &mut *c {
                r.run(&input, &mut output);
            }
        }
        let mut q = self.queue.lock().unwrap();
        if q.ran_dry && q.answering {
            q.cushion_ms = (q.cushion_ms * 2).min(LARGEST_CUSHION_MS);
        }
        q.ran_dry = false;
        q.answering = true;
        q.samples.extend(&output);
        let extra = q.samples.len().saturating_sub(LONGEST_S * q.rate as usize);
        q.samples.drain(..extra);
    }

    /// The answer is over and has been heard. What comes next is a new one.
    pub fn rest(&self) {
        let mut q = self.queue.lock().unwrap();
        q.answering = false;
        q.ran_dry = false;
        q.cushion_ms = (q.cushion_ms * 3 / 4).max(CUSHION_MS);
    }

    /// Silence, now.
    pub fn flush(&self) {
        if let Some((_, _, r)) = &mut *self.converter.lock().unwrap() {
            r.reset();
        }
        let mut q = self.queue.lock().unwrap();
        q.samples.clear();
        q.flowing = false;
        q.waited = 0;
        q.answering = false;
        q.ran_dry = false;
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
        let mut n = 0;
        {
            let mut q = self.queue.lock().unwrap();
            if !q.flowing && !q.samples.is_empty() {
                let cushion = q.rate as usize * q.cushion_ms / 1000;
                q.flowing = q.samples.len() >= cushion || q.waited >= cushion;
                q.waited += out.len();
            }
            if q.flowing {
                n = out.len().min(q.samples.len());
                out.iter_mut().zip(q.samples.drain(..n)).for_each(|(o, s)| *o = s);
                if q.samples.is_empty() {
                    q.flowing = false;
                    q.waited = 0;
                    q.ran_dry = true;
                }
            }
        }
        self.played.push(out);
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

    /// Plays `ms` in blocks of 10 ms and returns how many of them had a hole in them.
    fn holes(s: &Speaker, ms: usize) -> usize {
        let mut out = [0.0; 240];
        (0..ms / 10)
            .filter(|_| {
                s.fill(&mut out);
                out.iter().any(|v| *v < 0.2)
            })
            .count()
    }

    #[test]
    fn waits_for_a_cushion_then_plays_at_the_card_rate() {
        let s = Speaker::default();
        s.set_rate(48_000);
        s.push(&sound(60), 24_000);
        let mut out = [1.0; 480];
        s.fill(&mut out);
        assert!(out.iter().all(|v| *v == 0.0), "still collecting");
        s.push(&sound(70), 24_000);
        assert!((125..=130).contains(&s.left_ms()));
        s.fill(&mut out);
        assert!(out.iter().all(|v| (*v - 0.25).abs() < 0.01));
        assert!(s.level() > 0.0);
    }

    #[test]
    fn a_short_word_is_not_held_back_forever() {
        let s = Speaker::default();
        s.set_rate(24_000);
        s.push(&sound(10), 24_000);
        assert_eq!(holes(&s, 200), 19);
        assert_eq!(s.left_ms(), 0);
    }

    #[test]
    fn a_card_that_is_opened_again_goes_on_with_the_sentence() {
        let s = Speaker::default();
        s.set_rate(48_000);
        s.push(&sound(1000), 24_000);
        s.fill(&mut [0.0; 4800]);
        assert!((895..=900).contains(&s.left_ms()));
        s.set_rate(48_000);
        assert!((895..=900).contains(&s.left_ms()), "nothing is thrown away");
        s.set_rate(24_000);
        assert!((895..=900).contains(&s.left_ms()), "nor when the new card has another rate");
        assert_eq!(holes(&s, 800), 0);
    }

    #[test]
    fn a_network_that_stumbles_gets_a_longer_cushion_until_it_has_recovered() {
        let s = Speaker::default();
        s.set_rate(24_000);
        // Pieces of 100 ms, always 150 ms after the one before: slower than speech.
        let stumble = || {
            for _ in 0..60 {
                s.push(&sound(100), 24_000);
                holes(&s, 150);
            }
        };
        stumble();
        assert_eq!(s.queue.lock().unwrap().cushion_ms, LARGEST_CUSHION_MS);
        for _ in 0..12 {
            s.rest();
            s.push(&sound(2000), 24_000);
            assert_eq!(holes(&s, 1500), 0);
            holes(&s, 600);
        }
        assert_eq!(s.queue.lock().unwrap().cushion_ms, CUSHION_MS);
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
