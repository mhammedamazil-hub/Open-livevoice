//! The models that help the live one, over plain HTTPS. One answers hard questions about a sharp
//! photo. The other, a quick one, finds the exact place of what the live model wants to mark.

use crate::{tools, Endpoints};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use penlight_core::{ApiKey, Error, Result};
use penlight_rt::timeout;
use serde_json::{json, Value};
use std::time::Duration;

const LOCATE_LIMIT: Duration = Duration::from_secs(8);
const THINK_LIMIT: Duration = Duration::from_secs(50);

const LOCATE: &str = "\
Find each listed thing in the picture. For each id give box_2d as [ymin, xmin, ymax, xmax], whole \
numbers from 0 to 1000, tight around the visible part of that one thing. near is a rough guess at its \
[y, x] and often well off: use it only to tell things apart that look alike. If the thing is not in \
the picture, set found to false. Do not guess.";

const THINK: &str = "\
You are the careful second opinion behind a spoken assistant that looks through a camera. Study the \
photo and work the question out properly before you answer.
- answer: what the assistant should say, two to five plain sentences. State what you are unsure about.
- written: only if seeing it helps (a calculation, values, a list of steps, a transcription). Plain text, \
one item per line, at most 90 words, no markdown. Otherwise an empty string.
- title: two to four words for the written part.
Use the language of the question.";

const THINK_MARKS: &str = "
- marks: up to four things worth pointing out on the photo, each with box_2d as [ymin, xmin, ymax, xmax] \
from 0 to 1000. Leave the list empty if pointing adds nothing.";

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Insight {
    pub answer: String,
    pub title: String,
    pub written: String,
    /// Raw marks, in the same form the live model uses.
    pub marks: Value,
}

/// Something to be found in a picture.
#[derive(Debug, Clone, PartialEq)]
pub struct Wanted {
    pub id: u32,
    pub thing: String,
    /// `[y, x]` from 0 to 1000, roughly.
    pub near: Option<[u32; 2]>,
}

#[derive(Clone)]
pub struct Helper {
    pub key: ApiKey,
    pub model: String,
    pub endpoints: Endpoints,
}

fn image(jpeg: &[u8]) -> Value {
    json!({ "inlineData": { "mimeType": "image/jpeg", "data": B64.encode(jpeg) } })
}

fn request_body(system: &str, parts: Vec<Value>, schema: Value, effort: Option<&str>) -> Value {
    let mut generation = json!({ "responseMimeType": "application/json", "responseSchema": schema });
    if let Some(level) = effort {
        generation["thinkingConfig"] = json!({ "thinkingLevel": level });
    }
    json!({
        "systemInstruction": { "parts": [{ "text": system }] },
        "contents": [{ "role": "user", "parts": parts }],
        "generationConfig": generation,
    })
}

/// The JSON the model wrote, without its thoughts or any code fence around it.
fn read_answer(body: &[u8]) -> Result<Value> {
    let bad = |m: &str| Error::Protocol(format!("second model: {m}"));
    let v: Value = serde_json::from_slice(body).map_err(|_| bad("unreadable reply"))?;
    let parts = v.pointer("/candidates/0/content/parts").and_then(Value::as_array);
    let text: String = parts
        .ok_or_else(|| bad("empty reply"))?
        .iter()
        .filter(|p| p.get("thought").and_then(Value::as_bool) != Some(true))
        .filter_map(|p| p.get("text").and_then(Value::as_str))
        .collect();
    let text = text.trim().trim_start_matches("```json").trim_start_matches("```");
    serde_json::from_str(text.trim_end_matches("```").trim()).map_err(|_| bad("reply is not JSON"))
}

fn why_refused(status: u16, body: &[u8]) -> Error {
    let message = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|v| v.pointer("/error/message")?.as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("HTTP {status}"));
    match status {
        400 if message.to_lowercase().contains("api key") => Error::Auth(message),
        400 => Error::Protocol(message),
        401 | 403 => Error::Auth(message),
        404 => Error::Model(message),
        429 => Error::Quota(message),
        _ => Error::Network(message),
    }
}

impl Helper {
    async fn ask(
        &self,
        system: &str,
        parts: Vec<Value>,
        schema: Value,
        effort: &str,
        limit: Duration,
    ) -> Result<Value> {
        let url = format!("{}/{}:generateContent", self.endpoints.rest, self.model);
        for effort in [Some(effort), None] {
            let body = request_body(system, parts.clone(), schema.clone(), effort).to_string();
            let request = ehttp::Request {
                headers: ehttp::Headers::new(&[
                    ("Content-Type", "application/json"),
                    ("x-goog-api-key", self.key.expose()),
                ]),
                ..ehttp::Request::post(&url, body.into_bytes())
            }
            .with_timeout(Some(limit));
            let reply = timeout(limit, ehttp::fetch_async(request))
                .await
                .ok_or_else(|| Error::Network("the second model took too long".into()))?
                .map_err(|e| Error::Network(self.key.redact(&e.to_string())))?;
            if reply.ok {
                return read_answer(&reply.bytes);
            }
            match why_refused(reply.status, &reply.bytes) {
                // Not every model knows this thinking setting. Try once without it.
                Error::Protocol(m) if effort.is_some() && m.to_lowercase().contains("think") => {}
                e => return Err(e),
            }
        }
        Err(Error::Protocol("second model: request refused".into()))
    }

