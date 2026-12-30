"""The first page of a new Grace (GRACE_FIRST says it is one)."""
import json, os, sys, time
import gt
from t4_help import chat
s = gt.send; ok = 0; bad = []
def check(name, cond, extra=""):
    global ok
    if cond: ok += 1; print("ok  ", name)
    else: bad.append(name); print("FAIL", name, extra)
def wait(f, secs=5):
    end = time.time() + secs
    while time.time() < end:
        if r := f(): return r
        time.sleep(.04)
    return f()
DATA = gt.ROOT / "appdata" / "Grace-dev"; W = gt.ROOT / "work"; ESC, ENTER, TAB, F1 = 27, 13, 9, 0x70
P = lambda: s(cmd="welcome"); K = lambda: s(cmd="keycard"); key = lambda vk, **m: s(cmd="key", vk=vk, **m); tabs = lambda: s(cmd="list")["tabs"]
page = lambda: wait(lambda: (x := P())["open"] and x.get("buttons") and x)
def click(x, y):
    for d in ("move", "down", "up"): s(cmd="mouse", do=d, x=x, y=y)
def press(name): click(*next(b for b in page()["buttons"] if b[0] == name)[1:3])
def saved(): return json.loads((DATA / "session.json").read_text(encoding="utf-8"))
def begin(new=True):
    if gt.hwnd(): gt.stop()
    if new:
        for f in ("session.json", "session.copy.json", "projects.json"): (DATA / f).unlink(missing_ok=True)
        for f in (gt.CLAUDE / "sessions").glob("*.json"): f.unlink()
        os.environ["GRACE_FIRST"] = "1"
    gt.start(1366, 768); os.environ.pop("GRACE_FIRST", None)

begin(); c = page(); t = tabs(); check("a new Grace starts with the first page, and nothing runs", c and len(t) == 1 and t[0]["title"] == "Welcome" and c["ready"], (c, t)); time.sleep(.3); gt.shot("w1_first")
check("no bring-in without open chats", [b[0] for b in c["buttons"]] == ["folder", "start", "keys"], c["buttons"])
key(TAB); key(TAB); check("Tab goes through the buttons", P()["sel"] == "start", P()["sel"]); key(TAB, shift=True); check("and back", P()["sel"] == "folder", P()["sel"])
key(F1); check("F1 works there", wait(lambda: K()["open"])); key(ESC); press("keys"); check("and the words next to it", K()["open"]); key(ESC)
for sc, w, h in ((1.0, 1366, 768), (1.5, 1366, 768), (1.0, 520, 420)):
    s(cmd="scale", to=sc); gt.size(w, h); s(cmd="welcome", chats=2); time.sleep(.3); c = page(); check(f"{w}x{h} at {sc}: the buttons are inside", all(0 < b[1] < w and 40 < b[2] < h for b in c["buttons"] if b[0] in ("folder", "bring")), c["buttons"]); gt.shot(f"w2_{w}_{sc}")
for sc in (1.0, 1.5, 2.0): s(cmd="scale", to=sc); gt.size(420, 260); s(cmd="frame"); check(f"420x260 at {sc}: nothing breaks", s(cmd="list")["ok"])
s(cmd="scale", to=1.0); gt.size(1366, 768); time.sleep(1.3); gt.stop(); check("it is not saved as a tab", saved()["tabs"] == [] and saved()["welcome"], saved())
begin(new=False); check("nothing chosen yet: it comes back", page() and len(tabs()) == 1, tabs())
s(cmd="open_dir", dir=str(W / "Harbor")); check("a folder: its chat opens, and the page is gone", wait(lambda: len(tabs()) == 1 and tabs()[0]["project"] == "Harbor") and not P()["open"], tabs())
s(cmd="welcome", open=True); check("next to other tabs", len(tabs()) == 2 and P()["open"], tabs()); time.sleep(1.3); gt.stop(); check("there it is not saved", len(saved()["tabs"]) == 1 and not saved()["welcome"], saved())

begin(); page(); press("start"); check("without a project: a chat, and the page is gone", wait(lambda: len(tabs()) == 1 and tabs()[0]["title"] != "Welcome") and not P()["open"], tabs())
one = chat(W / "notes", "Release notes"); s(cmd="split", tab=one, vertical=True); s(cmd="welcome", open=True); check("opened again: one tab more", len(tabs()) == 3, tabs()); s(cmd="welcome", open=True); check("and only one of it", len(tabs()) == 3)
s(cmd="welcome", ready=False); time.sleep(.3); c = page(); check("no Claude Code: the setup page comes first", c["buttons"][0][0] == "setup" and "start" not in [b[0] for b in c["buttons"]], c["buttons"]); gt.shot("w3_install")
gt.u.PostMessageW(gt.hwnd(), 7, 0, 0); check("it looks again when you come back", wait(lambda: P()["ready"]), P()); gt.stop()
print(f"\n{ok} ok, {len(bad)} failed", bad); sys.exit(bool(bad))
