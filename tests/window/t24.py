"""The Git page: several repos in one folder, the graph, commit, push, pull, branches, conflicts, and
its place (tab, beside, under, dragged). Small repos of its own, with a server that is a folder."""
import json, os, shutil, stat, subprocess, sys, time
import gt
gt.own_clipboard()
from t4_help import chat, fresh_start
s = gt.send; ok = 0; bad = []
def check(name, cond, extra=""):
    global ok
    if cond: ok += 1; print("ok  ", name)
    else: bad.append(name); print("FAIL", name, str(extra)[:900])
def frame(secs=0):
    end = time.time() + secs
    while s(cmd="frame") and time.time() < end: time.sleep(.016)
def wait(f, secs=8):
    end = time.time() + secs
    while time.time() < end:
        frame()
        if r := f(): return r
        time.sleep(.03)
    return f()
G = lambda: s(cmd="git")
def idle(): return wait(lambda: (g := G())["open"] and g["branch"] and not g["busy"] and g)
key = lambda vk, **m: (s(cmd="key", vk=vk, **m), frame())
def typ(t):
    for c in t: s(cmd="type", text=c)
    frame()
def hit(name): return next((h[1] for h in G()["hits"] if h[0] == name), None)
def click(name, **k):
    r = wait(lambda: hit(name), 3); assert r, (name, [h[0] for h in G()["hits"]])
    s(cmd="mouse", do="move", x=r[0] + r[2] / 2, y=r[1] + r[3] / 2); s(cmd="click", x=r[0] + r[2] / 2, y=r[1] + r[3] / 2, **k); frame()
def git(d, *a, ok=True):
    r = subprocess.run(["git", "-C", str(d), *a], capture_output=True, text=True, encoding="utf-8", creationflags=0x08000000)
    assert r.returncode == 0 or not ok, (a, r.stderr); return r.stdout.strip()
def gone(p): shutil.rmtree(p, onerror=lambda f, q, e: (os.chmod(q, stat.S_IWRITE), f(q)))
def tabs(): return s(cmd="list")["tabs"]
def toast(): return s(cmd="find_file").get("toast") or ""
def yes(): assert wait(gt.asked, 4); frame(.05); gt.answer_box(True); frame()
ESC, ENTER, F5 = 27, 13, 0x74

BASE = gt.ROOT / "gitwork"
if BASE.exists(): gone(BASE)
H = BASE / "Harbor"; web, api, docs, server = H / "web", H / "api", H / "docs", BASE / "server.git"
for d in (web, api, docs, server, H / "node_modules" / "x"): d.mkdir(parents=True)
git(server, "init", "-q", "--bare", "-b", "main")
clock = [int(time.time()) - 5 * 86400]
def put(d, f, text, words=None, who="Mira", step=5 * 3600):
    (d / f).parent.mkdir(parents=True, exist_ok=True); (d / f).write_text(text, encoding="utf-8", newline="\n")
    if words:
        clock[0] = min(clock[0] + step, int(time.time()) - 60); git(d, "add", "-A")
        env = dict(os.environ, GIT_AUTHOR_NAME=who, GIT_AUTHOR_DATE=f"{clock[0]} +0000", GIT_COMMITTER_DATE=f"{clock[0]} +0000")
        subprocess.run(["git", "-C", str(d), "commit", "-q", "-m", words], env=env, check=True, creationflags=0x08000000)
for d, who in ((web, "Mira"), (api, "Jon"), (docs, "Mira")):
    git(d, "init", "-q", "-b", "main")
    for k, v in (("user.name", who), ("user.email", f"{who.lower()}@harbor.example"), ("commit.gpgsign", "false"), ("core.autocrlf", "false"), ("core.hooksPath", "none")): git(d, "config", k, v)
