"""The installer inside grace.exe: the question at the start, install, update while Grace runs,
uninstall. The test copy installs as "Grace-dev", in this test's own folders. Its line in Windows'
list of apps is the only thing outside of them; the test removes it."""
import ctypes, json, os, shutil, subprocess, sys, time, winreg
from ctypes import wintypes
import gt
from t4_help import chat
R = gt.ROOT; DATA = R / "appdata" / "Grace-dev"; HOME = R / "localappdata" / "Programs" / "Grace-dev"; EXE = HOME / "grace.exe"
LINK = R / "appdata/Microsoft/Windows/Start Menu/Programs/Grace-dev.lnk"; TEMP = R / "temp"; USER = R / "home"
KEY = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Grace-dev"
ENV = dict(TEMP=str(TEMP), TMP=str(TEMP), USERPROFILE=str(USER))
u = gt.u; ok = 0; bad = []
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

# ---- the installer's box
u.SendMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
def windows(cls):
    h = None; out = []
    while True:
        h = u.FindWindowExW(None, h, cls, None)
        if not h: return out
        p = wintypes.DWORD(); u.GetWindowThreadProcessId(h, ctypes.byref(p)); out.append((h, p.value))
ASK = "GraceDevAskWindow"
def box(p): return wait(lambda: next((h for h, pid in windows(ASK) if pid == p.pid and u.IsWindowVisible(h)), None), 8)
def press(p, button, tick=False):
    h = box(p); assert h, "no box"
    if tick: u.SendMessageW(h, 0x0111, 3, 0)
    u.PostMessageW(h, 0x0111, button, 0)       # the test copy takes a button's number (dialog.rs)
    wait(lambda: not u.IsWindow(h)); return h
def key(p, *keys):
    h = box(p); assert h, "no box"
    for k in keys: u.PostMessageW(h, 0x0100, k, 0)
    return h
YES, RUN, CANCEL, CLOSE = 100, 101, 2, 2
ESC, ENTER, TAB, SPACE, DOWN_KEY = 27, 13, 9, 32, 40
def picture(p, name):
    h = box(p); time.sleep(.4); real = gt.hwnd; gt.hwnd = lambda: h
    try: print(gt.shot(name))
    finally: gt.hwnd = real

# ---- what is installed
def reg():
    try: k = winreg.OpenKey(winreg.HKEY_CURRENT_USER, KEY)
    except OSError: return None
    with k: return {winreg.EnumValue(k, i)[0]: winreg.EnumValue(k, i)[1] for i in range(winreg.QueryInfoKey(k)[1])}
def files(): return sorted(f.name for f in HOME.iterdir()) if HOME.exists() else []
def version(src, to, v):
    """A copy of grace.exe that says it is another version."""
    b = bytearray(src.read_bytes()); i = b.rindex(b"\xbd\x04\xef\xfe\x00\x00\x01\x00")  # the last one: the files of console.rs are inside too
    b[i + 8:i + 12] = v[1].to_bytes(2, "little") + v[0].to_bytes(2, "little"); to.parent.mkdir(parents=True, exist_ok=True); to.write_bytes(b)
def quiet(what, exe=None):
    p = gt.launch(what, "--quiet", exe=exe or DOWN, env=ENV, stdout=subprocess.PIPE); out = p.communicate(timeout=60)[0].decode()
    return p.returncode, out.strip()
def window_of(exe):
    """The pid of the test window that runs from this file."""
    k = ctypes.windll.kernel32; k.OpenProcess.restype = wintypes.HANDLE
    for h, pid in windows("GraceDevWindow"):
        p = k.OpenProcess(0x1000, False, pid); buf = ctypes.create_unicode_buffer(600); n = wintypes.DWORD(600)
        if p and k.QueryFullProcessImageNameW(wintypes.HANDLE(p), 0, buf, ctypes.byref(n)) and os.path.normcase(buf.value) == os.path.normcase(str(exe)): k.CloseHandle(wintypes.HANDLE(p)); return pid
def adopt(pid): (R / "pid").write_text(str(pid)); wait(gt.hwnd); gt.send(cmd="list")