    /// Exact boxes for things described in words: `(id, [ymin, xmin, ymax, xmax])`.
    pub async fn locate(&self, jpeg: &[u8], wanted: &[Wanted]) -> Result<Vec<(u32, Value)>> {
        let schema = json!({ "type": "ARRAY", "items": {
            "type": "OBJECT",
            "properties": {
                "id": { "type": "INTEGER" },
                "found": { "type": "BOOLEAN" },
                "box_2d": { "type": "ARRAY", "items": { "type": "INTEGER" } }
            },
            "required": ["id", "found"]
        }});
        let parts = vec![image(jpeg), json!({ "text": wish_list(wanted) })];
        let answer = self.ask(LOCATE, parts, schema, "minimal", LOCATE_LIMIT).await?;
        Ok(read_places(&answer))
    }

    /// A considered answer to one question, with marks when drawing is on.
    pub async fn think(&self, jpeg: Option<&[u8]>, question: &str, draw: bool) -> Result<Insight> {
        let mut fields = json!({
            "answer": { "type": "STRING" },
            "title": { "type": "STRING" },
            "written": { "type": "STRING" }
        });
        let mut system = THINK.to_owned();
        if draw && jpeg.is_some() {
            fields["marks"] = json!({ "type": "ARRAY", "items": tools::mark_schema() });
            system.push_str(THINK_MARKS);
        }
        let schema = json!({ "type": "OBJECT", "properties": fields, "required": ["answer"] });
        let mut parts: Vec<Value> = jpeg.map(image).into_iter().collect();
        parts.push(json!({ "text": question }));
        let v = self.ask(&system, parts, schema, "medium", THINK_LIMIT).await?;
        read_insight(&v)
    }
}

fn wish_list(wanted: &[Wanted]) -> String {
    let one = |w: &Wanted| match w.near {
        Some(near) => json!({ "id": w.id, "thing": w.thing, "near": near }),
        None => json!({ "id": w.id, "thing": w.thing }),
    };
    Value::from(wanted.iter().map(one).collect::<Vec<_>>()).to_string()
}

fn read_places(v: &Value) -> Vec<(u32, Value)> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter(|p| p.get("found").and_then(Value::as_bool) != Some(false))
        .filter_map(|p| {
            let id = p.get("id")?.as_u64()? as u32;
            Some((id, p.get("box_2d").filter(|b| b.as_array().is_some_and(|b| b.len() == 4))?.clone()))
        })
        .collect()
}

fn read_insight(v: &Value) -> Result<Insight> {
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").trim().to_owned();
    let answer = text("answer");
    if answer.is_empty() {
        return Err(Error::Protocol("second model: no answer".into()));
    }
    Ok(Insight {
        answer,
        title: text("title"),
        written: text("written"),
        marks: v.get("marks").cloned().unwrap_or(Value::Null),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(text: &str) -> Vec<u8> {
        json!({ "candidates": [{ "content": { "parts": [
            { "text": "let me see", "thought": true }, { "text": text }
        ]}}]})
        .to_string()
        .into_bytes()
    }

    #[test]
    fn request_has_picture_schema_and_effort() {
        let b = request_body("s", vec![image(&[1])], json!({ "type": "OBJECT" }), Some("low"));
        assert_eq!(b["contents"][0]["parts"][0]["inlineData"]["data"], "AQ==");
        assert_eq!(b["generationConfig"]["thinkingConfig"]["thinkingLevel"], "low");
        assert_eq!(b["generationConfig"]["responseMimeType"], "application/json");
        let plain = request_body("s", vec![], json!({}), None);
        assert!(plain["generationConfig"].get("thinkingConfig").is_none());
    }

    #[test]
    fn reads_answers_without_thoughts_or_fences() {
        let v = read_answer(&reply("```json\n{\"answer\":\" 42 \",\"written\":\"6 x 7\"}\n```")).unwrap();
        let i = read_insight(&v).unwrap();
        assert_eq!((i.answer.as_str(), i.written.as_str()), ("42", "6 x 7"));
        assert!(read_answer(b"{}").is_err());
        assert!(read_insight(&json!({ "answer": "" })).is_err());
    }

    #[test]
    fn asks_for_things_by_name_with_a_rough_place() {
        let w = |id, near| Wanted { id, thing: "left tap".into(), near };
        let text = wish_list(&[w(3, Some([200, 740])), w(4, None)]);
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v[0], json!({ "id": 3, "thing": "left tap", "near": [200, 740] }));
        assert_eq!(v[1], json!({ "id": 4, "thing": "left tap" }));
    }

    #[test]
    fn keeps_only_places_that_were_found() {
        let v = json!([
            { "id": 1, "found": true, "box_2d": [1, 2, 3, 4] },
            { "id": 2, "found": false, "box_2d": [1, 2, 3, 4] },
            { "id": 3, "found": true, "box_2d": [1, 2] },
            { "found": true }
        ]);
        assert_eq!(read_places(&v), vec![(1, json!([1, 2, 3, 4]))]);
    }

    #[test]
    fn refusals() {
        let body = json!({ "error": { "message": "Quota exceeded" } }).to_string();
        assert!(matches!(why_refused(429, body.as_bytes()), Error::Quota(m) if m == "Quota exceeded"));
        assert!(matches!(why_refused(404, b""), Error::Model(_)));
        let key = json!({ "error": { "message": "API key not valid." } }).to_string();
        assert!(matches!(why_refused(400, key.as_bytes()), Error::Auth(_)));
    }
}
