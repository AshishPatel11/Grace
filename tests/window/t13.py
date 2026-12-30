"""Claude's status in Grace: the limits of every account in the sidebar, model and context in the
bar under the chat. The numbers come the real way, through `grace --status`, with made-up JSON."""
import gt,json,os,subprocess,time
from pathlib import Path
from t4_help import chat
s=gt.send; ok=0; bad=[]
def check(n,c,e=""):
    global ok
    if c: ok+=1
    else: bad.append(n); print("FAIL",n,e)
def lim(**k): return s(cmd="limits",**k)
def wait(f,sec=4):
    t=time.time()
    while time.time()-t<sec:
        if f(): return True
        time.sleep(.05)
    return False
def still(): return wait(lambda:not lim()["moving"])
def mv(x,y): s(cmd="mouse",do="move",x=x,y=y)
def click(x,y): mv(x,y); s(cmd="mouse",do="down",x=x,y=y); s(cmd="mouse",do="up",x=x,y=y)
def row(n): return next(r for r in lim()["rows"] if r["account"]==n)
now=lambda:int(time.time())
def tell(pane,dir="",five=None,week=None,ctx=10,api=0,model="Opus 5.6",effort="xhigh",sid="a",raw=None,**more):
    """What Claude does: it starts the command and gives it its JSON."""
    r={k:{"used_percentage":p,"resets_at":now()+t} for k,v in (("five_hour",five),("seven_day",week)) if v for p,t in [v]}
    j={"session_id":sid,"cwd":"C:/secret/folder","model":{"id":"x","display_name":model},"effort":{"level":effort},"thinking":{"enabled":True},
       "context_window":{"used_percentage":ctx,"context_window_size":1000000},"cost":{"total_api_duration_ms":api},**({"rate_limits":r} if r else {}),**more}
    env={k:v for k,v in os.environ.items() if not k.startswith("CLAUDE")}|{"USERNAME":gt.USER,"APPDATA":str(gt.ROOT/"appdata"),"GRACE_PANE":str(pane),"CLAUDECODE":"1"}
    if dir: env["CLAUDE_CONFIG_DIR"]=dir
    t=time.time(); p=subprocess.run([str(gt.EXE),"--dev","--status"],input=(raw if raw is not None else json.dumps(j)).encode(),env=env,capture_output=True,timeout=10)
    return p.returncode,p.stdout+p.stderr,time.time()-t

