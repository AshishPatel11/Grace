"""The ☰ menu, the settings inside Grace, and all shortcuts (F1)."""
import sys, time
import gt
from t4_help import chat, fresh_start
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
CFG = gt.ROOT / "appdata" / "Grace-dev" / "config.toml"; W = gt.ROOT / "work"
S = lambda: s(cmd="settings"); K = lambda: s(cmd="keycard")
key = lambda vk, **m: s(cmd="key", vk=vk, **m)
text = lambda t: s(cmd="type", text=t)
tabs = lambda: s(cmd="list")["tabs"]
def click(x, y):
    for d in ("move", "down", "up"): s(cmd="mouse", do=d, x=x, y=y)
def still(state): return wait(lambda: (x := state())["open"] and not x.get("moving") and x)
def at(kind, name): return wait(lambda: next((r for r in still(S)[kind] if r[0] == name), None))
def part(name): click(*at("parts", name)[1:3]); return still(S)
def row(name): r = at("rows", name); click(r[4] - 30, r[2])
def said(): return S()["note"]
def file(): return CFG.read_text(encoding="utf-8")
def line(name): return next((l for l in file().splitlines() if l.startswith(name)), None)
def pick(label):
    m = wait(lambda: (x := s(cmd="menu"))["open"] and x); time.sleep(.25); m = s(cmd="menu")
    i = next(i for c in m["cards"] for i in c["items"] if i.get("label") == label); click(*i["at"])
ESC, ENTER, TAB, DOWN, F1, COMMA, BACK = 27, 13, 9, 40, 0x70, 0xBC, 8

CFG.unlink(missing_ok=True); fresh_start(1366, 768); keep = file()  # from settings that nobody changed yet
CFG.write_text("# my own words\n" + keep.replace("notify_popup = false", "notify_popup = false # quiet, please"), encoding="utf-8"); s(cmd="menu_pick", menu="new", id=105)
one = chat(W / "Harbor", "Login redirect"); s(cmd="focus", tab=one)

# ---- the button and its menu
a = s(cmd="menu")["arrow"]; check("the button is as big as the + next to it", a[2] == a[3] == 28, a)
click(a[0] + a[2] / 2, a[1] + a[3] / 2); m = wait(lambda: (x := s(cmd="menu"))["open"] and x); names = [i.get("label") for c in m["cards"] for i in c["items"]]
check("the menu is as before, with the shortcuts", names[:4] == ["Open folder", "Open file", "Old chats", "Settings"] and "Keyboard shortcuts" in names, names)
pick("Settings"); c = still(S); check("Settings opens inside Grace", c["open"] and c["part"] == "Look" and not (gt.ROOT / "editor.log").exists(), c)
r = c["rect"]; check("in the middle, inside the window", r[0] > 0 and r[1] > 40 and r[0] + r[2] < 1366 and r[1] + r[3] < 768, r)
check("every part fits without scrolling", all(part(p[0])["high"] <= S()["area"][3] for p in c["parts"]), [p[0] for p in c["parts"]])