put(web, "app.ts", "one\n", "First version of the shop"); git(web, "tag", "v1.3.0"); put(web, "orders.ts", "o\n", "Add a page for orders")
git(web, "switch", "-q", "-c", "fix/webhooks"); put(web, "hooks.ts", "a\n", "Read the retry time from the settings", "Claude"); put(web, "hooks.ts", "a\nb\n", "Send a webhook only once", "Claude")
git(web, "switch", "-q", "main"); put(web, "orders.ts", "o\nwho\n", "Show who changed an order", "Jon"); clock[0] += 3600
subprocess.run(["git", "-C", str(web), "merge", "-q", "--no-ff", "-m", "Merge fix/webhooks", "fix/webhooks"], env=dict(os.environ, GIT_AUTHOR_DATE=f"{clock[0]} +0000", GIT_COMMITTER_DATE=f"{clock[0]} +0000"), check=True)
put(web, "hooks.ts", "a\nb\nwait\n", "Wait longer between webhook retries"); git(web, "tag", "v1.4.0")
git(web, "remote", "add", "origin", str(server)); git(web, "push", "-q", "-u", "origin", "main")
git(web, "switch", "-q", "-c", "fix/login"); put(web, "src/auth/login.ts", "login\n", "Add a test for the login redirect", "Claude"); put(web, "src/auth/redirect.ts", "go\nback\n", "Keep the address to go back to after sign-in", "Mira", 3600)
put(api, "api.ts", "x\n", "Start the api", "Jon"); put(docs, "readme.md", "# Docs\n", "Start the docs")
put(web, "src/auth/redirect.ts", "go\nback\nhome\n"); put(web, "src/auth/pages.ts", "pages\n"); put(web, "app.ts", "one!\n")

