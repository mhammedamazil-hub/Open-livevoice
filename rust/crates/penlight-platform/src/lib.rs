//! Keeps two things between runs: the API key and the settings. They never share a place.
//!
//! | system                  | key                                   | settings             |
//! |-------------------------|---------------------------------------|----------------------|
//! | Windows, macOS, Linux   | the system's keychain                 | JSON in the config folder |
//! | iOS                     | keychain                              | app folder           |
//! | Android                 | app folder, encrypted by the keystore | app folder           |
//! | browser                 | memory, or local storage if asked to  | local storage        |

use penlight_core::{ApiKey, Error, Result, Settings};
use std::path::PathBuf;
use std::sync::Mutex;

/// Where the key ended up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyHome {
    Keychain,
    /// Readable by anything running on the same web origin, so only on request.
    Browser,
    /// Gone when the app closes.
    ThisRun,
}

pub struct Vault {
    memory: Mutex<Option<ApiKey>>,
    /// Browsers have no folders and use local storage.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    folder: Option<PathBuf>,
    keychain: bool,
}

impl Vault {
    /// The usual places of this system.
    pub fn system() -> Self {
        Self::at(config_folder(), true)
    }

    /// Settings in `folder`. Without `keychain` the key stays in memory.
    pub fn at(folder: Option<PathBuf>, keychain: bool) -> Self {
        Self { memory: Mutex::new(None), folder, keychain }
    }

    pub fn load_key(&self) -> Option<(ApiKey, KeyHome)> {
        if self.keychain {
            match store::read() {
                Ok(Some(k)) => return Some((k, store::HOME)),
                Ok(None) => {}
                Err(e) => tracing::info!("no keychain: {e}"),
            }
        }
        let kept = self.memory.lock().unwrap().clone();
        #[cfg(not(target_arch = "wasm32"))]
        let kept = kept.or_else(|| std::env::var("GEMINI_API_KEY").ok().and_then(ApiKey::new));
        kept.map(|k| (k, KeyHome::ThisRun))
    }

    /// Stores the key in the best place there is. `remember` matters only in a browser, where the
    /// lasting place is less safe than a keychain.
    pub fn save_key(&self, key: &ApiKey, remember: bool) -> KeyHome {
        *self.memory.lock().unwrap() = Some(key.clone());
        let lasting = self.keychain && (remember || store::HOME == KeyHome::Keychain);
        if lasting {
            match store::write(key) {
                Ok(()) => return store::HOME,
                Err(e) => tracing::info!("key kept in memory: {e}"),
            }
        }
        KeyHome::ThisRun
    }

    pub fn forget_key(&self) {
        *self.memory.lock().unwrap() = None;
        if self.keychain {
            let _ = store::erase();
        }
    }

    pub fn load_settings(&self) -> Settings {
        self.read_settings()
            .and_then(|t| serde_json::from_str::<Settings>(&t).ok())
            .unwrap_or_default()
            .tidy()
    }

    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        let json = serde_json::to_string_pretty(s).map_err(|e| Error::Storage(e.to_string()))?;
        self.write_settings(&json)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn read_settings(&self) -> Option<String> {
        std::fs::read_to_string(self.folder.as_ref()?.join("settings.json")).ok()
    }

    /// Writes a new file and swaps it in, so a crash never leaves half a file behind.
    #[cfg(not(target_arch = "wasm32"))]
    fn write_settings(&self, json: &str) -> Result<()> {
        let Some(folder) = &self.folder else { return Ok(()) };
        let write = || {
            std::fs::create_dir_all(folder)?;
            let new = folder.join("settings.new");
            std::fs::write(&new, json)?;
            std::fs::rename(new, folder.join("settings.json"))
        };
        write().map_err(|e| Error::Storage(format!("Your settings could not be saved ({e}).")))
    }

    #[cfg(target_arch = "wasm32")]
    fn read_settings(&self) -> Option<String> {
        store::shelf()?.get_item("penlight.settings").ok()?
    }

    #[cfg(target_arch = "wasm32")]
    fn write_settings(&self, json: &str) -> Result<()> {
        // Private windows and embedded previews may refuse. The settings then last for this visit.
        if let Some(shelf) = store::shelf() {
            let _ = shelf.set_item("penlight.settings", json);
        }
        Ok(())
    }
}

