//! TLS WebSocket for desktop and mobile builds.
//!
//! The Live API takes the key in the URL. The URL is built here, never logged, and error texts are
//! scrubbed of the key.

use crate::live::{Dial, Incoming, Socket};
use crate::protocol::why_closed;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use penlight_core::{ApiKey, Error, Result};
use penlight_rt::{spawn, timeout};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream};

/// One message must be gone after this long, or the connection counts as lost.
const STUCK: Duration = Duration::from_secs(15);

type Stream = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub struct GeminiSocket {
    url: String,
    key: ApiKey,
    tls: Arc<rustls::ClientConfig>,
}

impl GeminiSocket {
    pub fn new(url: &str, key: ApiKey) -> Result<Self> {
        // Bundled root certificates: Android and iOS keep theirs in different places.
        #[allow(deprecated)] // ring only lacks post-quantum key exchange
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let tls = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| Error::Network(e.to_string()))?
            .with_root_certificates(roots)
            .with_no_client_auth();
        Ok(Self { url: url.to_owned(), key, tls: Arc::new(tls) })
    }
}

impl Dial for GeminiSocket {
    type Socket = Open;

    async fn dial(&self) -> Result<Open> {
        let url = format!("{}?key={}", self.url, self.key.expose());
        let tls = Connector::Rustls(self.tls.clone());
        match tokio_tungstenite::connect_async_tls_with_config(url, None, true, Some(tls)).await {
            Ok((stream, _)) => {
                let (sink, incoming) = stream.split();
                let (outgoing, queue) = mpsc::unbounded_channel();
                let waiting = Arc::new(AtomicUsize::new(0));
                spawn(send_all(queue, sink, waiting.clone()));
                Ok(Open { incoming, outgoing, waiting, key: self.key.clone() })
            }
            Err(tungstenite::Error::Http(r)) => Err(match r.status().as_u16() {
                401 | 403 => Error::Auth("refused".into()),
                429 => Error::Quota("too many requests".into()),
                s @ 400..=499 => why_closed(1007, &format!("HTTP {s}")),
                s => Error::Network(format!("HTTP {s}")),
            }),
            Err(e) => Err(Error::Network(self.key.redact(&e.to_string()))),
        }
    }
}

/// Sends one message after the other, and says goodbye when there are no more.
async fn send_all(
    mut queue: mpsc::UnboundedReceiver<String>,
    mut sink: SplitSink<Stream, Message>,
    waiting: Arc<AtomicUsize>,
) {
    while let Some(m) = queue.recv().await {
        let size = m.len();
        let sent = timeout(STUCK, sink.send(Message::text(m))).await;
        waiting.fetch_sub(size, Ordering::Relaxed);
        if !matches!(sent, Some(Ok(()))) {
            return;
        }
    }
    let _ = timeout(STUCK, sink.close()).await;
}

pub struct Open {
    incoming: SplitStream<Stream>,
    outgoing: mpsc::UnboundedSender<String>,
    waiting: Arc<AtomicUsize>,
    key: ApiKey,
}

impl Socket for Open {
    async fn send(&mut self, m: String) -> Result<()> {
        self.waiting.fetch_add(m.len(), Ordering::Relaxed);
        self.outgoing.send(m).map_err(|_| Error::Network("connection lost".into()))
    }

    async fn recv(&mut self) -> Option<Result<Incoming>> {
        loop {
            return Some(match self.incoming.next().await? {
                Ok(Message::Text(t)) => Ok(Incoming::Text(t.as_str().to_owned())),
                // Gemini sends its JSON in binary frames.
                Ok(Message::Binary(b)) => String::from_utf8(b.to_vec())
                    .map(Incoming::Text)
                    .map_err(|_| Error::Protocol("binary message".into())),
                Ok(Message::Close(f)) => Ok(match f {
                    Some(f) => Incoming::Closed { code: f.code.into(), reason: f.reason.to_string() },
                    None => Incoming::Closed { code: 1005, reason: String::new() },
                }),
                Ok(_) => continue,
                Err(e) => Err(Error::Network(self.key.redact(&e.to_string()))),
            });
        }
    }

    /// Once this is dropped, everything that is still waiting goes out, then the goodbye.
    async fn close(&mut self) {}

    fn waiting(&self) -> usize {
        self.waiting.load(Ordering::Relaxed)
    }
}
