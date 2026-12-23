//! Sound cards through cpal.
//!
//! On several systems a stream may only be touched by the thread that made it, so one thread owns
//! both streams and takes orders. Closing a stream releases the device: the system's "microphone
//! in use" light goes out when the user mutes.

use crate::echo::Canceller;
use crate::pipeline::{MicChunk, MicPipeline};
pub use crate::playback::Speaker;
use crate::Lost;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig};
use penlight_core::{Device, Error, Result};
use std::sync::mpsc as orders;
use std::thread::JoinHandle;
use tokio::sync::{mpsc, oneshot};

type Reply<T> = oneshot::Sender<T>;

enum Order {
    Listen(Option<String>, mpsc::Sender<MicChunk>, Reply<Result<()>>),
    StopListening,
    OpenSpeaker(Option<String>, Reply<Result<()>>),
    CloseSpeaker,
    List(Reply<(Vec<String>, Vec<String>)>),
}

/// Asks for the microphone, if this system wants that and nobody has asked yet. Before a
/// conversation starts, so that nothing waits for the answer once it runs.
pub async fn ask_for_microphone() {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let (tx, rx) = oneshot::channel();
        std::thread::spawn(move || tx.send(penlight_mobile::ask(Device::Microphone)));
        let _ = rx.await;
    }
}

pub struct Audio {
    orders: Option<orders::Sender<Order>>,
    speaker: Speaker,
    thread: Option<JoinHandle<()>>,
}

impl Audio {
    pub fn start(lost: mpsc::Sender<Lost>) -> Result<Self> {
        let (tx, rx) = orders::channel();
        let speaker = Speaker::default();
        let desk = Desk { speaker: speaker.clone(), lost, mic: None, card: None };
        let thread = std::thread::Builder::new()
            .name("penlight-audio".into())
            .spawn(move || desk.work(rx))
            .map_err(|e| Error::Hardware(Device::Speaker, e.to_string()))?;
        Ok(Self { orders: Some(tx), speaker, thread: Some(thread) })
    }

    fn order(&self, o: Order) {
        if let Some(tx) = &self.orders {
            let _ = tx.send(o);
        }
    }

    pub async fn listen(&self, device: Option<String>, sink: mpsc::Sender<MicChunk>) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.order(Order::Listen(device, sink, tx));
        rx.await.unwrap_or(Err(Error::Missing(Device::Microphone)))
    }

    pub fn stop_listening(&self) {
        self.order(Order::StopListening);
    }

    pub async fn open_speaker(&self, device: Option<String>) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.order(Order::OpenSpeaker(device, tx));
        rx.await.unwrap_or(Err(Error::Missing(Device::Speaker)))
    }

    pub fn close_speaker(&self) {
        self.speaker.flush();
        self.order(Order::CloseSpeaker);
    }

    pub fn speaker(&self) -> &Speaker {
        &self.speaker
    }

    /// Names of the microphones and the speakers.
    pub async fn devices(&self) -> (Vec<String>, Vec<String>) {
        let (tx, rx) = oneshot::channel();
        self.order(Order::List(tx));
        rx.await.unwrap_or_default()
    }
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.orders = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

struct Desk {
    speaker: Speaker,
    lost: mpsc::Sender<Lost>,
    mic: Option<Stream>,
    card: Option<Stream>,
}

impl Desk {
    fn work(mut self, orders: orders::Receiver<Order>) {
        #[cfg(target_os = "ios")]
        penlight_mobile::prepare_sound();
        let host = cpal::default_host();
        while let Ok(order) = orders.recv() {
            match order {
                Order::Listen(name, sink, reply) => {
                    self.mic = None;
                    let _ = reply.send(self.open_mic(&host, name.as_deref(), sink));
                }
                Order::StopListening => self.mic = None,
                Order::OpenSpeaker(name, reply) => {
                    self.card = None;
                    let _ = reply.send(self.open_card(&host, name.as_deref()));
                }
                Order::CloseSpeaker => self.card = None,
                Order::List(reply) => {
                    let _ = reply.send((names(&host, true), names(&host, false)));
                }
            }
        }
    }

    fn open_mic(
        &mut self,
        host: &cpal::Host,
        name: Option<&str>,
        sink: mpsc::Sender<MicChunk>,
    ) -> Result<()> {
        // Phones would open it all the same and deliver silence.
        #[cfg(any(target_os = "android", target_os = "ios"))]
        if !penlight_mobile::allowed(Device::Microphone) {
            return Err(Error::Denied(Device::Microphone));
        }
        let device = pick(host, name, true)?;
        let c = device.default_input_config().map_err(|e| explain(&e, Device::Microphone))?;
        let format = c.sample_format();
        let config = plain(c.channels(), c.sample_rate());
        let pipeline = MicPipeline::new(config.sample_rate, config.channels);
        let echo = Canceller::new(self.speaker.played());
        let lost = self.lost.clone();
        let stream = match format {
            SampleFormat::F32 => mic::<f32>(&device, config, (pipeline, echo), sink, lost),
            SampleFormat::I16 => mic::<i16>(&device, config, (pipeline, echo), sink, lost),
            SampleFormat::I32 => mic::<i32>(&device, config, (pipeline, echo), sink, lost),
            SampleFormat::U16 => mic::<u16>(&device, config, (pipeline, echo), sink, lost),
            f => Err(Error::Hardware(Device::Microphone, format!("{f:?} samples"))),
        }?;
        stream.play().map_err(|e| explain(&e, Device::Microphone))?;
        self.mic = Some(stream);
        Ok(())
    }

