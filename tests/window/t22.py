"""Vim keys: reading a shell, reading a program that fills the screen (as Claude does), files,
the Rich input box, and the list where you change the keys. On a clipboard of its own."""
import ctypes, json, re, subprocess, sys, time
import gt
gt.own_clipboard()
from t4_help import W as VIEW, setup, wait as file_wait, opened, chat
s = gt.send; ok = 0; bad = []
u, k32 = ctypes.WinDLL("user32", use_last_error=True), ctypes.WinDLL("kernel32", use_last_error=True)
u.OpenClipboard.argtypes = [ctypes.c_void_p]; u.GetClipboardData.restype = u.SetClipboardData.restype = ctypes.c_void_p; u.SetClipboardData.argtypes = [ctypes.c_uint, ctypes.c_void_p]
k32.GlobalAlloc.restype = k32.GlobalLock.restype = ctypes.c_void_p; k32.GlobalAlloc.argtypes = [ctypes.c_uint, ctypes.c_size_t]; k32.GlobalLock.argtypes = k32.GlobalUnlock.argtypes = [ctypes.c_void_p]

def check(name, cond, extra=""):
    global ok
    if cond: ok += 1; print("ok  ", name)
    else: bad.append(name); print("FAIL", name, extra)

def wait(f, secs=4):
    end = time.time() + secs
    while time.time() < end:
        if r := f(): return r
        frame(.03)
    return f()

def clip(text=None):
    assert wait(lambda: u.OpenClipboard(None)), "the clipboard is busy"
    if text is not None:
        d = (text + "\0").encode("utf-16-le"); h = k32.GlobalAlloc(2, len(d)); p = k32.GlobalLock(h); ctypes.memmove(p, d, len(d)); k32.GlobalUnlock(h)
        u.EmptyClipboard(); u.SetClipboardData(13, h); u.CloseClipboard(); return
    h = u.GetClipboardData(13); t = None
    if h: t = ctypes.wstring_at(k32.GlobalLock(h)); k32.GlobalUnlock(h)
    u.CloseClipboard(); return t and t.replace("\r\n", "\n")

NAMED = {"Esc": 27, "CR": 13, "BS": 8, "Del": 46, "Up": 38, "Down": 40, "Tab": 9, "PageDown": 34}
def keys(text):
    """Presses keys, written as Vim does: "3j<C-d><Esc>"."""
    for part in re.findall(r"<[^<> ]+>|[^<]+|<", text):
        m = re.fullmatch(r"<((?:[CSA]-)*)(.+)>", part)
        if not m:
            for c in part: s(cmd="type", text=c); frame()
            continue
        mods = m[1]; vk = NAMED.get(m[2]) or ord(m[2].upper())
        s(cmd="key", vk=vk, ctrl="C-" in mods, shift="S-" in mods, alt="A-" in mods); frame()
def frame(secs=0):
    """On the hidden desktop Windows never asks for a picture: this does. For `secs`, as on a screen."""
    end = time.time() + secs
    while s(cmd="frame") and time.time() < end: time.sleep(.016)
def V(): return s(cmd="vim")
def box(): return s(cmd="box")
def tabs(): return s(cmd="list")["tabs"]
def active(): return next(i + 1 for i, t in enumerate(tabs()) if t["active"])
def lines(): frame(); return s(cmd="dump", tab=active())["lines"]
def here():
    """The line under the cursor."""
    keys("yy"); return clip()
def copied(k, want, name=None):
    keys(k); got = clip(); check(name or f"{k} copies {want!r:.50}", got == want, repr(got))
def shell_tab():
    """Its number changes when a tab of another project opens."""
    return next(t["index"] for t in tabs() if any(l.startswith("PS ") for l in s(cmd="dump", tab=t["index"])["lines"]))
