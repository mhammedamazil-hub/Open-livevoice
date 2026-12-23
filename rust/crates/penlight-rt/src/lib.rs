//! The few runtime services that differ between native targets (tokio) and the browser.

use futures_util::future::{select, Either};
use std::future::Future;
use std::pin::pin;
use std::sync::OnceLock;
use std::time::Duration;
pub use web_time::Instant;

/// `Send` on native targets, nothing in the browser, where everything lives on one thread.
#[cfg(not(target_arch = "wasm32"))]
pub trait MaybeSend: Send {}
#[cfg(not(target_arch = "wasm32"))]
impl<T: Send> MaybeSend for T {}
#[cfg(target_arch = "wasm32")]
pub trait MaybeSend {}
#[cfg(target_arch = "wasm32")]
impl<T> MaybeSend for T {}

/// Runs a task in the background.
pub fn spawn(task: impl Future<Output = ()> + MaybeSend + 'static) {
    #[cfg(not(target_arch = "wasm32"))]
    tokio::spawn(task);
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_futures::spawn_local(task);
}

pub async fn sleep(d: Duration) {
    #[cfg(not(target_arch = "wasm32"))]
    tokio::time::sleep(d).await;
    #[cfg(target_arch = "wasm32")]
    gloo_timers::future::TimeoutFuture::new(d.as_millis() as u32).await;
}

/// `None` when `limit` passes first.
pub async fn timeout<F: Future>(limit: Duration, task: F) -> Option<F::Output> {
    match select(pin!(task), pin!(sleep(limit))).await {
        Either::Left((v, _)) => Some(v),
        Either::Right(_) => None,
    }
}

/// Milliseconds since the app started. Shared by the engine, the tracker and the animations.
pub fn now_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

#[cfg(target_arch = "wasm32")]
pub mod media;