    fn open_card(&mut self, host: &cpal::Host, name: Option<&str>) -> Result<()> {
        let device = pick(host, name, false)?;
        let c = device.default_output_config().map_err(|e| explain(&e, Device::Speaker))?;
        let format = c.sample_format();
        let config = plain(c.channels(), c.sample_rate());
        self.speaker.set_rate(config.sample_rate);
        let (speaker, lost) = (self.speaker.clone(), self.lost.clone());
        let stream = match format {
            SampleFormat::F32 => card::<f32>(&device, config, speaker, lost),
            SampleFormat::I16 => card::<i16>(&device, config, speaker, lost),
            SampleFormat::I32 => card::<i32>(&device, config, speaker, lost),
            SampleFormat::U16 => card::<u16>(&device, config, speaker, lost),
            f => Err(Error::Hardware(Device::Speaker, format!("{f:?} samples"))),
        }?;
        stream.play().map_err(|e| explain(&e, Device::Speaker))?;
        self.card = Some(stream);
        Ok(())
    }
}

fn plain(channels: u16, sample_rate: u32) -> StreamConfig {
    StreamConfig { channels, sample_rate, buffer_size: cpal::BufferSize::Default }
}

fn name_of(d: &cpal::Device) -> Option<String> {
    d.description().ok().map(|d| d.name().to_owned())
}

fn all(host: &cpal::Host, input: bool) -> Vec<cpal::Device> {
    if input {
        host.input_devices().map(Iterator::collect).unwrap_or_default()
    } else {
        host.output_devices().map(Iterator::collect).unwrap_or_default()
    }
}

fn names(host: &cpal::Host, input: bool) -> Vec<String> {
    let mut names: Vec<_> = all(host, input).iter().filter_map(name_of).collect();
    names.dedup();
    names
}

/// The named device, or the system's default when it is not connected any more.
fn pick(host: &cpal::Host, name: Option<&str>, input: bool) -> Result<cpal::Device> {
    let named = name.and_then(|n| all(host, input).into_iter().find(|d| name_of(d).as_deref() == Some(n)));
    let default = || if input { host.default_input_device() } else { host.default_output_device() };
    let kind = if input { Device::Microphone } else { Device::Speaker };
    named.or_else(default).ok_or(Error::Missing(kind))
}

fn explain(e: &cpal::Error, d: Device) -> Error {
    match e.kind() {
        cpal::ErrorKind::PermissionDenied => Error::Denied(d),
        cpal::ErrorKind::DeviceNotAvailable => Error::Missing(d),
        cpal::ErrorKind::StreamInvalidated => Error::Lost(d),
        _ => Error::Hardware(d, e.to_string()),
    }
}

/// The stream goes on after these: a crackle because the system was busy for a moment (an "xrun",
/// common on phones), a priority that was refused, or a new route such as headphones.
fn is_harmless(k: cpal::ErrorKind) -> bool {
    use cpal::ErrorKind::{DeviceChanged, RealtimeDenied, Xrun};
    matches!(k, Xrun | DeviceChanged | RealtimeDenied)
}

fn on_trouble(lost: mpsc::Sender<Lost>, d: Device) -> impl FnMut(cpal::Error) + Send + 'static {
    move |e| {
        if is_harmless(e.kind()) {
            tracing::debug!("{d}: {e}");
        } else {
            tracing::warn!("{d}: {e}");
            let _ = lost.try_send(Lost(d));
        }
    }
}

fn mic<T>(
    device: &cpal::Device,
    config: StreamConfig,
    (mut pipeline, mut echo): (MicPipeline, Canceller),
    sink: mpsc::Sender<MicChunk>,
    lost: mpsc::Sender<Lost>,
) -> Result<Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let on_sound = move |data: &[T], _: &cpal::InputCallbackInfo| {
        // A full queue means the app is behind. Dropping is better than blocking the sound card.
        let sound = data.iter().map(|s| f32::from_sample(*s));
        pipeline.feed(
            sound,
            |s| echo.clean(s),
            |c| {
                let _ = sink.try_send(c);
            },
        );
    };
    device
        .build_input_stream(config, on_sound, on_trouble(lost, Device::Microphone), None)
        .map_err(|e| explain(&e, Device::Microphone))
}

fn card<T>(
    device: &cpal::Device,
    config: StreamConfig,
    speaker: Speaker,
    lost: mpsc::Sender<Lost>,
) -> Result<Stream>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = usize::from(config.channels.max(1));
    let mut mono = vec![];
    let on_need = move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
        mono.resize(out.len() / channels, 0.0);
        speaker.fill(&mut mono);
        for (frame, s) in out.chunks_exact_mut(channels).zip(&mono) {
            frame.fill(T::from_sample(*s));
        }
    };
    device
        .build_output_stream(config, on_need, on_trouble(lost, Device::Speaker), None)
        .map_err(|e| explain(&e, Device::Speaker))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crackle_is_not_a_lost_device() {
        let (tx, mut rx) = mpsc::channel(4);
        let mut report = on_trouble(tx, Device::Speaker);
        report(cpal::ErrorKind::Xrun.into());
        report(cpal::ErrorKind::DeviceChanged.into());
        assert!(rx.try_recv().is_err(), "the voice must go on");
        report(cpal::ErrorKind::DeviceNotAvailable.into());
        assert_eq!(rx.try_recv(), Ok(Lost(Device::Speaker)));
    }
}
