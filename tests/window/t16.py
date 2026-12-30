"""The first start on a PC without Claude Code and without Git, with the normal settings: the tab
says what to do, and Claude is found after you installed it, also by npm. No real Claude can be
reached: PATH has only Windows' own folders in it, and the home folder is the test's."""
import os, shutil, sys, time, wave
from pathlib import Path
import gt
s = gt.send; R = gt.ROOT; DATA = R / "appdata" / "Grace-dev"; USER = R / "home"; NPM = R / "npm"; FAKE = gt.stand_in("fake_claude")
ok = 0; bad = []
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
root = Path(os.environ["SystemRoot"]); WIN = [root / "System32", root, root / "System32/WindowsPowerShell/v1.0"]
def first_start(*more):
    path = [str(p) for p in [*WIN, *more]]; assert not any((Path(p) / f"claude{e}").exists() for p in path if p != str(NPM) for e in (".exe", ".cmd", "")), path
    for f in ("session.json", "session.copy.json", "projects.json"): (DATA / f).unlink(missing_ok=True)
    p = gt.launch(env=dict(PATH=os.pathsep.join(path), USERPROFILE=str(USER))); (R / "pid").write_text(str(p.pid)); wait(gt.hwnd); gt.size(1000, 640); s(cmd="scale", to=1.0); return p
def dump(i=1): return s(cmd="dump", tab=i)
def claude(): return next(t["index"] for t in s(cmd="list")["tabs"] if t["title"] == "Claude")  # tabs are sorted by project
def text(i=1): return "\n".join(dump(i)["lines"])
def click(x, y): s(cmd="mouse", do="down", x=x, y=y); s(cmd="mouse", do="up", x=x, y=y)
def runs(i=1): return wait(lambda: "stand-in chat" in text(i))

