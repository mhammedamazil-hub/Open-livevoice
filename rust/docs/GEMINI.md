# Gemini notes

Checked against Google's documentation on 23 December 2026. These details change often.

| | Live model | For exact places | Second model |
|---|---|---|---|
| Default | `gemini-live-1` | `gemini-3.5-flash-lite` | `gemini-4-hydrogen` |
| Used for | seeing, hearing, talking, calling tools | where a mark belongs | hard questions |
| When | always | when it draws | only if turned on |
| Connection | WebSocket, `BidiGenerateContent`, `v1beta` | HTTPS, `generateContent` | HTTPS, `generateContent` |
| Free tier | free of charge | free of charge | free of charge |

All can be changed in Settings. If a key has no access to `gemini-live-1`, the app moves to
`gemini-4-live`, which speaks the same protocol.

## Limits worth knowing

* `gemini-live-1` on the free tier: 5 requests and 65,000 tokens a minute, 5 sessions at once. Your own
  limits are at <https://aistudio.google.com/rate-limit>.
* The free tier allows only about 20 questions a day to the second model, and about 500 a day to the one for exact
  places. Google shows the real numbers only in AI Studio. When the limit for exact places is reached, marks go
  where the live model points, and the app does not ask again for five minutes.
* One picture a second is the most the Live API looks at.
* A session with video would end after two minutes. Context compression removes that limit and is always on.
* After 120 seconds without sound or pictures the server hangs up. That happens when you are muted and the
  camera is off. The app says so and switches off.
* On the free tier Google may use what you send to improve its products.

## Things learned from the live server

* A wrong key is reported as close code **1007**, "API key not valid". Going by the documentation alone you
  would expect 1008.
* It takes any sound for an interruption, including its own voice from the loudspeaker. The app has to keep that away.
* `scheduling` belongs next to `response` in a tool result. Inside it, it is ignored.

## Giving the app to other people

Everyone has to use their own key. A key built into a program or a web page can be read by anyone who has it.

For a version where people do not need a key, you need a small server that holds yours and hands out
short-lived tokens (`auth_tokens.create`). The app would then connect to `BidiGenerateContentConstrained`
with `access_token` instead of `key`. The places to change are `socket_native.rs` and `socket_web.rs`, and
`helper.rs` would have to go through your server. None of this is built.
