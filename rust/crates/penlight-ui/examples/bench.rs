//! A test bench, not part of the app. It stands in for Gemini with a scripted conversation and,
//! on the desktop, plays a folder of JPEG pictures as the camera. Everything in between is the
//! real thing: sockets, engine, tracker and screen.
//!
//! ```text
//! cargo run -p penlight-ui --example bench -- script.json frames/      # opens the app
//! cargo run -p penlight-ui --example bench -- script.json serve 9100   # only the stand-in
//! ```
//! A script is `{"settings": {…}, "steps": [{"after": ms, "send": {…}}], "answers": [{…}]}`:
//! `steps` go over the live connection after the first picture, `answers` over HTTP in turn.

#[cfg(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))]
fn main() {}

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
fn main() -> eframe::Result<()> {
    use penlight_app::{Endpoints, Options, Vault};
    let args: Vec<String> = std::env::args().skip(1).collect();
    let script = std::fs::read_to_string(&args[0]).expect("a script file");
    let script: serde_json::Value = serde_json::from_str(&script).expect("valid JSON");
    let serve = args[1] == "serve";
    let port: u16 = if serve { args[2].parse().expect("a port") } else { 9100 };
    let server = std::thread::spawn({
        let script = script.clone();
        move || stand_in::run(port, script)
    });
    if serve {
        server.join().expect("runs until stopped");
        return Ok(());
    }
    let vault = Vault::at(Some(std::env::temp_dir().join("penlight-bench")), false);
    let settings = script.get("settings").cloned().unwrap_or(serde_json::json!({}));
    vault.save_settings(&serde_json::from_value(settings).expect("settings")).expect("a writable folder");
    if script.get("key").is_some() {
        vault.save_key(&penlight_core::ApiKey::new("bench-key-1234").expect("a key"), false);
    }
    let endpoints = Endpoints {
        live: format!("ws://127.0.0.1:{port}/live"),
        rest: format!("http://127.0.0.1:{port}/models"),
    };
    penlight_ui::run(Options {
        endpoints,
        cameras: film::opener(args[1].clone().into()),
        ..Options::with(vault)
    })
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
mod film {
    use penlight_camera::pixels::{Format, Raw};
    use penlight_camera::{Opener, Source};
    use penlight_core::{Device, Error, Result};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    /// Plays forwards and backwards at 25 pictures a second.
    struct Film {
        files: Vec<PathBuf>,
        start: Instant,
        shown: usize,
    }

    impl Source for Film {
        fn next(&mut self) -> Result<Raw> {
            self.shown += 1;
            let due = self.start + Duration::from_millis(40) * self.shown as u32;
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
            let n = self.files.len();
            let i = self.shown % (2 * n - 2);
            let file = &self.files[if i < n { i } else { 2 * n - 2 - i }];
            let data = std::fs::read(file).map_err(|e| Error::Hardware(Device::Camera, e.to_string()))?;
            Ok(Raw { w: 1, h: 1, format: Format::Mjpeg, data })
        }
    }

    pub fn opener(folder: PathBuf) -> Opener {
        Arc::new(move |_| {
            let mut files: Vec<PathBuf> = std::fs::read_dir(&folder)
                .map_err(|_| Error::Missing(Device::Camera))?
                .filter_map(|f| Some(f.ok()?.path()))
                .collect();
            files.sort();
            if files.len() < 2 {
                return Err(Error::Missing(Device::Camera));
            }
            Ok(Box::new(Film { files, start: Instant::now(), shown: 0 }))
        })
    }
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
mod stand_in {
    use futures_util::{SinkExt, StreamExt};
    use serde_json::{json, Value};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio_tungstenite::{accept_async, tungstenite::Message};

    pub fn run(port: u16, script: Value) {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
        rt.block_on(async move {
            let l = TcpListener::bind(("127.0.0.1", port)).await.expect("a free port");
            let script = Arc::new(script);
            let answered = Arc::new(AtomicUsize::new(0));
            while let Ok((s, _)) = l.accept().await {
                let (script, answered) = (script.clone(), answered.clone());
                tokio::spawn(async move {
                    let mut start = [0; 6];
                    let _ = s.peek(&mut start).await;
                    if &start[..5] == b"GET /" {
                        talk(s, &script).await;
                    } else {
                        answer(s, &script, &answered).await;
                    }
                });
            }
        });
    }

    async fn talk(s: TcpStream, script: &Value) {
        let Ok(mut ws) = accept_async(s).await else { return };
        let mut seen = false;
        let mut ready = false;
        while let Some(Ok(m)) = ws.next().await {
            let Message::Text(t) = m else { continue };
            if !ready && t.contains("\"setup\"") {
                ready = true;
                let _ =
                    ws.send(Message::binary(json!({ "setupComplete": {} }).to_string().into_bytes())).await;
            }
            if let Ok(v) = serde_json::from_str::<Value>(t.as_str()) {
                if let Some(r) = v.get("toolResponse") {
                    println!("app answered: {r}");
                }
                seen |= v.pointer("/realtimeInput/video").is_some();
            }
            if seen {
                break;
            }
        }
        println!("first picture arrived");
        let (mut tx, mut rx) = ws.split();
        let reader = tokio::spawn(async move {
            let (mut pictures, mut sound) = (0, 0);
            while let Some(Ok(m)) = rx.next().await {
                let Message::Text(t) = m else { continue };
                if t.contains("toolResponse") {
                    println!("app answered: {}", &t.as_str()[..t.len().min(400)]);
                } else if t.contains("image/jpeg") {
                    pictures += 1;
                } else if t.contains("audio/pcm") {
                    sound += 1;
                } else {
                    println!("app said: {}", &t.as_str()[..t.len().min(300)]);
                }
            }
            println!("conversation over: {pictures} more pictures, {sound} pieces of sound");
        });
        for step in script["steps"].as_array().into_iter().flatten() {
            tokio::time::sleep(Duration::from_millis(step["after"].as_u64().unwrap_or(0))).await;
            if tx.send(Message::binary(step["send"].to_string().into_bytes())).await.is_err() {
                break;
            }
        }
        let _ = reader.await;
    }

    async fn answer(mut s: TcpStream, script: &Value, n: &AtomicUsize) {
        let (mut got, mut block) = (vec![], vec![0; 65536]);
        loop {
            let Ok(k) = s.read(&mut block).await else { return };
            got.extend_from_slice(&block[..k]);
            let text = String::from_utf8_lossy(&got);
            let done = text
                .split_once("\r\n\r\n")
                .is_some_and(|(h, b)| h.starts_with("OPTIONS") || serde_json::from_str::<Value>(b).is_ok());
            if done || k == 0 {
                break;
            }
        }
        let mut body = String::new();
        if got.starts_with(b"POST") {
            let i = n.fetch_add(1, Ordering::SeqCst);
            let a = &script["answers"][i];
            println!("second model asked ({} kB), answering {a}", got.len() / 1000);
            tokio::time::sleep(Duration::from_millis(script["pause"].as_u64().unwrap_or(600))).await;
            body = json!({ "candidates": [{ "content": { "parts": [{ "text": a.to_string() }] } }] })
                .to_string();
        }
        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nAccess-Control-Allow-Origin: *\r\n\
             Access-Control-Allow-Headers: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = s.write_all((head + &body).as_bytes()).await;
    }
}
