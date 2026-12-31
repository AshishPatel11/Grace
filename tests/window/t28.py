"""Claude redraws while you type: Grace shows whole frames only (console.rs, pane.rs).
A stand-in sends each redraw in three pieces. With Grace's own console nobody ever sees a piece. With
the one of Windows the marks for a frame do not arrive, so there it must see pieces: that shows
the test really can tell."""
import re, time
import gt
ok = 0; bad = []
def check(name, cond, extra=""):
    global ok
    if cond: ok += 1
    else: bad.append(name); print("FAIL", name, extra)
S = gt.send; CFG = gt.ROOT / "appdata" / "Grace-dev" / "config.toml"
def look(i):
    d = S(cmd="dump", tab=i); l = d["lines"]; row = l[4].rstrip() if len(l) > 4 else ""
    return row, tuple(d["cursor"]), "SHOW_CURSOR" in d["mode"], (re.findall(r"working (\d+)", "\n".join(l)) or [None])[0]
def watch(i, typing=""):
    """Looks again and again, and types in between. Gives the pieces it saw."""
    pieces, frames, n, keys, end = [], set(), 0, list(typing), time.time() + 4
    while time.time() < end:
        if keys and n % 15 == 14: S(cmd="type", text=keys.pop(0))
        row, cur, shown, f = look(i); n += 1; frames.add(f)
        if not (shown and row.startswith("❯ hello") and cur == (4, len(row))): pieces.append((row, cur, shown))
    return pieces, len(frames), n
if gt.hwnd(): gt.stop()
gt.settings(); gt.projects(); F = gt.stand_in("fake_frames"); before = CFG.read_text(encoding="utf-8")
try:
    for own in (True, False):
        (CFG.parent / "session.json").unlink(missing_ok=True); (CFG.parent / "session.copy.json").unlink(missing_ok=True)
        t = "\n".join(l for l in gt.config(gt.stand_in("fake_claude")).splitlines() if not l.startswith("own_console"))
        CFG.write_text(f'own_console = {str(own).lower()}\n{t}\n[[profiles]]\nname = "Frames"\ncommand = "{F.as_posix()}"\n', encoding="utf-8")
        gt.start(1180, 760); i = S(cmd="new_tab", profile="Frames")["index"]
        end = time.time() + 10
        while time.time() < end and not look(i)[0].startswith("❯ hello"): time.sleep(.1)
        pieces, frames, n = watch(i, "abcdefgh" if own else ""); print("own console" if own else "Windows' console", ":", len(pieces), "pieces in", n, "looks,", frames, "frames")
        check("it looked at many frames", frames > 20 and n > 60, (frames, n))
        if own:
            check("never half a frame, never without the cursor", not pieces, pieces[:4])
            time.sleep(.5); check("every typed letter is there", look(i)[0] == "❯ helloabcdefgh", look(i))
        else: check("without the marks there are pieces: the test can see them", len(pieces) > 5, len(pieces))
        gt.stop()
finally:
    if gt.hwnd(): gt.stop()
    CFG.write_text(before, encoding="utf-8")
print(ok, "ok,", len(bad), "failed", bad)
