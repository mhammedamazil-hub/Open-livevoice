//! The browser's own WebSocket.

use crate::live::{Dial, Incoming, Socket};
use js_sys::{ArrayBuffer, Uint8Array};
use penlight_core::{ApiKey, Error, Result};
use tokio::sync::mpsc;
use wasm_bindgen::{prelude::Closure, JsCast, JsValue};
use web_sys::{BinaryType, CloseEvent, MessageEvent, WebSocket};

/// Pictures are skipped while more than this is waiting to be sent.
const BACKLOG: u32 = 400_000;

pub struct GeminiSocket {
    url: String,
    key: ApiKey,
}

impl GeminiSocket {
    pub fn new(url: &str, key: ApiKey) -> Result<Self> {
        Ok(Self { url: url.to_owned(), key })
    }
}

enum Happened {
    Opened,
    Got(Incoming),
}

/// The browser calls these for as long as the socket is open.
struct Handlers {
    _open: Closure<dyn FnMut()>,
    _message: Closure<dyn FnMut(MessageEvent)>,
    _close: Closure<dyn FnMut(CloseEvent)>,
}

pub struct Open {
    ws: WebSocket,
    events: mpsc::UnboundedReceiver<Happened>,
    _handlers: Handlers,
}

impl Dial for GeminiSocket {
    type Socket = Open;

    async fn dial(&self) -> Result<Open> {
        let url = format!("{}?key={}", self.url, self.key.expose());
        let ws = WebSocket::new(&url).map_err(|_| Error::Network("could not connect".into()))?;
        ws.set_binary_type(BinaryType::Arraybuffer);
        let (tx, events) = mpsc::unbounded_channel();

        let opened = tx.clone();
        let on_open = Closure::<dyn FnMut()>::new(move || {
            let _ = opened.send(Happened::Opened);
        });
        let got = tx.clone();
        let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |e: MessageEvent| {
            let data = e.data();
            let text = match data.dyn_ref::<ArrayBuffer>() {
                Some(buffer) => String::from_utf8(Uint8Array::new(buffer).to_vec()).ok(),
                None => data.as_string(),
            };
            if let Some(t) = text {
                let _ = got.send(Happened::Got(Incoming::Text(t)));
            }
        });
        let on_close = Closure::<dyn FnMut(CloseEvent)>::new(move |e: CloseEvent| {
            let closed = Incoming::Closed { code: e.code(), reason: e.reason() };
            let _ = tx.send(Happened::Got(closed));
        });
        ws.set_onopen(Some(on_open.as_ref().unchecked_ref()));
        ws.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
        ws.set_onclose(Some(on_close.as_ref().unchecked_ref()));

        let handlers = Handlers { _open: on_open, _message: on_message, _close: on_close };
        let mut open = Open { ws, events, _handlers: handlers };
        match open.events.recv().await {
            Some(Happened::Opened) => Ok(open),
            Some(Happened::Got(Incoming::Closed { code, reason })) if !reason.is_empty() => {
                Err(crate::protocol::why_closed(code, &reason))
            }
            _ => Err(Error::Network("could not connect".into())),
        }
    }
}

impl Socket for Open {
    async fn send(&mut self, m: String) -> Result<()> {
        let failed = |_: JsValue| Error::Network("connection lost".into());
        self.ws.send_with_str(&m).map_err(failed)
    }

    async fn recv(&mut self) -> Option<Result<Incoming>> {
        loop {
            if let Happened::Got(i) = self.events.recv().await? {
                return Some(Ok(i));
            }
        }
    }

    async fn close(&mut self) {
        let _ = self.ws.close_with_code(1000);
    }

    fn congested(&self) -> bool {
        self.ws.buffered_amount() > BACKLOG
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.ws.set_onopen(None);
        self.ws.set_onmessage(None);
        self.ws.set_onclose(None);
        let _ = self.ws.close_with_code(1000);
    }
}