if gt.hwnd(): gt.stop()
for d in (USER, NPM): shutil.rmtree(d, ignore_errors=True); d.mkdir(parents=True)
gt.CLAUDE.mkdir(parents=True, exist_ok=True); gt.settings(); gt.projects()
# Everything else is as on a new PC. (The normal voice engine would start a download.)
(DATA / "config.toml").write_text('voice_engine = "offline"\nnotify_popup = false\n')
try:
    first_start(); wait(lambda: dump().get("setup_link")); time.sleep(.4); link = dump().get("setup_link"); check("no Claude: the tab has a card with a link", link and dump()["sleeping"], dump()); gt.shot("f1_no_claude")
    click(link[0] + 5, link[1] + 5); check("a click on it opens the setup page", "setup page" in (dump()["toast"] or "")); check("and does not try to start Claude", dump().get("setup_link"))
    s(cmd="key", vk=13); time.sleep(.4); check("Enter, still no Claude: the same card", wait(lambda: dump().get("setup_link")), dump())
    r = s(cmd="new_tab", profile="PowerShell"); check("a shell works without Claude, in your own folder", wait(lambda: str(USER).lower() in text(r["index"]).lower(), 15), text(r["index"]))
    # Without Git there is nothing to compare, and Grace says why.
    n = s(cmd="new_tab", profile="PowerShell", cwd=str(R / "work" / "storefront"))["index"]; time.sleep(.5); d = s(cmd="diff", tab=n); check("no Git: it says so", not d["ok"] and "git-scm.com" in (d["toast"] or ""), d)
    # Anthropic's installer: ~\.local\bin, not in PATH. Grace is still open.
    (USER / ".local/bin").mkdir(parents=True); shutil.copy(FAKE, USER / ".local/bin/claude.exe"); i = claude(); s(cmd="focus", tab=i); s(cmd="key", vk=13); check("installed meanwhile: Enter starts it", runs(i), text(i))
    m = s(cmd="new_tab", profile="PowerShell")["index"]; time.sleep(2); s(cmd="send", tab=m, text="(Get-Command claude).Source\r"); check("a new shell finds claude", wait(lambda: r".local\bin\claude.exe" in "".join(dump(m)["lines"]), 10), text(m)); gt.stop()

    # npm: a claude.cmd in PATH, no .exe
    # Its program ends a moment after the window: until then Windows does not let it go.
    wait(lambda: shutil.rmtree(USER / ".local", ignore_errors=True) or not (USER / ".local").exists()); (NPM / "claude.cmd").write_text(f'@"{FAKE}" %*\n', newline="\r\n")
    first_start(NPM); check("npm's claude.cmd starts", runs(), text()); check("the tab knows that it is Claude", wait(lambda: s(cmd="thumbs")["tools"])); gt.stop()

    # Claude ends at once with an error: it stays readable, and Enter tries again
    (NPM / "claude.cmd").write_text("@echo Something is wrong here\n@exit /b 1\n", newline="\r\n")
    first_start(NPM); check("it ended at once: the words stay", wait(lambda: "Something is wrong here" in text()), text()); time.sleep(.5); gt.shot("f2_ended")
    (NPM / "claude.cmd").write_text(f'@"{FAKE}" %*\n', newline="\r\n"); s(cmd="key", vk=13); check("Enter tries again", runs(), text()); gt.stop()

    # ---- the mic. Its speech model is big: nothing is downloaded before you click the mic.
    # (The test copy never downloads: whisper.rs says "the test copy downloads nothing".)
    MODEL = R / "localappdata/Grace/whisper"; shutil.rmtree(MODEL.parent, ignore_errors=True); (DATA / "config.toml").write_text("notify_popup = false\n")
    mic = lambda: s(cmd="voice_state"); toast = lambda: mic().get("toast") or ""
    first_start(NPM); runs(); time.sleep(2.5); check("a first start downloads nothing", not mic()["downloading"] and not MODEL.exists() and "model" not in toast(), mic())
    s(cmd="voice_hold", down=True); time.sleep(.2); s(cmd="voice_hold", down=False); time.sleep(.8); check("a tap on Right Alt: nothing", "model" not in toast() and not MODEL.exists(), mic())
    s(cmd="voice_hold", down=True); s(cmd="key", vk=0x45); time.sleep(.8); s(cmd="voice_hold", down=False); check("AltGr with a letter: nothing", "model" not in toast() and not MODEL.exists(), mic())
    s(cmd="voice_hold", down=True); check("Right Alt held: it says how", wait(lambda: "Click the mic button to download it" in toast(), 3) and "about 157 MB" in toast(), mic()); gt.shot("f3_right_alt"); s(cmd="voice_hold", down=False); check("and downloads nothing", not mic()["downloading"] and not MODEL.exists())
    b = s(cmd="thumbs")["tools"][0]["mic"]; click(b[0] + b[2] / 2, b[1] + b[3] / 2); check("a click on the mic starts the download and says how big it is", toast().startswith("Downloading the speech model for the mic (about 157 MB)"), mic()); gt.shot("f4_mic")
    s(cmd="voice_hold", down=True); check("Right Alt meanwhile: how far it is", wait(lambda: "% of 157 MB" in toast(), 3), mic()); s(cmd="voice_hold", down=False)
    check("it failed: Grace says so", wait(lambda: "could not be downloaded" in toast(), 5) and not mic()["downloading"], mic()); gt.stop()
    # A PC that has the model: as before. (Files of the right size; no words come out of these.)
    exe = MODEL / next(l.split('"')[1] for l in (gt.REPO / "src/whisper.rs").read_text(encoding="utf-8").splitlines() if l.startswith("const ENGINE_DIR")) / "Release/whisper-cli.exe"; exe.parent.mkdir(parents=True, exist_ok=True); shutil.copy(FAKE, exe)
    for f, size in (("ggml-base.en.bin", 147_964_211), ("ggml-silero-v5.1.2.bin", 885_098)):
        with open(MODEL / f, "wb") as out: out.truncate(size)
    with wave.open(str(R / "quiet.wav"), "wb") as w: w.setnchannels(1); w.setsampwidth(2); w.setframerate(16000); w.writeframes(b"\0" * 64000)
    first_start(NPM); runs(); check("with the model: no word about it", "model" not in toast()); s(cmd="voice_hold", down=True, wav=(R / "quiet.wav").as_posix()); check("Right Alt listens at once", mic()["listening"] and mic()["hold"], mic()); s(cmd="voice_hold", down=False)
finally:
    if gt.hwnd(): gt.stop()
    shutil.rmtree(R / "localappdata/Grace", ignore_errors=True)
print(f"{ok} ok, {len(bad)} failed", bad); sys.exit(bool(bad))
