"""Test helper for Grace's test copy (--dev): start it alone, talk to its pipe, take pictures.

Each GT_NAME has its own window, settings folder, projects and pipe, so several can run at the
same time. It starts target/release/grace.exe (or the program in GT_EXE).

Everything it makes is in %TEMP%/grace-window-tests. The settings are not the user's, and
Claude is a stand-in that talks to nothing, so neither the user's Grace nor any real chat is
touched. That folder must be outside this repo: a project is found by its git folder.
"""
import ctypes, json, os, subprocess, sys, tempfile, time
from ctypes import wintypes
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
# Two runs at the same time need different GT_RUN, or they close each other's windows.
RUN = os.environ.get("GT_RUN", "")
OUT = Path(tempfile.gettempdir()).resolve() / f"grace-window-tests{RUN}"
NAME = os.environ.setdefault("GT_NAME", "main")
ROOT = OUT / NAME
EXE = Path(os.environ.get("GT_EXE") or REPO / "target" / "release" / "grace.exe")
SHOTS = OUT / "shots" / NAME
USER = f"gt{RUN}-{NAME}"
CLAUDE = ROOT / "claude"
u, g = ctypes.windll.user32, ctypes.windll.gdi32
u.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
u.FindWindowW.restype = wintypes.HWND
for f in (u.GetDC, u.GetWindowDC):
    f.restype = wintypes.HDC; f.argtypes = [wintypes.HWND]
g.CreateCompatibleDC.restype = wintypes.HDC; g.CreateCompatibleDC.argtypes = [wintypes.HDC]
g.CreateCompatibleBitmap.restype = wintypes.HBITMAP; g.CreateCompatibleBitmap.argtypes = [wintypes.HDC, ctypes.c_int, ctypes.c_int]
g.SelectObject.argtypes = [wintypes.HDC, wintypes.HGDIOBJ]; g.SelectObject.restype = wintypes.HGDIOBJ
g.DeleteObject.argtypes = [wintypes.HGDIOBJ]; g.DeleteDC.argtypes = [wintypes.HDC]; u.ReleaseDC.argtypes = [wintypes.HWND, wintypes.HDC]
u.PrintWindow.argtypes = [wintypes.HWND, wintypes.HDC, wintypes.UINT]
g.GetDIBits.argtypes = [wintypes.HDC, wintypes.HBITMAP, wintypes.UINT, wintypes.UINT, ctypes.c_void_p, ctypes.c_void_p, wintypes.UINT]
u.GetClientRect.argtypes = [wintypes.HWND, ctypes.c_void_p]
u.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
u.SetWindowPos.argtypes = [wintypes.HWND, wintypes.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, wintypes.UINT]


u.FindWindowExW.restype = wintypes.HWND
u.FindWindowExW.argtypes = [wintypes.HWND, wintypes.HWND, wintypes.LPCWSTR, wintypes.LPCWSTR]
u.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]


def own_clipboard():
    """Runs this script again in a hidden "window station" of its own. That has its own clipboard,
    so the clipboard of the person at the PC is not read and not changed. Call it before anything
    else. Only a program that is started in the station has its programs in there too: that is why
    it starts again, and does not just move over."""
    H, W, D = wintypes.HANDLE, wintypes.LPCWSTR, wintypes.DWORD
    w, k = ctypes.WinDLL("user32", use_last_error=True), ctypes.WinDLL("kernel32", use_last_error=True)
    w.CreateWindowStationW.restype = w.CreateDesktopW.restype = w.GetProcessWindowStation.restype = H
    w.CreateWindowStationW.argtypes = [W, D, D, ctypes.c_void_p]
    w.CreateDesktopW.argtypes = [W, W, ctypes.c_void_p, D, D, ctypes.c_void_p]
    w.SetProcessWindowStation.argtypes = [H]
    w.GetUserObjectInformationW.argtypes = [H, ctypes.c_int, ctypes.c_void_p, D, ctypes.c_void_p]

    def name(station):
        b = ctypes.create_unicode_buffer(260)
        w.GetUserObjectInformationW(station, 2, b, ctypes.sizeof(b), ctypes.byref(D()))
        return b.value

    normal = w.GetProcessWindowStation()
    if os.environ.get("GT_STATION"):
        assert name(normal) == os.environ["GT_STATION"], "this is not the clipboard for tests"
        return
    st = w.CreateWindowStationW(None, 0, 0xF037F, None)
    if not (st and w.SetProcessWindowStation(st)):
        raise SystemExit(f"no window station of its own: {ctypes.get_last_error()}")
    desk = w.CreateDesktopW("Default", None, None, 0, 0xF01FF, None)
    w.SetProcessWindowStation(normal)
    if not desk:
        raise SystemExit("no desktop of its own")

    class Startup(ctypes.Structure):  # Python's own one cannot name a desktop
        _fields_ = [("size", D), ("_1", ctypes.c_void_p), ("desktop", W), ("title", W), ("_2", D * 7), ("flags", D), ("_3", D), ("_4", ctypes.c_void_p), ("std", H * 3)]

    class Started(ctypes.Structure):
        _fields_ = [("process", H), ("thread", H), ("pid", D), ("tid", D)]

    os.environ["GT_STATION"] = name(st)
    k.GetStdHandle.restype = H
    std = (H * 3)(*[k.GetStdHandle(D(-10 - i & 0xFFFFFFFF)) for i in range(3)])
    for h in std:
        k.SetHandleInformation(H(h), 1, 1)
    how, new, code = Startup(desktop=name(st) + "\\Default", flags=0x100, std=std), Started(), D()
    how.size = ctypes.sizeof(how)
    line = ctypes.create_unicode_buffer(subprocess.list2cmdline([sys.executable, *sys.argv]))
    sys.stdout.flush()
    if not k.CreateProcessW(None, line, None, None, True, 0, None, None, ctypes.byref(how), ctypes.byref(new)):
        raise SystemExit(f"could not start again: {ctypes.get_last_error()}")
    k.WaitForSingleObject(H(new.process), D(0xFFFFFFFF))
    k.GetExitCodeProcess(H(new.process), ctypes.byref(code))
    sys.exit(code.value)


