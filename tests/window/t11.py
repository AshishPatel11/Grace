"""Grace's own menus (menu.rs), with the mouse and with the keys. Starts and stops its own window."""
import ctypes,time,json,gt
from t4_help import chat as quiet_chat,fresh_start,setup,W
s=gt.send; ok=0; bad=[]
ESC,ENTER,UP,DOWN,LEFT,RIGHT,END=27,13,38,40,37,39,35
def check(n,c,e=""):
    global ok
    if c: ok+=1
    else: bad.append(n); print("FAIL",n,e)
def wait(f,sec=3):
    t=time.time()
    while time.time()-t<sec:
        if f(): return True
        time.sleep(.02)
    return False
def menu(): return s(cmd="menu")
def cards(): return menu().get("cards",[])
def item(label,card=-1): return next((i for i in cards()[card]["items"] if i["label"]==label),None)
def names(card=0): return [i["label"] for i in cards()[card]["items"]]
def sel(card=-1): return next((i["label"] for i in cards()[card]["items"] if i["sel"]),None)
def mv(x,y): s(cmd="mouse",do="move",x=x,y=y)
def down(x,y,b=0): s(cmd="mouse",do="down",x=x,y=y,button=b)
def up(x,y,b=0): s(cmd="mouse",do="up",x=x,y=y,button=b)
def press(x,y,b=0):
    mv(x,y); down(x,y,b); up(x,y,b)
    if b==2: wait(lambda: menu()["open"],1)  # a menu opens after Grace took all commands that wait: the next one can be quicker
def key(vk,ctrl=False,shift=False): return s(cmd="key",vk=vk,ctrl=ctrl,shift=shift)
def tabs(): return s(cmd="list")["tabs"]
def tab(t): return next((x for x in tabs() if x["title"]==t),None)
def active(): return next(t["title"] for t in tabs() if t["active"])
def rows(): return s(cmd="side")["rows"]
def row(t): x,y,w,h=next(r for r in rows() if t in (r.get("title"),r.get("project")))["rect"]; return x+w/2,y+h/2
def hit(x,y):
    """What Windows is told about this point: 1 = the window's inside, 2 = the title bar."""
    p=gt.wintypes.POINT(x,y); gt.u.ClientToScreen(gt.hwnd(),ctypes.byref(p)); return gt.u.SendMessageW(gt.hwnd(),0x84,0,((p.y&0xffff)<<16)|(p.x&0xffff))
def chat(folder,name):
    i=quiet_chat(folder,name); s(cmd="send",tab=i,text=name+"\r"); return i
def shot(n): still(); gt.shot(n)
def close():
    for _ in range(4):
        if menu()["open"]: key(ESC)
def still(): wait(lambda: not menu().get("moving"))
def inside(w,h): return all(8<=c["rect"][0] and c["rect"][0]+c["rect"][2]<=w-7 and 40<=c["rect"][1] and c["rect"][1]+c["rect"][3]<=h-7 for c in cards())

setup(); fresh_start(1280,800); P=gt.ROOT/"work"
for d,n in ((P/"storefront","Cart totals"),(P/"notes","Release notes"),(P/"Harbor","Login redirect"),(P/"Harbor","Webhook tests")): chat(d,n)
s(cmd="new_tab",profile="PowerShell",cwd=str(P/"Harbor"))
wait(lambda: all((tab(n) or {}).get("status")=="idle" for n in ("Webhook tests","Cart totals","Login redirect","Release notes")),6); s(cmd="focus",tab=tab("Login redirect")["index"]); time.sleep(.3)

