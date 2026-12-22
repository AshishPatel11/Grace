"""Chrome per account: the menu lines, picking, opening (a stand-in for chrome.exe), the note."""
import json,os,time,gt
s=gt.send; ok=0; bad=[]
def check(n,c,e=""):
    global ok
    if c: ok+=1
    else: bad.append(n); print("FAIL",n,e)
D=gt.ROOT/"chrome data"; STATE=D/"Local State"; EXE=D/"fake chrome.cmd"; OUT=D/"opened.txt"; ACC=gt.ROOT/"appdata"/"Grace-dev"/"accounts.json"
for p in ("Default","Profile 1","Profile 2"): (D/p).mkdir(parents=True,exist_ok=True)
info={"Default":{"name":"Person 1","gaia_given_name":"Sam","is_using_default_name":True,"user_name":"sam@example.com"},"Profile 1":{"name":"R&D 🚀"},"Profile 2":{"name":"Work"},"Profile 5":{"name":"Folder is gone"}}
def state(x): STATE.write_text(x if isinstance(x,str) else json.dumps({"profile":{"info_cache":x,"profiles_order":["Default","Profile 1","Profile 2"]}}),encoding="utf8")
def fake(): EXE.write_text('@echo off\r\necho %* [%CLAUDE_CONFIG_DIR%]>>"%~dp0opened.txt"\r\n')
def opened(wait=1.5):
    t=time.time()
    while time.time()-t<wait:
        if OUT.exists() and OUT.read_text().endswith("\n"): break
        time.sleep(.05)
    r=OUT.read_text().strip() if OUT.exists() else ""; OUT.unlink(missing_ok=True); return r
def C(acc=0,label="",**k): return s(cmd="chrome",account=acc,label=label,**k)
state(info); fake(); OUT.unlink(missing_ok=True)
os.environ.update(GRACE_CHROME_STATE=str(STATE),GRACE_CHROME_EXE=str(EXE))
old=ACC.read_bytes() if ACC.exists() else None
ACC.parent.mkdir(parents=True,exist_ok=True)
ACC.write_text(json.dumps([{"name":"Main","dir":"","color":0,"chrome":None},{"name":"Work","dir":str(gt.ROOT/"claude-work"),"color":2,"chrome":None}]))
if gt.hwnd(): gt.stop()
gt.start(); time.sleep(1)
HELP="How to set up Chrome…"; OPEN="Open this account's Chrome"
# the lines
r=C(); check("lines, nothing chosen",r["items"]==["Chrome profile","None\t✓","Sam","R&&D 🚀","Work","Folder is gone",HELP],r); check("no e-mail","@" not in json.dumps(r))
check("no such account",not C(7)["ok"])
# pick, saved, tick
r=C(0,"R&&D 🚀"); check("pick",r["chosen"]=="Profile 1" and "R&D" in r["toast"],r)
check("saved",json.loads(ACC.read_text(encoding="utf8"))[0]["chrome"]=="Profile 1")
r=C(); check("tick and open line",r["items"][1]=="None" and "R&&D 🚀\t✓" in r["items"] and OPEN in r["items"],r)
r=C(1); check("used by the other account","R&&D 🚀\tused by Main" in r["items"],r)
r=C(1,"R&&D 🚀"); check("warns when shared","Main uses this" in r["toast"],r); r=C(1,"Work"); check("second account",r["chosen"]=="Profile 2",r)
# open: right folder, not this account's Claude folder
C(0,OPEN); o=opened(); check("opens profile 1",'--profile-directory=Profile 1' in o and "[]" in o,o)
C(1,OPEN); o=opened(); check("opens profile 2",'--profile-directory=Profile 2' in o,o)
# a restart keeps it
gt.stop(); gt.start(); time.sleep(1); check("kept after a restart",C(0)["chosen"]=="Profile 1" and C(1)["chosen"]=="Profile 2")
# deleted profiles are never opened
r=C(0,OPEN,set="Profile 9"); check("deleted: said and shown","any more" in r["toast"] and "Profile 9 (not found)\t✓" in r["items"],r); check("deleted: not opened",opened(.6)=="")
r=C(0,"Profile 9 (not found)"); check("deleted: pick explains","any more" in r["toast"],r)
r=C(0,OPEN,set="Profile 5"); check("folder gone: not opened","any more" in r["toast"] and opened(.6)=="",r)
r=C(0,"None"); check("none",r["chosen"] is None and OPEN not in C()["items"],r)
# one profile, broken, missing file
state({"Default":info["Default"]}); r=C(); check("one profile",r["items"]==["Chrome profile","None\t✓","Sam",HELP],r)
state('{"profile":'); r=C(0,OPEN,set="Profile 1"); check("broken file: nothing is opened, and it says so","could not read" in (r["toast"] or "") and opened(.6)=="",r)
STATE.unlink(); r=C(0,"None"); check("missing file",r["ok"] and r["chosen"] is None,r); r=C(); check("missing file: lines",r["items"]==["Chrome profile","None\t✓",HELP],r)
# no Chrome
EXE.unlink(); r=C(0,set="Profile 1"); check("no Chrome: only the help",r["items"]==[HELP],r); C(0,HELP); time.sleep(.3); gt.shot("n3_no_chrome"); s(cmd="key",vk=27)
# the note
fake(); state(info); s(cmd="mouse",do="move",x=5,y=400); r=C(0,HELP); check("note opens",r["note"] is not None,r); time.sleep(.4)
b=lambda r:(r[0]+r[2]/2,r[1]+r[3]/2)
n=C()["note"]; check("note is on screen",n["card"][2]>300 and n["ok"][2]>0 and n["open"][2]>0,n); gt.shot("n1_note")
x,y=b(n["ok"]); s(cmd="mouse",do="move",x=x,y=y); time.sleep(.3); gt.shot("n2_hover")
c=n["card"]; s(cmd="click",x=c[0]+20,y=c[1]+20); check("a click on the card keeps it",C()["note"] is not None)
s(cmd="type",text="x"); s(cmd="key",vk=65); check("letters keep it",C()["note"] is not None)
s(cmd="key",vk=27); check("Esc closes",C()["note"] is None)
C(0,HELP); time.sleep(.3); n=C()["note"]; s(cmd="click",x=b(n["ok"])[0],y=b(n["ok"])[1]); check("Got it closes",C()["note"] is None)
C(0,HELP); time.sleep(.3); n=C()["note"]; s(cmd="click",x=b(n["open"])[0],y=b(n["open"])[1]); check("button opens Chrome",C()["note"] is None and "Profile 1" in opened())
C(0,HELP); s(cmd="click",x=5,y=400); check("a click outside closes",C()["note"] is None)
gt.size(600,500); C(0,HELP); time.sleep(.4); n=C()["note"]; gt.shot("n4_narrow")
import ctypes; from ctypes import wintypes
w=wintypes.RECT(); gt.u.GetClientRect(gt.hwnd(),ctypes.byref(w)); check("fits a small window",n["card"][0]>=0 and n["card"][1]>=0 and n["ok"][1]+n["ok"][3]<=w.bottom and n["card"][0]+n["card"][2]<=w.right,(n,w.right,w.bottom))
s(cmd="key",vk=13); gt.size(1280,780); C(0,"None"); gt.stop()
if old is None: ACC.unlink(missing_ok=True)
else: ACC.write_bytes(old)
print(ok,"ok,",len(bad),"failed",bad)
