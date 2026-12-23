//! Talking to Gemini.
//!
//! * [`protocol`] - the Live API's JSON messages.
//! * [`tools`]    - what the live model may call, and how it is told to behave.
//! * [`live`]     - the session: setup, streaming, resuming after a drop.
//! * [`helper`]   - the models that help it, over plain HTTPS.
//! * `socket`     - the WebSocket itself, native or in the browser.

pub mod helper;
pub mod live;
pub mod protocol;
#[cfg(not(target_arch = "wasm32"))]
#[path = "socket_native.rs"]
mod socket;
#[cfg(target_arch = "wasm32")]
#[path = "socket_web.rs"]
mod socket;
pub mod tools;

pub use helper::{Helper, Insight, Wanted};
pub use live::{run, Control, End, Inputs, Retry, SessionEvent};
pub use protocol::{ServerEvent, SetupOptions, ToolCall};
pub use socket::GeminiSocket;

/// Where requests go. Only tests and the local test bench use anything but the default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    pub live: String,
    pub rest: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            live: "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent".into(),
            rest: "https://generativelanguage.googleapis.com/v1beta/models".into(),
        }
    }
}

/// Call once at startup: HTTPS on native targets needs a crypto provider.
pub fn init() {
    #[cfg(not(target_arch = "wasm32"))]
    {
        #[allow(deprecated)] // only lacks post-quantum key exchange
        let provider = rustls::crypto::ring::default_provider();
        let _ = provider.install_default();
    }
}
