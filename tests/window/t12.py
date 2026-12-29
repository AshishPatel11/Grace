"""Your tabs come back, however Grace ended: closed, closed while a chat works, ended by force,
Windows shutting down, or a damaged file. Uses the stand-in chat, so no real chat is touched."""
import json, subprocess, sys, time
import gt
from t4_help import chat, fresh_start
s = gt.send; W = gt.ROOT / "work"; HOME = gt.ROOT / "appdata" / "Grace-dev"; FILE = HOME / "session.json"
ok = 0; bad = []
def check(name, cond, extra=""):
    global ok
    if cond: ok += 1; print("ok  ", name)
    else: bad.append(name); print("FAIL", name, extra)
def wait(f, secs=5):
    end = time.time() + secs
    while time.time() < end:
        r = f()
        if r: return r
        time.sleep(.05)
    return f()
def tabs(): return [t["title"] for t in s(cmd="list")["tabs"]]
def gone(): return wait(lambda: not gt.hwnd(), 6)
def again(): gt.start(); time.sleep(.5); return tabs()
def named(folder, name, status="idle"):
    """A chat with a name. (Grace takes its name from what the program calls itself.)"""
    i = chat(W / folder, name, status); s(cmd="send", tab=i, text=name + "\r")
    wait(lambda: s(cmd="list")["tabs"][i - 1]["title"] == name)
    # Grace looks for new programs every 4th second, so it can take that long to know the chat.
    wait(lambda: s(cmd="list")["tabs"][i - 1]["claude_session"], 7); return i
def ids():
    """The chats in the saved file."""
    for _ in range(20):
        try: j = json.loads(FILE.read_text(encoding="utf-8")); break
        except (OSError, ValueError): time.sleep(.02)  # Grace is just putting a new one in its place
    else: return None
    out = []
    def go(n):
        if "Leaf" in n: out.append(n["Leaf"]["claude_session"])
        else: go(n["Split"]["a"]); go(n["Split"]["b"])
    for t in j["tabs"]: go(t["layout"])
    return out
def kill(): subprocess.run(["taskkill", "/F", "/PID", (gt.ROOT / "pid").read_text()], capture_output=True)

if gt.hwnd(): gt.stop()
fresh_start(1100, 700)
first = tabs()
named("storefront", "Cart totals"); named("notes", "Release notes"); time.sleep(1.2); before = tabs()
gt.stop(); check("closed: the same tabs", again() == before, (before, tabs()))

# a chat works, and you say yes to "Close Grace anyway?"
named("Harbor", "Login redirect", "busy"); time.sleep(1.4); before = tabs()
gt.u.PostMessageW(gt.hwnd(), 0x0010, 0, 0); check("asks first", wait(lambda: gt.answer_box(True), 4)); check("it closed", gone())
check("closed while a chat works: the same tabs", again() == before, (before, tabs()))

# the same, but you say no: it stays, and nothing is lost
i = named("storefront", "Prices", "busy"); time.sleep(1.4); before = tabs()
gt.u.PostMessageW(gt.hwnd(), 0x0010, 0, 0); wait(lambda: gt.answer_box(False), 4); time.sleep(.3); check("no keeps it open", gt.hwnd() and tabs() == before)

# ended by force, like a crash: a renamed tab, a closed one, two halves, another tab in front
s(cmd="close_tab", tab=1); s(cmd="split", tab=2, vertical=True); s(cmd="focus", tab=2); s(cmd="key", vk=0x52, ctrl=True, shift=True); [s(cmd="key", vk=8) for _ in range(30)]; s(cmd="type", text="My cart"); s(cmd="key", vk=13); time.sleep(1.6); before = tabs(); panes = len(ids() or [])
check("renamed", "My cart" in before, before); at_rest = [f.stat().st_mtime_ns for f in HOME.glob("session*.json")]; time.sleep(2.5); check("nothing is written while nothing changes", at_rest == [f.stat().st_mtime_ns for f in HOME.glob("session*.json")] and len(at_rest) == 2, at_rest)
kill(); gone(); check("ended by force: the same tabs", again() == before, (before, tabs()))

# Windows shuts down: it asks every window, then ends them. Chats can end before Grace does.
check("two halves again", len(ids() or []) == panes, (ids(), panes)); front = [t["active"] for t in s(cmd="list")["tabs"]]; check("the same tab in front", front.index(True) == 1, front)
named("notes", "Ideas"); time.sleep(1.4); before = tabs(); had = ids()
def end_session(sure): gt.u.SendMessageTimeoutW(gt.hwnd(), 0x0011, 0, 0, 2, 3000, None); gt.u.SendMessageTimeoutW(gt.hwnd(), 0x0016, int(sure), 0, 2, 3000, None)
def end_chats():
    for f in (gt.CLAUDE / "sessions").glob("*.json"): subprocess.run(["taskkill", "/F", "/PID", f.stem], capture_output=True)
end_chats(); time.sleep(1.5); check("a chat that just ended is still saved as open", ids() == had, (had, ids()))
end_session(True); s(cmd="close_tab", tab=1); time.sleep(1.4); check("nothing is saved while Windows shuts down", ids() == had)
kill(); gone(); check("Windows shut down: the same tabs", again() == before, (before, tabs()))
# another program says no to the shutdown: saving goes on
end_session(False); named("storefront", "Later"); check("the shutdown was called off: saved again", wait(lambda: len(ids() or []) == len(had) + 1, 4), ids())