# Nothing of the user's may be in reach.
assert all(str(R) in str(p) for p in (DATA, HOME, LINK, TEMP, USER)) and "Grace-dev" in KEY
if gt.hwnd(): gt.stop()
for d in (DATA, HOME.parents[1], TEMP, USER, R / "downloads", R / "other"): shutil.rmtree(d, ignore_errors=True)
LINK.unlink(missing_ok=True); subprocess.run(["reg", "delete", "HKCU\\" + KEY, "/f"], capture_output=True)
for d in (TEMP, USER, R / "downloads", R / "other"): d.mkdir(parents=True)
DOWN = R / "downloads" / "grace.exe"; shutil.copyfile(gt.EXE, DOWN); gt.CLAUDE.mkdir(exist_ok=True); (gt.CLAUDE / "sessions").mkdir(exist_ok=True)
gt.settings(); (DATA / "run_only.json").unlink(); gt.projects(); mine = (DATA / "config.toml").read_bytes()
# A browser marks what it downloads.
open(str(DOWN) + ":Zone.Identifier", "w").write("[ZoneTransfer]\nZoneId=3\n")
try:
    # ---- the question
    p = gt.launch(exe=DOWN, env=ENV); check("a downloaded file asks", box(p)); picture(p, "i1_install")
    press(p, CANCEL); check("closed: nothing runs, nothing is installed", wait(lambda: p.poll() == 0) and not HOME.exists() and reg() is None and not window_of(DOWN), (p.poll(), files()))
    p = gt.launch(exe=DOWN, env=ENV); key(p, ESC); check("Esc closes it too", wait(lambda: p.poll() == 0) and not HOME.exists())
    p = gt.launch(exe=DOWN, env=ENV); key(p, DOWN_KEY, ENTER); check("only run it: it runs from there", wait(lambda: window_of(DOWN) == p.pid) and not HOME.exists()); adopt(p.pid); gt.stop()
    p = gt.launch(exe=DOWN, env=ENV); check("not asked again for that folder", wait(lambda: window_of(DOWN) == p.pid) and not [1 for _, pid in windows(ASK) if pid == p.pid]); adopt(p.pid); gt.stop()
    # A build of your own never asks: every other test starts one, and none of them has a box.
    other = R / "other" / "grace.exe"; shutil.copyfile(gt.EXE, other); p = gt.launch(exe=other, env=ENV); check("another folder asks", box(p))

    # ---- install, from that box
    press(p, YES); check("install: the program ends", wait(lambda: p.poll() == 0), p.poll()); pid = wait(lambda: window_of(EXE)); check("and the installed Grace opens", pid)
    check("the file is the same, without the mark from the internet", EXE.read_bytes() == other.read_bytes() and not os.path.exists(str(EXE) + ":Zone.Identifier")); check("nothing else in the folder", files() == ["grace.exe"], files())
    j = reg(); size = EXE.stat().st_size // 1024; check("Windows' list of apps", j and j["DisplayName"] == "Grace-dev" and j["Publisher"] == "Grace" and j["EstimatedSize"] == size and j["DisplayIcon"] == str(EXE) and j["DisplayVersion"] and j["UninstallString"] == f'"{EXE}" --dev --uninstall' and j["QuietUninstallString"] == f'"{EXE}" --dev --uninstall --quiet', j)
    ps = f"$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{LINK}'); $s.TargetPath+'|'+$s.Arguments+'|'+$s.WorkingDirectory"
    got = subprocess.run(["powershell", "-NoProfile", "-Command", ps], capture_output=True, text=True).stdout.strip(); check("the Start menu shortcut", LINK.exists() and got.lower() == f"{EXE}|--dev|{USER}".lower(), got)
    adopt(pid); gt.stop()
    p = gt.launch(exe=other, env=ENV); check("the same version is installed: not asked", wait(lambda: window_of(other) == p.pid)); adopt(p.pid); gt.stop()

    # ---- update while Grace runs
    version(gt.EXE, EXE, (0, 0)); p = gt.launch(exe=EXE, env=ENV); wait(lambda: window_of(EXE)); adopt(p.pid); i = chat(R / "work" / "notes", "Release notes"); open_tabs = len(gt.send(cmd="list")["tabs"])
    q = gt.launch(exe=other, env=ENV); check("an older version is installed: asks to update", box(q)); picture(q, "i2_update"); press(q, YES)
    check("says that a new start finishes it", box(q)); picture(q, "i3_updated"); press(q, CLOSE); check("the update ends well", wait(lambda: q.poll() == 0), q.poll())
    check("the new file is in place, the old one aside", EXE.read_bytes() == other.read_bytes() and files() == ["grace.exe", "grace.replaced0.exe"], files())
    now = gt.send(cmd="list")["tabs"]; check("the open Grace and its chat went on", p.poll() is None and len(now) == open_tabs and "stand-in chat" in " ".join(gt.send(cmd="dump", tab=i)["lines"]), now)
    code, out = quiet("--install"); check("quiet update of a running Grace", code == 0 and "start it again" in out, (code, out))
    check("settings are as they were", (DATA / "config.toml").read_bytes() == mine)

    # ---- uninstall while Grace runs: not possible, and nothing is closed or removed
    code, out = quiet("--uninstall", EXE); check("quiet uninstall while it runs: code 3", code == 3 and "Close it first" in out, (code, out)); check("nothing was removed", p.poll() is None and EXE.exists() and LINK.exists() and reg())
    q = gt.launch("--uninstall", exe=EXE, env=ENV); picture(q, "i4_uninstall"); press(q, CANCEL); check("uninstall, cancelled: code 2", wait(lambda: q.poll() == 2), q.poll())
    q = gt.launch("--uninstall", exe=EXE, env=ENV); h = press(q, YES); check("it says that Grace is open", wait(lambda: box(q) not in (None, h))); picture(q, "i5_open"); check("and waits", q.poll() is None and EXE.exists())
    gt.stop(); wait(lambda: p.poll() is not None); (DATA / "keep").mkdir(); (DATA / "keep" / "chat.jsonl").write_text("{}"); speech = R / "localappdata/Grace-dev/whisper"; speech.mkdir(parents=True); (speech / "model.bin").write_text("x")
    press(q, YES); check("Grace closed, tried again: removed", wait(lambda: q.poll() == 0), q.poll())
    check("folder, shortcut, speech engine and list are clean", not HOME.exists() and not LINK.exists() and reg() is None and not speech.parent.exists(), (files(), reg()))
    check("settings and saved tabs are still there", (DATA / "config.toml").read_bytes() == mine and (DATA / "session.json").exists())
    check("nothing stays in Temp", wait(lambda: not list(TEMP.glob("grace-removed*")), 20), list(TEMP.iterdir()))

    # ---- quiet, from start to end
    code, out = quiet("--install"); check("quiet install", code == 0 and "is installed" in out and EXE.exists() and LINK.exists() and reg() and not window_of(EXE), (code, out))
    p = gt.launch(exe=EXE, env=ENV); check("the installed one never asks", wait(lambda: window_of(EXE) == p.pid)); adopt(p.pid); gt.stop()
    code, out = quiet("--uninstall", EXE); check("quiet uninstall keeps the settings", code == 0 and "settings are still in" in out and not HOME.exists() and not LINK.exists() and reg() is None and (DATA / "config.toml").exists(), (code, out, files()))
    code, out = quiet("--uninstall"); check("removed twice is fine too", code == 0, (code, out))
    # ---- and with the settings
    quiet("--install"); q = gt.launch("--uninstall", exe=EXE, env=ENV); key(q, TAB, SPACE); time.sleep(.3); picture(q, "i6_ticked"); key(q, ENTER); check("with the box ticked the settings go too", wait(lambda: q.poll() == 0) and not (DATA / "config.toml").exists() and not (DATA / "session.json").exists(), q.poll())
    check("a folder that is not Grace's stays, and Claude's folder too", (DATA / "keep" / "chat.jsonl").exists() and (gt.CLAUDE / "projects" / "x").exists())
    check("nothing stays in Temp", wait(lambda: not list(TEMP.glob("grace-removed*")), 20), list(TEMP.iterdir()))
finally:
    for h, pid in windows("GraceDevWindow"):
        if any(window_of(e) == pid for e in (EXE, DOWN, R / "other" / "grace.exe")): adopt(pid); gt.stop()
    subprocess.run(["reg", "delete", "HKCU\\" + KEY, "/f"], capture_output=True)
print(f"{ok} ok, {len(bad)} failed", bad); sys.exit(bool(bad))
