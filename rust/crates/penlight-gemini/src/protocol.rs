//! Messages of the Live API (`BidiGenerateContent`), JSON over WebSocket.
//! Reference: <https://ai.google.dev/api/live>

use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use penlight_core::{Error, Result, MIC_RATE};
use serde::Deserialize;
use serde_json::{json, Value};

/// Everything the first message of a session says.
#[derive(Debug, Clone, PartialEq)]
pub struct SetupOptions {
    pub model: String,
    pub voice: Option<String>,
    pub instruction: String,
    pub tools: Value,
}

impl SetupOptions {
    /// `resume` is the last handle the server gave us, to pick a dropped conversation up again.
    pub fn message(&self, resume: Option<&str>) -> String {
        let mut generation = json!({ "responseModalities": ["AUDIO"] });
        if let Some(v) = &self.voice {
            generation["speechConfig"] =
                json!({ "voiceConfig": { "prebuiltVoiceConfig": { "voiceName": v } } });
        }
        let resumption = resume.map_or(json!({}), |h| json!({ "handle": h }));
        json!({ "setup": {
            "model": format!("models/{}", self.model.trim_start_matches("models/")),
            "generationConfig": generation,
            "systemInstruction": { "parts": [{ "text": self.instruction }] },
            "tools": self.tools,
            "realtimeInputConfig": {
                "activityHandling": "START_OF_ACTIVITY_INTERRUPTS",
                // A cough, a door or a voice in the next room should not stop it in mid-sentence.
                "automaticActivityDetection": { "startOfSpeechSensitivity": "START_SENSITIVITY_LOW" },
            },
            // Without compression a session with video ends after two minutes.
            "contextWindowCompression": { "slidingWindow": {} },
            "sessionResumption": resumption,
            "inputAudioTranscription": {},
            "outputAudioTranscription": {},
        }})
        .to_string()
    }
}