def PANES(): return V()["panes"]
def pick(id): return s(cmd="menu_pick", menu="new", id=id)
VIM, LIST = 106, 107
CFG = gt.ROOT / "appdata" / "Grace-dev" / "config.toml"
if gt.hwnd(): gt.stop()
(CFG.parent / "session.json").unlink(missing_ok=True); (CFG.parent / "session.copy.json").unlink(missing_ok=True)
gt.settings(); TUI = gt.stand_in("fake_tui"); plain = gt.config(gt.stand_in("fake_claude"))
CFG.write_text("# my own words\n" + plain + f'[[profiles]]\nname = "Big"\ncommand = "{TUI.as_posix()}"\n', encoding="utf-8")
setup(); gt.start(1180, 760)
assert gt.hwnd(), "an older test copy of Grace answers: close it first"
try:
    # ---- off, on ----
    s(cmd="new_tab", profile="PowerShell"); shell = active()
    assert wait(lambda: any(l.startswith("PS ") for l in lines()), 15), lines()
    keys("<C-S-x>"); check("off at first: the shortcut does nothing", not V()["on"] and not V()["reading"], V())
    pick(VIM); v = V(); cfg = CFG.read_text(encoding="utf-8")
    check("the menu turns them on, and shows the list", v["on"] and v["card"], v)
    check("in the settings file: one line more, the rest as before", "vim = true" in cfg and "# my own words" in cfg and cfg.replace("vim = true\n", "").split() == ("# my own words\n" + plain + f'[[profiles]]\nname = "Big"\ncommand = "{TUI.as_posix()}"\n').split(), cfg)
    keys("<Esc>"); check("Esc closes the list", not V()["card"])

    # ---- a shell ----
    s(cmd="send", tab=shell, text='1..150 | % { "row $_ has some words" }\r')
    assert wait(lambda: (l := [x for x in lines() if x.strip()]) and len(l) > 1 and l[-1].startswith("PS ") and "row 150" in l[-2], 8), lines()
    keys("<C-S-x>"); check("reading starts", V()["reading"], V())
    keys("5k"); copied("yy", "row 146 has some words", "five lines up, and yy"); check("it says so", V()["said"] == "copied", V())
    copied("0wyiw", "146"); copied("$yb", "word"); copied("0y3w", "row 146 has "); copied("0vey", "row"); copied("0fhyt ", "has")
    keys("gg"); check("gg goes to the first line there is", (here() or "").strip() != "" and "row 1 " not in here(), here())
    keys("/row 77 has<CR>"); check("/ finds, Enter puts the cursor there", here() == "row 77 has some words", here())
    copied("Vjjy", "row 77 has some words\nrow 78 has some words\nrow 79 has some words", "V copies whole lines"); check("and counts them", V()["said"] == "3 lines copied", V())
    copied("wvjy", "77 has some words\nrow 7", "v over the end of a line")
    keys("0w*"); keys("G"); keys("15k"); at = here(); keys("<C-u>"); up = here(); keys("<C-d>"); check("Ctrl+D and Ctrl+U: half a page, and back", up != at and here() == at, (at, up, here()))
    keys("v"); check("selecting", V()["visual"] is False); keys("<Esc>"); check("Esc ends the selection, not the reading", V()["visual"] is None and V()["reading"] and not V()["selection"], V())
    keys("3"); keys("<Esc>"); check("Esc forgets the number", V()["typed"] == "" and V()["reading"])
    keys("dd"); keys("xyz<Esc>"); keys("i"); check("i types again", not V()["reading"]); frame(.3)
    check("nothing reached the shell", re.fullmatch(r"PS [^>]*>\s*", [l for l in lines() if l.strip()][-1]), [l for l in lines() if l.strip()][-1])
    clip("echo pasted-text"); keys("<C-S-x>p"); check("p pastes at the prompt", wait(lambda: any("echo pasted-text" in l for l in lines())) and not V()["reading"], lines()[-4:]); keys("<Esc>")

    # ---- a chat that fills the screen ----
    s(cmd="new_tab", profile="Big"); big = active()
    assert wait(lambda: any("line 198 of" in l for l in lines()), 10), lines()
    pid = lambda: re.search(r"pid (\d+)", json.dumps(tabs()[big - 1]))
    got = lambda: (f.read_text(encoding="utf-8") if (f := max(TUI.parent.glob("got-*.txt"), key=lambda p: p.stat().st_mtime, default=None)) else "")
    for f in TUI.parent.glob("got-*.txt"): f.unlink()
    T = lambda n: "line %d of the chat, about apples and pears" % n if n % 10 not in (3, 9) else "" if n % 10 == 9 else '  let total_%d = add(first_%d, "some words");' % (n, n)
    keys("<C-S-x>"); check("it starts at the last line of the chat, not in the typing line", here() == T(198), here())
    keys("k"); check("k", here() == T(197), here())
    for _ in range(45): keys("k"); frame(.02)
    check("45 more: over the top edge, line by line", wait(lambda: here() == T(152), 1), here())
    for _ in range(40): keys("j"); frame(.02)
    check("and down again", wait(lambda: here() == T(192), 1), here())
    keys("gg"); check("gg: the first line of the whole chat", wait(lambda: here() == T(0), 2), here())
    keys("G"); check("G: the last one", wait(lambda: here() == T(198), 2), here())
    row = V()["cursor"][0]; keys("<C-u>"); frame(.3); check("Ctrl+U: the chat moves, the cursor keeps its row", V()["cursor"][0] == row and here() != T(198), (row, V()["cursor"], here()))
    keys("G"); frame(.1); keys("V")
    for _ in range(60): keys("k"); frame(.02)
    frame(.3); keys("y"); c = clip().split("\n"); check("a selection longer than the screen", c[0] == T(138) and c[-1] == T(198) and len(c) == 61, (len(c), c[:2], c[-2:]))
    check("the cursor is at its start", here() == T(138), here())
    keys("/total_143<CR>"); frame(.2); check("/ finds in what is shown", here() == T(143), here())
    keys("<Esc><Esc><Esc>"); frame(.2); check("no key reached Claude, also not Esc", got() == "", repr(got()))
    keys("<C-c>"); check("Ctrl+C with nothing selected types again", not V()["reading"] and got() == "", (V(), got()))
    keys("hi"); check("now it reaches Claude", wait(lambda: got() == "hi"), repr(got()))

    # ---- panes and tabs ----
    n = len(tabs()); keys("<C-S-x>"); keys("<C-w>v"); check("Ctrl+W v splits", wait(lambda: PANES() == 2), PANES())
    keys("<C-w>q"); frame(.3); gt.answer_box(True); check("Ctrl+W q closes the pane", wait(lambda: PANES() == 1) and len(tabs()) == n, (PANES(), tabs()))
    a = active(); keys("gT"); check("gT", active() != a); keys("gt"); check("gt", active() == a, (a, active()))

    # ---- a file ----
    s(cmd="focus", tab=shell); opened(VIEW / "src/auth/index.ts"); at = lambda: V()["file"]["at"]
    check("a file has the cursor at once", at() == [1, 1] and not V()["reading"], V())
    keys("2jw"); check("2jw", at() == [3, 8], at()); copied("yiw", "async"); keys("jj"); copied("yy", "  if (!pass) throw new Error(`no password for ${user}`);")
    keys("^f("); copied("yi(", "!pass"); keys("0f("); keys("%"); check("% goes to the other bracket", at() == [5, 12], at())
    keys("gg"); copied("Vjjjy", "import { verify } from './token';\n\nexport async function login(user: string, pass: string): Promise<Session> {\n  // The old check let empty passwords through.", "V in a file")
    keys("/token<CR>"); a1 = at(); keys("n"); a2 = at(); keys("N"); check("/ n N", a1 != a2 and at() == a1 and a2[0] == 6, (a1, a2, at()))
    keys(":7<CR>"); check(":7", at()[0] == 7, at()); keys("dd"); check("a file cannot be changed, and it says so", "only shown" in (V()["said"] or ""), V()["said"])
    opened(VIEW / "src/app.rs"); keys("G"); frame(.4); last = at()[0]; check("G in a long file", last > 1000, at()); keys("<C-u>"); frame(.3); check("Ctrl+U in a file", last - 60 < at()[0] < last - 5, at())
    keys("100gg"); check("100gg", at()[0] == 100, at()); keys("gg")
    keys("<C-w>q"); frame(.2); check("Ctrl+W q closes the file", all("app.rs" not in str(f) for f in s(cmd="file").get("files", [])), s(cmd="file").get("files"))
    keys("i"); check("i goes back to where you type", V()["file"] is None and not V()["reading"], V())
    opened(VIEW / "src/auth/index.ts"); keys("<C-S-x>"); check("Ctrl+Shift+X goes to the chat too, to read there", V()["file"] is None and V()["reading"], V()); keys("i")

    # ---- the typing box ----
    c = chat(gt.ROOT / "work" / "notes", "Release notes"); s(cmd="focus", tab=c)
    if not box()["takes_keys"]: keys("<C-S-i>")
    check("the box is open", wait(lambda: box()["takes_keys"]), box()); T2 = lambda: box()["text"]
    keys("one two three"); check("typing first, as always", T2() == "one two three" and not V()["box"]["normal"], V()["box"])
    keys("<Esc>"); check("Esc: normal mode", V()["box"]["normal"] and box()["caret"] == 12, (V()["box"], box()["caret"]))
    keys("bdw"); check("bdw", T2() == "one two ", T2()); keys("u"); check("u", T2() == "one two three", T2())
    keys("0cwfour"); check("cw and typing", T2() == "four two three" and not V()["box"]["normal"], T2()); keys("<Esc>w."); check(". does it again", T2() == "four four three", T2())
    keys("yiw$p"); check("copy and paste inside", T2() == "four four threefour", T2()); clip("X"); keys("0P"); check("what you copied somewhere else later wins", T2() == "Xfour four threefour", T2())
    keys("ccnew text"); check("cc", T2() == "new text", T2()); before = "\n".join(lines()); keys("<Esc><CR>"); check("Enter sends, also in normal mode", wait(lambda: T2() == "" and "new text" in "\n".join(lines())), (T2(), lines()))
    check("the next message starts with typing", not V()["box"]["normal"], V()["box"])

    # ---- the list, and new keys ----
    keys("abc<Esc>g?"); C = lambda: V()["card"]; check("g? opens the list", C() and C()["lines"] > 80, C())
    keys("half a page down"); check("typing finds", C()["picked"] == "half_down" and len(C()["rows"]) == 1, C())
    keys("<CR>"); check("Enter waits for keys", C()["record"]["act"] == "half_down", C()); keys("w"); check("it says what loses the key", "Next word" in C()["record"]["says"][1] and C()["record"]["says"][0], C())
    keys("<BS>3"); keys("<CR>"); check("a number is refused", C()["record"] and not C()["record"]["says"][0], C()); keys("<BS><C-j>"); keys("<CR>")
    cfg = CFG.read_text(encoding="utf-8"); check("saved in the settings", '[vim_keys]' in cfg and 'half_down = "<C-j>"' in cfg and "# my own words" in cfg and not C()["record"], cfg[-300:])
    keys("<BS>" * 30 + "leave"); keys("<CR>jk<CR>"); check("jk to stop typing", V()["card"]["rows"] and 'leave_insert' in CFG.read_text(encoding="utf-8"), (C(), CFG.read_text(encoding="utf-8")[-200:]))
    keys("<Esc><Esc>"); check("Esc clears the search, then closes", not C(), C())
    keys("A"); keys("d"); check("typing", T2() == "abcd", T2()); keys("jk"); check("jk ends typing and is not in the text", V()["box"]["normal"] and T2() == "abcd", (T2(), V()["box"])); keys("dd")
    s(cmd="focus", tab=shell_tab()); keys("<C-S-x>G20k"); a1 = V()["cursor"], here(); keys("<C-d>"); same = here() == a1[1]; keys("<C-j>"); check("the new key works, the old one does not", same and here() != a1[1], (a1, here())); keys("i")
    pick(LIST); keys("half a page down<Del>"); check("Del: Vim's own key again", 'half_down' not in CFG.read_text(encoding="utf-8") and C()["rows"][0][3] == ["<C-d>"], C())
    r = C()["rows"][0]; s(cmd="click", x=r[1], y=r[2]); check("a click on a line changes it", C()["record"], C()); keys("<Esc>"); s(cmd="click", x=8, y=400); check("a click beside it closes it", not C(), C())

    # ---- Claude's own line ----
    r = s(cmd="new_tab", profile="Claude", cwd=str(gt.ROOT / "work" / "notes")); wait(lambda: "pid" in " ".join(s(cmd="dump", tab=r["index"])["lines"]), 8)
    p = re.search(r"pid (\d+)", " ".join(s(cmd="dump", tab=r["index"])["lines"]))[1]
    line = subprocess.run(["powershell", "-NoProfile", "-Command", f"(Get-CimInstance Win32_Process -Filter 'ProcessId={p}').CommandLine"], capture_output=True, text=True, creationflags=0x08000000).stdout
    f = CFG.parent / "claude-vim.json"; j = json.loads(f.read_text(encoding="utf-8")) if f.exists() else {}
    check("a new chat gets them in Claude's line", "claude-vim.json" in line and j.get("editorMode") == "vim" and j.get("vimInsertModeRemaps") == {"jk": "<Esc>"}, (line, j))
    s(cmd="focus", tab=shell_tab()); keys("<C-S-x>"); pick(VIM); check("off again: you type", not V()["on"] and not V()["reading"] and "vim = false" in CFG.read_text(encoding="utf-8"), V())
finally:
    print(f"{ok} ok, {len(bad)} failed", bad)
    gt.stop(); CFG.write_text(plain, encoding="utf-8")
sys.exit(bool(bad))