if gt.hwnd(): gt.stop()
fresh_start(1500, 900)
try:
    c = chat(H, "Fix the login redirect"); s(cmd="focus", tab=c); before = len(tabs())
    key(0x47, ctrl=True, shift=True); g = idle(); check("Ctrl+Shift+G opens a tab of its own", g and g["alone"] and len(tabs()) == before + 1, g)
    check("every repo of the folder, and no other", [r["name"] for r in g["repos"]] == ["api", "docs", "web"], g["repos"])
    if hit("Repo(2)"): click("Repo(2)")
    g = wait(lambda: (g := G())["branch"] == "fix/login" and not g["busy"] and g); check("a click opens another repo", g and g["repo"] == "web", G())
    words = [c[0] for c in g["commits"]]; check("what is not committed is on top", words[0] == "3 files not committed yet" and words[1].startswith("Keep the address"), words)
    mine = [c[0] for c in g["commits"] if c[3]]; check("only the line you are on shines", "Keep the address to go back to after sign-in" in mine and "Send a webhook only once" not in mine, mine)
    row = {c[0]: c for c in g["commits"]}; check("main is blue, the branch is not", row["Wait longer between webhook retries"][2] == 0 and not row["Wait longer between webhook retries"][3] and row["Keep the address to go back to after sign-in"][2:4] == [1, True], g["commits"]); check("a merged branch has a line of its own", row["Send a webhook only once"][1] != row["Merge fix/webhooks"][1], g["commits"])
    check("its own name", g["me"] == "Mira", g["me"]); frame(.4); gt.shot("g1_tab") if not os.environ.get("GT_STATION") else None
    click("Row(1)"); check("a click opens a commit, with its files", wait(lambda: G()["details"] == 1), G()["details"]); frame(.4)
    click("See"); check("See changes", wait(lambda: s(cmd="diff").get("open", True))); key(ESC)
    click("Ask"); check("Ask Claude: it is in the chat, not sent", "in your message" in toast() and any("About commit" in l for l in s(cmd="dump", tab=c)["lines"]), toast()); s(cmd="git", do="open"); idle()
    click("Copy"); check("Copy its id", "Copied" in toast(), toast()); key(40); check("the arrow goes on", G()["open_commit"] and G()["details"] is not None or wait(lambda: G()["details"])); key(ESC); check("Esc closes it", G()["open_commit"] is None)

    # ---- commit
    files = {f[1]: i for i, f in enumerate(G()["files"])}; click(f"Tick({files['app.ts']})"); check("a file can stay out", [f[2] for f in G()["files"]].count(True) == 2, G()["files"])
    check("every card says its branch", all(x["head"] for x in G()["repos"]), G()["repos"])
    click("Words"); check("Claude writes the words (a stand-in here)", wait(lambda: "stand-in" in G()["message"] and not G()["writing"]), G()["message"]); key(0x41, ctrl=True); key(8); key(ESC)
    click("Commit"); check("without words: it asks for them", "few words" in toast() and G()["typing"] == "Message", toast())
    typ("Only allow pages of this site"); key(ENTER, ctrl=True); g = wait(lambda: (g := G())["commits"][1][0].startswith("Only allow") and not g["busy"] and g)
    check("Ctrl+Enter commits the two", g and [f[1] for f in g["files"]] == ["app.ts"] and git(web, "log", "-1", "--format=%an %s") == "Mira Only allow pages of this site", G()["files"]); check("the box is empty again", g["message"] == "")
    check("both files are in it", sorted(git(web, "show", "--format=", "--name-only").split()) == ["src/auth/pages.ts", "src/auth/redirect.ts"])
    click("Push"); check("Push: the branch gets its place on the server", wait(lambda: "Pushed" in toast()) and "fix/login" in git(server, "branch", "--list", "fix/login"), toast()); idle()

    # ---- undo, aside
    r = hit("Changed(0)"); s(cmd="mouse", do="move", x=r[0] + 60, y=r[1] + 10); frame(.3); click("Undo(0)"); check("Undo asks first", wait(gt.asked) and "app.ts" in gt.asked()["title"] and (web / "app.ts").read_text() == "one!\n"); yes(); check("then it is as before", wait(lambda: (web / "app.ts").read_text() == "one\n")); idle()
    put(web, "app.ts", "later\n"); key(F5); wait(lambda: len(G()["files"]) == 1); check("a change shows by itself or with F5", len(G()["files"]) == 1)
    click("Aside"); check("put aside", wait(lambda: G()["stashes"] == 1 and not G()["files"]) and (web / "app.ts").read_text() == "one\n", G()); idle()

    # ---- branches
    click("NewBranch"); typ("feat/new menu"); key(ENTER); g = wait(lambda: (g := G())["branch"] == "feat/new-menu" and not g["busy"] and g); check("a new branch; a space is a mistake it repairs", g, G()["branch"])
    i = next(i for i, b in enumerate(G()["branches"]) if b[0] == "main"); click(f"Branch({i})"); g = wait(lambda: (g := G())["branch"] == "main" and not g["busy"] and g); check("a click switches", g and git(web, "branch", "--show-current") == "main"); check("the light goes to main", {c[0]: c for c in g["commits"]}["Wait longer between webhook retries"][3] and not {c[0]: c for c in g["commits"]}["Only allow pages of this site"][3], g["commits"])
    key(0x46, ctrl=True); typ("jon"); check("search finds a person", [c[0] for c in G()["commits"]] == ["Show who changed an order"], G()["commits"]); key(ESC); check("Esc ends it", len(G()["commits"]) > 5)

    # ---- which branches the graph shows
    everything = len(G()["commits"]); click("Which"); check("the menu of branches", wait(lambda: s(cmd="menu").get("open", True))); key(ESC); frame(.4)
    s(cmd="git", only="fix/webhooks"); g = wait(lambda: (g := G())["only"] == "fix/webhooks" and not g["busy"] and len(g["commits"]) < everything and g); check("only one branch", g and g["commits"][0][0] == "Send a webhook only once" and not any(c[0].startswith("Only allow") for c in g["commits"]), G()["commits"])
    s(cmd="git", only="origin/main"); check("one from the server", wait(lambda: (g := G())["only"] == "origin/main" and not g["busy"] and g["commits"][0][0].startswith("Wait longer")), G()["commits"][:2]); s(cmd="git", only="not-there"); check("one that is gone: all again", wait(lambda: G()["only"] is None and len(G()["commits"]) == everything), G()["only"]); idle()

    # ---- both sides have news
    other = BASE / "other"; git(BASE, "clone", "-q", str(server), "other"); [git(other, "config", k, v) for k, v in (("user.name", "Jon"), ("user.email", "j@h.example"), ("commit.gpgsign", "false"), ("core.autocrlf", "false"))]
    put(other, "app.ts", "theirs\n", "Theirs", "Jon"); git(other, "push", "-q"); put(web, "app.ts", "ours\n", "Ours")
    key(F5); idle(); click("Push"); check("Push is refused, in plain words", wait(lambda: "Pull first" in toast()), toast()); idle(); click("Pull"); check("Pull asks before it merges", wait(gt.asked) and "both sides" in gt.asked()["title"], gt.asked()); yes()
    g = wait(lambda: (g := G())["halfway"] == "merge" and not g["busy"] and g); check("the same line twice: a conflict", g and g["files"][0][0] == "!", G()); check("two ways out", hit("Solve") and hit("Stop")); frame(.3)
    click("Commit"); check("with its marks still in it, it is not committed", wait(lambda: "mark" in toast().lower()), toast()); idle()
    click("Stop"); yes(); check("Stop: as before", wait(lambda: G()["halfway"] is None and not G()["busy"]) and (web / "app.ts").read_text() == "ours\n", G()["halfway"])
    click("Pull"); yes(); wait(lambda: G()["halfway"] and not G()["busy"]); put(web, "app.ts", "both\n"); key(F5); idle(); click("CommitPush"); check("solved, committed and pushed", wait(lambda: git(server, "log", "-1", "--format=%s", "main").startswith("Finish the merge") or git(server, "show", "main:app.ts", ok=False) == "both", 10), toast()); idle()

    # ---- its place
    s(cmd="git", place=1); g = idle(); check("beside the chat", not g["alone"] and g["rect"][0] > 600 and g["rect"][3] > 700, g["rect"]); frame(.3)
    s(cmd="git", place=2); g = idle(); check("under the chat", not g["alone"] and g["rect"][1] > 350 and g["rect"][2] > 1000, g["rect"]); frame(.3)
    p = G()["place"]; s(cmd="click", x=p[0][0] + 5, y=p[0][1] + 5); g = idle(); check("the button in the title bar: a tab again", g["alone"], g["rect"])
    t = next(t for t in tabs() if t["active"]); x, y, w, h = t["rect"]; s(cmd="mouse", do="down", x=x + 40, y=y + 10); s(cmd="mouse", do="move", x=x + 60, y=400); s(cmd="mouse", do="move", x=320, y=450); frame(); check("dragged into the page: it shows where it lands", G()["open"] is False or G()["drop"]); s(cmd="mouse", do="up", x=320, y=450); g = idle(); check("dropped at the left edge", g and not g["alone"] and g["rect"][0] < 400, g and g["rect"])
    s(cmd="git", place=0); idle(); s(cmd="git", place=1); idle(); gt.size(760, 620); frame(.3); check("in a small window nothing is outside", all(h[1][0] + h[1][2] <= 760 and h[1][1] + h[1][3] <= 620 for h in G()["hits"]), G()["hits"]); gt.size(1500, 900)

    # ---- after a restart
    g = idle(); n = len(tabs()); time.sleep(1.5); gt.stop(); gt.start(1500, 900); s(cmd="focus", tab=next(t["index"] for t in tabs() if t["project"] == "Harbor")); g = idle(); check("after a restart it is there again, with the same repo", g and g["repo"] == "web" and not g["alone"] and len(tabs()) == n, g and g["repo"])
    check("it never touched your settings of git", git(api, "config", "user.name") == "Jon")
finally:
    print(f"{ok} ok, {len(bad)} failed", bad); gt.stop()
sys.exit(bool(bad))
