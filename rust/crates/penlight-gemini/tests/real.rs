//! The real Gemini, looking at the example picture. Needs a key and uses a little of its daily
//! limit, so it only runs when asked for:
//!
//! `GEMINI_API_KEY=… cargo test -p penlight-gemini --test real -- --ignored --nocapture`
#![cfg(not(target_arch = "wasm32"))]

use penlight_core::marks::{parse_box, parse_marks};
use penlight_core::settings::LOCATE_MODEL;
use penlight_core::{ApiKey, Area, Picture, Settings, LIVE_MODEL};
use penlight_gemini::protocol::{text, tool_result, Reaction};
use penlight_gemini::{run, tools, Control, End, Endpoints, GeminiSocket, Helper, Inputs, Retry};
use penlight_gemini::{ServerEvent, SessionEvent, SetupOptions, Wanted};
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};

const PICTURE: &[u8] = include_bytes!("../../penlight-ui/assets/example.jpg");
const ASPECT: f32 = 1568.0 / 1044.0;
/// Where things really are, as `[ymin, xmin, ymax, xmax]`.
const WHEEL: [u32; 4] = [198, 457, 240, 564];
const PIPE_END: [u32; 4] = [612, 890, 682, 936];

fn key() -> ApiKey {
    penlight_gemini::init();
    std::env::var("GEMINI_API_KEY").ok().and_then(ApiKey::new).expect("GEMINI_API_KEY is not set")
}

/// How far a mark is off, as a part of the picture's height.
fn off(found: &Area, real: [u32; 4]) -> f32 {
    (found.center() - parse_box(&json!(real), ASPECT).unwrap().center()).length()
}

#[tokio::test]
#[ignore = "needs a key"]
async fn finds_the_exact_place() {
    let helper = Helper { key: key(), model: LOCATE_MODEL.into(), endpoints: Endpoints::default() };
    let thing = |id, thing: &str, near| Wanted { id, thing: thing.into(), near };
    let wanted = [
        // The guess is as far off as the live model's can be.
        thing(1, "white wheel on top of the brass valve", Some([330, 420])),
        thing(2, "black open end of the pipe on the right", None),
        thing(3, "yellow rubber duck", Some([500, 500])),
    ];
    let start = Instant::now();
    let found = helper.locate(PICTURE, &wanted).await.unwrap();
    println!("{} ms: {found:?}", start.elapsed().as_millis());
    let place = |id| found.iter().find(|f| f.0 == id).and_then(|f| parse_box(&f.1, ASPECT));
    assert!(off(&place(1).unwrap(), WHEEL) < 0.03);
    assert!(off(&place(2).unwrap(), PIPE_END) < 0.05);
    assert!(place(3).is_none(), "there is no duck");
}

#[tokio::test]
#[ignore = "needs a key"]
async fn answers_and_draws() {
    let (_sound, audio) = mpsc::channel(8);
    let (orders, control) = mpsc::channel(8);
    let picture = Picture { key: 1, at_ms: 0, aspect: ASPECT, jpeg: PICTURE.to_vec() };
    let (_camera, pictures) = watch::channel(Some(Arc::new(picture)));
    let (tx, mut events) = mpsc::channel(256);
    let settings = Settings { drawing: true, ..Settings::default() };
    let setup = SetupOptions {
        model: std::env::var("LIVE_MODEL").unwrap_or(LIVE_MODEL.into()),
        voice: settings.voice.clone(),
        instruction: tools::instruction(&settings),
        tools: tools::declarations(),
    };
    let dial = GeminiSocket::new(&Endpoints::default().live, key()).unwrap();
    let retry = Retry { attempts: 1, ..Retry::default() };
    tokio::spawn(run(dial, setup, retry, Inputs { audio, control, pictures }, tx));

    let (mut said, mut spoken_ms, mut nearest) = (String::new(), 0, f32::MAX);
    let start = Instant::now();
    loop {
        let e = tokio::time::timeout(Duration::from_secs(40), events.recv()).await;
        match e.expect("it went quiet").expect("it ended without a word") {
            SessionEvent::Live => {
                // The picture first, then the question about it.
                tokio::time::sleep(Duration::from_millis(1500)).await;
                let ask = "What is this? Draw a circle around the white wheel. Two sentences, please.";
                orders.send(Control::Send(text(ask))).await.unwrap();
            }
            SessionEvent::Server(ServerEvent::Said(t)) => said += &t,
            SessionEvent::Server(ServerEvent::Audio { pcm, rate }) => {
                spoken_ms += pcm.len() as u32 * 500 / rate;
            }
            SessionEvent::Server(ServerEvent::Tools(calls)) => {
                for c in calls {
                    println!("{} ms: {} {}", start.elapsed().as_millis(), c.name, c.args);
                    let marks = parse_marks(&c.args, ASPECT);
                    nearest = marks.iter().fold(nearest, |n, m| n.min(off(&m.area, WHEEL)));
                    let done = tool_result(&c, json!({ "result": "on screen" }), Reaction::Silent);
                    orders.send(Control::Send(done)).await.unwrap();
                }
            }
            SessionEvent::Server(ServerEvent::Interrupted) => panic!("nobody spoke, but it stopped"),
            SessionEvent::Server(ServerEvent::TurnDone) if spoken_ms > 0 => break,
            SessionEvent::Ended(End::Failed(e)) => panic!("{e}"),
            _ => {}
        }
    }
    println!("{} ms: spoke for {spoken_ms} ms: {said}", start.elapsed().as_millis());
    println!("without help, its circle is off by {nearest}");
    assert!(spoken_ms > 1500 && said.len() > 30);
    assert!(nearest < 0.5, "it drew nothing near the wheel");
    orders.send(Control::Close).await.unwrap();
}