# ---- a switch, a list, a number, words
before = s(cmd="dump", tab=one)["lines"]; part("Look"); row("toolbar"); check("a switch is saved", wait(lambda: line("toolbar") == "toolbar = false"), line("toolbar")); check("and says so", said() == "Saved" and S()["values"]["toolbar"] == "false", said())
row("toolbar"); check("and back", wait(lambda: line("toolbar") == "toolbar = true"))
click(*at("other", "more")[1:3]); check("bigger text", wait(lambda: line("font_size") == "font_size = 12.0"), line("font_size")); click(*at("other", "less")[1:3]); click(*at("other", "less")[1:3]); check("smaller text", wait(lambda: line("font_size") == "font_size = 10.0"), line("font_size")); click(*at("other", "more")[1:3])
row("font_family"); pick("Consolas"); check("another font", wait(lambda: line("font_family") == 'font_family = "Consolas"'), line("font_family")); row("font_family"); pick("Cascadia Mono")
part("Chats"); row("notify_popup"); check("a comment behind a value stays", wait(lambda: line("notify_popup") == "notify_popup = true # quiet, please"), line("notify_popup")); row("notify_popup")
check("your own words stay", file().startswith("# my own words"))
row("ram_warn_mb"); pick("Above 2 GB"); check("a list: a number", wait(lambda: line("ram_warn_mb") == "ram_warn_mb = 2048"), line("ram_warn_mb"))
row("status_in_grace"); check("it says when a change counts later", wait(lambda: "from now on" in said()), said()); row("status_in_grace")
part("Voice"); row("voice_language"); check("a click starts typing", wait(lambda: S()["edit"]) and S()["edit"][0] == "voice_language", S()["edit"]); text("en-IN"); key(ENTER); check("Enter saves", wait(lambda: line("voice_language") == 'voice_language = "en-IN"'), line("voice_language"))
row("voice_language"); text("nonsense"); key(ESC); check("Esc leaves it as it was", S()["edit"] is None and S()["open"] and line("voice_language") == 'voice_language = "en-IN"', S()["edit"])
row("voice_language"); key(BACK); part("New tabs"); check("a click somewhere else saves, too", line("voice_language") == 'voice_language = ""', line("voice_language"))
row("command 1"); key(0x23); text(" -NoExit"); key(ENTER); check("what a tab runs", wait(lambda: 'command = "powershell.exe -NoLogo -NoProfile -NoExit"' in file()), file()[-300:]); check("only that tab", file().count("-NoExit") == 1 and "fake_claude" in file())
row("command 1"); text(""); key(BACK); key(ENTER); check("no command at all: nothing changes", "-NoExit" in file())
row("default_profile"); pick("PowerShell"); check("what + opens", wait(lambda: line("default_profile") == 'default_profile = "PowerShell"')); row("default_profile"); pick("Claude")

# ---- keys and the search
key(TAB); check("Tab goes to the next part", S()["part"] == "Typing and mouse", S()["part"]); key(DOWN); check("the arrows pick a line", S()["sel"] == "input_box", S()["sel"]); key(DOWN); key(ENTER); check("Enter flips it", wait(lambda: line("instant_typing") == "instant_typing = false"), line("instant_typing")); key(ENTER)
text("right alt"); check("the search finds it in all parts", wait(lambda: [r[0] for r in S()["rows"]] == ["voice_hold"]), S()["rows"]); key(ESC); check("Esc empties the search first", S()["open"] and S()["query"] == "")
text("zzz"); check("nothing found", S()["rows"] == []); key(ESC); part("Look"); gt.shot("s1_settings")
check("nothing went into the chat", s(cmd="dump", tab=one)["lines"] == before, s(cmd="dump", tab=one)["lines"]); key(ESC); check("Esc closes", not S()["open"])
key(COMMA, ctrl=True); check("Ctrl+, opens it", still(S)["open"]); click(5, 400); check("a click beside it closes", not S()["open"])

# ---- the file, changed somewhere else, and broken
good = file(); time.sleep(.05); CFG.write_text(good.replace("ram_warn_mb = 2048", "ram_warn_mb = 512"), encoding="utf-8"); gt.u.PostMessageW(gt.hwnd(), 7, 0, 0); time.sleep(.1); key(COMMA, ctrl=True)
part("Chats"); check("a change in the file counts when you come back", S()["values"]["ram_warn_mb"] == "Above 512 MB", S()["values"]); key(ESC)
CFG.write_text(good.replace("ram_warn_mb = 2048", "ram_warn_mb = "), encoding="utf-8"); broken = file(); m = s(cmd="menu_pick", menu="new", id=105); check("Reload with a mistake: nothing changes", "Nothing changed" in (m["toast"] or "") and "line" in m["toast"], m["toast"]); key(COMMA, ctrl=True); check("and the settings still count", still(S)["open"] and part("Chats")["values"]["ram_warn_mb"] == "Above 512 MB", S()["values"]); key(ESC); key(COMMA, ctrl=True); check("a mistake in the file is told", S()["bad"] and "mistake" in said(), said())
part("Look"); row("toolbar"); check("and the file stays as it is", wait(lambda: S()["bad"]) and file() == broken and said().startswith("Not saved"), said()); key(ESC); odd = ("# caf\u00e9\n" + good).encode("cp1252", "replace"); CFG.write_bytes(odd); key(COMMA, ctrl=True); check("a file that is not UTF-8 is told, too", S()["bad"] and "cannot be read" in said(), said()); part("Look"); row("toolbar"); time.sleep(.3); check("and never written over", CFG.read_bytes() == odd and said().startswith("Not saved"), said()); key(ESC); CFG.write_text(good, encoding="utf-8")
part_of = lambda: key(COMMA, ctrl=True) and part("Advanced"); part_of(); row("The settings file"); check("the file opens in the editor", wait(lambda: (gt.ROOT / "editor.log").exists()) and not S()["open"]); (gt.ROOT / "editor.log").unlink(missing_ok=True)
gt.size(620, 560); key(COMMA, ctrl=True); c = still(S); r = c["rect"]; check("a small window: it fits and scrolls", r[0] >= 0 and r[0] + r[2] <= 620 and r[1] + r[3] <= 560 and c["high"] > c["area"][3], c["area"])
s(cmd="mouse", do="wheel", x=400, y=300, delta=-1200); c = still(S); check("to the last line", abs(c["scroll"] - (c["high"] - c["area"][3])) < 1.5, c["scroll"]); gt.shot("s2_small"); key(ESC); gt.size(1366, 768)

