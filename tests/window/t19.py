"""Ctrl+V with everything that can be on the clipboard. Starts and stops its own window, on a
clipboard of its own: the clipboard of the person at the PC is not touched."""
import ctypes, io, json, os, re, struct, tempfile, time
from pathlib import Path
import gt
gt.own_clipboard()
from PIL import Image

s = gt.send; ok = 0; bad = []
u, k32 = ctypes.WinDLL("user32", use_last_error=True), ctypes.WinDLL("kernel32", use_last_error=True)
u.OpenClipboard.argtypes = [ctypes.c_void_p]; u.SetClipboardData.argtypes = [ctypes.c_uint, ctypes.c_void_p]; u.SetClipboardData.restype = ctypes.c_void_p
u.RegisterClipboardFormatW.argtypes = [ctypes.c_wchar_p]
k32.GlobalAlloc.restype = k32.GlobalLock.restype = ctypes.c_void_p; k32.GlobalAlloc.argtypes = [ctypes.c_uint, ctypes.c_size_t]; k32.GlobalLock.argtypes = k32.GlobalUnlock.argtypes = [ctypes.c_void_p]
TEXT, DIB, FILES = 13, 8, 15
PNG, OTHER = u.RegisterClipboardFormatW("PNG"), u.RegisterClipboardFormatW("Something else")

def check(n, c, e=""):
    global ok
    if c: ok += 1
    else: bad.append(n); print("FAIL", n, e)

def wait(f, sec=6):
    for _ in range(int(sec / .05)):
        if f(): return True
        time.sleep(.05)
    return False

def clip(**what):
    """Puts this on the clipboard, and nothing else."""
    assert wait(lambda: u.OpenClipboard(None)), "the clipboard is busy"
    u.EmptyClipboard()
    for name, d in what.items():
        h = k32.GlobalAlloc(2, len(d)); p = k32.GlobalLock(h); ctypes.memmove(p, d, len(d)); k32.GlobalUnlock(h)
        assert u.SetClipboardData({"text": TEXT, "dib": DIB, "files": FILES, "png": PNG, "other": OTHER}[name], h), name
    u.CloseClipboard()

pic = Image.new("RGB", (32, 24), "teal")
b = io.BytesIO(); pic.save(b, "PNG"); png = b.getvalue()
b = io.BytesIO(); pic.save(b, "BMP"); dib = b.getvalue()[14:]
text = lambda t: (t + "\0").encode("utf-16-le")
files = lambda *f: struct.pack("<IiiII", 20, 0, 0, 0, 1) + "".join(str(x) + "\0" for x in f).encode("utf-16-le") + b"\0\0"

def paste(): s(cmd="key", vk=0x56, ctrl=True)
def toast(): return s(cmd="find_file").get("toast") or ""
# A long path goes over the end of a line: so it is compared without spaces.
def shown(tab): return "".join("".join(s(cmd="dump", tab=tab)["lines"]).split())
def arrives(tab, what): return wait(lambda: "".join(str(what).split()) in shown(tab))
def fresh(profile, cwd):
    n = s(cmd="new_tab", profile=profile, cwd=str(cwd))["index"]
    assert wait(lambda: shown(n), 15), "the tab stays empty"
    return n

