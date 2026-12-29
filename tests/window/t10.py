"""Sharing a dev server with a link: the button, the card, every state, and that no program stays
behind. A stand-in for Microsoft's devtunnel.exe; nothing leaves this PC, no real sign-in."""
import ctypes,json,os,re,shutil,socket,subprocess,sys,time
import gt
from ctypes import wintypes
s=gt.send; ok=0; bad=[]; T0=time.time()
def check(n,c,e=""):
    global ok
    if c: ok+=1
    else: bad.append(n); print("FAIL",n,e)
def wait(f,sec=8):
    t=time.time()
    while time.time()-t<sec:
        r=f()
        if r: return r
        time.sleep(.04)
    return f()
D=gt.ROOT/"tunnel"; BIN=gt.ROOT/"bin"; WEB=gt.ROOT/"work"/"storefront"
D.mkdir(parents=True,exist_ok=True); BIN.mkdir(exist_ok=True)
def put(n,t=""): (D/n).write_text(t)
def gone(n): (D/n).unlink(missing_ok=True)
for n in ("mode","login","signed_in","log","drop"): gone(n)
TUN=D/"tunnels"; shutil.rmtree(TUN,ignore_errors=True); TUN.mkdir()
def tuns(): return sorted(f.name for f in TUN.iterdir() if f.suffix!=".open")   # on the account
def by_hand(n): (TUN/n).write_text("my-label made by hand")
by_hand("mine.inc1")   # one that Grace did not make
TOOL=D/"devtunnel.exe"; gone("devtunnel.exe")   # not installed yet
real=gt.stand_in("fake_devtunnel","devtunnel")
(BIN/"winget.cmd").write_text("@echo stand-in winget %*\r\n")
os.environ.update(GRACE_DEVTUNNEL=str(TOOL),FAKE_TUNNEL=str(D),PATH=str(BIN)+os.pathsep+os.environ["PATH"])
# never the real winget, never the real tool
w=subprocess.run(["powershell","-NoProfile","-Command","(Get-Command winget).Source"],capture_output=True,text=True).stdout.strip()
assert w.lower()==str(BIN/"winget.cmd").lower(),w
def free(p):
    with socket.socket() as c:
        try: c.bind(("127.0.0.1",p)); return True
        except OSError: return False
P,Q=[p for p in range(3000,3900,100) if free(p)][:2]
k=ctypes.windll.kernel32; k.OpenProcess.restype=wintypes.HANDLE
def alive(pid):
    h=k.OpenProcess(0x1000,False,pid)
    if not h: return False
    # Windows gives the number of a program that ended to a new one: the name must be right too.
    c=wintypes.DWORD(); n=wintypes.DWORD(600); exe=ctypes.create_unicode_buffer(600); k.GetExitCodeProcess(wintypes.HANDLE(h),ctypes.byref(c)); k.QueryFullProcessImageNameW(wintypes.HANDLE(h),0,exe,ctypes.byref(n)); k.CloseHandle(wintypes.HANDLE(h)); return c.value==259 and exe.value.lower().endswith("devtunnel.exe")
def log(): return [(int(l.split(" ",1)[0]),l.split(" ",1)[1]) for l in (D/"log").read_text().splitlines()] if (D/"log").exists() else []
def runs(what): return [p for p,a in log() if a.startswith(what) and alive(p)]
S=lambda **k:s(cmd="share",**k)
def sh(p=None): return next((x for x in S()["shares"] if x["port"]==(p or P)),None)
def st(p=None): x=sh(p); return x and x["state"]
def chip(p=None): return next((c for c in S()["chips"] if c["port"]==(p or P)),None)
def card(): return S()["card"]
def mid(r): return r[0]+r[2]/2,r[1]+r[3]/2
def mouse(r,b=0,**k):
    x,y=mid(r) if len(r)==4 else r
    s(cmd="mouse",do="move",x=x,y=y); s(cmd="mouse",do="down",x=x,y=y,button=b); return s(cmd="mouse",do="up",x=x,y=y,button=b,**k)
