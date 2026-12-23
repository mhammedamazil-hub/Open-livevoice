//! Takes the app's own voice out of what the microphone hears, so that it can be interrupted over
//! a loudspeaker and never interrupts itself. The work is done by WebRTC's echo canceller, in the
//! pure Rust version of the `sonora` crate. Browsers have one built in.

use crate::dsp::Resampler;
use penlight_core::MIC_RATE;
use sonora::config::EchoCanceller;
use sonora::{AudioProcessing, Config, StreamConfig};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// The canceller works in steps of 10 ms.
const STEP: usize = MIC_RATE as usize / 100;
const LONGEST: usize = 50 * STEP;
/// How often to look whether the two clocks have drifted apart, in steps, and by how much they may.
const CHECK_EVERY: u32 = 300;
const SLACK: usize = 3 * STEP;

#[derive(Default)]
struct Tape {
    resampler: Option<Resampler>,
    samples: VecDeque<f32>,
    spare: Vec<f32>,
    steps: u32,
    /// The fewest samples left over since the last check.
    least: usize,
}

/// What the sound card plays, at the microphone's rate, on its way to the canceller.
#[derive(Clone, Default)]
pub(crate) struct Played(Arc<Mutex<Tape>>);

impl Played {
    pub fn set_rate(&self, rate: u32) {
        self.0.lock().unwrap().resampler = Some(Resampler::new(rate, MIC_RATE));
    }

    pub fn push(&self, block: &[f32]) {
        let t = &mut *self.0.lock().unwrap();
        let Some(r) = &mut t.resampler else { return };
        t.spare.clear();
        r.run(block, &mut t.spare);
        t.samples.extend(&t.spare);
        let extra = t.samples.len().saturating_sub(LONGEST);
        t.samples.drain(..extra);
    }

    fn start_over(&self) {
        let t = &mut *self.0.lock().unwrap();
        t.samples.clear();
        (t.steps, t.least) = (0, usize::MAX);
    }

    /// The canceller wants exactly one step played for every step heard. The card and the
    /// microphone deliver blocks of their own sizes, and this evens them out.
    fn take(&self, step: &mut [f32; STEP]) {
        let t = &mut *self.0.lock().unwrap();
        if t.samples.len() < STEP {
            step.fill(0.0);
            t.least = 0;
        } else {
            step.iter_mut().zip(t.samples.drain(..STEP)).for_each(|(to, s)| *to = s);
            t.least = t.least.min(t.samples.len());
        }
        t.steps += 1;
        if t.steps >= CHECK_EVERY {
            if t.least > SLACK {
                let extra = (t.least - STEP).min(t.samples.len());
                t.samples.drain(..extra);
            }
            (t.steps, t.least) = (0, usize::MAX);
        }
    }
}

pub(crate) struct Canceller {
    played: Played,
    engine: AudioProcessing,
}

impl Canceller {
    pub fn new(played: Played) -> Self {
        played.start_over();
        let stream = StreamConfig::new(MIC_RATE, 1);
        let config = Config { echo_canceller: Some(EchoCanceller::default()), ..Config::default() };
        let engine =
            AudioProcessing::builder().config(config).capture_config(stream).render_config(stream).build();
        Self { played, engine }
    }

