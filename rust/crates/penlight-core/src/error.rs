use std::fmt;
use thiserror::Error as ThisError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    Microphone,
    Speaker,
    Camera,
}

impl fmt::Display for Device {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Device::Microphone => "microphone",
            Device::Speaker => "speaker",
            Device::Camera => "camera",
        })
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, ThisError, Clone, PartialEq, Eq)]
pub enum Error {
    #[error("no API key")]
    MissingKey,
    #[error("key rejected: {0}")]
    Auth(String),
    #[error("model unavailable: {0}")]
    Model(String),
    #[error("quota reached: {0}")]
    Quota(String),
    #[error("network: {0}")]
    Network(String),
    #[error("protocol: {0}")]
    Protocol(String),
    #[error("connection closed: {0}")]
    Closed(String),
    #[error("settings: {0}")]
    Settings(String),
    #[error("storage: {0}")]
    Storage(String),
    #[error("{0} not allowed")]
    Denied(Device),
    #[error("no {0} found")]
    Missing(Device),
    #[error("{0} disconnected")]
    Lost(Device),
    #[error("{0}: {1}")]
    Hardware(Device, String),
    #[error("not supported here: {0}")]
    Unsupported(String),
}

impl Error {
    /// Worth trying again after a pause.
    pub fn is_retryable(&self) -> bool {
        matches!(self, Error::Network(_) | Error::Closed(_))
    }

    /// What happened and what to do about it, in the app's own words.
    pub fn say(&self) -> String {
        match self {
            Error::MissingKey => "Add your Gemini API key to start.".into(),
            Error::Auth(_) => {
                "Google didn't accept that API key. Check it in Settings and paste it again.".into()
            }
            Error::Model(_) => {
                "That Gemini model isn't available for your key. Pick another in Settings.".into()
            }
            Error::Quota(_) => {
                "You've reached the free limit for now. Wait a minute, then switch on again.".into()
            }
            Error::Network(_) | Error::Closed(_) => {
                "The connection to Gemini dropped. Check your internet, then switch on again.".into()
            }
            Error::Denied(d) => {
                format!("The {d} is blocked. Allow it for Penlight and try again.")
            }
            Error::Missing(d) => format!("No {d} found. Connect one and try again."),
            Error::Lost(d) => format!("The {d} was unplugged. Reconnect it and try again."),
            Error::Hardware(d, _) => {
                format!("The {d} didn't start. Another app may be using it. Close that app, then try again.")
            }
            Error::Protocol(m) => format!("Gemini refused the session: {m}"),
            Error::Settings(m) | Error::Storage(m) | Error::Unsupported(m) => m.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_connection_trouble_is_retried() {
        assert!(Error::Network("x".into()).is_retryable());
        assert!(Error::Closed("x".into()).is_retryable());
        for e in [
            Error::Auth("x".into()),
            Error::Quota("x".into()),
            Error::Model("x".into()),
            Error::Denied(Device::Camera),
        ] {
            assert!(!e.is_retryable(), "{e}");
        }
    }

    #[test]
    fn messages_name_the_device() {
        assert!(Error::Denied(Device::Camera).say().contains("camera"));
        assert!(Error::Missing(Device::Microphone).say().contains("microphone"));
    }
}
