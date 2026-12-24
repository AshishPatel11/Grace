"""The page of a sleeping tab: what it shows for a chat and for a terminal, in every size of pane, how
it wakes, and that it is a still picture. The chats are made up."""
import json, os, re, shutil, subprocess, sys, time
import gt
s = gt.send; R = gt.ROOT; W = R / "work" / "asleep"; DATA = R / "appdata" / "Grace-dev"; WORK = R / "claude-work"; ok = 0; bad = []
def check(name, cond, extra=""):
    global ok
    if cond: ok += 1; print("ok  ", name)
    else: bad.append(name); print("FAIL", name, extra)
def wait(f, secs=6):
    end = time.time() + secs
    while time.time() < end:
        r = f()
        if r: return r
        time.sleep(.05)
    return f()
def dump(i): return s(cmd="dump", tab=i)
def page(i): return dump(i).get("page") or {}
def tab(title): return next(t["index"] for t in s(cmd="list")["tabs"] if t["title"] == title)
def rest(): s(cmd="mouse", do="move", x=5, y=5); time.sleep(.3)
def show(title): i = tab(title); s(cmd="focus", tab=i); rest(); return i
def inner(w, h):
    """The window with this much inside."""
    r = gt.wintypes.RECT(); gt.size(w, h); gt.u.GetClientRect(gt.hwnd(), gt.ctypes.byref(r)); gt.size(2 * w - r.right, 2 * h - r.bottom); time.sleep(.2)
def click(x, y): s(cmd="mouse", do="move", x=x, y=y); s(cmd="mouse", do="down", x=x, y=y); s(cmd="mouse", do="up", x=x, y=y)
def frames_at_rest():
    """How many frames in 4 seconds. Counted again when the real mouse was over the window: it counts too."""
    at = gt.wintypes.POINT(); n = 0
    for _ in range(4):
        s(cmd="list"); mine = False
        for _ in range(80): time.sleep(.05); gt.u.GetCursorPos(gt.ctypes.byref(at)); mine |= gt.u.WindowFromPoint(at) == gt.hwnd()
        n = s(cmd="list")["frames"]
        if not mine: break
    return n
def runs(i): return wait(lambda: "stand-in chat" in "\n".join(dump(i)["lines"]))

# ---- projects with a branch, and chats with a log. `days`: when they were used.
REPOS = {"Harbor": "fix/login", "storefront": "feat/cart", "atlas-api": "main", "notes": "main"}
def git(d, *a): subprocess.run(["git", "-C", str(d), "-c", "user.name=t", "-c", "user.email=t@t", *a], check=True, capture_output=True)
def user(text, **more): return dict(type="user", message=dict(role="user", content=text), **more)
def answer(text): return dict(type="assistant", message=dict(content=[dict(type="text", text=text)]))
TOOL = user([dict(type="tool_result", content="x" * 3000)])
ASKED = "After login, users land on the start page and not on the page they asked for. Can you find out why?"
LONG = "Move the rate limit for each key out of the gateway and into its own small service that both the public API and the internal tools can use without a new database"
n = 0
def chat(name, folder, days, lines, account=""):
    """A saved tab with a chat."""
    global n; n += 1
    sid = f"00000000-0000-0000-0018-{n:012d}"; f = gt.CLAUDE / "projects" / "asleep" / f"{sid}.jsonl"
    f.write_text("".join(json.dumps(l, separators=(",", ":")) + "\n" for l in lines), encoding="utf-8"); t = time.time() - days * 86400 - 60; os.utime(f, (t, t))
    leaf = dict(profile="Claude", cwd=str(W / folder), claude_session=sid, claude_name=name)
    if account: leaf["account"] = str(account)
    return dict(title=None, layout=dict(Leaf=leaf))
def saved(tabs, active=0):
    for f in ("session.json", "session.copy.json"): (DATA / f).write_text(json.dumps(dict(window=None, tabs=tabs, active=active)), encoding="utf-8")

