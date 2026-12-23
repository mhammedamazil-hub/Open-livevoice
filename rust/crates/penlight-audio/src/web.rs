//! Web Audio. The browser cancels echo, so this works on loudspeakers.

use crate::dsp::{from_pcm16, loudness, meter};
use crate::pipeline::{MicChunk, MicPipeline};
use crate::Lost;
use penlight_core::{Device, Error, Result};
use penlight_rt::media;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use tokio::sync::mpsc;
use wasm_bindgen::{prelude::Closure, JsCast, JsValue};
use web_sys::{
    AnalyserNode, AudioBufferSourceNode, AudioContext, AudioProcessingEvent, MediaStream,
    MediaStreamAudioSourceNode, MediaStreamTrack, ScriptProcessorNode,
};

fn broken(d: Device) -> impl Fn(JsValue) -> Error {
    move |e| {
        let (name, message) = media::explain(&e);
        match name.as_str() {
            "NotAllowedError" | "SecurityError" => Error::Denied(d),
            "NotFoundError" | "OverconstrainedError" => Error::Missing(d),
            _ => Error::Hardware(d, message),
        }
    }
}

/// A small cushion before a sentence starts, so an uneven network does not chop it up. Grows when
/// that was not enough.
const CUSHION_S: f64 = 0.12;
const LARGEST_CUSHION_S: f64 = 0.72;

#[derive(Default)]
struct Out {
    ctx: Option<AudioContext>,
    meter: Option<AnalyserNode>,
    /// When the audio queued so far ends, on the context's clock.
    ends: f64,
    cushion: f64,
    /// An answer has begun, and nobody has said yet that it is over.
    answering: bool,
    playing: VecDeque<(f64, AudioBufferSourceNode)>,
    scope: Vec<f32>,
}

#[derive(Clone, Default)]
pub struct Speaker(Rc<RefCell<Out>>);

impl Speaker {
    pub fn push(&self, pcm: &[u8], rate: u32) {
        let mut o = self.0.borrow_mut();
        let (Some(ctx), Some(m)) = (o.ctx.clone(), o.meter.clone()) else { return };
        let samples: Vec<f32> = from_pcm16(pcm).collect();
        if samples.is_empty() {
            return;
        }
        let now = ctx.current_time();
        let dry = o.ends < now + 0.01;
        if dry && o.answering {
            o.cushion = (o.cushion * 2.0).min(LARGEST_CUSHION_S);
        }
        o.cushion = o.cushion.max(CUSHION_S);
        o.answering = true;
        let start = if dry { now + o.cushion } else { o.ends };
        let play = || -> std::result::Result<AudioBufferSourceNode, JsValue> {
            let buffer = ctx.create_buffer(1, samples.len() as u32, rate as f32)?;
            buffer.copy_to_channel(&samples, 0)?;
            let source = ctx.create_buffer_source()?;
            source.set_buffer(Some(&buffer));
            source.connect_with_audio_node(&m)?;
            source.start_with_when(start)?;
            Ok(source)
        };
        if let Ok(source) = play() {
            o.ends = start + samples.len() as f64 / f64::from(rate);
            let ends = o.ends;
            o.playing.push_back((ends, source));
        }
        while o.playing.front().is_some_and(|(end, _)| *end < now) {
            o.playing.pop_front();
        }
    }

    /// The answer is over and has been heard. What comes next is a new one.
    pub fn rest(&self) {
        let mut o = self.0.borrow_mut();
        o.answering = false;
        o.cushion *= 0.75;
    }

    #[allow(deprecated)] // `stop` is only marked deprecated on the wrong interface
    pub fn flush(&self) {
        let mut o = self.0.borrow_mut();
        for (_, s) in o.playing.drain(..) {
            let _ = s.stop();
        }
        o.ends = 0.0;
        o.answering = false;
    }

    pub fn left_ms(&self) -> u32 {
        let o = self.0.borrow();
        let now = o.ctx.as_ref().map_or(0.0, |c| c.current_time());
        ((o.ends - now).max(0.0) * 1000.0) as u32
    }

    pub fn level(&self) -> f32 {
        let mut o = self.0.borrow_mut();
        let Some(m) = o.meter.clone() else { return 0.0 };
        o.scope.resize(512, 0.0);
        m.get_float_time_domain_data(&mut o.scope);
        meter(loudness(&o.scope))
    }
}

