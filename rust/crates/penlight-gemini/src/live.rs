//! One conversation: connect, set up, stream both ways, and pick it up again after a drop.
//! Generic over the socket, so all of it is tested without a network.

use crate::protocol::{self, ServerEvent, SetupOptions};
use penlight_core::{Error, Picture, Result};
use penlight_rt::{sleep, timeout, Instant, MaybeSend};
use std::future::{pending, Future};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, watch};

const HANDSHAKE: Duration = Duration::from_secs(15);
/// More than this waiting to go out, in bytes, and the next picture is skipped. Sound must not
/// have to queue behind pictures on a slow connection.
const PICTURE_BACKLOG: usize = 48_000;
/// More than this, and sound is skipped too: about ten seconds behind.
const SOUND_BACKLOG: usize = 450_000;
/// When the server wants to hang up, let an answer finish for this long.
const FAREWELL: Duration = Duration::from_secs(12);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Incoming {
    Text(String),
    Closed { code: u16, reason: String },
}

/// A two-way message pipe. `recv` must be safe to cancel, and `send` must not wait for the
/// network: while it did, no speech would come in.
pub trait Socket: MaybeSend {
    fn send(&mut self, message: String) -> impl Future<Output = Result<()>> + MaybeSend;
    /// `None` when the pipe ended without saying why.
    fn recv(&mut self) -> impl Future<Output = Option<Result<Incoming>>> + MaybeSend;
    fn close(&mut self) -> impl Future<Output = ()> + MaybeSend;
    /// Bytes accepted by `send` that have not gone out yet.
    fn waiting(&self) -> usize {
        0
    }
}

