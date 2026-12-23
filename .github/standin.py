# temporary: stands in for Gemini, speaks a long answer and draws one mark
import asyncio, base64, json, math, struct, threading, time
from http.server import BaseHTTPRequestHandler, HTTPServer
import websockets
T0 = time.time()
def log(*a):
    print("%.1f" % (time.time() - T0), *a, flush=True)
def voice(sec, rate=24000, pitch=190, loud=.5, x=0x12345678):
    out, Y, ph = [], [[0, 0] for _ in range(3)], 0.
    def rnd():
        nonlocal x
        x ^= (x << 13) & 0xffffffff; x ^= x >> 17; x ^= (x << 5) & 0xffffffff
        return x / 4294967295
    while len(out) < sec * rate:
        L, k = rate * (.09 + .2 * rnd()), rnd()
        f = [250 + 600 * rnd(), 900 + 1400 * rnd(), 2300 + 1200 * rnd()]
        M = [(2 * math.exp(-math.pi * b / rate) * math.cos(2 * math.pi * q / rate), -math.exp(-2 * math.pi * b / rate)) for q, b in zip(f, (80, 120, 180))]
        p, g = pitch * (.8 + .5 * rnd()), .4 + .6 * rnd()
        for i in range(int(L)):
            n, s = rnd() - .5, 0.
            if .15 <= k < .35: s = .12 * n
            elif k >= .35:
                ph += p * (1 + .1 * math.sin(6 * i / L)) / rate
                u = 1. if ph >= 1 else 0.; ph -= u; s = u + .02 * n
            v = 0
            for (a, b), y, q in zip(M, Y, (1, .6, .35)):
                y[0], y[1] = s + a * y[0] + b * y[1], y[0]; v += q * y[0]
            out.append(v * g * math.sqrt(math.sin(math.pi * i / L)))
    peak = max(abs(v) for v in out)
    return b"".join(struct.pack("<h", int(v * loud / peak * 32767)) for v in out)
VOICE = voice(14)
class Rest(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_POST(self):
        b = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        parts = b["contents"][0]["parts"]
        text = next(p["text"] for p in parts if "text" in p)
        size = [len(p["inlineData"]["data"]) * 3 // 4 for p in parts if "inlineData" in p]
        log("REST", self.path, text, "picture bytes", size)
        r = json.dumps([{"id": w["id"], "found": True, "box_2d": [420, 380, 580, 620]} for w in json.loads(text)])
        out = json.dumps({"candidates": [{"content": {"parts": [{"text": r}]}}]}).encode()
        self.send_response(200); self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(out))); self.end_headers(); self.wfile.write(out)
async def live(ws):
    log("connected"); s = json.loads(await ws.recv())["setup"]
    log("setup", s["model"], json.dumps(s["realtimeInputConfig"]), "drawing ON" if "Drawing is ON" in json.dumps(s) else "drawing off")
    say = lambda v: ws.send(json.dumps(v).encode())
    await say({"setupComplete": {}})
    n = {"pictures": 0, "sound": 0, "silent": 0}
    async def listen():
        async for m in ws:
            v = json.loads(m); r = v.get("realtimeInput", {})
            if "video" in r: n["pictures"] += 1
            elif "audio" in r: n["sound"] += 1; n["silent"] += not any(base64.b64decode(r["audio"]["data"]))
            else: log("got", m[:300])
        log("closed", n)
    task = asyncio.create_task(listen())
    while not n["pictures"]: await asyncio.sleep(.2)
    log("first picture"); await asyncio.sleep(3)
    words = "I see a table. On it there is a cup, a pen and an open book, and this long answer should be heard to its end.".split()
    for turn in range(2):
        await say({"serverContent": {"inputTranscription": {"text": "What is on the table?"}}})
        await say({"toolCall": {"functionCalls": [{"id": f"d{turn}", "name": "draw_on_picture", "args": {"marks": [{"kind": "circle", "box_2d": [100, 100, 200, 200], "target": "white cup", "label": "The cup"}]}}]}})
        log("speaks for", len(VOICE) / 48000, "s", dict(n))
        for i in range(0, len(VOICE), 9600):
            await say({"serverContent": {"modelTurn": {"parts": [{"inlineData": {"mimeType": "audio/pcm;rate=24000", "data": base64.b64encode(VOICE[i:i + 9600]).decode()}}]}}})
            w = words[i // 9600 * len(words) // (len(VOICE) // 9600 + 1):][:1] if i // 9600 < len(words) else []
            if w: await say({"serverContent": {"outputTranscription": {"text": words[i // 9600] + " "}}})
            await asyncio.sleep(.08)
        await say({"serverContent": {"generationComplete": True}})
        for _ in range(8): await asyncio.sleep(2); log("while it speaks", dict(n))
        await say({"serverContent": {"turnComplete": True}}); log("turn complete"); await asyncio.sleep(4)
    await task
async def main():
    threading.Thread(target=HTTPServer(("0.0.0.0", 9001), Rest).serve_forever, daemon=True).start()
    async with websockets.serve(live, "0.0.0.0", 9000, max_size=None): log("ready"); await asyncio.Future()
asyncio.run(main())