A=gt.ROOT/"appdata"/"Grace-dev"; A.mkdir(parents=True,exist_ok=True)
if gt.hwnd(): gt.stop()
for f in ("session.json","session.copy.json","projects.json","limits.json","claude-status.json"): (A/f).unlink(missing_ok=True)
D={n:str(gt.ROOT/f".claude-{n.lower()}") for n in ("Work","Client","Studio","Spare")}
for d in D.values(): os.makedirs(d,exist_ok=True)
(A/"accounts.json").write_text(json.dumps([{"name":"Main","dir":"","color":0}]+[{"name":n,"dir":d,"color":i+3 if i else 3} for i,(n,d) in enumerate(D.items())]))
try:
    gt.start(1280,780); W=gt.ROOT/"work"; K=s(cmd="side")["scale"]; shut=lambda:not lim()["open"] and abs(lim()["rect"][3]-50*K)<=1
    a=chat(W/"storefront","Fix the login redirect"); p=lim()["pane"]
    # Claude is started with Grace's settings file, and that names this very program
    f=json.loads((A/"claude-status.json").read_text())["statusLine"]; check("the command Claude gets",f["command"].endswith("grace.exe --dev --status") and "\\" not in f["command"] and '"' not in f["command"],f)
    # nothing known yet
    check("closed at first",shut(),lim()["rect"]); check("no numbers yet",all(r["line"]=="no numbers yet" for r in lim()["rows"]),lim()["rows"]); check("no status yet",lim()["chat"] is None); gt.shot("l0_empty")
    # the first message: model and effort, no numbers
    code,out,secs=tell(p,ctx=None); check("prints nothing",(code,out)==(0,b""),(code,out)); check("is fast",secs<1,secs); print(f"grace --status takes {secs*1000:.0f} ms")
    c=lim()["chat"]; check("model and effort first",(c["model"],c["effort"],c["context"],c["free"])==("Opus 5.6","xhigh","",""),c); gt.shot("l1_first")
    tell(p,five=(21,6180),week=(37,200000),ctx=10,api=100,prompt_cache={"hit_ratio":.92,"warm":True,"expires_at":now()+240}); c=lim()["chat"]
    check("context",(c["context"],c["free"],c["form"])==("10%"," · 900k free",1),c); check("the tip",c["tip"]==["Opus 5.6 xhigh, thinking on","Context: 100k of 1.0M used, 900k free","Cache: 92% hit, warm for 4m"],c["tip"])
    r=row("Main"); check("this account",(r["five"],r["week"],r["line"])==(21,37,"resets in 1h 43m"),r)
    # the other accounts, each from its own folder
    tell(p,D["Work"],five=(64,11400),week=(58,300000),api=200); tell(p,D["Client"],five=(92,3120),week=(71,90000),api=300); tell(p,D["Studio"],five=(100,3000),week=(12,400000),api=400)
    check("each account its own numbers",[(r["account"],r.get("five"),r.get("week")) for r in lim()["rows"]]==[("Main",21,37),("Work",64,58),("Client",92,71),("Studio",100,12),("Spare",None,None)],lim()["rows"])
    check("full soon, full now",row("Client")["line"].startswith("full in ") and row("Studio")["line"]=="full for 50m",lim()["rows"])
    # an old chat repeats old numbers; a folder nobody knows; broken input
    tell(p,five=(5,6180),week=(30,200000),api=400); check("old numbers do not come back",(row("Main")["five"],row("Main")["week"])==(21,37),row("Main"))
    tell(p,five=(24,6180),week=(37,200000),api=900); check("new numbers do",row("Main")["five"]==24,row("Main"))
    n=len(lim()["rows"]); tell(p,"C:/nobody",five=(77,600),api=950); check("an unknown folder is left out",len(lim()["rows"])==n and all(r.get("five")!=77 for r in lim()["rows"]))
    check("broken input is no problem",tell(p,raw="{oops")[:2]==(0,b"") and tell(p,raw="")[:2]==(0,b"") and s(cmd="list")["ok"]); check("a pane that is gone",tell(99999,ctx=50)[0]==0 and lim()["chat"]["context"]=="10%",lim()["chat"])
    check("pace, network and commit in the bar",wait(lambda:"B/s" in lim()["info"]["says"][1],6) and lim()["info"]["says"][0].startswith("on track · ~") and lim()["info"]["more"]==4,lim()["info"])
    t=s(cmd="thumbs")["tools"][0]; c=lim()["chat"]["rect"]; i=lim()["info"]["rect"]; check("first the model, then the buttons, then the rest",c[0]<20+s(cmd="side")["width"] and c[0]+c[2]<t["mic"][0]<t["rich"][0]<t["changes"][0]<i[0],(c,t,i))
    mv(700,300); gt.shot("l2_closed"); x,y,w,h=lim()["rings"][2]; mv(x+w/2,y+h/2); time.sleep(.3); gt.shot("l3_ring_tip")
    x,y,w,h=lim()["chat"]["rect"]; mv(x+w/2,y+h/2); time.sleep(.3); gt.shot("l4_context_tip")
    # a click opens it, the header closes it
    gt.size(1280,int(780*K)); foot=s(cmd="side")["foot"]; x,y,w,h=lim()["rect"]; click(x+w-20,y+h/2); check("opens with a glide",lim()["open"] and lim()["moving"]); time.sleep(.08); gt.shot("l5_opening"); still()
    L=lim(); check("all accounts fit",L["scroll"]==[0,0] and L["rect"][3]>280*K,L["rect"]); check("the last line stays",s(cmd="side")["foot"]==foot)
    check("pace, network, commit",[e[0] for e in lim()["extras"]]==["Pace","Network","Last commit"],lim()["extras"])
    check("the pace",lim()["extras"][0][1].startswith("on track · ~"),lim()["extras"]); check("the network speed comes",wait(lambda:"KB/s" in lim()["extras"][1][1] or "MB/s" in lim()["extras"][1][1],6),lim()["extras"])
    mv(700,300); time.sleep(.2); gt.shot("l6_open"); x,y,w,h=lim()["rings"][1]; mv(x+w/2,y+h/2); time.sleep(.3); gt.shot("l7_row_tip"); click(x+w/2,y+h/2); check("a click on an account does not close it",lim()["open"])
    # the last commit: of a real one, and the next
    R=W/"webshop"; R.mkdir(exist_ok=True); g=lambda *q:subprocess.run(["git","-C",str(R),"-c","user.name=t","-c","user.email=t@t",*q],capture_output=True,text=True,check=True).stdout.strip()
    g("init","-q","-b","master"); g("commit","-q","--allow-empty","-m","first")
    b=chat(R,"Webhook tests"); h1=g("log","-1","--format=%h"); check("the last commit",wait(lambda:lim()["extras"][2][1].startswith(h1)),(h1,lim()["extras"]))
    g("commit","-q","--allow-empty","-m","next"); h2=g("log","-1","--format=%h"); check("the next commit",h1!=h2 and wait(lambda:lim()["extras"][2][1]==f"{h2} · just now"),(h2,lim()["extras"])); s(cmd="focus",tab=a)
    # a low window: it scrolls, the projects keep their part
    gt.size(1280,480); still(); L=lim(); check("low window: scrolls",L["scroll"][1]>0,L); check("projects keep a part",L["rect"][1]-58*K>90,L["rect"]); x,y,w,h=L["rect"]; mv(x+60,y+h-20); s(cmd="mouse",do="wheel",x=x+60,y=y+h-20,delta=-1200); check("the wheel moves it",lim()["scroll"][0]==lim()["scroll"][1],lim()["scroll"]); gt.shot("l8_low")
    gt.size(1280,780); x,y,w,h=lim()["rect"]; click(x+60,y+15); still(); check("the header closes it",shut(),lim()["rect"])
    # less and less room in the bar
    forms=[]
    for w in (1500,1280,1100,900,800,720): gt.size(int(w*K),600); forms.append((lim()["chat"]["form"],-lim()["info"]["more"])); gt.shot(f"l9_{w}")
    check("the status gets shorter, and stays",forms==sorted(forms) and forms[0][1]<=-3 and forms[-1]>(1,-4),forms); gt.size(1280,780)
    s(cmd="scale",to=1.5); time.sleep(.3); lim(open=True); still(); gt.shot("l10_150"); check("150%",s(cmd="list")["ok"]); s(cmd="scale",to=1.0); time.sleep(.2)
    # it is there after a restart, open as it was
    time.sleep(1.2); gt.stop(); gt.start(1280,780); check("numbers and panel come back",lim()["open"] and row("Main")["five"]==24 and row("Work")["week"]==58,lim())
    lim(open=False); still(); mv(700,300); time.sleep(2); s(cmd="list"); time.sleep(3); f=s(cmd="list")["frames"]; check("closed: only the network speed is drawn at rest",f<=30,f); print("idle frames in 3 s",f)
    # without a chat: Claude is asked for the limits of each account, on a timer
    def put(name,five=None,week=None,**more):
        iso=lambda t:time.strftime("%Y-%m-%dT%H:%M:%S",time.gmtime(now()+t))+".123456+00:00" if t else None
        w=lambda v:v and {"utilization":v[0],"resets_at":iso(v[1])}
        (Path(D.get(name) or gt.CLAUDE)/"usage.json").write_text(json.dumps({"subscription_type":"max","rate_limits_available":True,"rate_limits":{"five_hour":w(five),"seven_day":w(week)},**more}))
    def log(name):
        f=Path(D.get(name) or gt.CLAUDE)/"asked.log"; return [l.split("\t") for l in f.read_text().splitlines()] if f.exists() else []
    everybody=["Main",*D]; asks=lambda:[len(log(n)) for n in everybody]; tips=lambda:dict(zip(everybody,lim()["tips"]))
    gt.stop(); c=A/"config.toml"; t=c.read_text(encoding="utf-8"); on="\n".join(["limits_every = 5",*[l for l in t.splitlines() if not l.startswith("limits_every")]])+"\n"
    for n in everybody: (Path(D.get(n) or gt.CLAUDE)/"asked.log").unlink(missing_ok=True); (Path(D.get(n) or gt.CLAUDE)/"usage.json").unlink(missing_ok=True)
    old=json.loads((A/"limits.json").read_text())
    for l in old.values(): l["seen"]=now()-20*3600
    (A/"limits.json").write_text(json.dumps(old))
    put("Main",(3,9000),(44,200000)); put("Work",(100,2400),(90,300000)); put("Client",(0,None),(57,90000)); put("Studio",rate_limits=None); put("Spare",rate_limits_available=False,subscription_type=None,rate_limits=None)
    try:
        gt.start(1280,780); check("not asked by default in a test",asks()==[0]*5,asks()); gt.stop()
        c.write_text(on,encoding="utf-8"); os.environ["ANTHROPIC_API_KEY"]="made-up"; gt.start(1280,int(780*K)); lim(open=True); still(); gt.shot("l12_before")
        check("each account is asked once",wait(lambda:asks()==[1]*5 and not lim()["asking"],15),(asks(),lim()["asking"])); r={x["account"]:(x.get("five"),x.get("week"),x["line"]) for x in lim()["rows"]}
        check("new numbers without a chat",r["Main"][:2]==(3,44) and r["Main"][2].startswith("resets in 2h") and r["Work"][:2]==(100,90) and r["Work"][2]=="full for 40m",r); check("5 hours that did not start",r["Client"]==(0,57,"ready"),r)
        check("no numbers: the old ones stay, with their age",r["Studio"][:2]==(100,12) and "Updated 20h ago" in tips()["Studio"] and tips()["Studio"][-1].startswith("No answer the last time. Grace asks again in 5m"),(r,tips()["Studio"])); check("not signed in",r["Spare"]==(None,None,"not signed in?") and "/login" in tips()["Spare"][-1],(r,tips()["Spare"]))
        check("the tip says how new",tips()["Main"][-2:]==["Updated just now","Grace asks again in 5m"],tips()["Main"])
        q=log("Main")[0]; check("no message, no tools, no hooks, no chat file, no tidying up",all(x in q[2] for x in ("-p ","--safe-mode","--strict-mcp-config","--no-session-persistence",'--settings {"cleanupPeriodDays":36500}')) and json.loads(q[3])["request"]["subtype"]=="get_usage",q)
        check("a key wins only for the normal account",[log(n)[0][1] for n in everybody]==["true","false","false","false","false"],[log(n)[0][1] for n in everybody])
        mv(700,300); time.sleep(.3); gt.shot("l13_asked"); x,y,w,h=lim()["rings"][0]; mv(x+w/2,y+h/2); time.sleep(.3); gt.shot("l14_asked_tip"); mv(700,300)
        check("kept on disk",json.loads((A/"limits.json").read_text())[""]["five"]["used"]==3)
        # signed in since then, and a first answer in a chat
        p=lim()["pane"]; time.sleep(1.1); tell(p,D["Spare"],five=(6,9000),week=(2,400000),api=100,sid="new"); check("signed in: the chat's numbers count",row("Spare")["line"].startswith("resets in 2h") and row("Spare")["five"]==6 and not any("/login" in l for l in tips()["Spare"]),(row("Spare"),tips()["Spare"]))
        # opening the list: only numbers older than a minute are asked for again
        lim(open=False); still(); lim(open=True); time.sleep(2.5); check("opened again: too soon",asks()==[1]*5,asks())
        old=json.loads((A/"limits.json").read_text()); gt.stop(); old[""]["seen"]=now()-90; old[D["Work"]]["seen"]=now()-200; old[D["Client"]]["seen"]=now()-400; (A/"limits.json").write_text(json.dumps(old)); lim_open=json.loads((A/"session.json").read_text()).get("limits_open"); gt.start(1280,int(780*K))
        check("only the old ones after a start",wait(lambda:asks()==[1,1,2,2,1],12) and lim_open,(asks(),lim_open)); lim(open=False); still(); time.sleep(1.2); check("still so",asks()==[1,1,2,2,1],asks()); lim(open=True); check("opened: sooner",wait(lambda:asks()==[2,2,2,2,1],6),asks())
    finally:
        os.environ.pop("ANTHROPIC_API_KEY",None)
        if gt.hwnd(): gt.stop()
        c.write_text(t,encoding="utf-8")
    gt.start(1280,780)
    # your own status line, if you want that
    gt.stop(); c=A/"config.toml"; t=c.read_text(encoding="utf-8")
    try:
        c.write_text("status_in_grace = false\n"+t,encoding="utf-8"); gt.start(1280,780); check("switched off: no panel",lim()["rect"][3]==0,lim()["rect"]); gt.shot("l11_off")
    finally: gt.stop(); c.write_text(t,encoding="utf-8")
finally:
    if gt.hwnd(): gt.stop()
print(ok,"ok,",len(bad),"failed",bad)
