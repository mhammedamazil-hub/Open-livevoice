import base64, json, math, struct, sys
def voice(sec, rate=24000):
    out = []
    for i in range(int(sec * rate)):
        t = i / rate
        a = max(0, math.sin(2 * math.pi * 2.6 * t)) * (0.6 + 0.4 * math.sin(2 * math.pi * 0.7 * t))
        s = sum(math.sin(2 * math.pi * 150 * k * t) / k for k in range(1, 8))
        out.append(int(9000 * a * s / 1.6))
    return base64.b64encode(struct.pack("<%dh" % len(out), *out)).decode()
VOICE = voice(9)
def heard(t, after): return {"after": after, "send": {"serverContent": {"inputTranscription": {"text": t}}}}
def tool(name, args, after): return {"after": after, "send": {"toolCall": {"functionCalls": [{"id": "1", "name": name, "args": args}]}}}
def said(t, after): return [
    {"after": after, "send": {"serverContent": {"modelTurn": {"parts": [{"inlineData": {"mimeType": "audio/pcm;rate=24000", "data": VOICE}}]}}}},
    {"after": 50, "send": {"serverContent": {"outputTranscription": {"text": t}}}},
    {"after": 50, "send": {"serverContent": {"generationComplete": True, "turnComplete": True}}}]
def marks(*m): return {"marks": [dict(kind=k, target=t, label=l, color=c, box_2d=b, **x) for k, t, l, c, b, x in m]}
def found(*b): return [[{"id": i + 1, "found": True, "box_2d": x} for i, x in enumerate(b)]] * 3
CUP, BOOK, PLANT, PEN = [227, 104, 485, 298], [318, 236, 900, 766], [138, 768, 454, 926], [482, 67, 770, 181]
def step(n, t, l, b): return ("step", t, l, "yellow", b, {"step": n})
S = {
 "steps": ([heard("I want to clear this desk. Where do I start?", 1500),
   tool("draw_on_picture", marks(step(1, "cup", "Cup first", CUP), step(2, "book", "Then the book", BOOK), step(3, "succulent", "Plant last", PLANT)), 2500)]
   + said("Start with the cup, so nothing spills.", 1500), found(CUP, BOOK, PLANT), {"drawing": True}),
 "pen": ([heard("Where did I put my pen?", 1500),
   tool("draw_on_picture", marks(("circle", "blue pen", "Your pen", "yellow", PEN, {})), 2500)]
   + said("Right there, just below your cup.", 1500), found(PEN), {"drawing": True}),
 "equation": ([heard("Can you solve this one with me?", 1500),
   tool("think_it_through", {"question": "Solve the equation in the notebook."}, 2000)]
   + said("Take away five on both sides first.", 2800),
   [{"answer": "x is 5.", "title": "3x + 5 = 20", "written": "Take away 5 on both sides:\n3x = 15\n\nDivide both sides by 3:\nx = 5\n\nCheck: 3 × 5 + 5 = 20",
     "marks": [{"kind": "circle", "target": "equation", "label": "x = 5", "color": "yellow", "box_2d": [354, 350, 555, 700]}]}], {"drawing": True, "helper": True}),
 "plant": ([heard("Does it look healthy to you?", 1500),
   tool("draw_on_picture", marks(("circle", "yellow leaf", "Cut this one", "yellow", [471, 102, 663, 400], {})), 2500)]
   + said("Yes, except for one old leaf.", 1500), found([471, 102, 663, 400]), {"drawing": True}),
}
for n, (steps, answers, settings) in S.items():
    json.dump({"key": True, "settings": settings, "steps": steps, "answers": answers, "pause": 500}, open(f"{sys.argv[1]}/{n}.json", "w"))
json.dump({"settings": {}, "steps": [], "answers": []}, open(f"{sys.argv[1]}/welcome.json", "w"))
