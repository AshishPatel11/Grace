"""Grace's own question box (dialog.rs): what it asks, every way to answer, and that nothing under
it reacts while it is open."""
import json, sys, time
import gt
from t4_help import chat, fresh_start
s = gt.send; ok = 0; bad = []
def check(name, cond, extra=""):
    global ok
    if cond: ok += 1; print("ok  ", name)
    else: bad.append(name); print("FAIL", name, extra)
def wait(f, secs=4):
    end = time.time() + secs
    while time.time() < end:
        r = f()
        if r: return r
        time.sleep(.04)
    return f()
def tabs(): return s(cmd="list")["tabs"]
def box(title=""): return wait(lambda: (q := gt.asked()) and title in q["title"] and len(q["buttons"]) and q)
def closed(): return wait(lambda: not gt.asked())
def key(vk, **m): return s(cmd="key", vk=vk, **m)
ESC, ENTER, TAB, SPACE, LEFT = 27, 13, 9, 32, 37
def screen(i): return "\n".join(s(cmd="dump", tab=i)["lines"])
def menu(**k): return s(cmd="menu_pick", menu="tab", **k)

if gt.hwnd(): gt.stop()
fresh_start(1180, 760)
W = gt.ROOT / "work"
chat(W / "notes", "Release notes", "idle"); busy = chat(W / "storefront", "Checkout page redesign", "busy"); n = len(tabs())
assert wait(lambda: tabs()[busy - 1]["status"] == "busy", 8), tabs()

# ---- closing a busy tab
s(cmd="focus", tab=busy); menu(tab=busy, id=6); q = box("Close “"); check("a busy tab asks", q and q["stops"] and [b["label"] for b in q["buttons"]] == ["Close tab", "Cancel"], q)
check("the main button is picked", q["picked"] == q["buttons"][0]["id"]); time.sleep(.4); gt.shot("d1_close_tab")
check("not twice for the same thing", menu(tab=busy, id=6)["ok"] and gt.asked()["waiting"] == 0, gt.asked())
key(ESC); check("Esc: it stays open", closed() and len(tabs()) == n)
menu(tab=busy, id=6); q = box("Close “"); no = q["buttons"][1]; s(cmd="click", x=no["x"], y=no["y"]); check("Cancel, with the mouse", closed() and len(tabs()) == n)
menu(tab=busy, id=6); box("Close “"); key(ord("N")); check("N", closed() and len(tabs()) == n)
menu(tab=busy, id=6); box("Close “"); key(TAB); time.sleep(.2); gt.shot("d2_keyboard"); check("Tab picks Cancel", gt.asked()["picked"] == 2); key(ENTER); check("and Enter presses it", closed() and len(tabs()) == n)

# ---- the page under it is off
menu(tab=busy, id=6); q = box("Close “"); yes = q["buttons"][0]
before = screen(busy); s(cmd="type", text="hello"); key(65); s(cmd="mouse", do="wheel", x=600, y=300, delta=120); time.sleep(.3)
check("typing goes nowhere", screen(busy) == before and gt.asked())
row = next(r for r in s(cmd="side")["rows"] if r.get("tab") == 1); s(cmd="focus", tab=busy); s(cmd="click", x=20, y=300); s(cmd="click", x=600, y=20); check("a click on the page does nothing", gt.asked() and tabs()[busy - 1]["active"], tabs())
s(cmd="mouse", do="down", x=yes["x"], y=yes["y"]); s(cmd="mouse", do="up", x=30, y=500); check("down on the button, up beside it: no answer", gt.asked() and len(tabs()) == n)
gt.size(620, 420); time.sleep(.3); q = gt.asked(); check("it stays in the middle of a small window", all(0 < b["x"] < 620 and 0 < b["y"] < 420 for b in q["buttons"]), q); gt.shot("d3_small"); gt.size(1180, 760); time.sleep(.2)

# ---- a second question waits
gt.u.PostMessageW(gt.hwnd(), 0x0010, 0, 0); q = box("Close Grace?"); check("closing the window asks too, on top", q and q["waiting"] == 1 and "1 tab" in " ".join(q["text"]), q); time.sleep(.4); gt.shot("d4_close_grace")
gt.u.PostMessageW(gt.hwnd(), 0x0010, 0, 0); time.sleep(.3); check("asked once", gt.asked()["waiting"] == 1)
key(ESC); check("then the first one is back", box("Close “")["waiting"] == 0 and gt.hwnd())
key(ENTER); check("Enter: the tab is closed", closed() and wait(lambda: len(tabs()) == n - 1))

# ---- pasting several lines in a shell
s(cmd="new_tab", profile="PowerShell"); shell = len(tabs()) if tabs()[-1]["active"] else next(i + 1 for i, t in enumerate(tabs()) if t["active"])
check("the shell is ready", wait(lambda: ">" in screen(shell), 15), screen(shell))
s(cmd="paste", ask=True, tab=shell, text="$a = 1\r\n$b = 2\r\n\tWrite-Host ('sum-' + ($a + $b))\r\n"); q = box("Paste 3 lines?"); check("it shows the lines", q and not q["stops"] and "$b = 2\n    Write-Host" in q["text"][1], q); time.sleep(.4); gt.shot("d5_paste")
key(ESC); closed(); time.sleep(.3); check("Esc: nothing is pasted", "$a" not in screen(shell), screen(shell))
s(cmd="paste", ask=True, tab=shell, text="\n".join(f"Write-Host line{i}" for i in range(20))); q = box("Paste 20 lines?"); check("a long one is cut", q and q["text"][1].count("\n") == 5 and q["text"][1].endswith("… and 15 more"), q)
key(ord("Y")); closed(); check("Y pastes", wait(lambda: "line19" in screen(shell), 8), screen(shell))

# ---- a project
m = next(t for t in tabs() if t["project"] == "notes"); s(cmd="menu_pick", menu="project", tab=m["index"], id=9); q = box("Close all"); check("a project asks", q and "notes" in q["title"], q); time.sleep(.4); gt.shot("d6_project"); gt.answer_box(False); check("and stays", closed() and any(t["project"] == "notes" for t in tabs()))
print(f"{ok} ok, {len(bad)} failed", bad); gt.stop(); sys.exit(bool(bad))
