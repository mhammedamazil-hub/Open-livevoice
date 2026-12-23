//! Everything behind the screen. The screen sends [`Command`]s and reads [`AppState`] snapshots;
//! one task owns the rest, so nothing needs a lock except the tracker's scene.

mod engine;
mod talk;

pub use penlight_camera::{CameraInfo, Stage, Viewfinder};
pub use penlight_core::AppState;
pub use penlight_gemini::Endpoints;
pub use penlight_platform::{KeyHome, Vault};

use penlight_core::Settings;
use std::sync::{Arc, Mutex};
use tokio::sync::{mpsc, watch};

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Switch the light on: camera, microphone, conversation.
    Start,
    Stop,
    Mute(bool),
    Camera(bool),
    FlipCamera,
    SaveKey {
        key: String,
        remember: bool,
        start: bool,
    },
    ForgetKey,
    Change(Box<Settings>),
    ClearMarks,
    CloseNote,
    CloseNotice,
    ListDevices,
}

/// Facts that change rarely.
#[derive(Debug, Clone, Default)]
pub struct Info {
    pub settings: Settings,
    /// Last characters of the stored key and where it is kept.
    pub key: Option<(String, KeyHome)>,
    pub cameras: Vec<CameraInfo>,
    pub microphones: Vec<String>,
    pub speakers: Vec<String>,
    /// The picture should be shown mirrored.
    pub mirrored: bool,
}

pub struct Options {
    pub vault: Vault,
    pub endpoints: Endpoints,
    /// Show the camera as soon as the app opens. Nothing is sent before [`Command::Start`].
    pub preview: bool,
    #[cfg(not(target_arch = "wasm32"))]
    pub cameras: penlight_camera::Opener,
}

impl Options {
    pub fn system() -> Self {
        Self::with(Vault::system())
    }

    pub fn with(vault: Vault) -> Self {
        Self {
            vault,
            endpoints: Endpoints::default(),
            // A browser would ask for permission before the user has seen what this is.
            preview: cfg!(not(target_arch = "wasm32")),
            #[cfg(not(target_arch = "wasm32"))]
            cameras: penlight_camera::system_cameras(),
        }
    }
}

#[derive(Clone)]
pub struct Handle {
    commands: mpsc::Sender<Command>,
    state: watch::Receiver<AppState>,
    info: Arc<Mutex<Info>>,
    pub view: Viewfinder,
}

impl Handle {
    pub fn send(&self, c: Command) {
        if self.commands.try_send(c).is_err() {
            tracing::warn!("the engine is not taking commands");
        }
    }
    pub fn state(&self) -> AppState {
        self.state.borrow().clone()
    }
    pub fn info(&self) -> Info {
        self.info.lock().unwrap().clone()
    }
}

/// Starts the engine. `wake` is called whenever there is something new to show. On native targets
/// this must run inside a tokio runtime.
pub fn start(options: Options, wake: Arc<dyn Fn() + Send + Sync>) -> Handle {
    penlight_gemini::init();
    let (commands, orders) = mpsc::channel(64);
    let (publish, state) = watch::channel(AppState::default());
    let settings = options.vault.load_settings();
    let key = options.vault.load_key();
    let info = Info {
        key: key.as_ref().map(|(k, home)| (k.tail(), *home)),
        settings: settings.clone(),
        ..Info::default()
    };
    let info = Arc::new(Mutex::new(info));
    let view = Viewfinder::default();
    let engine =
        engine::Engine::new(options, settings, key.map(|k| k.0), info.clone(), view.clone(), publish, wake);
    penlight_rt::spawn(engine.run(orders));
    Handle { commands, state, info, view }
}