def btn(n): r=S(do="click",button=n); assert r["ok"],r; return r
def rest(): wait(lambda:not (card() or {}).get("moving")); time.sleep(.05)
def pic(n): rest(); return gt.shot(n)
def menu(label="",p=None): return s(cmd="menu_pick",menu="port",port=p or P,label=label)
def did(): return S()["did"]
def typed(t,tab): s(cmd="send",tab=tab,text=t+"\r")
for f in ("session.json","session.copy.json","projects.json"): (gt.ROOT/"appdata"/"Grace-dev"/f).unlink(missing_ok=True)
if gt.hwnd(): gt.stop()
gt.start(1280,780); time.sleep(.6)
# A dev server that stops when it is told to. (Ctrl+C does not reach it in every test shell.)
(D/"serve.py").write_text("import http.server,sys,threading,time,pathlib\np=int(sys.argv[1]); f=pathlib.Path(__file__).with_name('stop')\nh=http.server.ThreadingHTTPServer(('127.0.0.1',p),http.server.SimpleHTTPRequestHandler)\nthreading.Thread(target=h.serve_forever,daemon=True).start(); print('serving',p,flush=True)\nwhile not f.exists(): time.sleep(.05)\n")
def run_server(tab,p): gone("stop"); typed(f"python '{D/'serve.py'}' {p}",tab)
def quit_server(): put("stop"); wait(lambda:free(P) and free(Q),4)
def serve(p):
    i=s(cmd="new_tab",profile="PowerShell",cwd=str(WEB))["index"]; time.sleep(.3); run_server(i,p); return i
web=serve(P)
# the button
check("the port shows up",wait(chip,15),S()); c=chip(); r,e=c["rect"],c["share"]
check("the share icon is its right end",e[0]>r[0]+r[2]/2 and abs(e[0]+e[2]-r[0]-r[2])<1 and e[2]>=20,c)
check("menu of a port",menu()["items"]==["Open in browser","Copy address","Share…"],menu())
menu("Copy address"); menu("Open in browser"); check("address: copy, open",did()==[f"copy http://localhost:{P}/",f"open http://localhost:{P}/"],did())
x,y=mid(e); s(cmd="mouse",do="move",x=x,y=y); time.sleep(.25); gt.shot("a1_chip_tip")
check("right click opens a menu, not the pane's",mouse((r[0]+20,y),2,no_menu=1)["menu"])
mouse((r[0]+20,y)); check("a click on the address opens the site",did()[-1]==f"open http://localhost:{P}/" and len(did())==3,did())
# not installed
mouse(e); check("not installed",wait(lambda:st()=="missing") and list(card()["buttons"])==["Install in a new tab"],S()); pic("b1_missing"); check("the tool did not run",log()==[],log())
s(cmd="key",vk=27); check("Esc closes the card and forgets it",card() is None and sh() is None,S())
mouse(e); wait(lambda:st()=="missing"); n=len(s(cmd="list")["tabs"]); btn("Install in a new tab")
check("install: a new tab runs winget",wait(lambda:any("stand-in winget install --id Microsoft.devtunnel -e" in l for l in s(cmd="dump")["lines"])) and len(s(cmd="list")["tabs"])==n+1,s(cmd="dump")["lines"][:4]); check("no card any more",card() is None)
s(cmd="close_tab",tab=next(t["index"] for t in s(cmd="list")["tabs"] if t["active"])); s(cmd="focus",tab=web); shutil.copy(real,TOOL)
# signing in
e=chip()["share"]; mouse(e); check("not signed in",wait(lambda:st()=="signed out") and set(card()["buttons"])=={"Sign in with GitHub","Sign in with Microsoft"},S()); pic("b2_signed_out")
put("login","wait"); btn("Sign in with GitHub"); check("waits for the browser",st()=="signing in" and wait(lambda:runs("user login")),S()); pic("b3_signing_in"); check("the tool got -g",log()[-2][1]=="user login -g" or log()[-1][1]=="user login -g",log())
btn("Cancel"); check("cancel ends the sign-in",wait(lambda:not runs("user login"),3),log()); check("but not the browser",len(runs("browser"))==1,log())
put("login","fail"); mouse(chip()["share"]); wait(lambda:st()=="signed out"); btn("Sign in with Microsoft"); check("a sign-in that failed",wait(lambda:(sh() or {}).get("text")=="tried"),S()); check("the tool got -e","user login -e" in [a for _,a in log()],log())
put("login","ok"); btn("Sign in with GitHub"); check("signed in: goes on to the link",wait(lambda:st()=="on"),S())
# the link, private
u=sh()["text"]; first=runs("host"); check("private is the start",not sh()["public"] and len(first)==1 and [a for p,a in log() if p in first and re.fullmatch(rf"host -p {P} --protocol http --labels grace-[0-9a-f]{{8}} --description Grace-[0-9a-f]{{8}}",a)],log())
check("the link",u.startswith("https://") and u.endswith(f"-{P}.inc1.devtunnels.ms"),u); check("the card's buttons",set(card()["buttons"])=={"Copy","Only me","Anyone with the link","Open link","Stop sharing"},card()); shot=pic("c1_private")
check("QR code holds the link",card()["qr"]==u,card())
def decode(f,u):
    # The dots are light on a dark plate. OpenCV only knows dark on light, so it gets the negative. And it finds only
    # square corner marks: they are painted over the rings here. Phones do both by themselves (try one after a change).
    # The name of a server is in capitals in the code: that is the same address.
    import cv2; im=255-cv2.imread(str(f)); x,y,m,n=map(int,card()["qr_at"])
    for a,b in ((0,0),(n-7,0),(0,n-7)):
        for i,j,c in ((-1,9,235),(0,7,0),(1,5,235),(2,3,0)): cv2.rectangle(im,(x+(a+i)*m,y+(b+i)*m),(x+(a+i+j)*m-1,y+(b+i+j)*m-1),(c,c,c),-1)
    return cv2.QRCodeDetector().detectAndDecode(im[y-3*m:y+(n+3)*m,x-3*m:x+(n+3)*m])[0].lower()==u
