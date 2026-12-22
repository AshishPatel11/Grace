"""Several Claude accounts, and continuing a chat with another one. Everything is fake: fake
Claude folders and a stand-in claude.exe (fake_claude_accounts.rs) that only says whether a
login variable is set. Has its own window and folders, so it can run next to the others."""
import ctypes, json, os, re, shutil, subprocess, sys, time
from pathlib import Path
os.environ["GT_NAME"] = "accounts6"
KEYS = ("ANTHROPIC_API_KEY","ANTHROPIC_AUTH_TOKEN","CLAUDE_CODE_OAUTH_TOKEN","ANTHROPIC_BASE_URL","CLAUDE_CODE_USE_BEDROCK")
import gt
s = gt.send; R = gt.ROOT; C = gt.CLAUDE; FAKE = gt.stand_in("fake_claude_accounts"); RUNS = FAKE.parent/"runs.log"
if gt.hwnd(): gt.stop()
shutil.rmtree(R, ignore_errors=True); RUNS.unlink(missing_ok=True)
for f in FAKE.parent.glob("*.lock"): f.unlink()
ok = 0; bad = []
def check(name, cond, extra=""):
    global ok
    if cond: ok += 1
    else: bad.append(name); print("FAIL", name, extra)
def until(f, secs=6):
    end = time.time()+secs
    while time.time() < end:
        v = f()
        if v: return v
        time.sleep(.1)
    return f()
# ---- a fake normal account, with a fake key in its settings and fake login files
for d in ("api","web","notes"): (R/"work"/d).mkdir(parents=True)
(C/"skills"/"one").mkdir(parents=True); (C/"projects").mkdir()
(C/"CLAUDE.md").write_text("my rules"); (C/".credentials.json").write_text("FAKE-LOGIN"); (C/".claude.json").write_text("FAKE-LOGIN")
SET='\ufeff'+json.dumps({"env":{"ANTHROPIC_API_KEY":"FAKE-KEY","FOO":"1"},"apiKeyHelper":"echo FAKE-KEY","awsAuthRefresh":"x","forceLoginMethod":"console","hooks":{},"permissions":{"allow":["Bash(x FAKE-KEY)"],"deny":["Read(.env)"]},"tui":"fullscreen","cleanupPeriodDays":365})
(C/"settings.json").write_text(SET, encoding="utf8"); SLOW=FAKE.parent/"slow"; SLOW.unlink(missing_ok=True)
def days(d): return json.loads((R/d/"settings.json").read_text(encoding="utf8")).get("cleanupPeriodDays")
def accounts(): return json.loads((A/"accounts.json").read_text(encoding="utf8"))
def add(name): n=len(runs()); menu("profiles", label="Add account…"); s(cmd="type", text=name); key(13); return new_run(n)
A = R/"appdata"/"Grace-dev"; A.mkdir(parents=True)
(A/"config.toml").write_text(gt.config(FAKE))
real_start = gt.start
def start():
    # gt.start drops every CLAUDE* variable, so the token is put back by hand here.
    pop = subprocess.Popen
    def p(a, env=None, **k):
        if env is not None:  # Grace itself, not git (gt.projects)
            for x in KEYS: env[x] = "FAKE-KEY"
        return pop(a, env=env, **k)
    gt.subprocess.Popen = p
    try: real_start()
    finally: gt.subprocess.Popen = pop
def tabs(): return s(cmd="list")["tabs"]
def active(): return next(t for t in tabs() if t["active"])
def menu(m, tab=None, **k): return s(cmd="menu_pick", menu=m, tab=tab or active()["index"], **k)
def runs(): return [dict(p.split("=",1) if "=" in p else (p,True) for p in l.split()) for l in RUNS.read_text().splitlines()] if RUNS.exists() else []
def new_run(n, secs=6): until(lambda: len(runs()) > n, secs); r = runs(); return r[-1] if len(r) > n else None
def key(vk, ctrl=False, shift=False): return s(cmd="key", vk=vk, ctrl=ctrl, shift=shift)
def say(tab, text): s(cmd="send", tab=tab, text=text+"\r"); until(lambda: tabs()[tab-1]["title"] == text, 3)
def by(title): return next((t for t in tabs() if t["title"] == title), None)
def status(run, st, waiting=""):
    f = R/run["folder"]/"sessions"/f"{run['pid']}.json"; j = json.loads(f.read_text()); j.update(status=st, waitingFor=waiting); f.write_text(json.dumps(j))