struct Mic {
    track: MediaStreamTrack,
    source: MediaStreamAudioSourceNode,
    node: ScriptProcessorNode,
    _on_sound: Closure<dyn FnMut(AudioProcessingEvent)>,
    _on_end: Closure<dyn FnMut()>,
}

impl Drop for Mic {
    fn drop(&mut self) {
        self.track.set_onended(None);
        self.node.set_onaudioprocess(None);
        let _ = self.source.disconnect();
        let _ = self.node.disconnect();
        self.track.stop();
    }
}

pub struct Audio {
    speaker: Speaker,
    mic: RefCell<Option<Mic>>,
    lost: mpsc::Sender<Lost>,
}

impl Audio {
    pub fn start(lost: mpsc::Sender<Lost>) -> Result<Self> {
        Ok(Self { speaker: Speaker::default(), mic: RefCell::new(None), lost })
    }

    fn context(&self) -> Result<AudioContext> {
        let mut o = self.speaker.0.borrow_mut();
        if let Some(c) = &o.ctx {
            return Ok(c.clone());
        }
        let build = || -> std::result::Result<_, JsValue> {
            let ctx = AudioContext::new()?;
            let m = ctx.create_analyser()?;
            m.set_fft_size(512);
            m.connect_with_audio_node(&ctx.destination())?;
            Ok((ctx, m))
        };
        let (ctx, m) = build().map_err(broken(Device::Speaker))?;
        o.ctx = Some(ctx.clone());
        o.meter = Some(m);
        Ok(ctx)
    }

    pub async fn open_speaker(&self, _device: Option<String>) -> Result<()> {
        // Not awaited: until the page has been tapped once, this promise stays open.
        let _ = self.context()?.resume();
        Ok(())
    }

    pub async fn listen(&self, _device: Option<String>, sink: mpsc::Sender<MicChunk>) -> Result<()> {
        self.stop_listening();
        let err = broken(Device::Microphone);
        let track = match media::collect("audio") {
            Some(t) => t,
            None => {
                let stream = media::request(Some(media::microphone_wish()), None).await;
                let tracks = stream.map_err(&err)?.get_audio_tracks();
                tracks.get(0).dyn_into().map_err(|_| Error::Missing(Device::Microphone))?
            }
        };
        let ctx = self.context()?;
        let _ = ctx.resume();
        let stream = MediaStream::new().map_err(&err)?;
        stream.add_track(&track);

        let mut pipeline = MicPipeline::new(ctx.sample_rate() as u32, 1);
        let on_sound = Closure::<dyn FnMut(AudioProcessingEvent)>::new(move |e: AudioProcessingEvent| {
            if let Ok(samples) = e.input_buffer().and_then(|b| b.get_channel_data(0)) {
                // The browser has already taken the echo out.
                let nothing = |_: &mut [f32]| {};
                pipeline.feed(samples.into_iter(), nothing, |c| {
                    let _ = sink.try_send(c);
                });
            }
        });
        let lost = self.lost.clone();
        let on_end = Closure::<dyn FnMut()>::new(move || {
            let _ = lost.try_send(Lost(Device::Microphone));
        });
        let wire = || -> std::result::Result<_, JsValue> {
            let source = ctx.create_media_stream_source(&stream)?;
            let node = ctx.create_script_processor_with_buffer_size_and_number_of_input_channels_and_number_of_output_channels(2048, 1, 1)?;
            node.set_onaudioprocess(Some(on_sound.as_ref().unchecked_ref()));
            track.set_onended(Some(on_end.as_ref().unchecked_ref()));
            source.connect_with_audio_node(&node)?;
            // It outputs silence, but browsers only run nodes that lead somewhere.
            node.connect_with_audio_node(&ctx.destination())?;
            Ok((source, node))
        };
        let (source, node) = wire().map_err(&err)?;
        *self.mic.borrow_mut() = Some(Mic { track, source, node, _on_sound: on_sound, _on_end: on_end });
        Ok(())
    }

    pub fn stop_listening(&self) {
        self.mic.borrow_mut().take();
    }

    pub fn close_speaker(&self) {
        self.speaker.flush();
    }

    pub fn speaker(&self) -> &Speaker {
        &self.speaker
    }

    /// Browsers let the user pick devices themselves.
    pub async fn devices(&self) -> (Vec<String>, Vec<String>) {
        (vec![], vec![])
    }
}