    /// Cleans 16 kHz mono sound in place. Works on whole steps of 10 ms.
    pub fn clean(&mut self, sound: &mut [f32]) {
        let (mut own, mut same, mut clean) = ([0.0; STEP], [0.0; STEP], [0.0; STEP]);
        for step in sound.chunks_exact_mut(STEP) {
            self.played.take(&mut own);
            let told = self.engine.process_render_f32(&[&own], &mut [&mut same]);
            let done = self.engine.process_capture_f32(&[&*step], &mut [&mut clean]);
            if told.is_ok() && done.is_ok() {
                step.copy_from_slice(&clean);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::push_pcm16;
    use crate::pipeline::MicPipeline;
    use crate::{Ear, MicChunk, Speaker, CHUNK_MS};

    /// Something with the ups and downs, the changing pitch and the hiss of speech.
    fn speech(seconds: f32, rate: u32, pitch: f32, loud: f32) -> Vec<f32> {
        let mut phase = 0f32;
        let mut noise = 0x1234_5678u32;
        (0..(seconds * rate as f32) as usize)
            .map(|i| {
                let t = i as f32 / rate as f32;
                let f = pitch * (1.0 + 0.25 * (2.1 * t).sin() + 0.1 * (5.3 * t).sin());
                phase = (phase + f / rate as f32).fract();
                noise ^= noise << 13;
                noise ^= noise >> 17;
                noise ^= noise << 5;
                let hiss = noise as f32 / u32::MAX as f32 - 0.5;
                let tone: f32 =
                    (1..=12).map(|k| (std::f32::consts::TAU * phase * k as f32).sin() / k as f32).sum();
                let syllable = (3.7 * t * std::f32::consts::PI).sin().abs().powf(0.6);
                let breath = if (t * 0.45).fract() < 0.88 { 1.0 } else { 0.0 };
                loud * syllable * breath * (0.45 * tone + 0.25 * hiss)
            })
            .collect()
    }

    /// A phone on a table: its loudspeaker plays `voice`, and the microphone hears that 90 ms
    /// later, louder than anybody in the room, together with `user`.
    fn room(voice: &[f32], user: &[f32], cancel: bool) -> Vec<MicChunk> {
        const CARD: usize = 960; // 20 ms at 48 kHz
        const MIC: usize = 480; // 10 ms at 48 kHz
        let speaker = Speaker::default();
        speaker.set_rate(48_000);
        let mut pcm = vec![];
        voice.iter().for_each(|s| push_pcm16(*s, &mut pcm));
        speaker.push(&pcm, 24_000);
        let mut canceller = Canceller::new(speaker.played());
        let mut pipeline = MicPipeline::new(48_000, 1);
        let mut air = vec![0.0; 4320];
        let (mut heard, mut block, mut dull) = (vec![], [0.0; CARD], 0.0);
        let mut hum = 0x9E37_79B9u32;
        for i in 0..user.len() / MIC {
            if i % 2 == 0 {
                speaker.fill(&mut block);
                air.extend(block);
            }
            let at = i * MIC;
            let sound = (at..at + MIC).map(|n| {
                // The table and the walls send some of it back a little later.
                let echo = 0.9 * air[n] + 0.3 * air[n.saturating_sub(600)];
                dull += 0.5 * (echo - dull);
                hum = hum.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let hum = (hum >> 8) as f32 / 16_777_216.0 - 0.5;
                (dull + user[n] + 0.002 * hum).clamp(-1.0, 1.0)
            });
            let clean = |s: &mut [f32]| {
                if cancel {
                    canceller.clean(s);
                }
            };
            pipeline.feed(sound, clean, |c| heard.push(c));
        }
        heard
    }

    /// Lets an ear listen to all of it while the app speaks. Returns the pieces that got through.
    fn passed(ear: &mut Ear, heard: &[MicChunk]) -> Vec<usize> {
        ear.answer_begins();
        let real = |b: &Vec<u8>| b.iter().any(|v| *v != 0);
        (0..heard.len())
            .filter(|i| ear.hear(heard[*i].clone(), Some(0.6)).send.iter().any(real))
            .collect()
    }

    fn mean(heard: &[MicChunk]) -> f32 {
        let power: f32 = heard.iter().map(|c| 10f32.powf(c.level / 10.0)).sum();
        10.0 * (power / heard.len() as f32).log10()
    }

    #[test]
    fn its_own_voice_is_taken_out_and_never_gets_through() {
        let voice = speech(14.0, 24_000, 190.0, 0.5);
        let quiet = vec![0.0; 14 * 48_000];
        let (raw, clean) = (room(&voice, &quiet, false), room(&voice, &quiet, true));
        let later = 3000 / CHUNK_MS as usize..;
        let (before, after) = (mean(&raw[later.clone()]), mean(&clean[later]));
        assert!(before > -30.0, "the phone hears itself loudly: {before}");
        assert!(after < before - 20.0, "{before} dBFS became only {after} dBFS");
        let through = passed(&mut Ear::new(-42.0), &clean);
        assert!(through.is_empty(), "it interrupted itself at {through:?}");
        // And if a canceller ever failed completely, the voice would still not get through.
        assert!(passed(&mut Ear::new(-42.0), &raw).is_empty());
    }

    #[test]
    fn someone_who_talks_over_it_gets_through() {
        let voice = speech(14.0, 24_000, 190.0, 0.4);
        let mut user = vec![0.0; 14 * 48_000];
        let from = 7 * 48_000;
        for (u, s) in user[from..].iter_mut().zip(speech(3.0, 48_000, 115.0, 0.35)) {
            *u = s;
        }
        let through = passed(&mut Ear::new(-42.0), &room(&voice, &user, true));
        let first = through.first().map(|i| *i as u32 * CHUNK_MS).unwrap_or_default();
        assert!((7000..8200).contains(&first), "came through at {first} ms: {through:?}");
        assert!(through.len() as u32 * CHUNK_MS > 1500, "{through:?}");
    }

    #[test]
    fn two_clocks_that_drift_apart_are_brought_together_again() {
        let p = Played::default();
        p.set_rate(MIC_RATE);
        p.start_over();
        let mut step = [0.0; STEP];
        // The card is 2 % fast, far worse than any real one.
        for i in 0..3000 {
            p.push(&[0.1; STEP][..STEP - usize::from(i % 2 == 0)]);
            p.push(&[0.1; 4]);
            p.take(&mut step);
        }
        assert!(p.0.lock().unwrap().samples.len() < LONGEST / 2);
    }
}