def stand_in(source, name="claude"):
    """Builds a stand-in for claude.exe (each in its own folder, the name must be claude.exe)."""
    src, exe = HERE / f"{source}.rs", OUT / source / f"{name}.exe"
    if not exe.exists() or exe.stat().st_mtime < src.stat().st_mtime:
        exe.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(["rustc", "-O", "--edition", "2021", "-o", str(exe), str(src)], check=True)
    return exe


def config(claude):
    """Settings with stand-ins for everything that would start a real program or a download."""
    ROOT.mkdir(parents=True, exist_ok=True)
    editor = ROOT / "fake-editor.cmd"  # writes what it was asked to open to editor.log
    editor.write_text('@>>"%~dp0editor.log" echo %2\n', newline="\r\n")
    # GT_CONSOLE=windows: with the console of Windows, not the one inside grace.exe (console.rs).
    own = str(os.environ.get("GT_CONSOLE") != "windows").lower()
    return (f"editor = '{editor.as_posix()}'\nvoice_engine = \"offline\"\nown_console = {own}\nlimits_every = 0\n"
            f'claude_command = "{claude.as_posix()}"\nnotify_popup = false\ndefault_profile = "Claude"\n'
            f'[[profiles]]\nname = "Claude"\ncommand = "{claude.as_posix()}"\n'
            '[[profiles]]\nname = "PowerShell"\ncommand = "powershell.exe -NoLogo -NoProfile"\n')


def projects():
    """Small projects to open tabs in: three git repos, a worktree of the first, plain folders."""
    w = ROOT / "work"
    if (w / "ready").exists():
        return
    for d in ("Harbor/src", "storefront/src", "pulse-term/src", "notes", "client-a/web", "client-b/web"):
        (w / d).mkdir(parents=True, exist_ok=True)
    git = lambda d, *a: subprocess.run(["git", "-C", str(w / d), "-c", "user.name=t", "-c", "user.email=t@t", *a], check=True, capture_output=True)
    for d in ("Harbor", "storefront", "pulse-term"):
        git(d, "init", "-q", "-b", "master")
    git("Harbor", "commit", "-q", "--allow-empty", "-m", "first")
    git("Harbor", "worktree", "add", "-q", "-b", "fix", str(w / "harbor-fix"))
    (w / "ready").write_text("")


def hwnd():
    """The window of THIS agent's test copy (others may run at the same time)."""
    try:
        pid = int((ROOT / "pid").read_text())
    except (OSError, ValueError):
        return None
    h = None
    while True:
        h = u.FindWindowExW(None, h, "GraceDevWindow", None)
        if not h:
            return None
        p = wintypes.DWORD()
        u.GetWindowThreadProcessId(h, ctypes.byref(p))
        if p.value == pid:
            return h


def send(**kw):
    """One command to the test copy's own pipe."""
    path = rf"\\.\pipe\grace-dev-{USER}"
    for _ in range(200):
        try:
            with open(path, "r+b", buffering=0) as p:
                p.write((json.dumps(kw) + "\n").encode())
                out = b""
                while not out.endswith(b"\n"):
                    part = p.read(65536)
                    if not part:
                        break
                    out += part
                return json.loads(out)
        except OSError:
            time.sleep(0.05)
    raise SystemExit("the test copy does not answer")