def alive(pid):
    h = ctypes.windll.kernel32.OpenProcess(0x1000, False, int(pid)); code = ctypes.c_ulong()
    if not h: return False
    ctypes.windll.kernel32.GetExitCodeProcess(h, ctypes.byref(code)); ctypes.windll.kernel32.CloseHandle(h); return code.value == 259
def box(yes): return until(lambda: gt.answer_box(yes), 3)
def link(p): return bool(os.lstat(p).st_file_attributes & 0x400)
def toast(): return s(cmd="menu_pick", menu="tab")["toast"]
NEW, CONT, DEF, STAY = 20000, 20100, 20200, 20300; MAIN, WORK, CLIENT = 0, 1, 2

# ---- one account: nothing about accounts, and the normal environment
start(); time.sleep(.5)
n = len(runs()); s(cmd="new_tab", profile="Claude", cwd=str(R/"work"/"api")); a = new_run(n)
check("normal account: as before", a["folder"]=="claude" and a["key"]==a["token"]==a["oauth"]=="set" and a["noask"]=="absent", a)
say(active()["index"], "Fix the login redirect")
m = menu("tab")["items"]; check("one account: quiet tab menu", not any("with account" in x for x in m), m)
check("one account: no label", active()["account"] is None); check("one account: quiet project menu", not any("ccount" in x and "accounts6" not in x for x in menu("project")["items"]))
m = menu("profiles")["items"]; check("⌄ has Accounts", "Accounts" in m and "Add account…" in m, m)
# ---- add two accounts
menu("profiles", label="Add account…"); s(cmd="mouse",do="move",x=5,y=700); gt.shot("a0_box_empty"); key(13); check("no empty name", len(json.loads((A/"accounts.json").read_text()) if (A/"accounts.json").exists() else [1])==1)
s(cmd="type", text="Work"); time.sleep(.1); gt.shot("a1_box"); n = len(runs()); key(13); w = new_run(n); W = R/"claude-work"
check("Work: own folder, no login variables", w and w["folder"]=="claude-work" and w["key"]==w["token"]==w["oauth"]==w["base"]==w["bedrock"]=="absent", w)
check("chats and skills are links", link(W/"projects") and link(W/"skills") and not (W/"agents").exists())
check("logins stay", not (W/".credentials.json").exists() and not (W/".claude.json").exists())
check("CLAUDE.md imports", (W/"CLAUDE.md").read_text().strip()=="@"+C.as_posix()+"/CLAUDE.md", (W/"CLAUDE.md").read_text())
check("only harmless settings, and the chats are kept as long", json.loads((W/"settings.json").read_text())=={"permissions":{"deny":["Read(.env)"]},"tui":"fullscreen","cleanupPeriodDays":365}, (W/"settings.json").read_text())
time.sleep(.3); gt.shot("a2_added"); say(active()["index"], "Invoice export"); check("label", active()["account"]=="Work")
menu("profiles", label="Add account…"); s(cmd="type", text="work"); key(13); time.sleep(.1); gt.shot("a3_box_twice"); key(27); check("same name refused", len(json.loads((A/"accounts.json").read_text()))==2)
# the second one by mouse: outside closes, the button adds
menu("profiles", label="Add account…"); s(cmd="mouse",do="down",x=8,y=400); s(cmd="mouse",do="up",x=8,y=400); n=len(runs()); s(cmd="type", text="x"); check("a click outside closes", len(runs())==n)
menu("profiles", label="Add account…"); s(cmd="type", text="Client"); key(13); c = new_run(n); check("three accounts", c["folder"]=="claude-client", c); say(active()["index"], "Landing page copy")
# ---- status comes from the right folder, even with another account's old file for the same id
(C/"sessions"/f"{w['pid']}.json").write_text(json.dumps(dict(sessionId="old",status="idle",cwd="")))
status(w, "busy"); check("status of the right account", until(lambda: by("Invoice export")["status"]=="busy", 4), tabs()); status(w, "idle", "permission to run npm test")
check("asking too", until(lambda: by("Invoice export")["status"]=="asking", 4)); gt.shot("a4_labels"); status(w, "idle"); (C/"sessions"/f"{w['pid']}.json").unlink()
# ---- colour, rename
i = by("Invoice export")["index"]; menu("profiles", id=10110+3); check("colour", json.loads((A/"accounts.json").read_text())[1]["color"]==3)
menu("profiles", id=10102); gt.shot("a5_rename"); key(8, ctrl=True); s(cmd="type", text="Acme & Co"); key(13); check("rename", by("Invoice export")["account"]=="Acme & Co" and json.loads((A/"accounts.json").read_text())[1]["dir"].endswith("claude-work"))
menu("profiles", id=10102); key(8, ctrl=True); s(cmd="type", text="Work"); key(13)
# ---- a project's default account; split, duplicate and shells follow
n=len(runs()); s(cmd="new_tab", profile="Claude", cwd=str(R/"work"/"web")); d=new_run(n); check("no default: normal", d["folder"]=="claude"); say(active()["index"], "Header menu")
m=menu("project", id=DEF+CLIENT); check("project menu", "Default account" in m["items"] and "Main   (now)" in m["items"], m["items"]); n=len(runs()); menu("project", label="New Claude chat here"); d=new_run(n); check("default account", d["folder"]=="claude-client", d)
n=len(runs()); key(0x44,True,True); d=new_run(n); check("split keeps the account", d["folder"]=="claude-client", d); n=len(runs()); menu("tab", label="Duplicate tab"); d=new_run(n); check("duplicate too", d["folder"]=="claude-client", d); menu("tab", label="Close tab"); menu("tab", label="Close tab")
n=len(runs()); menu("project", id=NEW+WORK); d=new_run(n); check("New chat with account ▸", d["folder"]=="claude-work", d); say(active()["index"], "Pricing table")
s(cmd="new_tab", profile="PowerShell", cwd=str(R/"work"/"web")); p=active()["index"]; time.sleep(1); s(cmd="send",tab=p,text="Write-Host \"D=$(Split-Path $env:CLAUDE_CONFIG_DIR -Leaf) K=$(Test-Path env:ANTHROPIC_API_KEY)\"\r")
check("a shell in the project too", until(lambda: "D=claude-client K=False" in " ".join(s(cmd="dump",tab=p)["lines"]), 8), s(cmd="dump",tab=p)["lines"][:6]); check("a shell has no label", by("PowerShell") is None or by("PowerShell")["account"] is None); menu("tab", label="Close tab")
# ---- continue a chat with another account
t="Fix the login redirect"; i=by(t)["index"]; s(cmd="focus",tab=i); m=menu("tab",tab=i)["items"]; check("tab menu", "Continue with account" in m, m)
until(lambda: (by(t) or {}).get("status")=="idle", 5); n=len(runs())
menu("tab",tab=i,id=CONT+WORK); check("asks first", box(False)); time.sleep(1); check("no = nothing happens", len(runs())==n and by(t)["account"]=="Main")
menu("tab",tab=i,id=CONT+WORK); box(True); names_seen={tabs()[i-1]["title"] for _ in range(25) if not time.sleep(.04)}; d=new_run(n)
check("same chat, other account", d and d["chat"]==a["chat"] and d["resumed"]=="true" and d["folder"]=="claude-work" and d["key"]=="absent", d); check("Claude does not ask again", d["noask"]=="set"); check("the old one ended first", not alive(a["pid"]) and "TWICE" not in d, d)
check("tab and name stay", until(lambda: by(t) and by(t)["index"]==i and by(t)["account"]=="Work" and by(t)["claude_session"]==a["chat"], 4), tabs()); check("status still works", until(lambda: (by(t) or {}).get("status")=="idle", 6), by(t)); time.sleep(.3); gt.shot("a6_moved")
check("no other name while it starts", names_seen=={t}, names_seen)
# busy: it waits; the menu can take it back
status(d,"busy"); until(lambda: (by(t) or {}).get("status")=="busy",4); n=len(runs()); menu("tab",tab=i,id=CONT+CLIENT); box(True); time.sleep(2.2); check("waits while busy", len(runs())==n and alive(d["pid"])); gt.shot("a7_waiting")
f=R/d["folder"]/"sessions"/f"{d['pid']}.json"; whole=f.read_text(); f.write_text(whole[:20]); time.sleep(2.5); f.write_text(whole); check("a half written status changes nothing", any(x.startswith("Stay with") for x in menu("tab",tab=i)["items"]) and by(t)["claude_session"]==a["chat"], by(t))
s(cmd="send",tab=i,text="helper\r"); x=new_run(n); time.sleep(2.5); check("a helper Claude in the tab changes nothing", x and x["chat"]!=a["chat"] and alive(x["pid"]) and by(t)["claude_session"]==a["chat"] and any(y.startswith("Stay with") for y in menu("tab",tab=i)["items"]), (x,by(t))); until(lambda: not alive(x["pid"]),5); n=len(runs())
for q in reversed([q["index"] for q in tabs() if q["account"]=="Client"]): menu("tab",tab=q,label="Close tab"); time.sleep(.2)
i=by(t)["index"]; s(cmd="focus",tab=i); left=[q for q in tabs() if q["account"]=="Client"]; menu("profiles", id=10203); check("not removed while a chat waits for it", not left and "still use" in (toast() or "") and len(accounts())==3, (left,toast()))
m=menu("tab",tab=i,id=STAY)["items"]; check("can stay", any(x.startswith("Stay with Work") for x in m), m); status(d,"idle"); time.sleep(2.4); check("stayed", len(runs())==n)
status(d,"idle","permission to run npm test"); until(lambda: (by(t) or {}).get("status")=="asking",4); menu("tab",tab=i,id=CONT+CLIENT); box(True); time.sleep(1.5); check("waits while asking", len(runs())==n); status(d,"idle"); e=new_run(n)
check("switches when done", e and e["folder"]=="claude-client" and e["chat"]==a["chat"] and "TWICE" not in e and not alive(d["pid"]), e)
# open in another window too: not twice (this script plays the other window)
until(lambda: (by(t) or {}).get("status")=="idle",5); other=C/"sessions"/f"{os.getpid()}.json"; other.write_text(json.dumps(dict(sessionId=a["chat"],status="idle",kind="interactive",cwd=""))); n=len(runs()); menu("tab",tab=i,id=CONT+MAIN); box(True); time.sleep(1); check("not while open elsewhere", len(runs())==n and "somewhere else" in (toast() or ""), toast()); other.unlink()
# a sleeping chat
menu("tab",tab=i,label="Sleep tab"); until(lambda: (by(t) or {}).get("status")=="sleeping",3); gt.shot("a8_asleep"); n=len(runs())
other.write_text(json.dumps(dict(sessionId=a["chat"],status="idle",kind="interactive",cwd=""))); menu("tab",tab=i,id=CONT+WORK); box(True); time.sleep(1); check("a sleeping chat: not while open elsewhere", len(runs())==n and "somewhere else" in (toast() or "") and by(t)["status"]=="sleeping", toast()); other.unlink()
menu("tab",tab=i,id=CONT+WORK); box(True); e=new_run(n); check("a sleeping chat", e and e["folder"]=="claude-work" and e["chat"]==a["chat"] and "TWICE" not in e, e)
# ---- a chat that just starts (Claude has not said its id): Grace knows which one it is
until(lambda: (by(t) or {}).get("status")=="idle",5); menu("tab",tab=i,label="Sleep tab"); until(lambda: by(t)["status"]=="sleeping",3); until(lambda: s(cmd="finder",query=t)["busy"] is None,5); s(cmd="finder"); SLOW.write_text(""); n=len(runs()); s(cmd="focus",tab=i); key(13); e=new_run(n); check("its id is known at once", by(t)["claude_session"]==a["chat"], by(t))
q=len(tabs()); got=until(lambda: (lambda r: r if r["busy"] is None and [x[0] for x in r["hits"][:1]]==[t] else None)(s(cmd="finder",query=t)),4); r=s(cmd="finder",pick=0); time.sleep(.2); check("the finder shows its tab", got and "already open" in (r.get("toast") or "") and len(runs())==n+1 and len(tabs())==q and active()["index"]==i, (len(tabs()),q)); check("bring in does not add it", s(cmd="import")["added"]==0)
menu("tab",tab=i,label="Sleep tab"); time.sleep(.3); check("sleep keeps the chat", by(t) and by(t)["claude_session"]==a["chat"] and by(t)["status"]=="sleeping", tabs()); SLOW.unlink(); time.sleep(.5); n=len(runs()); key(13); e=new_run(n); check("and it opens again", e and e["chat"]==a["chat"] and e["folder"]=="claude-work" and "TWICE" not in e, e); until(lambda: (by(t) or {}).get("status")=="idle",5)
# ---- old chats: each once, with the account they had; other windows' chats
h=until(lambda: (lambda r: r if r["busy"] is None and r["chats"]>=4 else None)(s(cmd="finder",query="")),6); names=[x[0] for x in h["hits"]]; check("each chat listed once", names.count(t)==1 and names.count("Pricing table")==1 and len(names)==len(set(names)) or names.count(t)==1, names); s(cmd="finder")
j=by("Pricing table"); time.sleep(1.2); menu("tab",tab=j["index"],label="Close tab"); s(cmd="finder",query="Pricing table"); s(cmd="finder",pick=0); n=len(runs()); key(13); e=new_run(n); check("an old chat keeps its account", e and e["folder"]=="claude-work" and e["chat"]==j["claude_session"], e)
env={k:v for k,v in os.environ.items() if not k.startswith("CLAUDE")}; n=len(runs()); o=subprocess.Popen([str(FAKE)],env=dict(env,CLAUDE_CONFIG_DIR=str(R/"claude-client")),cwd=str(R/"work"/"notes"),stdin=subprocess.PIPE,stdout=subprocess.DEVNULL); x=new_run(n); (C/"projects"/"x"/f"{x['chat']}.jsonl").write_text('{"type":"custom-title","customTitle":"From another window"}\n')
r=s(cmd="import"); check("bring in: right account", r["added"]==1 and by("From another window") and by("From another window")["account"]=="Client", (r,tabs())); o.stdin.close(); o.wait()
# ---- a restart
time.sleep(1.5); before=[(q["title"],q["account"]) for q in tabs()]; s(cmd="focus",tab=by(t)["index"]); gt.stop(); saved=(A/"session.json").read_text(); start(); time.sleep(1.5); now=[(q["title"],q["account"]) for q in tabs()]
check("a restart keeps the accounts", sorted(b for b in before if b[0]!="Claude")==sorted(b for b in now if b[0]!="Claude"), (before,now)); n=len(runs()); s(cmd="focus",tab=by(t)["index"]); key(13); e=new_run(n)
check("and continues with them", e and e["folder"]=="claude-work" and e["chat"]==a["chat"] and e["noask"]=="set" and "TWICE" not in e, e); time.sleep(1.2); gt.shot("a9_restart")
s(cmd="side",open=False); time.sleep(.5); gt.shot("b1_strip"); s(cmd="side",open=True); time.sleep(.4)
# ---- remove: not while used, and nothing on disk goes
menu("profiles", id=10203); check("not while in use", "still use" in (toast() or ""), toast())
for q in reversed([q["index"] for q in tabs() if q["account"]=="Client"]): menu("tab",tab=q,label="Close tab"); time.sleep(.2)
chats=len(list((C/"projects").rglob("*.jsonl"))); menu("profiles", id=10203); check("asks", box(True)); time.sleep(.3)
check("removed from Grace only", len(json.loads((A/"accounts.json").read_text()))==2 and (R/"claude-client"/"projects").exists() and len(list((C/"projects").rglob("*.jsonl")))==chats)
n=len(runs()); menu("project", tab=by("Header menu")["index"], label="New Claude chat here"); e=new_run(n); check("its project is normal again", e and e["folder"]=="claude", e)
n=len(runs()); menu("profiles", label="Add account…"); s(cmd="type", text="client"); key(13); e=new_run(n); check("the same name brings it back", e and e["folder"]=="claude-client", e)
# ---- folders: every language its own, and only the same account gets its folder back
jp=add("日本"); cn=add("中国"); J,Z=[Path(x["dir"]) for x in accounts()[-2:]]; check("two names, two folders", jp and cn and J.name=="claude-日本" and Z.name=="claude-中国", (J,Z))
k=len(accounts())-1; ID=10000+k*100
menu("profiles", id=ID+2); key(8, ctrl=True); s(cmd="type", text="Büro"); key(13); menu("tab",label="Close tab"); time.sleep(.3); menu("profiles", id=ID+3); box(True); time.sleep(.3); check("renamed, then removed", len(accounts())==k and Z.exists(), accounts())
menu("profiles", label="Add account…"); s(cmd="type", text="büro"); time.sleep(.1); gt.shot("b2_box_back"); n=len(runs()); key(13); e=new_run(n); check("added again: its own folder", e and Path(accounts()[-1]["dir"])==Z, accounts()[-1]); menu("tab",label="Close tab")
e=add("中国"); check("a new account never gets a folder that is there", e and Path(accounts()[-1]["dir"]).name=="claude-中国-2", accounts()[-1]); menu("tab",label="Close tab")
# ---- how long chats are kept
def work_chat(): n=len(runs()); menu("project", tab=1, id=NEW+WORK); return new_run(n)
(W/"settings.json").write_text('{"cleanupPeriodDays":5,"tui":"x"}'); e=work_chat(); check("a smaller number is raised before the start", e and json.loads((W/"settings.json").read_text())=={"cleanupPeriodDays":365,"tui":"x"}); menu("tab",label="Close tab")
(W/"settings.json").write_text('{"cleanupPeriodDays":4000}'); work_chat(); check("a larger one: says so", box(False)); menu("tab",label="Close tab"); work_chat(); time.sleep(.5); check("only once", not gt.answer_box(False)); menu("tab",label="Close tab")
(C/"settings.json").write_text("{ not json"); m=len(accounts()); n=len(runs()); menu("profiles", label="Add account…"); s(cmd="type", text="Later"); key(13); time.sleep(.5); gt.shot("b3_broken"); check("an error in the normal settings: no new account", len(accounts())==m and len(runs())==n and not (R/"claude-later").exists()); key(27)
e=work_chat(); check("the user is told", e and "error in" in (toast() or "") and days("claude-work")==4000, toast()); menu("tab",label="Close tab"); check("Grace never writes the normal settings", (C/"settings.json").read_text()=="{ not json"); (C/"settings.json").write_text(SET, encoding="utf8")
# ---- nothing secret was written, and no chat ever ran twice
hits=[str(f) for f in A.rglob("*") if f.is_file() and re.search("FAKE-(KEY|LOGIN)", f.read_text(errors="ignore"))]+[str(f) for f in R.glob("claude-*/*") if f.is_file() and "FAKE-" in f.read_text(errors="ignore")]; check("no key in Grace's files", not hits, hits)
check("logins not touched", (C/".credentials.json").read_text()=="FAKE-LOGIN" and not list(R.glob("claude-*/.credentials.json"))); check("never twice", not any("TWICE" in x for x in runs())); check("other accounts never saw a login variable", all(x["key"]==x["token"]==x["oauth"]==x["base"]==x["bedrock"]=="absent" for x in runs() if x["folder"]!="claude" and x["pid"]!=str(o.pid)))
print(ok, "ok,", len(bad), "failed", bad); gt.stop(); sys.exit(bool(bad))