# ---- all shortcuts
key(F1); c = still(K); check("F1 shows the keyboard", c["board"] and not c["list"] and c["layer"] == "Ctrl + Shift", c); n = len(tabs()); gt.shot("k1_keyboard")
key(0x11, ctrl=True); check("hold Ctrl: the picture follows", K()["layer"] == "Ctrl", K()["layer"]); key(0x10, ctrl=True, shift=True); check("and Ctrl+Shift", K()["layer"] == "Ctrl + Shift")
key(0x54, ctrl=True, shift=True); check("a shortcut only says what it does", K()["says"] == "New tab" and len(tabs()) == n, K()["says"])
key(0x27, ctrl=True, alt=True); check("Ctrl+Alt+→", K()["layer"] == "Ctrl + Alt" and "right" in K()["says"], K()["says"])
click(*wait(lambda: next((l for l in K()["layers"] if l[0] == "All"), None))[1:3]); c = wait(lambda: (x := still(K))["high"] > 300 and x); check("All is a list", c and c["list"], K()["high"]); s(cmd="mouse", do="wheel", x=600, y=400, delta=-6000); check("it scrolls", wait(lambda: K()["scroll"] > 50), K()["scroll"])
text("rename"); check("the search", wait(lambda: [k[0] for k in K()["keys"]] == ["Rename the tab"]), K()["keys"]); key(ESC); check("Esc empties it", K()["open"] and K()["query"] == ""); key(F1); check("F1 closes", not K()["open"])
key(COMMA, ctrl=True); click(*at("other", "keys")[1:3]); check("from the settings, too", still(K)["open"]); key(ESC); check("and back to them", not K()["open"] and S()["open"]); key(ESC)
s(cmd="menu_pick", menu="new", label="Keyboard shortcuts"); check("and from the menu", still(K)["open"]); click(2, 700); check("a click beside it closes", not K()["open"])
for scale, w, h in ((1.25, 1366, 768), (1.0, 700, 500), (1.5, 1000, 700)):
    s(cmd="scale", to=scale); gt.size(w, h); key(F1); c = still(K); r = c["rect"]; check(f"{w}x{h} at {scale}: inside", r[0] >= 0 and r[1] >= 0 and r[0] + r[2] <= w and r[1] + r[3] <= h and c["board"] == (w == 1366), (r, c["board"])); gt.shot(f"k2_{w}"); key(ESC)
for scale in (1.0, 1.5, 2.0):  # the smallest window Windows allows
    s(cmd="scale", to=scale); gt.size(420, 260); key(F1); s(cmd="frame"); key(ESC); key(COMMA, ctrl=True); s(cmd="frame")
    for _ in range(7): key(TAB); s(cmd="frame")
    key(DOWN); text("e"); s(cmd="frame"); key(ESC); key(ESC); check(f"420x260 at {scale}: nothing breaks", s(cmd="list")["ok"] and not S()["open"])
s(cmd="scale", to=1.0); gt.size(1366, 768); check("nothing went into the chat here either", s(cmd="dump", tab=one)["lines"][:len(before)] == before)

gt.stop(); CFG.write_text(keep, encoding="utf-8")
print(f"\n{ok} ok, {len(bad)} failed", bad); sys.exit(bool(bad))
