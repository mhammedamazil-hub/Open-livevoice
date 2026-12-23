# How Penlight works

```
 camera ──► screen (every picture)
   │  └───► tracker (small grey copy, while drawing is on)
   └──────► Gemini Live (one JPEG a second)          ┌─► second model (sharp photo, on request)
 microphone ─► 16 kHz, 40 ms pieces ─► Gemini Live ──┤
 speaker ◄── 24 kHz voice ◄────────────┘             └─► drawing ─► tracker ─► ink on the picture
```

One task (`penlight-app/src/engine.rs`) owns all state. The screen sends it commands and reads
snapshots. Queues are short and drop when full, so a slow network costs a piece of sound or a picture,
never memory. Pictures use a single slot: an old one is never sent after a newer one exists.

## Drawing on a moving object

This is the hard part. The model answers about a picture it saw a second or two ago, and the camera has
moved since.

1. **Follow the picture.** About 140 corners are followed from frame to frame on a 320-pixel grey copy
   (pyramidal Lucas-Kanade). Each is followed forwards and back again, and dropped if it does not return
   to where it started.
2. **Remember what was sent.** Every picture sent to Gemini is stored with the position of each corner at
   that moment.
3. **Place the mark in its own picture.** The drawing call gives positions from 0 to 1000 in the picture
   the model was looking at. The corners around that spot, then and now, give the shift, turn and zoom
   that carry the mark to the present (RANSAC, so a hand passing by does not drag it along).
4. **Survive leaving the view.** Without its corners, a mark rides on the camera's overall motion. When
   the object should be back in view, a small copy of its original appearance is searched for, and the
   mark snaps back onto it.

The picture on screen and its marks always belong to the same frame, so ink does not lag behind.

The live model sees small pictures and points roughly. With the second model on, the mark appears at once
where the live model put it. Then the second model is asked for the exact box in that same picture, and
the mark glides there.

## Tools the live model can call

| Tool | What the app does |
|---|---|
| `draw_on_picture` | Shows the marks and answers silently, so the voice does not pause |
| `clear_drawing` | Removes them |
| `think_it_through` | Takes a sharp photo, asks the second model, shows its working, hands the answer back to be spoken |

The tools are always declared. If a switch is off, the app answers the call with "switched off", and
flipping a switch during a conversation tells the model. That avoids reconnecting.

## When things go wrong

* **Dropped connection:** reconnects with the last resumption handle, waiting 0.4 s, 0.8 s and so on, six times.
* **Server moving on (`goAway`):** reconnects at once and keeps the conversation.
* **No access to `gemini-live-1`:** tries `gemini-4-live` once and says so.
* **No microphone or speaker:** the conversation continues with subtitles, and a message says what is missing.
* **Second model fails:** the live model is told, and answers by itself.

## Where the look comes from

A real penlight: a barrel of white enamel, one slide switch, and the row of dots that doctors' penlights
have printed on them. All controls are printed on that barrel. While the light is off, the picture is dim
with one bright pool in it. Switching on opens the pool.

The logo, the icons and the AI's marks are all made by the same round-ended stroke
(`penlight-ui/src/ink.rs`). The bowl of the `p` is a circle drawn around something in one sweep. To
export the logo files again: `cargo run -p penlight-ui --example logo`.