pub trait Dial: MaybeSend {
    type Socket: Socket;
    fn dial(&self) -> impl Future<Output = Result<Self::Socket>> + MaybeSend;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Control {
    Close,
    /// Any finished message: text, tool results, end of audio.
    Send(String),
}

/// What the app feeds a session. Audio is a short queue that drops when full; the picture is a
/// single slot, so an old picture is never sent after a newer one exists.
pub struct Inputs {
    pub audio: mpsc::Receiver<Vec<u8>>,
    pub control: mpsc::Receiver<Control>,
    pub pictures: watch::Receiver<Option<Arc<Picture>>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum End {
    ByUser,
    /// The server hangs up after two minutes without sound or pictures.
    Quiet,
    Failed(Error),
}

#[derive(Debug, Clone, PartialEq)]
pub enum SessionEvent {
    Reconnecting(u32),
    Live,
    Server(ServerEvent),
    Ended(End),
}

#[derive(Debug, Clone, Copy)]
pub struct Retry {
    pub attempts: u32,
    pub first: Duration,
    pub longest: Duration,
}

impl Default for Retry {
    fn default() -> Self {
        Self { attempts: 6, first: Duration::from_millis(400), longest: Duration::from_secs(12) }
    }
}

impl Retry {
    fn wait(&self, attempt: u32) -> Duration {
        self.first.saturating_mul(1 << attempt.saturating_sub(1).min(12)).min(self.longest)
    }
}

enum Leave {
    ByUser,
    Quiet,
    Retry(Error),
    Give(Error),
    Nobody,
}

fn leave(e: Error) -> Leave {
    if e.is_retryable() {
        Leave::Retry(e)
    } else {
        Leave::Give(e)
    }
}

async fn connect<D: Dial>(dial: &D, setup: String) -> Result<D::Socket> {
    let slow = || Error::Network("no answer".into());
    let mut s = timeout(HANDSHAKE, dial.dial()).await.ok_or_else(slow)??;
    s.send(setup).await?;
    loop {
        match timeout(HANDSHAKE, s.recv()).await.ok_or_else(slow)? {
            None => return Err(Error::Closed("during setup".into())),
            Some(Err(e)) => return Err(e),
            Some(Ok(Incoming::Closed { code, reason })) => return Err(protocol::why_closed(code, &reason)),
            Some(Ok(Incoming::Text(t))) => {
                if protocol::read(&t)?.contains(&ServerEvent::Ready) {
                    return Ok(s);
                }
            }
        }
    }
}

/// The server closes every connection after a while. The conversation goes on over a new one.
async fn move_on<S: Socket>(s: &mut S) -> Leave {
    s.close().await;
    Leave::Retry(Error::Closed("server is moving on".into()))
}

async fn stream<S: Socket>(
    s: &mut S,
    inputs: &mut Inputs,
    events: &mpsc::Sender<SessionEvent>,
    handle: &mut Option<String>,
) -> Leave {
    // The model is in the middle of an answer.
    let mut answering = false;
    let mut leave_by: Option<Instant> = None;
    loop {
        let farewell = async move {
            match leave_by {
                Some(t) => sleep(t.saturating_duration_since(Instant::now())).await,
                None => pending().await,
            }
        };
        let sent = tokio::select! {
            c = inputs.control.recv() => match c {
                None | Some(Control::Close) => {
                    s.close().await;
                    return Leave::ByUser;
                }
                Some(Control::Send(m)) => s.send(m).await,
            },
            Some(pcm) = inputs.audio.recv() => {
                if s.waiting() < SOUND_BACKLOG {
                    s.send(protocol::audio(&pcm)).await
                } else {
                    Ok(())
                }
            }
            Ok(()) = inputs.pictures.changed() => {
                let newest = inputs.pictures.borrow_and_update().clone();
                match newest {
                    Some(p) if s.waiting() < PICTURE_BACKLOG => s.send(protocol::picture(&p.jpeg)).await,
                    _ => Ok(()),
                }
            }
            () = farewell => return move_on(s).await,
            m = s.recv() => match m {
                None => return Leave::Retry(Error::Closed("connection dropped".into())),
                Some(Err(e)) => return leave(e),
                Some(Ok(Incoming::Closed { code, reason })) => {
                    if reason.to_lowercase().contains("inactivity") {
                        return Leave::Quiet;
                    }
                    return leave(protocol::why_closed(code, &reason));
                }
                Some(Ok(Incoming::Text(t))) => {
                    // One odd message should not end a conversation.
                    let read = protocol::read(&t).unwrap_or_else(|e| {
                        tracing::warn!("{e}");
                        vec![]
                    });
                    for e in read {
                        match &e {
                            ServerEvent::Handle(h) => {
                                *handle = Some(h.clone());
                                continue;
                            }
                            ServerEvent::Leaving => {
                                leave_by = Some(Instant::now() + FAREWELL);
                                continue;
                            }
                            ServerEvent::Audio { .. } | ServerEvent::Said(_) => answering = true,
                            ServerEvent::TurnDone | ServerEvent::Interrupted => answering = false,
                            _ => {}
                        }
                        if events.send(SessionEvent::Server(e)).await.is_err() {
                            return Leave::Nobody;
                        }
                    }
                    if leave_by.is_some() && !answering {
                        return move_on(s).await;
                    }
                    Ok(())
                }
            },
        };
        if let Err(e) = sent {
            return leave(e);
        }
    }
}

/// Runs a conversation to its end, reconnecting on the way when it can.
pub async fn run<D: Dial>(
    dial: D,
    setup: SetupOptions,
    retry: Retry,
    mut inputs: Inputs,
    events: mpsc::Sender<SessionEvent>,
) {
    let mut handle: Option<String> = None;
    let mut attempt = 0;
    let end = loop {
        let problem = match connect(&dial, setup.message(handle.as_deref())).await {
            Ok(mut s) => {
                attempt = 0;
                if events.send(SessionEvent::Live).await.is_err() {
                    return;
                }
                match stream(&mut s, &mut inputs, &events, &mut handle).await {
                    Leave::ByUser => break End::ByUser,
                    Leave::Quiet => break End::Quiet,
                    Leave::Give(e) => break End::Failed(e),
                    Leave::Nobody => return,
                    Leave::Retry(e) => e,
                }
            }
            Err(e) if !e.is_retryable() => {
                // An expired handle is refused too. Start afresh once before giving up.
                if handle.take().is_some() {
                    continue;
                }
                break End::Failed(e);
            }
            Err(e) => e,
        };
        attempt += 1;
        if attempt > retry.attempts {
            break End::Failed(problem);
        }
        tracing::info!("reconnecting ({attempt}): {problem}");
        if events.send(SessionEvent::Reconnecting(attempt)).await.is_err() {
            return;
        }
        tokio::select! {
            () = sleep(retry.wait(attempt)) => {}
            c = inputs.control.recv() => if matches!(c, None | Some(Control::Close)) {
                break End::ByUser;
            },
        }
    };
    let _ = events.send(SessionEvent::Ended(end)).await;
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    const READY: &str = r#"{"setupComplete":{}}"#;
    type Script = Result<Vec<Incoming>>;
    type Sent = Arc<Mutex<Vec<(usize, String)>>>;

    struct FakeSocket {
        n: usize,
        incoming: VecDeque<Incoming>,
        sent: Sent,
    }
    impl Socket for FakeSocket {
        async fn send(&mut self, m: String) -> Result<()> {
            self.sent.lock().unwrap().push((self.n, m));
            Ok(())
        }
        async fn recv(&mut self) -> Option<Result<Incoming>> {
            match self.incoming.pop_front() {
                Some(i) => Some(Ok(i)),
                None => std::future::pending().await,
            }
        }
        async fn close(&mut self) {}
    }

    struct FakeDial {
        scripts: Mutex<VecDeque<Script>>,
        sent: Sent,
        n: Mutex<usize>,
    }
    impl Dial for FakeDial {
        type Socket = FakeSocket;
        async fn dial(&self) -> Result<FakeSocket> {
            let script = self.scripts.lock().unwrap().pop_front().expect("no more scripts");
            let n = {
                let mut n = self.n.lock().unwrap();
                *n += 1;
                *n
            };
            Ok(FakeSocket { n, incoming: script?.into(), sent: self.sent.clone() })
        }
    }

    fn text(t: &str) -> Incoming {
        Incoming::Text(t.into())
    }
    fn closed(code: u16, reason: &str) -> Incoming {
        Incoming::Closed { code, reason: reason.into() }
    }
    fn handle(h: &str) -> Incoming {
        text(&format!(r#"{{"sessionResumptionUpdate":{{"newHandle":"{h}","resumable":true}}}}"#))
    }

    struct Bench {
        audio: mpsc::Sender<Vec<u8>>,
        control: mpsc::Sender<Control>,
        pictures: watch::Sender<Option<Arc<Picture>>>,
        events: mpsc::Receiver<SessionEvent>,
        sent: Sent,
    }
    impl Bench {
        async fn next(&mut self) -> SessionEvent {
            self.events.recv().await.expect("session ended silently")
        }
        fn setups(&self) -> Vec<String> {
            let sent = self.sent.lock().unwrap();
            sent.iter().map(|s| s.1.clone()).filter(|m| m.contains("\"setup\"")).collect()
        }
    }

    fn bench(scripts: Vec<Script>) -> Bench {
        let sent = Sent::default();
        let dial = FakeDial { scripts: Mutex::new(scripts.into()), sent: sent.clone(), n: Mutex::new(0) };
        let (audio, a) = mpsc::channel(8);
        let (control, c) = mpsc::channel(8);
        let (pictures, p) = watch::channel(None);
        let (tx, events) = mpsc::channel(64);
        let setup = SetupOptions {
            model: "m".into(),
            voice: None,
            instruction: String::new(),
            tools: serde_json::json!([]),
        };
        let retry = Retry { attempts: 3, first: Duration::from_millis(5), ..Retry::default() };
        tokio::spawn(run(dial, setup, retry, Inputs { audio: a, control: c, pictures: p }, tx));
        Bench { audio, control, pictures, events, sent }
    }

    #[tokio::test(start_paused = true)]
    async fn streams_both_ways() {
        let call = r#"{"toolCall":{"functionCalls":[{"id":"1","name":"clear_drawing","args":{}}]}}"#;
        let mut b = bench(vec![Ok(vec![text(READY), text(call)])]);
        assert_eq!(b.next().await, SessionEvent::Live);
        assert!(matches!(b.next().await, SessionEvent::Server(ServerEvent::Tools(_))));
        b.audio.send(vec![1, 2]).await.unwrap();
        let p = Picture { key: 1, at_ms: 0, aspect: 1.6, jpeg: vec![0xff, 0xd8] };
        b.pictures.send_replace(Some(Arc::new(p)));
        b.control.send(Control::Send(protocol::audio_paused())).await.unwrap();
        sleep(Duration::from_millis(5)).await;
        b.control.send(Control::Close).await.unwrap();
        assert_eq!(b.next().await, SessionEvent::Ended(End::ByUser));
        let sent = b.sent.lock().unwrap().clone();
        assert!(sent[0].1.contains("\"setup\""));
        for part in ["audio/pcm;rate=16000", "image/jpeg", "audioStreamEnd"] {
            assert!(sent.iter().any(|s| s.1.contains(part)), "missing {part}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn resumes_after_a_drop_and_after_goaway() {
        let mut b = bench(vec![
            Ok(vec![text(READY), handle("H1"), closed(1006, "")]),
            Ok(vec![text(READY), handle("H2"), text(r#"{"goAway":{"timeLeft":"9s"}}"#)]),
            Ok(vec![text(READY)]),
        ]);
        let mut lives = 0;
        while lives < 3 {
            if b.next().await == SessionEvent::Live {
                lives += 1;
            }
        }
        let s = b.setups();
        assert!(!s[0].contains("handle"));
        assert!(s[1].contains("\"handle\":\"H1\""));
        assert!(s[2].contains("\"handle\":\"H2\""));
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_is_finished_before_the_connection_changes() {
        let words =
            |t: &str| text(&format!(r#"{{"serverContent":{{"outputTranscription":{{"text":"{t}"}}}}}}"#));
        let goaway = || text(r#"{"goAway":{"timeLeft":"50s"}}"#);
        let done = text(r#"{"serverContent":{"turnComplete":true}}"#);
        let mut b = bench(vec![
            Ok(vec![text(READY), words("I see"), goaway(), words(" a cup."), done, words("lost")]),
            // This one never says that it has finished.
            Ok(vec![text(READY), words("And"), goaway()]),
            Ok(vec![text(READY)]),
        ]);
        let mut seen = vec![];
        while seen.last() != Some(&"live") || seen.iter().filter(|s| **s == "live").count() < 3 {
            seen.push(match b.next().await {
                SessionEvent::Live => "live",
                SessionEvent::Reconnecting(_) => "again",
                SessionEvent::Server(ServerEvent::Said(_)) => "said",
                SessionEvent::Server(ServerEvent::TurnDone) => "done",
                e => panic!("{e:?}"),
            });
        }
        assert_eq!(seen, ["live", "said", "said", "done", "again", "live", "said", "again", "live"]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_refused_handle_starts_a_fresh_conversation() {
        let mut b = bench(vec![
            Ok(vec![text(READY), handle("OLD"), closed(1006, "")]),
            Ok(vec![closed(1007, "invalid handle")]),
            Ok(vec![text(READY)]),
        ]);
        let mut lives = 0;
        while lives < 2 {
            if b.next().await == SessionEvent::Live {
                lives += 1;
            }
        }
        assert!(b.setups()[1].contains("OLD") && !b.setups()[2].contains("OLD"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_bad_key_is_final() {
        let mut b = bench(vec![Ok(vec![closed(1007, "API key not valid.")])]);
        assert!(matches!(b.next().await, SessionEvent::Ended(End::Failed(Error::Auth(_)))));
        assert_eq!(b.setups().len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn gives_up_after_the_last_attempt() {
        let mut b = bench((0..4).map(|_| Err(Error::Network("down".into()))).collect());
        for n in 1..=3 {
            assert_eq!(b.next().await, SessionEvent::Reconnecting(n));
        }
        assert!(matches!(b.next().await, SessionEvent::Ended(End::Failed(Error::Network(_)))));
    }

    #[tokio::test(start_paused = true)]
    async fn two_quiet_minutes_is_not_an_error() {
        let quiet = closed(1008, "Session closed due to client inactivity.");
        let mut b = bench(vec![Ok(vec![text(READY), quiet])]);
        assert_eq!(b.next().await, SessionEvent::Live);
        assert_eq!(b.next().await, SessionEvent::Ended(End::Quiet));
    }

    #[test]
    fn waits_double_up_to_a_limit() {
        let r = Retry::default();
        assert_eq!(r.wait(1), Duration::from_millis(400));
        assert_eq!(r.wait(3), Duration::from_millis(1600));
        assert_eq!(r.wait(30), r.longest);
    }
}
