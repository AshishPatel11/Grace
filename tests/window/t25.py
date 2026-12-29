"""Hindi and other scripts whose letters join (script.rs), and the newer console Grace brings along (console.rs).
A stand-in writes them like Claude does: each word goes to its own column, and a small sign has no column."""
import json, os, re, shutil, subprocess, sys, time, unicodedata as u
import gt
ok = 0; bad = []
def check(name, cond, extra=""):
    global ok
    if cond: ok += 1
    else: bad.append(name); print("FAIL", name, extra)
def wait(f, secs=10):
    end = time.time() + secs
    while time.time() < end:
        r = f()
        if r: return r
        time.sleep(.05)
    return f()
def free(f):
    """Grace just ended: Windows can hold its files a moment longer."""
    def go():
        try: f(); return True
        except PermissionError: return False
    assert wait(go), "a file of the test copy is still in use"
S = gt.send; DATA = gt.ROOT / "appdata" / "Grace-dev"; HOME = gt.ROOT / "localappdata" / "Grace-dev" / "console"; W = gt.ROOT / "work" / "notes"
ROWS = ["हाँ बोलिए, पर मैं थोड़ा परेशान हूँ।", "परेशान क्यों हैं? क्या बच्चे की पढ़ाई को लेकर कोई खास चिंता है?", "दूसरा बिंदु: क्लास का समय और test ठीक है जी।", "ไทย ภาษา, plain words, é and 中文 ✅ end"]
bare = lambda t: "".join(c for c in t if u.category(c) != "Mn")   # what "dump" gives: the letters without their small signs
wide = lambda t: sum(2 if u.east_asian_width(c) in "WF" else 1 for c in bare(t))
# A letter with two columns (中, ✅) has an empty cell behind it in what "dump" gives.
tight = lambda l: re.sub(r"(.) ", lambda m: m[1] if u.east_asian_width(m[1]) in "WF" else m[0], l)
END = 100
(W := W).mkdir(parents=True, exist_ok=True)
(W / "say.py").write_text(f"""import sys
rows = {ROWS!r}
import unicodedata as u
wide = lambda t: sum(0 if u.category(c) == 'Mn' else 2 if u.east_asian_width(c) in 'WF' else 1 for c in t)
out = '\\x1b[2J\\x1b[H'
for r in rows:
    x = 3; out += '\\u2502'
    for w in r.split(' '):
        out += f'\\x1b[{{x}}G    \\x1b[{{x}}G{{w}}'; x += wide(w) + 1
    out += f'\\x1b[{END}G\\u2502\\r\\n'
sys.stdout.reconfigure(encoding='utf-8'); sys.stdout.write(out + 'that is all\\r\\n'); sys.stdout.flush()
""", encoding="utf-8")
def own(on):
    c = DATA / "config.toml"; t = "\n".join(l for l in c.read_text(encoding="utf-8").splitlines() if not l.startswith("own_console"))
    c.write_text(f"own_console = {str(on).lower()}\n{t}\n", encoding="utf-8")
def say():
    i = S(cmd="new_tab", profile="PowerShell", cwd=str(W))["index"]; time.sleep(1); S(cmd="send", tab=i, text="python say.py\r")
    L = wait(lambda: (lambda l: l if any(x.startswith("that is all") for x in l) else None)(S(cmd="dump", tab=i)["lines"]), 15); return i, L or []
def loaded():
    pid = (gt.ROOT / "pid").read_text(); out = subprocess.run(["powershell", "-NoProfile", "-Command", f"(Get-Process -Id {pid}).Modules.FileName; Get-CimInstance Win32_Process -Filter 'ParentProcessId={pid}' | ForEach-Object {{ 'child ' + $_.Name }}"], capture_output=True, text=True).stdout.lower().splitlines()
    return [l.strip() for l in out if l.strip().endswith("conpty.dll")], sorted({l[6:].strip() for l in out if l.startswith("child ")})

if gt.hwnd(): gt.stop()
gt.settings(); gt.projects(); shutil.rmtree(HOME, ignore_errors=True); (DATA / "grace.log").unlink(missing_ok=True)
try:
    gt.start(1280, 780); i, L = say()
    dll, kids = loaded(); check("Grace's own console is loaded, from its own folder", len(dll) == 1 and dll[0].startswith(str(HOME).lower()), dll); check("and it runs", "openconsole.exe" in kids and "conhost.exe" not in kids, kids)
    for n, r in enumerate(ROWS):
        l = tight(L[n]) if len(L) > n else ""; words = re.sub(r" +", " ", l.strip("│ ")); check(f"row {n + 1}: every letter is there", words == re.sub(r" +", " ", bare(r)), (words, bare(r)))
        check(f"row {n + 1}: the right border is in its column", l.endswith("│") and wide(l) == END, (wide(l), l))
    print(gt.shot("n1_scripts")); S(cmd="scale", to=2.0); gt.size(1800, 900); time.sleep(.3); gt.shot("n2_double"); S(cmd="scale", to=1.0)
    # the same words in an open file
    (W / "words.md").write_text("# हिंदी\n\n" + "\n".join(ROWS) + "\n", encoding="utf-8"); S(cmd="open_file", path=str(W / "words.md")); time.sleep(.6); gt.size(1280, 780); print(gt.shot("n3_file"))
    log = DATA / "grace.log"; check("nothing in the log", "console:" not in (log.read_text(encoding="utf-8", errors="replace") if log.exists() else ""))
    gt.stop()

    # a changed file is never loaded: it is put right first
    f = next(HOME.glob("*/conpty.dll")); good = f.read_bytes(); free(lambda: f.write_bytes(b"MZ something else")); (HOME / "0.9").mkdir(); (HOME / "0.9" / "conpty.dll").write_bytes(b"old")
    gt.start(1280, 780); i, L = say(); check("a changed file is put right again", f.read_bytes() == good and loaded()[1].count("openconsole.exe") == 1, loaded()); check("the files of an older version are gone", not (HOME / "0.9").exists())
    gt.stop()

    # switched off: the console of Windows
    own(False); gt.start(1280, 780); i, L = say(); dll, kids = loaded(); check("switched off: Windows' own console", not dll and "conhost.exe" in kids and "openconsole.exe" not in kids and L, (dll, kids)); gt.stop()

    # a folder where Grace cannot write: it still works, with the console of Windows
    own(True); free(lambda: shutil.rmtree(HOME)); HOME.write_text("a file, not a folder"); gt.start(1280, 780); i, L = say(); dll, kids = loaded(); check("no place for the files: tabs work anyway", not dll and L, (dll, kids)); check("and the log says why", "console:" in (DATA / "grace.log").read_text(encoding="utf-8", errors="replace"))
finally:
    gt.stop(); HOME.is_file() and HOME.unlink(); own(True)
print(f"{ok} ok, {len(bad)} failed", bad); sys.exit(bool(bad))
