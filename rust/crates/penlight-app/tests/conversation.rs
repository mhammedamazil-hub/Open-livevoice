//! The whole engine against a scripted stand-in for Gemini: a real WebSocket and a real HTTP
//! request, a made-up camera, and no sound card needed.
#![cfg(not(target_arch = "wasm32"))]

use futures_util::{SinkExt, StreamExt};
use penlight_app::{start, AppState, Command, Endpoints, Handle, Options, Vault};
use penlight_camera::pixels::{Format, Raw};
use penlight_camera::{Opener, Source};
use penlight_core::{Lens, Link, Result, Settings};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::protocol::{frame::coding::CloseCode, CloseFrame};
use tokio_tungstenite::{accept_async, tungstenite::Message, WebSocketStream};

/// A picture with enough texture to follow, 25 times a second.
struct Pattern(u32);
impl Source for Pattern {
    fn next(&mut self) -> Result<Raw> {
        std::thread::sleep(Duration::from_millis(40));
        self.0 += 1;
        let (w, h) = (640u32, 360u32);
        let data = (0..w * h)
            .map(|i| {
                let (x, y) = (i % w / 12, i / w / 12);
                ((x * 7919 + y * 104_729 + x * y * 31) % 200 + 20) as u8
            })
            .collect();
        Ok(Raw { w, h, format: Format::Gray, data })
    }
}

async fn listener() -> (TcpListener, String) {
    let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = l.local_addr().unwrap().to_string();
    (l, address)
}

fn app(live: &str, rest: &str, settings: Settings) -> Handle {
    // Windows allows no colon in a file name.
    let name = format!("penlight-it-{}-{}", std::process::id(), live.replace(':', "-"));
    let folder = std::env::temp_dir().join(name);
    let vault = Vault::at(Some(folder), false);
    vault.save_settings(&settings).unwrap();
    let cameras: Opener = Arc::new(|_| Ok(Box::new(Pattern(0)) as Box<dyn Source>));
    let endpoints = Endpoints { live: format!("ws://{live}/live"), rest: format!("http://{rest}/models") };
    let options = Options { endpoints, preview: false, cameras, ..Options::with(vault) };
    start(options, Arc::new(|| {}))
}