if gt.hwnd(): gt.stop()
shutil.rmtree(gt.CLAUDE / "projects" / "asleep", ignore_errors=True)
for d in (gt.CLAUDE / "projects" / "asleep", gt.CLAUDE / "sessions", DATA, WORK): d.mkdir(parents=True, exist_ok=True)
for f in [DATA / "projects.json", *(gt.CLAUDE / "sessions").glob("*.json")]: f.unlink(missing_ok=True)
for name, branch in REPOS.items():
    if not (W / name / ".git").exists(): (W / name).mkdir(parents=True, exist_ok=True); git(W / name, "init", "-q", "-b", branch); git(W / name, "commit", "-q", "--allow-empty", "-m", "first")
(DATA / "accounts.json").write_text(json.dumps([dict(name="Main", dir="", color=0), dict(name="Work", dir=str(WORK), color=3)]))
NOISE = [answer("Both redirects are fixed."), TOOL, user("<command-name>/clear</command-name>"), user("Caveat: local commands", isMeta=True), user("[Request interrupted by user]")]
saved([chat("Fix the login redirect", "Harbor", 3, [user("Look at the login page"), answer("I will."), user(ASKED), *NOISE]),
       chat("Webhook retry tests", "Harbor", 0, [answer("Nobody asked yet")]),
       chat("Image upload is slow", "storefront", 1, [user("Big photos take ten seconds to upload. Make them smaller before they are sent, but keep the original.")], WORK),
       chat("Cart totals are wrong", "storefront", 2, [user("Prices with a discount are one cent off.")]),
       chat(LONG, "atlas-api", 16, [user("Start with the counter. It must stay right when two servers add to it at the same time, and it must not need a new database for that. " * 3)]),
       chat("Release notes draft", "notes", 0, [user("Write the notes for the next version.")])])
