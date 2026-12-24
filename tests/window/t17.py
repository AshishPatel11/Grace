"""Pictures that a chat names: Grace shows them, and any program can still write and delete their
files. A path to another PC: Grace does not go there until you click. Links behind a word: only web and
mail links open, and a program is shown, not started. And DLLs next to grace.exe are not loaded."""
import ctypes, json, os, shutil, subprocess, sys, time
from ctypes import wintypes
import gt
from t4_help import chat, fresh_start
from PIL import Image
s = gt.send; P = gt.ROOT / "work" / "pictures"; ok = 0; bad = []
def check(name, cond, extra=""):
    global ok
    if cond: ok += 1
    else: bad.append(name); print("FAIL", name, extra)
def wait(f, secs=6):
    end = time.time() + secs
    while time.time() < end:
        r = f()
        if r: return r
        time.sleep(.05)
    return f()
def make(f, colour):
    im = Image.new("RGBA", (256, 256), colour)
    im.save(f, sizes=[(16, 16), (32, 32), (48, 48), (256, 256)]) if f.suffix == ".ico" else (im if f.suffix != ".jpg" else im.convert("RGB")).save(f)
def held(f):
    """What another program cannot do with this file now: write it, or delete it."""
    no = []
    try: b = f.read_bytes(); open(f, "r+b").close(); f.write_bytes(b)
    except OSError as e: no.append(f"write: {e.strerror}")
    try: to = f.with_suffix(".moved"); f.rename(to); to.rename(f)
    except OSError as e: no.append(f"delete: {e.strerror}")
    return no