async fn until(h: &Handle, what: &str, test: impl Fn(&AppState) -> bool) -> AppState {
    for _ in 0..400 {
        let s = h.state();
        if test(&s) {
            return s;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("never happened: {what}. Last state: {:?}", h.state());
}

type Ws = WebSocketStream<TcpStream>;

async fn say(ws: &mut Ws, v: Value) {
    // Gemini sends its JSON in binary frames.
    ws.send(Message::binary(v.to_string().into_bytes())).await.unwrap();
}

/// Reads until a message satisfies `pick`, skipping the steady stream of pictures and sound.
async fn wait_for(ws: &mut Ws, pick: impl Fn(&Value) -> bool) -> Value {
    loop {
        let m = tokio::time::timeout(Duration::from_secs(8), ws.next()).await;
        let m = m.expect("the app went quiet").unwrap().unwrap();
        if let Message::Text(t) = m {
            let v: Value = serde_json::from_str(t.as_str()).unwrap();
            if pick(&v) {
                return v;
            }
        }
    }
}

fn key(start: bool) -> Command {
    Command::SaveKey { key: " test-key ".into(), remember: false, start }
}

#[tokio::test(flavor = "multi_thread")]
async fn sees_draws_thinks_and_stops() {
    let (live, live_at) = listener().await;
    let (rest, rest_at) = listener().await;

    // The second model: first finds the exact place, then answers a question.
    let (asked, mut questions) = mpsc::unbounded_channel::<Value>();
    tokio::spawn(async move {
        let replies = [
            json!([{ "id": 1, "found": true, "box_2d": [400, 400, 600, 600] }]),
            json!({ "answer": "It is twelve.", "title": "The sum", "written": "3 x 4 = 12", "marks": [] }),
        ];
        for reply in replies {
            let (mut s, _) = rest.accept().await.unwrap();
            let mut got = vec![];
            let mut block = [0; 65536];
            let body = loop {
                let n = s.read(&mut block).await.unwrap();
                got.extend_from_slice(&block[..n]);
                let text = String::from_utf8_lossy(&got).to_string();
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    assert!(head.to_lowercase().contains("x-goog-api-key: test-key"));
                    if let Ok(v) = serde_json::from_str::<Value>(body) {
                        break v;
                    }
                }
            };
            asked.send(body).unwrap();
            let out = json!({ "candidates": [{ "content": { "parts": [{ "text": reply.to_string() }] } }] })
                .to_string();
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                out.len()
            );
            s.write_all((head + &out).as_bytes()).await.unwrap();
        }
    });

    let settings = Settings { drawing: true, helper: true, ..Settings::default() };
    let h = app(&live_at, &rest_at, settings);
    h.send(key(true));

    let (stream, _) = live.accept().await.unwrap();
    let mut ws = accept_async(stream).await.unwrap();
    let setup = wait_for(&mut ws, |v| v.get("setup").is_some()).await;
    assert_eq!(setup["setup"]["model"], "models/gemini-live-1");
    assert!(setup["setup"]["systemInstruction"]["parts"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Drawing is ON"));
    say(&mut ws, json!({ "setupComplete": {} })).await;
    until(&h, "live with camera", |s| s.link == Link::Live && s.lens == Lens::On).await;

    // It sees: a JPEG arrives without anyone asking for it.
    let v = wait_for(&mut ws, |v| v.pointer("/realtimeInput/video").is_some()).await;
    assert_eq!(v["realtimeInput"]["video"]["mimeType"], "image/jpeg");

    // It draws, and the second model puts the mark in its exact place.
    say(&mut ws, json!({ "toolCall": { "functionCalls": [{
        "id": "d1", "name": "draw_on_picture",
        "args": { "marks": [{ "kind": "circle", "box_2d": [100, 100, 200, 200], "target": "white wheel", "label": "This one" }] }
    }]}}))
    .await;
    let r = wait_for(&mut ws, |v| v.get("toolResponse").is_some()).await;
    let r = &r["toolResponse"]["functionResponses"][0];
    assert_eq!((&r["id"], &r["scheduling"]), (&json!("d1"), &json!("SILENT")));
    until(&h, "a mark on screen", |s| s.marks == 1).await;
    let q = questions.recv().await.unwrap();
    assert!(q.to_string().contains("white wheel"));
    let mut settled = false;
    for _ in 0..100 {
        if let Some(f) = h.view.latest() {
            let c = f.marks.first().map(|m| m.mark.area.center());
            settled = c.is_some_and(|c| (c.y - 0.5).abs() < 0.02 && (c.x - 0.5 * 16.0 / 9.0).abs() < 0.02);
        }
        if settled {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(settled, "the mark moved to where the second model found the wheel");

    // It hands over a hard question, shows the working and gets the answer to speak.
    say(
        &mut ws,
        json!({ "toolCall": { "functionCalls": [{
            "id": "t1", "name": "think_it_through", "args": { "question": "What is 3 x 4?" }
        }]}}),
    )
    .await;
    until(&h, "second model busy", |s| s.deep).await;
    assert!(questions.recv().await.unwrap().to_string().contains("What is 3 x 4?"));
    let r = wait_for(&mut ws, |v| v.get("toolResponse").is_some()).await;
    let r = &r["toolResponse"]["functionResponses"][0];
    assert_eq!(r["response"]["answer"], "It is twelve.");
    assert_eq!(r["scheduling"], "WHEN_IDLE");
    let s = until(&h, "the written note", |s| s.note.is_some() && !s.deep).await;
    assert_eq!(s.note.unwrap().body, "3 x 4 = 12");

    // It talks, with subtitles.
    say(&mut ws, json!({ "serverContent": { "outputTranscription": { "text": "It is twelve." } } })).await;
    until(&h, "a subtitle", |s| s.caption.as_ref().is_some_and(|c| c.text == "It is twelve.")).await;

    // Flipping the switch clears the picture and tells the model.
    let off = Settings { drawing: false, ..h.info().settings };
    h.send(Command::Change(Box::new(off)));
    let v = wait_for(&mut ws, |v| v.pointer("/realtimeInput/text").is_some()).await;
    assert!(v["realtimeInput"]["text"].as_str().unwrap().contains("Drawing is OFF"));
    until(&h, "marks gone", |s| s.marks == 0).await;

    h.send(Command::Stop);
    let s = until(&h, "off", |s| s.link == Link::Off).await;
    assert_eq!(s.lens, Lens::On, "the picture stays, but nothing is sent");
    // Machines without a sound card report the missing microphone, and nothing else.
    let fine = |n: &penlight_core::Notice| !n.error || n.text.contains("microphone");
    assert!(s.notice.as_ref().is_none_or(fine), "{:?}", s.notice);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_without_live_1_moves_on_to_live_4() {
    let (live, at) = listener().await;
    let h = app(&at, &at, Settings::default());
    h.send(key(true));
    let mut models = vec![];
    for refuse in [true, false] {
        let (stream, _) = live.accept().await.unwrap();
        let mut ws = accept_async(stream).await.unwrap();
        let setup = wait_for(&mut ws, |v| v.get("setup").is_some()).await;
        models.push(setup["setup"]["model"].as_str().unwrap().to_owned());
        if refuse {
            let reason = "models/gemini-live-1 is not found for API version v1beta";
            let frame = CloseFrame { code: CloseCode::Policy, reason: reason.into() };
            ws.close(Some(frame)).await.unwrap();
        } else {
            say(&mut ws, json!({ "setupComplete": {} })).await;
            let s = until(&h, "live", |s| s.link == Link::Live).await;
            assert!(s.notice.is_some());
        }
    }
    assert_eq!(models, ["models/gemini-live-1", "models/gemini-4-live"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_key_says_so_and_drawing_stays_off_until_asked() {
    let (live, at) = listener().await;
    let h = app(&at, &at, Settings::default());
    h.send(Command::Start);
    until(&h, "asks for a key", |s| s.notice.is_some()).await;
    h.send(key(true));

    let (stream, _) = live.accept().await.unwrap();
    let mut ws = accept_async(stream).await.unwrap();
    wait_for(&mut ws, |v| v.get("setup").is_some()).await;
    say(&mut ws, json!({ "setupComplete": {} })).await;
    say(
        &mut ws,
        json!({ "toolCall": { "functionCalls": [{ "id": "1", "name": "draw_on_picture",
        "args": { "marks": [{ "kind": "circle", "box_2d": [1, 1, 99, 99], "target": "x" }] } }] } }),
    )
    .await;
    let r = wait_for(&mut ws, |v| v.get("toolResponse").is_some()).await;
    assert!(r.to_string().contains("switched off"));
    assert_eq!(h.state().marks, 0);

    let reason = "API key not valid. Please pass a valid API key.";
    let frame = CloseFrame { code: CloseCode::Invalid, reason: reason.into() };
    ws.close(Some(frame)).await.unwrap();
    let s = until(&h, "off with a reason", |s| s.link == Link::Off).await;
    assert!(s.notice.unwrap().text.contains("didn't accept that API key"));
}