try: import cv2; seen=decode(shot,u)
except ImportError: seen=None; print("no OpenCV: the picture of the QR code was not read")
if seen is not None: check("a reader reads the QR code from the picture",seen)
a=chip(); check("the button says it is shared",a["share"][2]>e[2]+20,(a,e)); mouse(card()["buttons"]["Copy"]); mouse(card()["buttons"]["Open link"]); check("copy and open the link",did()[-2:]==[f"copy {u}",f"open {u}"] and card()["copied"],did()); gt.shot("c2_copied")
s(cmd="key",vk=67,ctrl=True); check("Ctrl+C copies the link",did()[-1]==f"copy {u}" and len([d for d in did() if d==f"copy {u}"])==2)
s(cmd="key",vk=9); s(cmd="key",vk=9); check("Tab goes through the buttons",card()["picked"]=="Only me",card()); s(cmd="key",vk=9,shift=True); check("and back",card()["picked"]=="Copy")
s(cmd="mouse",do="down",x=640,y=300,button=0); s(cmd="mouse",do="up",x=640,y=300,button=0); check("a click outside closes the card, sharing goes on",card() is None and st()=="on" and runs("host")==first,S()); s(cmd="mouse",do="move",x=640,y=300); time.sleep(.3); gt.shot("c3_chip_private")
says=lambda:[r["says"] for r in s(cmd="side")["rows"] if r.get("says")]
check("the sidebar says it is shared","Shared, only for you" in says(),says()); check("menu while private",menu()["items"]==["Open in browser","Copy address","Copy link","Open link","Make public…","Stop sharing"],menu()); menu("Copy link"); check("menu: copy link",did()[-1]==f"copy {u}")
# public
menu("Make public…"); check("the warning first",card()["warn"] and not sh()["public"] and runs("host")==first,S()); check("the warning has its buttons",wait(lambda:{"Make public","Keep private"}<=set(card()["buttons"]),2),card()); pic("d1_warning")
s(cmd="key",vk=13); check("Enter does not make it public",not sh()["public"] and runs("host")==first); s(cmd="key",vk=27); check("Esc closes only the warning",card() and not card()["warn"]); btn("Anyone with the link"); btn("Keep private"); check("keep private",not sh()["public"] and not card()["warn"] and runs("host")==first)
btn("Anyone with the link"); rest(); mouse(card()["buttons"]["Make public"]); check("public after the second click",wait(lambda:st()=="on" and sh()["public"]),S()); now=runs("host"); check("the tool started again with --allow-anonymous",[a.endswith("--allow-anonymous") for p,a in log() if p in now]==[True] and not set(now)&set(first),log()); v=sh()["text"]; check("the link is a new one",v!=u and card()["qr"]==v,(u,v)); shot=pic("d2_public")
if seen is not None: check("QR code of the new link",decode(shot,v))
s(cmd="key",vk=27); s(cmd="mouse",do="move",x=640,y=300); time.sleep(.3); gt.shot("d3_chip_public"); check("the sidebar says it is public","Shared with anyone" in says(),says()); check("menu while public","Make private" in menu()["items"] and "Make public…" not in menu()["items"],menu())
menu("Make private"); check("private again",wait(lambda:st()=="on" and not sh()["public"]) and not [p for p,a in log() if a.startswith(f"host -p {P} ") and a.endswith("--allow-anonymous") and alive(p)],S()); s(cmd="key",vk=27)
# speed, and nothing drawn at rest
def at_rest():
    # The real mouse over the window draws too, and when a window of another test closes, Windows
    # can give this one the focus: then its cursor blinks for 5 seconds. The calmest look counts.
    n=[]
    while len(n)<6 and (not n or min(n)>3): s(cmd="list"); time.sleep(1.6); n.append(s(cmd="list")["frames"])
    return min(n)
