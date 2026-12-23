#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn main() -> eframe::Result<()> {
    use tracing_subscriber::EnvFilter;
    // On iOS, winit warns with every frame about questions that iOS has no answer to.
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn,winit=error"));
    tracing_subscriber::fmt().with_env_filter(filter).init();
    penlight_ui::run(penlight_app::Options::system())
}

#[cfg(any(target_arch = "wasm32", target_os = "android"))]
fn main() {}
