//! TLS WebSocket for desktop and mobile builds.
//!
//! The Live API takes the key in the URL. The URL is built here, never logged, and error texts are
//! scrubbed of the key.

use crate::live::{Dial, Incoming, Socket};
use crate::protocol::why_closed;
use futures_util::{SinkExt, StreamExt};
use penlight_core::{ApiKey, Error, Result};
use std::sync::Arc;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream};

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
            Ok((stream, _)) => Ok(Open { stream, key: self.key.clone() }),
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

pub struct Open {
    stream: WebSocketStream<MaybeTlsStream<TcpStream>>,
    key: ApiKey,
}

impl Socket for Open {
    async fn send(&mut self, m: String) -> Result<()> {
        let sent = self.stream.send(Message::text(m)).await;
        sent.map_err(|e| Error::Network(self.key.redact(&e.to_string())))
    }

    async fn recv(&mut self) -> Option<Result<Incoming>> {
        loop {
            return Some(match self.stream.next().await? {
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

    async fn close(&mut self) {
        let _ = self.stream.close(None).await;
    }
}