pub fn audio(pcm: &[u8]) -> String {
    let data = B64.encode(pcm);
    format!(r#"{{"realtimeInput":{{"audio":{{"data":"{data}","mimeType":"audio/pcm;rate={MIC_RATE}"}}}}}}"#)
}

pub fn picture(jpeg: &[u8]) -> String {
    let data = B64.encode(jpeg);
    format!(r#"{{"realtimeInput":{{"video":{{"data":"{data}","mimeType":"image/jpeg"}}}}}}"#)
}

pub fn audio_paused() -> String {
    json!({ "realtimeInput": { "audioStreamEnd": true } }).to_string()
}

pub fn text(t: &str) -> String {
    json!({ "realtimeInput": { "text": t } }).to_string()
}

/// How the model should react to a tool result that arrives while it may be talking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reaction {
    /// Take note, say nothing.
    Silent,
    /// Talk about it at the next pause.
    WhenIdle,
}

pub fn tool_result(call: &ToolCall, response: Value, reaction: Reaction) -> String {
    json!({ "toolResponse": { "functionResponses": [{
        "id": call.id,
        "name": call.name,
        "response": response,
        "scheduling": match reaction { Reaction::Silent => "SILENT", Reaction::WhenIdle => "WHEN_IDLE" },
    }]}})
    .to_string()
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct ToolCall {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub args: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ServerEvent {
    Ready,
    /// 16-bit little-endian mono PCM.
    Audio {
        pcm: Vec<u8>,
        rate: u32,
    },
    Heard(String),
    Said(String),
    Interrupted,
    /// Nothing more will come in this answer. Most of it has yet to be heard.
    AllSaid,
    TurnDone,
    Tools(Vec<ToolCall>),
    /// The server is about to hang up; reconnect with the latest handle.
    Leaving,
    Handle(String),
}

fn rate_of(mime: &str) -> u32 {
    mime.split(';').find_map(|p| p.trim().strip_prefix("rate=")?.parse().ok()).unwrap_or(24_000)
}

/// Reads one server message. Unknown fields are ignored: Google adds new ones often.
pub fn read(message: &str) -> Result<Vec<ServerEvent>> {
    let bad = |e: String| Error::Protocol(format!("unreadable message ({e})"));
    let m: Value = serde_json::from_str(message).map_err(|e| bad(e.to_string()))?;
    let mut out = vec![];
    if m.get("setupComplete").is_some() {
        out.push(ServerEvent::Ready);
    }
    if let Some(c) = m.get("serverContent") {
        let flag = |k: &str| c.get(k).and_then(Value::as_bool) == Some(true);
        let words =
            |k: &str| c.pointer(&format!("/{k}/text")).and_then(Value::as_str).filter(|t| !t.is_empty());
        if flag("interrupted") {
            out.push(ServerEvent::Interrupted);
        }
        for part in c.pointer("/modelTurn/parts").and_then(Value::as_array).into_iter().flatten() {
            let mime = part.pointer("/inlineData/mimeType").and_then(Value::as_str).unwrap_or("");
            if let (true, Some(data)) =
                (mime.starts_with("audio/"), part.pointer("/inlineData/data").and_then(Value::as_str))
            {
                let pcm = B64.decode(data).map_err(|e| bad(e.to_string()))?;
                out.push(ServerEvent::Audio { pcm, rate: rate_of(mime) });
            }
        }
        if let Some(t) = words("inputTranscription") {
            out.push(ServerEvent::Heard(t.to_owned()));
        }
        if let Some(t) = words("outputTranscription") {
            out.push(ServerEvent::Said(t.to_owned()));
        }
        if flag("generationComplete") {
            out.push(ServerEvent::AllSaid);
        }
        if flag("turnComplete") {
            out.push(ServerEvent::TurnDone);
        }
    }
    if let Some(calls) = m.pointer("/toolCall/functionCalls").and_then(Value::as_array) {
        let calls: Vec<ToolCall> =
            calls.iter().filter_map(|c| serde_json::from_value(c.clone()).ok()).collect();
        if !calls.is_empty() {
            out.push(ServerEvent::Tools(calls));
        }
    }
    if let Some(h) = m.pointer("/sessionResumptionUpdate/newHandle").and_then(Value::as_str) {
        // An empty handle means "not resumable right now": keep the previous one.
        if !h.is_empty() {
            out.push(ServerEvent::Handle(h.to_owned()));
        }
    }
    if m.get("goAway").is_some() {
        out.push(ServerEvent::Leaving);
    }
    Ok(out)
}

/// Turns the server's reason for hanging up into something the app can act on.
pub fn why_closed(code: u16, reason: &str) -> Error {
    let r = reason.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|w| r.contains(w));
    let reason = reason.to_owned();
    // Seen on the live endpoint: a bad key closes with 1007 "API key not valid. …".
    if says(&["api key", "api_key", "unauthenticated", "credential"]) {
        Error::Auth(reason)
    } else if says(&["quota", "exhausted", "rate limit"]) {
        Error::Quota(reason)
    } else if says(&["billing", "paid tier", "free tier"])
        || (r.contains("model")
            && says(&["not found", "not supported", "not available", "unavailable", "access", "exist"]))
    {
        Error::Model(reason)
    } else {
        match code {
            1007 => Error::Protocol(reason),
            1008 if !r.contains("abort") => Error::Auth(reason),
            _ => Error::Closed(format!("{code} {reason}").trim().to_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setup_carries_everything_once() {
        let o = SetupOptions {
            model: "gemini-live-1".into(),
            voice: Some("Kore".into()),
            instruction: "Be kind.".into(),
            tools: json!([{ "functionDeclarations": [] }]),
        };
        let v: Value = serde_json::from_str(&o.message(Some("h-1"))).unwrap();
        let s = &v["setup"];
        assert_eq!(s["model"], "models/gemini-live-1");
        assert_eq!(s["generationConfig"]["responseModalities"], json!(["AUDIO"]));
        assert_eq!(
            s["generationConfig"]["speechConfig"]["voiceConfig"]["prebuiltVoiceConfig"]["voiceName"],
            "Kore"
        );
        assert_eq!(s["sessionResumption"]["handle"], "h-1");
        assert!(s["contextWindowCompression"]["slidingWindow"].is_object());
        assert!(s["tools"].is_array());
        let hearing = &s["realtimeInputConfig"]["automaticActivityDetection"];
        assert_eq!(hearing["startOfSpeechSensitivity"], "START_SENSITIVITY_LOW");
        let fresh: Value = serde_json::from_str(&o.message(None)).unwrap();
        assert_eq!(fresh["setup"]["sessionResumption"], json!({}));
    }

    #[test]
    fn media_messages() {
        let v: Value = serde_json::from_str(&audio(&[1, 2, 3, 4])).unwrap();
        assert_eq!(
            v,
            json!({"realtimeInput": {"audio": {"data": "AQIDBA==", "mimeType": "audio/pcm;rate=16000"}}})
        );
        let v: Value = serde_json::from_str(&picture(&[0xff, 0xd8])).unwrap();
        assert_eq!(v["realtimeInput"]["video"], json!({"data": "/9g=", "mimeType": "image/jpeg"}));
    }

    #[test]
    fn scheduling_sits_beside_the_response() {
        let call = ToolCall { id: "c1".into(), name: "draw_on_picture".into(), args: Value::Null };
        let v: Value =
            serde_json::from_str(&tool_result(&call, json!({"result": "ok"}), Reaction::Silent)).unwrap();
        let r = &v["toolResponse"]["functionResponses"][0];
        assert_eq!((&r["id"], &r["scheduling"]), (&json!("c1"), &json!("SILENT")));
        assert!(r["response"].get("scheduling").is_none());
    }

    #[test]
    fn reads_a_mixed_message_in_order() {
        let m = r#"{"serverContent":{"interrupted":true,"modelTurn":{"parts":[
            {"text":"skip"},{"inlineData":{"mimeType":"audio/pcm;rate=24000","data":"AQID"}}]},
            "inputTranscription":{"text":"hi"},"outputTranscription":{"text":"hello"},
            "generationComplete":true,"turnComplete":true},"goAway":{"timeLeft":"30s"},"brandNew":1}"#;
        assert_eq!(
            read(m).unwrap(),
            vec![
                ServerEvent::Interrupted,
                ServerEvent::Audio { pcm: vec![1, 2, 3], rate: 24_000 },
                ServerEvent::Heard("hi".into()),
                ServerEvent::Said("hello".into()),
                ServerEvent::AllSaid,
                ServerEvent::TurnDone,
                ServerEvent::Leaving,
            ]
        );
    }

    #[test]
    fn reads_tool_calls_and_handles() {
        let m = r#"{"toolCall":{"functionCalls":[{"id":"7","name":"clear_drawing"},{"bad":1}]},
                    "sessionResumptionUpdate":{"newHandle":"","resumable":false}}"#;
        let e = read(m).unwrap();
        assert_eq!(e.len(), 1);
        let ServerEvent::Tools(calls) = &e[0] else { panic!("{e:?}") };
        assert_eq!((calls.len(), calls[0].name.as_str()), (1, "clear_drawing"));
        let m = r#"{"sessionResumptionUpdate":{"newHandle":"abc","resumable":true}}"#;
        assert_eq!(read(m).unwrap(), vec![ServerEvent::Handle("abc".into())]);
        assert!(read("nonsense").is_err());
    }

    #[test]
    fn reasons_for_hanging_up() {
        use Error::*;
        let bad_key = why_closed(1007, "API key not valid. Please pass a valid API key.");
        assert!(matches!(bad_key, Auth(_)));
        assert!(matches!(why_closed(1011, "You exceeded your current quota"), Quota(_)));
        assert!(matches!(why_closed(1008, "models/x is not found for API version v1beta"), Model(_)));
        assert!(matches!(why_closed(1007, "Invalid JSON payload"), Protocol(_)));
        assert!(why_closed(1006, "").is_retryable());
        assert!(why_closed(1011, "Internal error").is_retryable());
    }
}
