use std::fmt;

/// A Google AI Studio key. `Debug` and `Display` never print it, so it cannot slip into a log.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    /// Trims whitespace and stray quotes from a pasted key. `None` if nothing is left.
    pub fn new(raw: impl AsRef<str>) -> Option<Self> {
        let key = raw.as_ref().trim().trim_matches(|c| c == '"' || c == '\'').trim();
        (!key.is_empty()).then(|| Self(key.to_owned()))
    }

    /// The secret itself. Used only where a request is built.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Last four characters, so the user can tell which key is stored.
    pub fn tail(&self) -> String {
        let n = self.0.chars().count();
        self.0.chars().skip(n.saturating_sub(4)).collect()
    }

    /// Removes the key from text that may be shown or logged.
    pub fn redact(&self, text: &str) -> String {
        text.replace(&self.0, "[key]")
    }
}

impl fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ApiKey([hidden])")
    }
}

impl fmt::Display for ApiKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[hidden]")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_prints_the_secret() {
        let k = ApiKey::new("  \"AIzaSECRET\" \n").unwrap();
        assert_eq!(k.expose(), "AIzaSECRET");
        assert_eq!(k.tail(), "CRET");
        assert!(!format!("{k:?} {k}").contains("SECRET"));
        assert_eq!(k.redact("wss://x?key=AIzaSECRET"), "wss://x?key=[key]");
    }

    #[test]
    fn blank_is_none() {
        assert!(ApiKey::new("  \n").is_none());
        assert!(ApiKey::new("\"\"").is_none());
    }
}