time.sleep(5.2); f=at_rest(); check("nothing drawn at rest with a shared port",f<=3,f); e=chip()["share"]; mouse(e); rest(); f2=at_rest(); check("nothing drawn at rest with the card open",f2<=3,f2)
b=list(card()["buttons"].values())
for _ in range(4):
    for r in b: s(cmd="mouse",do="move",x=mid(r)[0],y=mid(r)[1]); time.sleep(.03)
l=s(cmd="list"); check("a frame with the card is fast",l["frame_avg_ms"]<6,l["frame_avg_ms"]); print("rest: frames in 1.6 s",f,"and with the card",f2,"| card frame avg/max ms",l["frame_avg_ms"],l["frame_max_ms"],"n",l["frames"])
btn("Stop sharing"); check("stop: the tool and its helper are gone",wait(lambda:not runs("host") and not runs("helper"),3) and sh() is None and card() is None,S())
check("stop: its tunnel is deleted, the one made by hand stays",wait(lambda:tuns()==["mine.inc1"],5),(tuns(),log()[-4:]))
# the account is full: Grace's own leftovers go, and it tries again
mark=(gt.ROOT/"appdata"/"Grace-dev"/"share_id").read_text()
for i in range(9): (TUN/f"left-{i}.inc1").write_text(f"grace-{mark} Grace-0000000{i}")
menu("Share…"); check("full of its own leftovers: shares anyway",wait(lambda:st()=="on") and wait(lambda:len(tuns())==2 and "mine.inc1" in tuns(),5),(S(),tuns())); menu("Stop sharing"); wait(lambda:tuns()==["mine.inc1"],5)
for i in range(9): by_hand(f"other-{i}.inc1")
menu("Share…"); check("full of others: says so, and deletes none",wait(lambda:st()=="failed") and "10 tunnels" in sh()["text"] and len(tuns())==10,(S(),tuns())); pic("e0_full"); s(cmd="key",vk=27)
for i in range(9): (TUN/f"other-{i}.inc1").unlink()
# what can go wrong
put("mode","fail"); mouse(chip()["share"]); check("failed, with the tool's reason",wait(lambda:st()=="failed") and "limit of 10 tunnels" in sh()["text"] and "Request ID" not in sh()["text"],S()); pic("e1_failed"); put("mode","slow"); btn("Try again"); check("starting",st()=="starting" and wait(lambda:runs("helper"))); pic("e2_starting"); btn("Cancel"); check("cancel while it starts",wait(lambda:not runs("host") and not runs("helper"),3),log())
put("mode","silent"); menu("Share…"); wait(lambda:runs("host")); S(do="age",port=P,secs=61); check("no link within a minute",st()=="failed" and wait(lambda:not runs("host"),3),S()); s(cmd="key",vk=27)
put("mode","old"); menu("Share…"); check("the older output",wait(lambda:st()=="on") and sh()["text"].endswith(f"-{P}.inc1.devtunnels.ms"),S()); menu("Stop sharing")
put("mode","lost"); menu("Share…"); wait(lambda:st()=="on"); s(cmd="key",vk=27); put("drop"); check("connection lost for good: said, and ended",wait(lambda:st()=="failed") and "lost" in sh()["text"] and "not shared" in S()["toast"] and not runs("host"),S()); gt.shot("e3_chip_failed"); mouse(chip()["share"]); check("its card says why, and starts nothing",st()=="failed" and card() and not runs("host"),S()); put("mode","ok"); gone("drop"); s(cmd="key",vk=9); s(cmd="key",vk=32); check("and shared again",wait(lambda:st()=="on"),S()); s(cmd="key",vk=27)
# the server restarts
u=sh()["text"]; pid=runs("host"); quit_server(); check("server off: the button and the link stay",wait(lambda:sh()["gone"],9) and chip() and st()=="on",S()); mouse(chip()["share"]); pic("f1_server_off"); s(cmd="key",vk=27)
run_server(web,P); check("server back: the same link",wait(lambda:not sh()["gone"],9) and sh()["text"]==u and runs("host")==pid,S())
quit_server(); wait(lambda:sh()["gone"],9); S(do="age",port=P,secs=31); check("off for 30 seconds: it stops, and says so",sh() is None and wait(lambda:not runs("host"),3) and "30 seconds" in S()["toast"],S()); check("and the button goes",wait(lambda:not chip(),5))
# another tab takes the port
run_server(web,P); wait(chip,9); menu("Share…"); wait(lambda:st()=="on"); s(cmd="key",vk=27); quit_server(); other=serve(P); check("another tab took the port: it stops at once",wait(lambda:sh() is None,9) and "another tab" in (S()["toast"] or "") and wait(lambda:not runs("host"),3),S())
# tabs that sleep and close
wait(chip,9); menu("Share…"); wait(lambda:st()=="on"); s(cmd="sleep",tab=other); check("the tab sleeps: not shared, no button",sh() is None and chip() is None and wait(lambda:not runs("host"),3),S()); s(cmd="close_tab",tab=other); three=serve(Q); wait(lambda:chip(Q),9); menu("Share…",Q); wait(lambda:st(Q)=="on"); s(cmd="close_tab",tab=three); check("the tab closes: not shared",sh(Q) is None and wait(lambda:not runs("host"),3),S())
# narrow, and bigger screens
three=serve(Q); wait(lambda:chip(Q),9); menu("Share…",Q); wait(lambda:st(Q)=="on"); s(cmd="key",vk=27)
for w in (760,620):
    gt.size(w,560); time.sleep(.2); check(f"a shared port keeps its button at {w}",chip(Q) is not None,s(cmd="thumbs")["tools"]); mouse(chip(Q)["share"]); pic(f"g1_{w}"); r=card()["rect"]; check(f"the card fits at {w}",r[0]>=0 and r[1]>=0 and r[0]+r[2]<=w,r); s(cmd="key",vk=27)