fn config_folder() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let base = if cfg!(target_os = "windows") {
        var("APPDATA")
    } else if cfg!(any(target_os = "macos", target_os = "ios")) {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config")))
    };
    base.map(|b| b.join("penlight"))
}

#[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos", target_os = "ios"))]
mod store {
    use super::*;

    pub const HOME: KeyHome = KeyHome::Keychain;

    fn entry() -> keyring::Result<keyring::Entry> {
        keyring::Entry::new("app.penlight", "gemini-api-key")
    }
    fn trouble(e: keyring::Error) -> Error {
        Error::Storage(e.to_string())
    }

    pub fn read() -> Result<Option<ApiKey>> {
        match entry().and_then(|e| e.get_password()) {
            Ok(k) => Ok(ApiKey::new(k)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(trouble(e)),
        }
    }
    pub fn write(k: &ApiKey) -> Result<()> {
        entry().and_then(|e| e.set_password(k.expose())).map_err(trouble)
    }
    pub fn erase() -> Result<()> {
        entry().and_then(|e| e.delete_credential()).map_err(trouble)
    }
}

#[cfg(target_arch = "wasm32")]
mod store {
    use super::*;

    pub const HOME: KeyHome = KeyHome::Browser;
    const NAME: &str = "penlight.key";

    pub fn shelf() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok()?
    }
    fn blocked() -> Error {
        Error::Storage("this browser window does not keep data".into())
    }

    pub fn read() -> Result<Option<ApiKey>> {
        let kept = shelf().ok_or_else(blocked)?.get_item(NAME).map_err(|_| blocked())?;
        Ok(kept.and_then(ApiKey::new))
    }
    pub fn write(k: &ApiKey) -> Result<()> {
        shelf().ok_or_else(blocked)?.set_item(NAME, k.expose()).map_err(|_| blocked())
    }
    pub fn erase() -> Result<()> {
        shelf().ok_or_else(blocked)?.remove_item(NAME).map_err(|_| blocked())
    }
}

#[cfg(target_os = "android")]
mod store {
    use super::*;
    use penlight_mobile::keystore;

    pub const HOME: KeyHome = KeyHome::Keychain;

    pub fn read() -> Result<Option<ApiKey>> {
        let kept = keystore::read().map_err(|e| Error::Storage(e.into()))?;
        Ok(kept.and_then(ApiKey::new))
    }
    pub fn write(k: &ApiKey) -> Result<()> {
        keystore::write(k.expose()).map_err(|e| Error::Storage(e.into()))
    }
    pub fn erase() -> Result<()> {
        keystore::erase();
        Ok(())
    }
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "windows",
    target_os = "macos",
    target_os = "ios",
    target_os = "android",
    target_arch = "wasm32"
)))]
mod store {
    use super::*;

    pub const HOME: KeyHome = KeyHome::ThisRun;

    fn none() -> Error {
        Error::Storage("no secure storage on this system yet".into())
    }
    pub fn read() -> Result<Option<ApiKey>> {
        Err(none())
    }
    pub fn write(_: &ApiKey) -> Result<()> {
        Err(none())
    }
    pub fn erase() -> Result<()> {
        Err(none())
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let f = std::env::temp_dir().join(format!("penlight-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&f);
        f
    }

    #[test]
    fn the_key_never_reaches_the_settings_file() {
        let f = folder("key");
        let v = Vault::at(Some(f.clone()), false);
        let key = ApiKey::new("AIza-secret-123").unwrap();
        assert_eq!(v.save_key(&key, true), KeyHome::ThisRun);
        assert_eq!(v.load_key().unwrap().0, key);
        v.save_settings(&Settings { drawing: true, ..Settings::default() }).unwrap();
        let file = std::fs::read_to_string(f.join("settings.json")).unwrap();
        assert!(!file.contains("secret"));
        assert!(v.load_settings().drawing);
        v.forget_key();
        assert!(v.memory.lock().unwrap().is_none());
        let _ = std::fs::remove_dir_all(f);
    }

    #[test]
    fn a_damaged_file_means_default_settings() {
        let f = folder("bad");
        std::fs::create_dir_all(&f).unwrap();
        std::fs::write(f.join("settings.json"), "{ half a fi").unwrap();
        assert_eq!(Vault::at(Some(f.clone()), false).load_settings(), Settings::default());
        let _ = std::fs::remove_dir_all(f);
    }
}
