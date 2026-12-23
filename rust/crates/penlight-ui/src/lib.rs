//! Penlight's screen.
//!
//! The camera picture fills it. Everything the user touches sits on one white barrel at the
//! bottom, and what the AI draws is painted straight onto the picture.

mod app;
mod ink;
mod kit;
pub mod logo;
mod marks;
mod settings;
mod video;
#[cfg(target_os = "ios")]
mod video_metal;

pub use app::PenlightApp;

/// Runs the app in a window, or on the whole screen of an iPhone.
#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub fn run(options: penlight_app::Options) -> eframe::Result<()> {
    use eframe::egui;
    let icon = egui::IconData { rgba: logo::icon_pixels(128), width: 128, height: 128 };
    let window = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Penlight")
            .with_app_id("app.penlight")
            .with_icon(icon)
            .with_inner_size([1120.0, 720.0])
            .with_min_inner_size([320.0, 480.0]),
        #[cfg(target_os = "ios")]
        wgpu_options: metal(),
        ..Default::default()
    };
    eframe::run_native("Penlight", window, Box::new(|cc| Ok(Box::new(PenlightApp::new(cc, options)))))
}

/// Asks for no more than the graphics chip offers. The fixed wishes of the toolkit are too much for some
/// iPhones and for the simulator, and then the app would close at the start.
#[cfg(target_os = "ios")]
fn metal() -> eframe::WgpuConfiguration {
    let mut config = eframe::NativeOptions::default().wgpu_options;
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut config.wgpu_setup {
        let usual = setup.device_descriptor.clone();
        setup.device_descriptor = std::sync::Arc::new(move |adapter| {
            let mut wish = usual(adapter);
            wish.required_limits = wish.required_limits.or_worse_values_from(&adapter.limits());
            wish
        });
    }
    config
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    use penlight_app::{Options, Vault};
    let level = log::LevelFilter::Info;
    android_logger::init_once(android_logger::Config::default().with_max_level(level));
    penlight_mobile::start(&app);
    let vault = Vault::at(app.internal_data_path(), true);
    let window = eframe::NativeOptions { android_app: Some(app), ..Default::default() };
    let made = eframe::run_native(
        "Penlight",
        window,
        Box::new(|cc| Ok(Box::new(PenlightApp::new(cc, Options::with(vault))))),
    );
    if let Err(e) = made {
        log::error!("{e}");
    }
    // A second start in the same process is not possible with this event loop.
    std::process::exit(0);
}

/// Runs the app on a canvas of a web page.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub async fn start(canvas: web_sys::HtmlCanvasElement) -> Result<(), wasm_bindgen::JsValue> {
    let options = web_options();
    eframe::WebRunner::new()
        .start(
            canvas,
            eframe::WebOptions::default(),
            Box::new(|cc| Ok(Box::new(PenlightApp::new(cc, options)))),
        )
        .await
}

/// On this machine only, the test bench may stand in for Gemini: `?live=ws://…&rest=http://…`.
/// Any other address is ignored, so that a link can never send someone's key elsewhere.
#[cfg(target_arch = "wasm32")]
fn web_options() -> penlight_app::Options {
    let mut options = penlight_app::Options::system();
    let query = web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default();
    for part in query.trim_start_matches('?').split('&') {
        match part.split_once('=') {
            Some(("live", v)) if v.starts_with("ws://127.0.0.1:") => options.endpoints.live = v.into(),
            Some(("rest", v)) if v.starts_with("http://127.0.0.1:") => options.endpoints.rest = v.into(),
            _ => {}
        }
    }
    options
}