gt.projects(); work = gt.ROOT / "work"
one, two = gt.ROOT / "one.png", gt.ROOT / "two words.png"
for f in (one, two): f.write_bytes(png)
(work / "notes" / "todo.md").write_text("# To do\n", encoding="utf-8")
temp = Path(tempfile.gettempdir()); before = set(temp.glob("grace-pasted-*.png")); old = temp / "grace-pasted-1.png"
gt.start()
assert gt.hwnd(), "an older test copy of Grace answers: close it first"  # it would have the real clipboard
try:
    # ---- a Claude chat ----
    c = fresh("Claude", work / "Harbor")
    clip(files=files(one)); paste(); check("a copied file: its path", arrives(c, one), shown(c)[-200:])
    clip(files=files(two)); paste(); check("a path with a space is in quotes", arrives(c, f'"{two}"'), shown(c)[-200:])
    c = fresh("Claude", work / "Harbor")
    clip(files=files(one, two)); paste(); check("two files at once", arrives(c, f'{one} "{two}"'), shown(c)[-200:])
    clip(files=files(work / "storefront")); paste(); check("a folder", arrives(c, work / "storefront"), shown(c)[-200:])
    c = fresh("Claude", work / "Harbor")
    clip(dib=dib, png=png); paste(); check("a screenshot: Claude is told to take it", wait(lambda: shown(c).endswith("v")), shown(c)[-80:])
    c = fresh("Claude", work / "Harbor")
    clip(text=text("only words"), dib=dib); paste(); check("text comes before a picture", arrives(c, "only words"), shown(c)[-80:])
    old.write_bytes(png); os.utime(old, (time.time() - 3 * 86400,) * 2)
    c = fresh("Claude", work / "Harbor")
    clip(png=png); paste(); check("only PNG: the path of a file", arrives(c, "grace-pasted-"), shown(c)[-200:])
    new = set(temp.glob("grace-pasted-*.png")) - before - {old}
    check("the file is the picture", [f.read_bytes() for f in new] == [png], new)
    check("one from three days ago is deleted", not old.exists())
    at = shown(c); clip(other=b"x"); paste()
    check("something else: Grace says so", "text, pictures and files" in toast(), toast())
    check("and Claude gets nothing", shown(c) == at)

    # ---- the small preview of each picture: the same numbers as in Claude ----
    c = fresh("Claude", work / "Harbor"); pid = int(re.search(r"pid(\d+)", shown(c)).group(1))
    (gt.CLAUDE / "sessions" / f"{pid}.json").write_text(json.dumps(dict(pid=pid, sessionId="19191919-0000-4000-8000-000000000019", cwd=str(work / "Harbor"), status="idle", name="pictures")))
    clip(files=files(one, gt.ROOT / "notes.txt")); paste(); clip(dib=dib); paste(); clip(files=files(two)); paste()
    s(cmd="send", tab=c, text="\r[Image #1] [Image #2] [Image #3]"); arrives(c, "[Image #3]")
    def source(n):
        d = s(cmd="dump", tab=c); r, l = next((r, l) for r, l in reversed(list(enumerate(d["lines"]))) if f"[Image #{n}]" in l)
        s(cmd="hover", x=5, y=5); return s(cmd="hover", x=d["origin"][0] + d["cell"][0] * (l.index(f"[Image #{n}]") + 3), y=d["origin"][1] + d["cell"][1] * (r + .5)).get("pasted")
    wait(lambda: source(1), 8); got = [source(n) for n in (1, 2, 3)]
    check("each number has its own picture", got == [str(one), "clipboard", str(two)], got)

    # ---- the Rich input box ----
    s(cmd="key", vk=0x49, ctrl=True, shift=True); check("the box is open", wait(lambda: s(cmd="box")["takes_keys"]))
    at = shown(c); clip(files=files(two)); paste()
    check("a file goes into the box", s(cmd="box")["text"] == f'"{two}" ', s(cmd="box")["text"])
    check("and not to Claude", shown(c) == at)

    # ---- a shell ----
    p = fresh("PowerShell", work / "Harbor"); wait(lambda: ">" in shown(p), 15)
    clip(files=files(two)); paste(); check("a shell gets the path too", arrives(p, f'"{two}"'), shown(p)[-200:])
    s(cmd="key", vk=0x49, ctrl=True, shift=True)
    if wait(lambda: s(cmd="box")["takes_keys"], 2):
        clip(dib=dib); paste(); check("a picture in a shell: Grace says so", "Only a Claude chat" in toast(), toast())

    # ---- a file pane ----
    s(cmd="open_file", path=str(work / "notes" / "todo.md")); wait(lambda: s(cmd="file").get("files"))
    clip(files=files(one)); paste()
    check("in a file pane it opens there", wait(lambda: any(f.endswith("one.png") for f in s(cmd="file")["files"])), s(cmd="file").get("files"))
finally:
    gt.stop()
    old.unlink(missing_ok=True)
    for f in set(temp.glob("grace-pasted-*.png")) - before: f.unlink()
print(f"{ok} ok, {len(bad)} failed", bad)
raise SystemExit(bool(bad))