def settings():
    """The test copy's settings file. Never the real Claude: without it Grace would start that."""
    cfg = ROOT / "appdata" / "Grace-dev" / "config.toml"
    if not cfg.exists() or "fake" not in cfg.read_text(encoding="utf-8", errors="replace"):
        cfg.parent.mkdir(parents=True, exist_ok=True)
        cfg.write_text(config(stand_in("fake_claude")), encoding="utf-8")
    assert "fake_claude" in cfg.read_text(encoding="utf-8"), "the stand-in Claude is not set"
    # The settings stay from run to run, but GT_CONSOLE counts for this one.
    if want := os.environ.get("GT_CONSOLE"):
        rest = [l for l in cfg.read_text(encoding="utf-8").splitlines() if not l.startswith("own_console")]
        cfg.write_text("\n".join([f"own_console = {str(want != 'windows').lower()}", *rest]) + "\n", encoding="utf-8")
    # Nor does a test ask for limits by itself, also not with settings from an older run.
    t = cfg.read_text(encoding="utf-8")
    if not any(l.startswith("limits_every") for l in t.splitlines()):
        cfg.write_text("limits_every = 0\n" + t, encoding="utf-8")
    # A program from another folder (GT_EXE) would ask first if it should be installed.
    (cfg.parent / "run_only.json").write_text(json.dumps([str(EXE.parent)]))


def launch(*args, exe=EXE, env={}, **how):
    """The only way a test may start Grace. When it finds CLAUDECODE (a test that Claude runs has
    it), it goes back to the user's own variables: then it would use the real settings and the
    real Claude. So no CLAUDE variable goes along. The folders that the installer uses are the
    test's own too."""
    all = {k: v for k, v in os.environ.items() if not k.startswith("CLAUDE")}
    all.update(APPDATA=str(ROOT / "appdata"), LOCALAPPDATA=str(ROOT / "localappdata"), CLAUDE_CONFIG_DIR=str(CLAUDE), USERNAME=USER)
    (ROOT / "localappdata").mkdir(parents=True, exist_ok=True)
    all.update(env)
    return subprocess.Popen([str(exe), "--dev", *args], env=all, cwd=str(ROOT), **how)


def start(width=1280, height=780):
    if hwnd():
        raise SystemExit("a test copy already runs")
    (ROOT / "appdata").mkdir(parents=True, exist_ok=True)
    (CLAUDE / "sessions").mkdir(parents=True, exist_ok=True)
    settings()
    projects()
    p = launch()
    (ROOT / "pid").write_text(str(p.pid))
    for _ in range(100):
        if hwnd():
            break
        time.sleep(0.05)
    size(width, height)
    # The tests count in pixels at 100%, also on a screen that is set to 125%.
    send(cmd="scale", to=1.0)
    return p


def size(w, h):
    # Behind everything, without taking the keyboard.
    u.SetWindowPos(hwnd(), wintypes.HWND(1), 40, 40, w, h, 0x0010)
    time.sleep(0.15)


def asked():
    """The question (dialog.rs) that is open now, or None."""
    q = send(cmd="ask")
    return q if q and q.get("open") else None


def answer_box(yes=True):
    """Answers the open question with a click on its button. False: nothing is asked."""
    if not asked():
        return False
    time.sleep(0.05)  # its place is known after the first picture of it
    b = next(b for b in asked()["buttons"] if (b["id"] == 2) != yes)
    send(cmd="click", x=b["x"], y=b["y"])
    time.sleep(0.2)
    return True


def stop():
    h = hwnd()
    if h:
        for f in (CLAUDE / "sessions").glob("*.json"):
            j = json.loads(f.read_text()); j.update(status="idle", waitingFor=""); f.write_text(json.dumps(j))
        # A test that failed can leave a question open.
        while (q := asked()) and "Close Grace" not in q["title"]:
            answer_box(False)
        if not answer_box():
            time.sleep(1.3)
            u.PostMessageW(h, 0x0010, 0, 0)
        for _ in range(60):
            if not hwnd():
                return
            time.sleep(0.05)
        raise SystemExit("the test copy did not close")


def shot(name):
    from PIL import Image
    h = hwnd()
    r = wintypes.RECT(); u.GetClientRect(h, ctypes.byref(r))
    w, ht = r.right, r.bottom
    dc = u.GetDC(h); mem = g.CreateCompatibleDC(dc); bmp = g.CreateCompatibleBitmap(dc, w, ht)
    g.SelectObject(mem, bmp)
    u.PrintWindow(h, mem, 3)  # client area only, with what Direct2D drew
    head = ctypes.create_string_buffer(40)
    ctypes.memmove(head, (ctypes.c_int32 * 3)(40, w, -ht), 12)
    ctypes.memmove(ctypes.addressof(head) + 12, (ctypes.c_int16 * 2)(1, 32), 4)
    buf = ctypes.create_string_buffer(w * ht * 4)
    g.GetDIBits(mem, bmp, 0, ht, buf, head, 0)
    g.DeleteObject(bmp); g.DeleteDC(mem); u.ReleaseDC(h, dc)
    SHOTS.mkdir(parents=True, exist_ok=True)
    out = SHOTS / f"{name}.png"
    Image.frombuffer("RGB", (w, ht), buf, "raw", "BGRX", 0, 1).save(out)
    return out