def thumbs(): return s(cmd="thumbs")["thumbs"]
def click(x, y): s(cmd="mouse", do="move", x=x, y=y); s(cmd="mouse", do="down", x=x, y=y); s(cmd="mouse", do="up", x=x, y=y)
def at(i, word):
    """The point on screen of a word in tab `i`."""
    wait(lambda: any(word in l for l in s(cmd="dump", tab=i)["lines"])); d = s(cmd="dump", tab=i); n, l = next((n, l) for n, l in enumerate(d["lines"]) if word in l); (x, y), (w, h) = d["origin"], d["cell"]
    return x + (l.index(word) + len(word) // 2 + .5) * w, y + (n + .5) * h

# ---- "another PC": a pipe of this test, by its address in the network. It notices who comes.
k = ctypes.WinDLL("kernel32", use_last_error=True); k.CreateNamedPipeW.restype = wintypes.HANDLE
class Trap:
    def __init__(self, name):
        self.path = rf"\\localhost\pipe\{name}"; self.h = wintypes.HANDLE(k.CreateNamedPipeW(rf"\\.\pipe\{name}", 3, 1, 1, 64, 64, 0, None)); assert self.h.value != wintypes.HANDLE(-1).value
    def visited(self):
        """Has a program been here since the last question?"""
        k.ConnectNamedPipe(self.h, None); e = ctypes.get_last_error()
        if e == 536: return False   # nobody yet
        k.DisconnectNamedPipe(self.h); k.ConnectNamedPipe(self.h, None); return True

if gt.hwnd(): gt.stop()
shutil.rmtree(P, ignore_errors=True); (P / "img").mkdir(parents=True); fresh_start(1100, 760)
files = [P / "img" / f"logo{e}" for e in (".png", ".ico", ".jpg", ".gif", ".bmp", ".webp", ".tif")]
for f in files: make(f, (200, 90, 40, 255))
try:
    for f in files:
        i = chat(P, f.name); s(cmd="focus", tab=i); s(cmd="send", tab=i, text=f"see img/{f.name}\r")
        check(f"{f.name}: a small picture", wait(lambda: any(t["title"] == f.name for t in thumbs())), thumbs())
        check(f"{f.name}: free after the small one", not held(f), held(f))
        x, y = at(i, "img/logo"); check(f"{f.name}: under the mouse", s(cmd="hover", x=x, y=y)["preview"] == f.name); time.sleep(.2); check(f"{f.name}: free after that", not held(f), held(f)); s(cmd="hover", x=5, y=5)
        t = next(t for t in thumbs() if t["title"] == f.name)["rect"]; click(t[0] + t[2] / 2, t[1] + t[3] / 2)
        check(f"{f.name}: big", wait(lambda: s(cmd="thumbs")["modal"] == f.name)); gt.shot("p_" + f.suffix[1:]); check(f"{f.name}: free while it is big", not held(f), held(f)); s(cmd="key", vk=27)
        s(cmd="open_file", path=str(f)); check(f"{f.name}: next to the chat", wait(lambda: s(cmd="file").get("size") not in (None, [0, 0])), s(cmd="file")); check(f"{f.name}: free in the file view", not held(f), held(f))

    # ---- a path to another PC, in the text and behind a word (as a program can print it)
    trap = Trap(f"grace-net-{gt.USER}.png"); check("the trap is empty", not trap.visited())
    try: open(trap.path, "rb").close()
    except OSError: pass
    check("and it notices a visit", trap.visited())
    i = chat(P, "Other PC"); s(cmd="focus", tab=i); s(cmd="send", tab=i, text=f"see {trap.path}\r"); x, y = at(i, "grace-net"); time.sleep(1); gt.shot("p_net")
    check("nobody goes there to draw the chat", not trap.visited()); check("and no small picture", not [t for t in thumbs() if "grace-net" in t["title"]], thumbs())
    for n in range(-3, 4): s(cmd="mouse", do="move", x=x + 6 * n, y=y)
    r = s(cmd="hover", x=x, y=y); time.sleep(.5); check("nobody goes there with the mouse over it", not trap.visited() and r["preview"] is None, r)
    (P / "osc.txt").write_bytes(b"\x1b]8;;file:///" + trap.path.replace("\\", "/").encode() + b"\x1b\\my-picture\x1b]8;;\x1b\\\r\n")
    q = s(cmd="new_tab", profile="PowerShell", cwd=str(P))["index"]; time.sleep(1.5); s(cmd="send", tab=q, text="cls; type osc.txt\r"); wait(lambda: any(l.startswith("my-picture") for l in s(cmd="dump", tab=q)["lines"]))
    x2, y2 = at(q, "my-picture"); r = s(cmd="hover", x=x2, y=y2); time.sleep(.5); check("nor with a picture behind a word", not trap.visited() and r["preview"] is None, r)
    # A click shows the menu, still from here. Only "Open in Grace" goes there.
    click(x2, y2); m = wait(lambda: s(cmd="menu").get("open") and s(cmd="menu")); check("the click's menu", m and any(l["label"] == "Open in Grace" for l in m["cards"][0]["items"]), m); time.sleep(.3); check("the menu alone does not go there", not trap.visited())
    a = next(l for l in s(cmd="menu")["cards"][0]["items"] if l["label"] == "Open in Grace")["at"]; click(*a); check("your click on Open does", wait(trap.visited))

    # ---- what stands behind a word: a program, an address of an app, a program as a file, a web page
    (P / "tool.exe").write_bytes(b"MZ"); links = {"to-program": r"C:\Windows\System32\calc.exe", "to-app": "ms-settings:", "to-file": "file:///" + str(P / "tool.exe").replace("\\", "/"), "to-web": "https://example.com/a"}
    (P / "osc2.txt").write_text("".join(f"\x1b]8;;{u}\x1b\\{w}\x1b]8;;\x1b\\\r\n" for w, u in links.items()), newline=""); q = s(cmd="new_tab", profile="PowerShell", cwd=str(P))["index"]; time.sleep(1.5); s(cmd="send", tab=q, text="cls; type osc2.txt\r"); wait(lambda: any(l.startswith("to-web") for l in s(cmd="dump", tab=q)["lines"]))
    for w, first in (("to-program", "Copy link"), ("to-app", "Copy link"), ("to-file", "Show in File Explorer [Ctrl+Click]"), ("to-web", "Open in ")):
        x3, y3 = at(q, w); r = s(cmd="link", x=x3, y=y3); check(f"{w}: the menu starts with {first}", r["ok"] and r["items"][0].startswith(first), r)
        if w in ("to-program", "to-app"): check(f"{w}: nothing opens it", not any("Open" in l or "Run" in l for l in r["items"]), r)
    gt.stop()

    # ---- DLLs with the names of Windows' own, next to grace.exe (as in the Downloads folder)
    D = gt.ROOT / "planted"; shutil.rmtree(D, ignore_errors=True); D.mkdir(); exe = D / "grace.exe"; shutil.copyfile(gt.EXE, exe)
    for n in ("conpty", "uxtheme", "dwmapi", "version"): shutil.copyfile(os.path.join(os.environ["WINDIR"], "System32", "wtsapi32.dll"), D / f"{n}.dll")
    gt.settings(); (gt.ROOT / "appdata" / "Grace-dev" / "run_only.json").write_text(json.dumps([str(D)]))
    p = gt.launch(exe=exe); (gt.ROOT / "pid").write_text(str(p.pid)); check("it starts with DLLs planted beside it", wait(gt.hwnd)); s(cmd="new_tab", profile="PowerShell", cwd=str(P)); time.sleep(1)
    m = subprocess.run(["powershell", "-NoProfile", "-Command", f"(Get-Process -Id {p.pid}).Modules.FileName"], capture_output=True, text=True).stdout.lower().split("\n"); m = [l.strip() for l in m if l.strip()]
    check("the list of loaded DLLs is there", len(m) > 20 and any(l.endswith("uxtheme.dll") for l in m), len(m)); check("none of the planted ones is loaded", not [l for l in m if l.startswith(str(D).lower()) and l.endswith(".dll")], [l for l in m if "planted" in l])
finally:
    gt.stop()
print(f"{ok} ok, {len(bad)} failed", bad); sys.exit(bool(bad))
