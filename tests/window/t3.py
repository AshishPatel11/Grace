"""Crowded strip, restart, and close / sleep a whole project."""
import time,gt,json
s=gt.send; ok=0; bad=[]
def check(n,c,e=""):
    global ok
    if c: ok+=1
    else: bad.append(n); print("FAIL",n,e)
def tabs(): return s(cmd="list")["tabs"]
def groups():
    out=[]
    for r in s(cmd="side")["rows"]:
        if "project" in r: out.append((r["project"],[]))
        else: out[-1][1].append(r["title"])
    return out
def fits(name):
    l=[t for t in tabs() if t["rect"][2]>0]; last=max(t["rect"][0]+t["rect"][2] for t in l)
    import ctypes; from ctypes import wintypes
    r=wintypes.RECT(); gt.u.GetClientRect(gt.hwnd(),ctypes.byref(r))
    check(name+": clear of the window buttons",last<r.right-138-56,(last,r.right)); check(name+": open tab visible",any(t["active"] for t in l)); return len(l)
# a restart keeps projects, order, names, the moved tab, width and the open tab
before,act,w=groups(),next(t["title"] for t in tabs() if t["active"]),s(cmd="side")["width"]
s(cmd="side",open=False); gt.stop(); gt.start(); time.sleep(1.5)
check("closed stays closed",s(cmd="side")["width"]==0); s(cmd="side",open=True); time.sleep(.4)
now=groups(); check("same projects",[g[0] for g in now]==[g[0] for g in before],(before,now)); check("same number of tabs",[len(g[1]) for g in now]==[len(g[1]) for g in before]); check("same width",s(cmd="side")["width"]==w)
# crowded
s(cmd="side",open=False); time.sleep(.4); s(cmd="mouse",do="move",x=700,y=400); fits("10 tabs"); gt.shot("c1_ten")
s(cmd="mouse",do="move",x=130,y=20); time.sleep(.4); gt.shot("c2_tip")
gt.size(600,500); n=fits("narrow"); s(cmd="mouse",do="move",x=300,y=300); gt.shot("c3_narrow")
for i in range(len(tabs())): s(cmd="focus",tab=i+1); fits(f"narrow, tab {i+1}")
gt.size(1280,780); s(cmd="side",open=True); time.sleep(.4)
# sleep and close a project: only its own tabs
i=next(t["index"] for t in tabs() if t["project"]=="storefront"); total=len(tabs()); mine=sum(t["project"]=="storefront" for t in tabs())
s(cmd="menu_pick",menu="project",tab=i,label="Sleep all its tabs (frees their RAM)"); time.sleep(1.5); st=[(r["title"],r["status"]) for r in s(cmd="side")["rows"] if "tab" in r]
check("project sleeps",sum(x[1]=="sleeping" for x in st)>=1,st); gt.shot("c4_sleep")
m=s(cmd="menu_pick",menu="project",tab=i,label=f"Close its {mine} tabs…"); time.sleep(.4); check("asks first",len(tabs())==total); yes=gt.answer_box(); time.sleep(.4)
check("closes its tabs only",yes and len(tabs())==total-mine and all(t["project"]!="storefront" for t in tabs()),(yes,m,len(tabs()),total,mine))
print(ok,"ok,",len(bad),"failed",bad); gt.stop()
