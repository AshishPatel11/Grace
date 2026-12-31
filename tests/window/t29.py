"""Links to files with spaces in the path (links.rs): the mouse over them, a click, and a path that goes on in the next row."""
import time
import gt
ok = 0; bad = []
def check(name, cond, extra=""):
    global ok
    if cond: ok += 1
    else: bad.append(name); print("FAIL", name, extra)
S = gt.send; W = gt.ROOT / "work" / "notes"; D = W / "My Docs"
if gt.hwnd(): gt.stop()
gt.settings(); gt.projects(); D.mkdir(parents=True, exist_ok=True)
for n in ("plan one.md", "two words.pdf"): (D / n).write_text("# Plan\n", encoding="utf-8")
(W / "rows.txt").write_text(f"I wrote {D}\\plan one.md and it is ready\nThe report is in My Docs/two words.pdf, please look\n  This long line ends with My Docs/plan\n  one.md and goes on\n{D}\\not there.md\nthat is all\n", encoding="utf-8")
try:
    gt.start(1500, 760); i = S(cmd="new_tab", profile="PowerShell", cwd=str(W))["index"]; time.sleep(1); S(cmd="send", tab=i, text="cls; cat rows.txt\r")
    end = time.time() + 10
    while time.time() < end and not any(l.startswith("that is all") for l in S(cmd="dump", tab=i)["lines"]): time.sleep(.1)
    d = S(cmd="dump", tab=i, styles=True); (ox, oy), (cw, ch) = d["origin"], d["cell"]; L = d["lines"]
    def at(word, **kw):
        r = next(n for n, l in enumerate(L) if word in l); return S(cmd="link", x=ox + (L[r].index(word) + 1.5) * cw, y=oy + (r + .5) * ch, **kw)
    path = lambda n: str(D / n).replace("\\", "\\\\")
    for name, words, want in (("a full path", ("My Docs\\plan", "one.md and it"), "plan one.md"), ("a path in the folder", ("My Docs/two", "words.pdf"), "two words.pdf"), ("over two rows", ("My Docs/plan", "one.md and goes"), "plan one.md")):
        for w in words:
            r = at(w); h = (r.get("hover") or "").replace("/", "\\\\"); check(f"{name}: '{w}' is the link", r["ok"] and path(want) in h, r)
            check(f"{name}: '{w}' can be opened and copied", any("Open" in x for x in r.get("items", [])) and any("Copy path" in x for x in r.get("items", [])), r)
    for w in ("wrote", "ready", "please", "This long", "goes on"): check(f"'{w}' is no link", not at(w)["ok"], at(w))
    check("a file that is not there is no link", not at("there.md")["ok"], at("there.md"))
    r = next(n for n, l in enumerate(L) if "My Docs/plan" in l); S(cmd="mouse", do="move", x=ox + (L[r].index("My Docs/plan") + 1.5) * cw, y=oy + (r + .5) * ch); time.sleep(.3); gt.shot("two_rows")
    at("My Docs\\plan", label="Open"); end = time.time() + 5
    while time.time() < end and "plan one.md" not in str(S(cmd="file")): time.sleep(.1)
    check("a click on Open shows the file", "plan one.md" in str(S(cmd="file")), str(S(cmd="file"))[:300])
finally:
    if gt.hwnd(): gt.stop()
print(ok, "ok,", len(bad), "failed", bad)