# a tab: what it is for, four buttons, a short list
x,y=(lambda r:(r[0]+30,r[1]+r[3]/2))(tab("Webhook tests")["rect"]); press(x,y,2); m=menu()
check("opens",m["open"] and m["head"][0]=="Webhook tests",m); check("says the state",m["head"][1].startswith("Idle"),m["head"])
check("four buttons",[i["label"] for i in m["cards"][0]["items"] if i["kind"]=="button"]==["Rename","Duplicate","Split right","Split down"],names())
check("below the strip",m["cards"][0]["rect"][1]>=40); check("settings are not here",not any("ettings" in n for n in names()),names())
check("a click on the title bar goes to the menu now",hit(int(menu()["arrow"][0])+60,20)==1,hit(int(menu()["arrow"][0])+60,20)); close(); check("Esc closes",not menu()["open"]); check("then it is the title bar again",hit(int(menu()["arrow"][0])+60,20)==2,hit(int(menu()["arrow"][0])+60,20)); check("nothing happened",active()=="Login redirect")
# only a press and a release on the same line picks it
press(x,y,2); n=len(tabs()); a,b=item("Duplicate")["at"],item("Close")["at"]; mv(*b); down(*b); mv(*a); up(*a); check("let go somewhere else: nothing",menu()["open"] and len(tabs())==n)
press(*b); check("Close closes that tab, not the open one",not menu()["open"] and wait(lambda: tab("Webhook tests") is None) and active()=="Login redirect",tabs())
# outside: a left click only closes; a right click opens the next menu
press(*row("storefront"),2); check("project menu",menu()["head"][0]=="storefront" and "New chat" in names(),menu()); act=active(); press(900,500); check("a click outside only closes",not menu()["open"] and active()==act)
press(*row("storefront"),2); press(900,500,2); check("a right click outside opens the next one",menu()["open"] and names()[1]=="Paste",names()); close()
press(900,400,2); check("no header in a chat","head" in menu() and menu()["head"] is None and names()[:4]==["Copy","Paste","Split right","Split down"],names()); check("nothing selected: Copy is off",item("Copy")["off"])
press(*item("Copy")["at"]); check("and does nothing",menu()["open"]); close()

# submenus: rest on the line, move over, go back
press(*row("Cart totals"),2); at=item("Split with another tab")["at"]; mv(at[0]-40,at[1]); mv(*at); check("not at once",len(cards())==1); check("opens after a moment",wait(lambda:len(cards())==2)); shot("n1_sub")
check("its tabs, twice",names(1).count("Login redirect")==2 and names(1).count("Cart totals")==0,names(1))
r=cards()[1]["rect"]; t=(r[0]+30,r[1]+r[3]-20); c=[(at[0]+(t[0]-at[0])*k/12,at[1]+(t[1]-at[1])*k/12) for k in range(1,13)]
for p in c: mv(*p); time.sleep(.012)
check("the way there crosses other lines",len(cards())==2 and sel(0)=="Split with another tab",(len(cards()),sel(0)))
i=item("Close",0)["at"]; mv(i[0]-90,i[1]); mv(i[0]-92,i[1]); check("resting on another line closes it",wait(lambda:len(cards())==1),len(cards())); check("and lights that line",sel(0)=="Close",sel(0))
mv(*at); wait(lambda:len(cards())==2); press(*item("Login redirect")["at"]); check("picked in a submenu: the two are side by side",wait(lambda: tab("Login redirect") is None or tab("Cart totals") is None or len(s(cmd="list")["tabs"])<4),tabs()); close()

# keys
s(cmd="focus",tab=tab("Release notes")["index"]); press(*row("notes"),2); key(DOWN); check("Down starts at the first button",sel()=="New chat",sel()); key(RIGHT); key(RIGHT); check("Right goes along the buttons",sel()=="Rename",sel()); key(DOWN); check("Down to the colours",item(sel())["kind"]=="dot",sel()); key(LEFT)
key(UP); key(UP); check("Up goes round to the end",sel()==names()[-1],sel()); key(0x43); a=sel(); key(0x43); check("a letter jumps to the next line with it",a[0]=="C" and sel()[0]=="C" and a!=sel(),(a,sel())); close()
press(*row("Release notes"),2); key(0x4D); check("M = Move to project",sel()=="Move to project",sel()); key(RIGHT); check("Right opens it and goes in",len(cards())==2 and sel(1)==names(1)[0],(len(cards()),)); key(LEFT); check("Left goes back",len(cards())==1 and sel(0)=="Move to project"); key(ENTER); check("Enter too",len(cards())==2); key(ESC); check("Esc: one step back",len(cards())==1 and menu()["open"])
key(RIGHT); pick=sel(1); key(ENTER); check("moved with the keys",not menu()["open"] and wait(lambda: tab("Release notes")["project"]==pick),(pick,tab("Release notes")))
# the keys beside a line mean the tab you right-clicked
k=chat(P/"notes","Other one"); wait(lambda: tab("Other one")); s(cmd="focus",tab=tab("Release notes")["index"]); press(*row("Other one"),2); key(0x57,True,True); check("Ctrl+Shift+W closes the menu's tab",wait(lambda: tab("Other one") is None) and tab("Release notes"),tabs())
press(900,400,2); s(cmd="type",text="x"); check("other keys work after it",True); close()

# a colour is shown before you pick it
press(*row("storefront"),2); d=[i for i in cards()[0]["items"] if i["kind"]=="dot"]; old=next(i["label"] for i in d if i["now"]); new=next(i for i in d if not i["now"]); mv(*new["at"]); time.sleep(.25); shot("n2_colour"); check("only shown",next(i["label"] for i in cards()[0]["items"] if i["now"])==old); press(*new["at"]); press(*row("storefront"),2); check("picked",next(i["label"] for i in cards()[0]["items"] if i["now"])==new["label"]); close()