# /clear and /resume inside Claude: the same tab and program, but another chat. That one comes back.
def said(name): return next(f for f in (gt.CLAUDE / "sessions").glob("*.json") if json.loads(f.read_text())["name"] == name)
def switch(name, sid, written=True):
    f = said(name); j = json.loads(f.read_text()); j["sessionId"] = sid; f.write_text(json.dumps(j))
    if written: (gt.CLAUDE / "projects" / "x" / f"{sid}.jsonl").write_text("{}\n")
def chat_of(name): return next(t["claude_session"] for t in s(cmd="list")["tabs"] if t["title"] == name)
old = chat_of("Later"); new = "11111111-0000-0000-0000-000000000001"; switch("Later", new)
check("after /clear the new chat is saved", wait(lambda: new in ids() and old not in ids(), 4), (old, ids())); kill(); gone(); again()
check("and comes back", chat_of("Later") == new, (old, new, chat_of("Later")))
# the first message comes later than /clear: until then there is nothing to go on with
named("notes", "Empty"); empty = "22222222-0000-0000-0000-000000000002"; switch("Empty", empty, written=False); wait(lambda: empty in ids(), 4)
kill(); gone(); again(); check("cleared and nothing written: a new chat, not the old one", chat_of("Empty") is None, chat_of("Empty")); s(cmd="close_tab", tab=next(t["index"] for t in s(cmd="list")["tabs"] if t["title"] == "Empty"))
named("notes", "First words"); sid = "33333333-0000-0000-0000-000000000003"; switch("First words", sid, written=False); wait(lambda: sid in ids(), 4); (gt.CLAUDE / "projects" / "x" / f"{sid}.jsonl").write_text("{}\n")
kill(); gone(); again(); check("the first message was written later: it comes back", chat_of("First words") == sid, chat_of("First words"))

# you end a chat yourself, then close Grace: that tab is a shell, not the chat
named("storefront", "Bye"); time.sleep(2.5); bye = chat_of("Bye"); check("saved while it runs", bye in ids()); subprocess.run(["taskkill", "/F", "/PID", said("Bye").stem], capture_output=True); time.sleep(.6)
gt.stop(); check("a chat you ended does not come back", bye not in ids(), ids()); again()

# a tab stays watched when its program is replaced by another one (Windows reports an end late)
def newest_pid(i, old):
    import re
    return wait(lambda: next((p for p in re.findall(r"pid (\d+)", " ".join(s(cmd="dump", tab=i)["lines"]))[::-1] if p not in old), None), 8)
def speaks(pid, name, sid):
    (gt.CLAUDE / "projects" / "x" / f"{sid}.jsonl").write_text("{}\n"); (gt.CLAUDE / "sessions" / f"{pid}.json").write_text(json.dumps(dict(sessionId=sid, name=name, status="idle", waitingFor="", cwd=str(W / "notes"))))
def chat_in(i): return s(cmd="list")["tabs"][i - 1]["claude_session"]
i = named("notes", "Ends"); time.sleep(2); pid = said("Ends").stem; subprocess.run(["taskkill", "/F", "/PID", pid], capture_output=True); time.sleep(2.5)
s(cmd="send", tab=i, text=f'& "{gt.stand_in("fake_claude")}"\r'); p2 = newest_pid(i, [pid]); a2 = "44444444-0000-0000-0000-000000000004"; speaks(p2, "Typed", a2)
check("claude typed in a tab where a chat ended: Grace knows the chat", wait(lambda: chat_in(i) == a2, 7), (pid, p2, chat_in(i)))
i = named("notes", "Naps"); time.sleep(1.5); pid = said("Naps").stem; s(cmd="sleep", tab=i); s(cmd="resume", tab=i); p2 = newest_pid(i, [pid]); a3 = "55555555-0000-0000-0000-000000000005"; time.sleep(1); speaks(p2, "Naps", a3)
check("asleep and awake at once: Grace still knows the chat", wait(lambda: chat_in(i) == a3, 7), (pid, p2, chat_in(i)))

# closed and started again at once: the new one waits for the old one to end
for n in range(4):
    # Without these files nothing works, so Grace does not ask. Some names come from them: look at the tabs after that.
    for f in (gt.CLAUDE / "sessions").glob("*.json"): f.unlink()
    time.sleep(1.2); before = tabs() if n == 0 else before; gt.u.PostMessageW(gt.hwnd(), 0x0010, 0, 0); time.sleep(.03 * n); (gt.ROOT / "pid").unlink(); p = gt.start()
    now = tabs()
    if p.poll() is not None or now != before: break
check("closed and started again at once: it opens, with the same tabs", p.poll() is None and now == before, (n, p.poll(), before, now))
# two starts at the same moment: one window
gt.stop(); two = [gt.launch() for _ in range(2)]; time.sleep(2.5)
left = [p for p in two if p.poll() is None]; check("two starts at once: one Grace", len(left) == 1, [p.poll() for p in two])
(gt.ROOT / "pid").write_text(str(left[0].pid)); now = tabs(); check("it has the tabs, and one more from the second start", now[:len(before)] == before and len(now) == len(before) + 1, (before, now)); s(cmd="close_tab", tab=len(now))

# the file is damaged (a power cut while it was written)
time.sleep(1); before = tabs(); gt.stop(); FILE.write_bytes(bytes(900)); check("a damaged file: the tabs come from the copy", again() == before, (before, tabs()))

gt.stop()
print(f"{ok} ok, {len(bad)} failed", bad); sys.exit(bool(bad))
