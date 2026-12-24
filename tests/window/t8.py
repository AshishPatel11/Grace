"""Project sidebar: what the review found. Starts and stops its own window."""
import gt,time,json,subprocess,shutil
from t4_help import chat,fresh_start
s=gt.send; ok=0; bad=[]
def check(n,c,e=""):
    global ok
    if c: ok+=1
    else: bad.append(n); print("FAIL",n,e)
def side(): return s(cmd="side")
def rows(): return side()["rows"]
def tab(t): return next(r for r in rows() if r.get("title")==t)
def proj(t): return next(r for r in rows() if r.get("project")==t)
def mid(r): x,y,w,h=r["rect"]; return x+w/2,y+h/2
def mv(x,y): s(cmd="mouse",do="move",x=x,y=y)
def click(x,y,b=0): mv(x,y); s(cmd="mouse",do="down",x=x,y=y,button=b); s(cmd="mouse",do="up",x=x,y=y,button=b)
def wait(f,sec=4):
    t=time.time()
    while time.time()-t<sec:
        if f(): return True
        time.sleep(.05)
    return False
B=gt.ROOT/"work"/"bar"
def repo(n):
    d=B/n; (d/".git"/"refs").mkdir(parents=True,exist_ok=True); (d/".git"/"objects").mkdir(exist_ok=True); (d/".git"/"HEAD").write_text("ref: refs/heads/main\n"); return d
A={n:repo(n) for n in ("alpha","beta","gamma","delta","eps")}
fresh_start(1280,780)
for t in list(s(cmd="list")["tabs"]): pass
# colours: reopened project meets a newer one
def new(d): return s(cmd="new_tab",profile="PowerShell",cwd=str(d))["index"]
new(A["alpha"]); a0=proj("alpha")["color"]; click(*mid(next(r for r in rows() if "tab" in r and r["tab"]==next(t["index"] for t in s(cmd="list")["tabs"] if t["project"]=="alpha"))),b=1)
check("alpha closed",not any(r.get("project")=="alpha" for r in rows()),rows())
new(A["beta"]); new(A["alpha"]); c=[r["color"] for r in rows() if r.get("project") in("alpha","beta")]; check("two open projects, two colours",len(set(c))==2,(a0,c))
# the branch comes from the background and follows a checkout
check("branch shown",wait(lambda:"main" in proj("alpha")["line"]),proj("alpha")["line"]); (A["alpha"]/".git"/"HEAD").write_text("ref: refs/heads/fix/login\n"); check("branch follows",wait(lambda:proj("alpha")["line"].startswith("fix/login")),proj("alpha")["line"])
(A["alpha"]/".git"/"HEAD").write_text("ref: refs/heads/main\n")
# many tabs in a short window
for n in ("gamma","delta","eps"):
    for k in range(3):
        i=chat(A[n],"x"); s(cmd="menu_pick",menu="tab",tab=i,label="Rename"); [s(cmd="key",vk=8) for _ in range(8)]; s(cmd="type",text=f"{n} chat {k}"); s(cmd="key",vk=13)
wait(lambda:any(r.get("title")=="eps chat 2" for r in rows())); gt.size(1000,460); time.sleep(.5)
s(cmd="focus",tab=next(r["tab"] for r in rows() if r.get("title")=="gamma chat 0")); time.sleep(.4)
x,y=120,250; mv(x,y)
for d in (-120,-120,120,-240):
    s(cmd="mouse",do="wheel",x=x,y=y,delta=d); r=[r for r in rows() if r["rect"][1]<=y<r["rect"][1]+r["rect"][3]]; h=[r.get("title",r.get("project")) for r in rows() if r["hot"]]
    check(f"after the wheel the highlight is under the mouse ({d})",h==[q.get("title",q.get("project")) for q in r],(h,[q.get("title") for q in r]))
# closing another tab leaves the list where it is
sc=side()["scroll"]; check("list is scrolled",sc>0,sc); act=next(t["title"] for t in s(cmd="list")["tabs"] if t["active"]); v=[r for r in rows() if "tab" in r and r["title"]!=act and 100<r["rect"][1]<330][0]
n=len(s(cmd="list")["tabs"]); click(*mid(v),b=1); time.sleep(.35); check("another tab closed",len(s(cmd="list")["tabs"])==n-1); check("the list did not jump",sc-31<=side()["scroll"]<=sc,(sc,side()["scroll"])); check("same tab open",act==next(t["title"] for t in s(cmd="list")["tabs"] if t["active"]))
# double click on a row under the bottom fade renames that row
s(cmd="mouse",do="wheel",x=x,y=y,delta=2400); time.sleep(.1); foot=s(cmd="limits")["rect"][1]+5; v=[r for r in rows() if "tab" in r and r["rect"][1]+10<foot-6 and not r["title"]=="PowerShell"][-1]; X,Y=60,v["rect"][1]+5
click(X,Y); click(X,Y); s(cmd="type",text="!"); gt.shot("b1_rename"); s(cmd="key",vk=13); check("double click at the edge renames that row",any(r.get("title")==v["title"]+"!" for r in rows()),(v["title"],[r.get("title") for r in rows()]))
# folding at the bottom: rows fade out, nothing jumps
s(cmd="mouse",do="wheel",x=x,y=y,delta=-4800); time.sleep(.1); p=proj("eps"); click(*mid(p)); check("folding glides",side()["moving"]); time.sleep(.04); gt.shot("b2_folding"); time.sleep(.3); check("then rests",not side()["moving"]); check("folded and open: says which tab","eps" not in (proj("eps")["line"],) ,proj("eps")["line"]); gt.shot("b3_folded")
# a very long name in a narrow window: tooltip and rename box
gt.size(1280,780); i=next(t["index"] for t in s(cmd="list")["tabs"] if t["title"].startswith("gamma")); s(cmd="focus",tab=i); s(cmd="menu_pick",menu="tab",tab=i,label="Rename"); s(cmd="type",text=" with a really long name that never ends"*6); gt.shot("b4_long"); s(cmd="key",vk=13)
for w in (1000,700,520,420):
    gt.size(w,500); t=[t for t in s(cmd="list")["tabs"] if t["rect"][2]>0][0]["rect"]; mv(t[0]+20,t[1]+10); time.sleep(.12); gt.shot(f"b5_tip{w}")
check("tooltips in narrow windows do not crash",s(cmd="list")["ok"]); gt.size(1280,780)
time.sleep(.5); s(cmd="list"); mv(700,400); time.sleep(2.5); f=s(cmd="list")["frames"]; check("idle: nothing drawn",f<=30,f); print("idle frames in 2.5 s",f)
print(ok,"ok,",len(bad),"failed",bad); gt.stop()