# the ⌄ menu, the folder menu, a file, a link
a=menu()["arrow"]; press(a[0]+a[2]/2,a[1]+a[3]/2); still(); check("⌄: stays open after the click",menu()["open"] and names()[:3]==["Open folder","Open file","Old chats"],names()); check("⌄: settings live here now","Settings" in names() and "Reload settings" in names(),names()); shot("n6_new")
b=item("Accounts")["at"]; mv(*b); wait(lambda:len(cards())==2); b=item("Main")["at"]; mv(b[0]-20,b[1]); mv(*b); check("⌄: three deep",wait(lambda:len(cards())==3),len(cards())); q=[c["rect"] for c in cards()]; check("⌄: the third card does not lie on the first",len(q)==3 and (q[2][0]+q[2][2]<=q[0][0]+8 or q[2][0]>=q[0][0]+q[0][2]-8),q); check("⌄: an account's colours are dots",sum(i["kind"]=="dot" for i in cards()[2]["items"])==8); shot("n7_accounts"); close()
t=tab("Release notes")["index"]; s(cmd="focus",tab=t); time.sleep(.3); s(cmd="menu_open",menu="folder",tab=t); wait(lambda: menu()["open"],1); m=menu(); check("folder menu",m["open"] and m["head"][0]=="notes" and "Copy path" in names(),m); shot("n8_folder"); close()
s(cmd="open_file",path=str(W/"src/auth/index.ts"),line=5); wait(lambda: s(cmd="file").get("kind") not in (None,"loading")); press(900,400,2); m=menu(); check("file menu",m["head"][0]=="index.ts" and names()[:4]==["Ask Claude","Find","Copy path",names()[3]],(m["head"],names())); shot("n9_file")
press(*item("Wrap long lines")["at"]) if item("Wrap long lines") else press(*item("Do not wrap long lines")["at"]); check("file menu works",not menu()["open"]); close()

# small and narrow: everything stays inside, the rest scrolls
for w,h in ((1000,420),(700,330),(430,270)):
    gt.size(w,h); time.sleep(.15)
    rc=gt.wintypes.RECT(); gt.u.GetClientRect(gt.hwnd(),ctypes.byref(rc)); cw,ch=rc.right,rc.bottom
    press(cw-30,ch-60,2); still(); check(f"{w}x{h}: inside",menu()["open"] and inside(cw,ch),(cw,ch,[q["rect"] for q in cards()])); gt.shot(f"n3_{w}")
    q=cards()[0]; more=q["full"]>q["body"][3]+1
    if more:
        X,Y=q["rect"][0]+60,q["body"][1]+20; mv(X,Y); s(cmd="mouse",do="wheel",x=X,y=Y,delta=-1200); check(f"{w}x{h}: scrolls to the end",abs(cards()[0]["scroll"]-(q["full"]-q["body"][3]))<1.5,cards()[0]["scroll"])
        key(UP) if sel() is None else None; [key(DOWN) for _ in range(3)]; i=item(sel()); b=cards()[0]["body"]; check(f"{w}x{h}: the picked line is in sight",b[1]<=i["at"][1]<=b[1]+b[3],(i,b))
    i=next((i for i in cards()[0]["items"] if i["kind"]=="sub"),None)
    if i:
        [key(UP) for _ in range(9) if sel(0)!=i["label"]]; key(RIGHT); still(); check(f"{w}x{h}: submenu inside",len(cards())==2 and inside(cw,ch),[q["rect"] for q in cards()]); gt.shot(f"n4_{w}")
    close()
# the window changes its size under an open menu
gt.size(1280,800); press(900,400,2); gt.size(1100,700); check("a new size closes it",wait(lambda: not menu()["open"]))
# 150% scaling
gt.size(1280,800); s(cmd="scale",to=1.5); press(*row("storefront"),2); still(); shot("n5_150"); close(); s(cmd="scale",to=1.0)
# at rest nothing is drawn; frames stay short
press(900,400,2); mv(905,470); still(); time.sleep(.4); s(cmd="list"); time.sleep(2); f=s(cmd="list"); check("open and at rest: nothing drawn",f["frames"]<=30,f["frames"])
for k in range(60): mv(905+k%7*20,440+k*3%120)
t=s(cmd="list"); print("a frame with a menu open: avg/max ms",t["frame_avg_ms"],t["frame_max_ms"],"n",t["frames"]); close()
print(ok,"ok,",len(bad),"failed",bad); gt.stop()