gt.size(620,560); s(cmd="split",vertical=True); time.sleep(.3); s(cmd="mouse",do="move",x=300,y=200); c=chip(Q); check("in a very narrow pane it gets shorter, and stays",c and c["rect"][2]<110,S()["chips"]); gt.shot("g1_split"); n=len(s(cmd="list")["tabs"])
s(cmd="key",vk=87,ctrl=True,shift=True); time.sleep(.2)
check("still shared after the other pane closed",st(Q)=="on" and chip(Q) and len(s(cmd="list")["tabs"])==n,S())
for k2,sz in ((1.5,(1500,900)),(2,(1800,1150))):
    gt.size(*sz); s(cmd="scale",to=k2); time.sleep(.2); mouse(chip(Q)["share"]); shot=pic(f"g2_scale{k2}"); check(f"QR code at {k2}",seen is None or decode(shot,sh(Q)["text"])); s(cmd="key",vk=27)
s(cmd="scale",to=1); gt.size(1280,780)
# the log has no link, and no program stays when Grace is ended by force
data=gt.ROOT/"appdata"/"Grace-dev"; check("no link in Grace's files",not [f for f in data.rglob("*") if f.is_file() and b"devtunnels.ms" in f.read_bytes()])
check("shared before the end",len(runs("host"))==1); subprocess.run(["taskkill","/F","/PID",(gt.ROOT/"pid").read_text()],capture_output=True); check("Grace ended by force: nothing stays",wait(lambda:not runs("host") and not runs("helper"),3),log()[-4:]); wait(lambda:not gt.hwnd())
check("ended by force: its tunnel is left",len(tuns())==2,tuns()); left=tuns()
# and closed the normal way
gt.start(1280,780); time.sleep(.6); web=serve(P); wait(chip,15); menu("Share…"); wait(lambda:st()=="on"); check("the next share deletes what was left",wait(lambda:len(tuns())==2 and tuns()!=left and "mine.inc1" in tuns(),6),(left,tuns())); s(cmd="key",vk=27); gt.stop(); check("Grace closed: nothing stays",wait(lambda:not runs("host") and not runs("helper"),3),log()[-4:]); check("only arguments that the tool knows","UNKNOWN ARGUMENTS" not in [a for _,a in log()],log())
for p in runs("browser"): subprocess.run(["taskkill","/F","/PID",str(p)],capture_output=True)
print(ok,"ok,",len(bad),"failed",bad,f"{time.time()-T0:.0f} s")
