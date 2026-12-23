"""Clicks, drags and shortcuts of the project sidebar, checked through the test copy's pipe."""
import time,gt,json
s=gt.send; ok=0; bad=[]
def check(name,cond,extra=""):
    global ok
    if cond: ok+=1
    else: bad.append(name); print("FAIL",name,extra)
def side(): return s(cmd="side")
def groups():
    out=[]
    for r in side()["rows"]:
        if "project" in r: out.append((r["project"],[]))
        else: out[-1][1].append(r["title"])
    return out
def row(title): return next(r for r in side()["rows"] if r.get("title")==title or r.get("project")==title)
def mid(r): x,y,w,h=r; return x+w/2,y+h/2
def click(x,y,b=0): s(cmd="mouse",do="move",x=x,y=y); s(cmd="mouse",do="down",x=x,y=y,button=b); s(cmd="mouse",do="up",x=x,y=y,button=b)
def key(vk,ctrl=False,shift=False): return s(cmd="key",vk=vk,ctrl=ctrl,shift=shift)
def active(): return next(t for t in s(cmd="list")["tabs"] if t["active"])
def strip(): return [t["title"] for t in s(cmd="list")["tabs"] if t["rect"][2]>0]

# a click on a row shows that tab, and the strip shows its project only
click(*mid(row("Fix the login redirect")["rect"])); time.sleep(.6)
check("click opens tab",active()["title"]=="Fix the login redirect"); check("strip = project",strip()==["Fix the login redirect","PowerShell","Webhook retry tests"],strip())
# jump to the chat that needs you, with the key and with the red button
key(0x41,True,True); check("Ctrl+Shift+A",active()["title"]=="Webhook retry tests",active())
click(*mid(row("Release notes draft")["rect"])); click(*mid(side()["pill"])); check("red button",active()["title"]=="Webhook retry tests")
# Ctrl+Shift+2 goes to the 2nd project, and back to the tab it was left at
key(0x32,True,True); check("Ctrl+Shift+2",active()["project"]=="storefront"); key(0x32,True); check("Ctrl+2 = 2nd in strip",active()["title"]=="PowerShell")
key(0x31,True,True); check("back to last tab",active()["title"]=="Webhook retry tests"); key(0x32,True,True); check("remembers PowerShell",active()["title"]=="PowerShell" and active()["project"]=="storefront")
# Ctrl+Tab goes round inside the project; the key above Tab goes to the next project
import ctypes; OVER=ctypes.windll.user32.MapVirtualKeyW(0x29,1); TAB=9; seen=[]
click(*mid(row("Fix the login redirect")["rect"]))
for _ in range(4): seen.append(active()["title"]); key(TAB,True)
check("Ctrl+Tab stays in the project",seen==["Fix the login redirect","PowerShell","Webhook retry tests","Fix the login redirect"],seen); key(TAB,True,True); key(TAB,True,True); check("Ctrl+Shift+Tab goes back, round too",active()["title"]=="Webhook retry tests",active()["title"])
click(*mid(row("Webhook retry tests")["rect"])); order=[g[0] for g in groups()]; seen=[]
for _ in range(len(order)+1): seen.append(active()["project"]); key(OVER,True)
check("Ctrl+` goes through the projects, round and round",seen==[order[(order.index("Classpulse")+k)%len(order)] for k in range(len(order)+1)],(seen,order)); key(OVER,True,True); check("Ctrl+Shift+` goes back, to the tab you left",active()["title"]=="Webhook retry tests",active()["title"])
click(*mid(row("Release notes draft")["rect"])); key(TAB,True); check("a project with one tab: Ctrl+Tab stays and says why",active()["title"]=="Release notes draft" and "Ctrl+`" in (s(cmd="menu_pick",menu="tab",tab=active()["index"])["toast"] or "")); key(0x32,True,True)
# fold and unfold
time.sleep(.6); click(*mid(row("Classpulse")["rect"])); check("folds",dict(groups())["Classpulse"]==[]); check("glides",side()["moving"]); time.sleep(.35); check("then stops",not side()["moving"])
gt.shot("s2_folded"); click(*mid(row("Classpulse")["rect"])); check("unfolds",len(dict(groups())["Classpulse"])==3)
# drag a project up; it must not fold
a=mid(row("pulse-term")["rect"]); b=mid(row("Classpulse")["rect"])
s(cmd="mouse",do="down",x=a[0],y=a[1])
for k in range(1,9): s(cmd="mouse",do="move",x=a[0],y=a[1]+(b[1]-a[1])*k/8)
s(cmd="mouse",do="up",x=b[0],y=b[1]); g=[x[0] for x in groups()]
check("project dragged first",g[0]=="pulse-term",g); check("not folded by a drag",len(dict(groups())["pulse-term"])==1); check("Other stays last",g[-1]=="Other")
check("active tab kept",active()["project"]=="storefront")
# drag a tab inside its project; another project does not take it
time.sleep(.6); a=mid(row("Webhook retry tests")["rect"]); b=mid(row("Fix the login redirect")["rect"]); c=mid(row("notes")["rect"])
s(cmd="mouse",do="down",x=a[0],y=a[1]); s(cmd="mouse",do="move",x=b[0],y=b[1]); s(cmd="mouse",do="up",x=b[0],y=b[1])
check("tab dragged up",dict(groups())["Classpulse"][0]=="Webhook retry tests",groups())
time.sleep(.6); a=mid(row("Webhook retry tests")["rect"]); s(cmd="mouse",do="down",x=a[0],y=a[1]); s(cmd="mouse",do="move",x=c[0],y=c[1]+30); s(cmd="mouse",do="up",x=c[0],y=c[1]+30)
check("tab stays in project","Webhook retry tests" in dict(groups())["Classpulse"])
# menus
i=next(t["index"] for t in s(cmd="list")["tabs"] if t["title"]=="Release notes draft")
m=s(cmd="menu_pick",menu="tab",tab=i,label="storefront"); check("Move to project",("Release notes draft" in dict(groups())["storefront"]) and "notes" not in dict(groups()),(m["items"],groups()))
i=next(t["index"] for t in s(cmd="list")["tabs"] if t["title"]=="Release notes draft"); s(cmd="menu_pick",menu="tab",tab=i,label="Back to its own"); check("and back","Release notes draft" in dict(groups()).get("notes",[]),groups())
i=next(t["index"] for t in s(cmd="list")["tabs"] if t["project"]=="Classpulse")
s(cmd="menu_pick",menu="project",tab=i,label="Rename"); [key(8) for _ in range(12)]; s(cmd="type",text="School app"); gt.shot("s3_rename"); key(13); check("rename project","School app" in dict(groups()),groups())
s(cmd="menu_pick",menu="project",tab=i,label="Sky"); s(cmd="menu_pick",menu="project",tab=i,label="Move up"); check("Move up",groups()[0][0]=="School app",groups())
# double-click renames a tab in its row
time.sleep(.6); p=mid(row("Cart totals are wrong")["rect"]); click(*p); click(*p); s(cmd="type",text=" (VAT)"); key(13); check("double-click rename","Cart totals are wrong (VAT)" in dict(groups())["storefront"],groups())
# + on a header: a new chat in that folder
n=len(dict(groups())["notes"]); click(*mid(row("notes")["button"])); check("+ adds here",len(dict(groups())["notes"])==n+1 and active()["project"]=="notes",groups())
# Ctrl+Shift+T inside a project stays in it
key(0x54,True,True); check("new tab stays in project",len(dict(groups())["notes"])==n+2 and active()["project"]=="notes")
# × closes on release; the next open tab is in the same project
time.sleep(.6); r=[x for x in side()["rows"] if x.get("tab")==active()["index"]][0]; click(*mid(r["button"])); check("x closes",len(dict(groups())["notes"])==n+1 and active()["project"]=="notes",groups()); time.sleep(.5)
r=[x for x in side()["rows"] if x.get("tab")==active()["index"]][0]; s(cmd="mouse",do="down",x=mid(r["button"])[0],y=mid(r["button"])[1]); s(cmd="mouse",do="up",x=600,y=400); check("let go elsewhere = not closed",len(dict(groups())["notes"])==n+1)
r=[x for x in side()["rows"] if x.get("tab")==active()["index"]][0]; click(*mid(r["rect"]),b=1); check("middle click closes",len(dict(groups())["notes"])==n)
# same folder name twice
for c in "ab": s(cmd="new_tab",profile="PowerShell",cwd=str(gt.ROOT/"work"/f"client-{c}"/"web"))
g=[x[0] for x in groups()]; check("twins named apart","web (client-a)" in g and "web (client-b)" in g,g)
# resize, close, narrow window
s(cmd="mouse",do="down",x=side()["width"],y=300); s(cmd="mouse",do="move",x=300,y=300); s(cmd="mouse",do="up",x=300,y=300); check("resize",side()["width"]==300,side()["width"])
click(*mid(row("School app")["rect"])); time.sleep(.4); gt.shot("s4_wide"); click(*mid(row("School app")["rect"]))
key(0x42,True,True); time.sleep(.12); gt.shot("s5_sliding"); time.sleep(.4); check("Ctrl+Shift+B closes",side()["width"]==0); check("strip shows all",len(strip())==len(s(cmd="list")["tabs"])); gt.shot("s6_closed")
click(*mid(side()["toggle"])); time.sleep(.4); check("button opens",side()["width"]==300)
gt.size(600,500); check("narrow window hides it",side()["width"]==0 and side()["open"]); gt.shot("s7_narrow"); gt.size(1280,780); check("and it comes back",side()["width"]==300)
s(cmd="list"); time.sleep(.2)
for k in range(60): s(cmd="mouse",do="move",x=100,y=60+k*8)
l=s(cmd="list"); print("frame avg/max ms",l["frame_avg_ms"],l["frame_max_ms"],"frames",l["frames"],"grace MB",l["grace_mb"])
s(cmd="mouse",do="move",x=700,y=400); time.sleep(.8); s(cmd="list"); time.sleep(3); print("frames drawn in 3 idle s:",s(cmd="list")["frames"])
before=groups(); (gt.ROOT/"before.json").write_text(json.dumps(before)); print(ok,"ok,",len(bad),"failed",bad)