try:
    gt.start(); inner(1500, 900); time.sleep(.6); a = show("Fix the login redirect"); p = wait(lambda: page(a).get("words") and page(a))
    check("the chat's page", p and p["title"] == "Fix the login redirect" and p["words"] == ASKED and p["ring"] == 150, p)
    check("project, branch and time", wait(lambda: page(a)["info"] == "Harbor · fix/login · 3 days ago"), page(a)); check("how to wake it", p["go"] == "Press [Enter] or click to wake it", p); rest(); gt.shot("chat")

    # ---- a still picture: only the network speed and the RAM number change, now and then
    time.sleep(1); f = frames_at_rest(); check("nothing is drawn while it rests", f <= 4, f); print("frames in 4 s at rest:", f)
    s(cmd="mouse", do="move", x=900, y=700); time.sleep(.3); gt.shot("chat_hover"); time.sleep(.5); f = frames_at_rest(); check("nor with the mouse on it", f <= 4, f)

    # ---- other pages
    b = show("Webhook retry tests"); time.sleep(.3); p = page(b); check("no question in the log: no such line", p["words"] is None and p["ring"] == 150, p); gt.shot("no_question")
    c = show("Image upload is slow"); p = wait(lambda: page(c).get("words") and page(c)); check("another account is named", p and "Work" in p["info"], p); gt.shot("account")
    d = show(LONG); p = wait(lambda: page(d).get("words") and page(d)); check("a long title: two lines", p and p["title_lines"] == 2, p); rest(); gt.shot("long_title")

    # ---- wake with Enter, with a click anywhere on the page, and sleep again
    show("Fix the login redirect"); s(cmd="key", vk=13); time.sleep(.1); gt.shot("waking"); check("Enter wakes it", runs(a), dump(a)); time.sleep(.5); s(cmd="list"); rest(); gt.shot("awake")
    c2 = show("Cart totals are wrong"); click(1300, 780); check("a click anywhere wakes it", runs(c2), dump(c2))
    s(cmd="sleep", tab=c2); check("asleep again", wait(lambda: page(c2).get("title") and dump(c2).get("sleeping")), dump(c2)); s(cmd="key", vk=0x41); s(cmd="type", text="abc"); time.sleep(.3); check("other keys do not wake it", dump(c2).get("sleeping"))

    # ---- a terminal
    t = s(cmd="new_tab", profile="PowerShell", cwd=str(W / "notes"))["index"]; wait(lambda: "PS " in "\n".join(dump(t)["lines"]), 15); time.sleep(4.5); s(cmd="sleep", tab=t); time.sleep(.3); p = page(t)
    check("a terminal: its name and folder", p["title"] == "PowerShell" and p["words"].endswith("notes") and p["go"] == "Press [Enter] or click to start it", p); check("what sleeping gave back", re.search(r"gave back \d+ MB", p["info"]), p); rest(); gt.shot("terminal")
    s(cmd="key", vk=13); check("Enter starts it again", wait(lambda: "PS " in "\n".join(dump(t).get("lines", [])), 15), dump(t)); s(cmd="close_tab", tab=t)

    # ---- low and narrow panes: always the title and how to wake it, and nothing outside
    show("Fix the login redirect"); s(cmd="sleep", tab=a); wait(lambda: page(a).get("words")); s(cmd="side", open=False); time.sleep(.5); seen = {}
    for h in (620, 500, 380, 300, 230, 200, 150):
        inner(1000, h + 86); time.sleep(.1); p = page(a); seen[h] = (round(p["ring"]), bool(p["words"]), bool(p["info"])); check(f"{h} high: the last line is inside", p["title"] and p["bottom"] <= 40 + h, p)
        if h in (300, 200): rest(); gt.shot(f"low_{h}")
    print(seen); check("the ring gets smaller first, then the question goes, then the ring", seen[620][0] == 150 and 64 <= seen[300][0] < 120 and seen[300][1] and seen[230][0] and not seen[230][1] and not seen[150][0], seen)
    inner(436, 640); time.sleep(.2); p = page(a); x, y, bw, bh = p["enter"]; check("420 wide: inside", x > 8 and x + bw < 420 and "3 days ago" in p["info"] and p["info"].startswith("Harbor"), p); rest(); gt.shot("narrow_420")
    # Two panes in one tab, 600 and then 260 wide. The new one has the keyboard.
    inner(1500, 900); s(cmd="side", open=True); s(cmd="focus", tab=a); s(cmd="split", tab=a, vertical=True); time.sleep(1); rest(); gt.shot("split"); s(cmd="side", open=False); time.sleep(.5)
    inner(540, 640); rest(); gt.shot("narrow_260"); click(130, 200); wait(lambda: page(a)); p = page(a); check("260 wide: a click in a split wakes it", "stand-in chat" in "\n".join(dump(a)["lines"]) or runs(a), p)

    # ---- other screen scalings
    a = show("Webhook retry tests")
    for sc in (1.25, 1.5): s(cmd="scale", to=sc); inner(int(1500 * sc), int(900 * sc)) if sc < 1.5 else inner(1900, 1200); time.sleep(.3); show(LONG); rest(); gt.shot(f"scale_{int(sc * 100)}")
    s(cmd="scale", to=1.0); gt.stop()

    # ---- the move when it wakes, and none with Windows' "animation effects" off. (The text cursor blinks for 5 seconds.)
    for still in (False, True):
        if still: os.environ["GRACE_STILL"] = "1"
        saved([chat("Fix the login redirect", "Harbor", 3, [user(ASKED)])]); gt.start(); inner(1500, 900); wait(lambda: page(1).get("words")); rest(); time.sleep(1)
        s(cmd="list"); s(cmd="key", vk=13); time.sleep(.6); f = s(cmd="list")["frames"]; print("frames while it wakes:", f, "(effects off)" if still else ""); check("no movement with the effects off" if still else "it glides away", f <= 8 if still else f >= 10, f)
        time.sleep(6); f = frames_at_rest(); check("and then nothing is drawn", f <= 4, f); gt.stop()
finally:
    os.environ.pop("GRACE_STILL", None)
    if gt.hwnd(): gt.stop()
    (DATA / "accounts.json").unlink(missing_ok=True)
print(f"{ok} ok, {len(bad)} failed", bad); sys.exit(bool(bad))
