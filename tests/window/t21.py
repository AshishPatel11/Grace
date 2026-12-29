"""Minimize, maximize and restore with Grace's own buttons: what it draws has the window's size.
(Another size: Windows stretches the picture, and all letters look big and unclear.)
A maximized window comes to the front, so this runs on a desktop of its own that nobody sees."""
import sys, time
import gt
gt.own_clipboard()
s = gt.send; ok = 0; bad = []
def check(name, cond, extra=""):
    global ok
    if cond: ok += 1; print("ok  ", name)
    else: bad.append(name); print("FAIL", name, extra)
MIN, MAX = 8, 9
def press(hit):
    """A click on a button of the title bar, as Windows sends it."""
    h = gt.hwnd()
    for m in (0x00A1, 0x00A2): gt.u.PostMessageW(h, m, hit, 0)
    time.sleep(.5)
def look(name, big):
    z = s(cmd="sizes"); col = z["panes"][0]
    check(f"{name}: the window", z["maximized"] == big, z)
    # Only the sidebar and the edges are beside the pane.
    check(f"{name}: the page fills it", z["window"][0] - col[1] < 320, z)
    check(f"{name}: the lines fill the page", 0 <= col[1] - col[0] * col[2] < 60, z)
    # On a desktop that nobody sees, Windows may not ask for a picture at all.
    check(f"{name}: the picture has its size", z["picture"] in (None, [round(v) for v in z["window"]]), z)
    return z

if gt.hwnd(): gt.stop()
gt.start(900, 560); assert gt.hwnd(); time.sleep(.5)
small = look("at first", False)
press(MAX); big = look("maximize", True); check("it is bigger now", big["window"][0] > small["window"][0], (small, big))
press(MAX); back = look("restore", False); check("as before", back["window"] == small["window"], (small, back))
press(MAX); press(MIN); gt.u.ShowWindow(gt.hwnd(), 9); time.sleep(.5); look("maximized, minimized, back", True)
# The same with Windows' own command (a double click on the title bar, Win+Up).
gt.u.PostMessageW(gt.hwnd(), 0x0112, 0xF120, 0); time.sleep(.5); look("restored by Windows", False)
gt.u.PostMessageW(gt.hwnd(), 0x0112, 0xF030, 0); time.sleep(.5); look("maximized by Windows", True)
print(f"{ok} ok, {len(bad)} failed", bad); gt.stop(); sys.exit(bool(bad))
