"""The file view, in a real window: python t4.py (through run.sh). Ends with the window closed."""
import ctypes,json,subprocess,sys,time,wave,gt
from t4_help import *
ok=bad=0
def ck(name,good,info=""):
    global ok,bad
    if good: ok+=1
    else: bad+=1
    print(("ok   " if good else "FAIL ")+name+("" if good else f"   {info}"))
key=lambda vk,**k:gt.send(cmd="key",vk=vk,**k)["used"]
m=lambda d,x,y,**k:gt.send(cmd="mouse",do=d,x=x,y=y,**k)
def click(x,y,**k): m("down",x,y,**k); m("up",x,y,**k)
def at(s,row,col): return s["x0"]+(col+.1)*s["cw"], s["text"][1]+(row+.5)*s["lh"]
def tabs(): return gt.send(cmd="list")["tabs"]
def lines(p): return (W/p).read_text(encoding="utf-8").split("\n")
def put(p,l): (W/p).write_text("\n".join(l),encoding="utf-8",newline="\n")
ESC,HOME,END,PGDN,PGUP,UP,DOWN,RIGHT,ENTER=0x1B,0x24,0x23,0x22,0x21,0x26,0x28,0x27,0x0D
setup(); fresh_start(); t=chat(W,"Fix the login redirect"); time.sleep(2.2)
before=tabs()
def idle():
    # Asking draws one frame, and now and then the RAM numbers in the bar change.
    out=[]
    for _ in range(3): gt.send(cmd="list"); time.sleep(2.5); r=gt.send(cmd="list"); out.append(r["frames"])
    return out,r["grace_mb"]
time.sleep(4); base,mb0=idle(); print(f"     idle without a file: {base} frames in 2.5 s each, {mb0} MB")

# --- opening ---
src=lines("src/app.rs"); s=opened(W/"src/app.rs",120)
ck("opens next to the chat at the line",s["kind"]=="text" and s["line"]==120 and s["focused"] and s["top"][0]<120<s["top"][0]+s["page"],s)
ck("the line is about a third down",abs((120-s["top"][0])-s["page"]//3)<=1,s["top"])
n_lines=len(src)-1  # the text ends with a line end
ck("all lines are there",s["lines"]==n_lines,(s["lines"],n_lines))
now=tabs()
ck("no new tab, same name and status",len(now)==len(before) and now[t-1]["title"]==before[t-1]["title"] and now[t-1]["status"]==before[t-1]["status"],now)
ck("same project",now[t-1]["project"]=="viewer",now[t-1])
s=opened("src/app.rs",10); ck("a short path works, the same file is not opened twice",s["files"]==["src\\app.rs"] and s["line"]==10,s["files"])

# --- scrolling ---
key(HOME,ctrl=True); s=still(); ck("Ctrl+Home: the first line",s["top"]==[1,0],s["top"])
key(PGDN); s1=still(); ck("Page Down moves a page less two lines",s1["top"][0]==1+s["page"]-2,s1["top"])
key(DOWN); key(DOWN); s2=still(); ck("arrow keys move one line",s2["top"][0]==s1["top"][0]+2)
key(PGUP); key(UP); key(UP); ck("and back",still()["top"]==[1,0])
key(END,ctrl=True); s=still(); ck("Ctrl+End: the last line is the last one shown",s["top"][0]+s["page"]-1==s["lines"],s["top"])
x,y=at(s,5,5); m("wheel",x,y,delta=120); ck("the wheel moves three lines",still()["top"][0]==s["top"][0]-3)
r=s["text"]; bar=r[0]+r[2]-5
m("down",bar,r[1]+r[3]/2); m("up",bar,r[1]+r[3]/2); s=still(); ck("a click in the middle of the scrollbar",abs(s["top"][0]+s["page"]/2-s["lines"]/2)<40,s["top"])
key(HOME); still(); key(PGDN); time.sleep(.05); a=state(); ck("it glides (still moving after 50 ms)",a["moving"]); still()

# --- selecting and copying ---
s=opened(W/"src/auth/index.ts"); L=lines("src/auth/index.ts")
click(*at(s,2,13)); click(*at(s,2,13)); ck("double click: a word",state()["selection"]=="async" or state()["selection"]=="function",state()["selection"])
time.sleep(.6); click(*at(s,4,4)); click(*at(s,4,4)); click(*at(s,4,4)); ck("triple click: the line",state()["selection"]==L[4]+"\n",state()["selection"])
time.sleep(.6); a,b=at(s,0,0),at(s,2,6); m("down",*a); m("move",*b); m("up",*b); want=L[0]+"\n\n"+L[2][:6]
ck("a drag selects over lines",state()["selection"]==want,state()["selection"])
u,k32=ctypes.windll.user32,ctypes.windll.kernel32
k32.GlobalLock.restype=ctypes.c_void_p; k32.GlobalLock.argtypes=[ctypes.c_void_p]; k32.GlobalUnlock.argtypes=[ctypes.c_void_p]; k32.GlobalAlloc.restype=ctypes.c_void_p; k32.GlobalAlloc.argtypes=[ctypes.c_uint,ctypes.c_size_t]
u.GetClipboardData.restype=ctypes.c_void_p; u.SetClipboardData.argtypes=[ctypes.c_uint,ctypes.c_void_p]
def opencb():
    for _ in range(40):
        if u.OpenClipboard(None): return
        time.sleep(.02)
    raise SystemExit("clipboard is busy")
def getcb():
    opencb(); h=u.GetClipboardData(13); v=None
    if h: v=ctypes.wstring_at(k32.GlobalLock(h)); k32.GlobalUnlock(h)
    u.CloseClipboard(); return v
def kinds():
    opencb(); f,o=0,[]
    while f:=u.EnumClipboardFormats(f): o.append(f)
    u.CloseClipboard(); return o
if set(kinds())<={1,7,13,16}:  # only plain text there: it can be put back
    old=getcb(); key(0x43,ctrl=True); got=getcb(); opencb(); u.EmptyClipboard()
    if old is not None:
        d=(old+"\0").encode("utf-16-le"); h=k32.GlobalAlloc(2,len(d)); ctypes.memmove(k32.GlobalLock(h),d,len(d)); k32.GlobalUnlock(h); u.SetClipboardData(13,h)
    u.CloseClipboard(); ck("Ctrl+C copies it",(got or "").replace("\r\n","\n")==want,got)
else: print("skip Ctrl+C (the clipboard holds more than text; not touched)")
key(0x41,ctrl=True); ck("Ctrl+A: all of it",state()["selection"]=="\n".join(L)); key(ESC); ck("Esc clears it",state()["selection"] is None)
x,y=at(s,3,0); m("down",s["x0"]-30,y); m("up",s["x0"]-30,y); ck("a click on a line number takes the line",state()["selection"]==L[3]+"\n",state()["selection"])

# --- find, go to line ---
s=opened(W/"src/app.rs"); key(HOME); still(); key(0x46,ctrl=True); gt.send(cmd="type",text="fn relayout"); s=still()
n="\n".join(src).lower().count("fn relayout"); ck("Ctrl+F finds it",s["hits"]==n and (s["selection"] or "").lower()=="fn relayout",(s["hits"],n))
key(0x08); [key(0x08) for _ in range(12)]; gt.send(cmd="type",text="self.invalidate"); s=still(); n="\n".join(src).count("self.invalidate")
h=s["hit"]; ck("counts all places",s["hits"]==n and h,(s["hits"],n,h)); key(ENTER); key(ENTER); ck("Enter: the next ones",still()["hit"]==h+2,(h,still()["hit"]))
key(ENTER,shift=True); ck("Shift+Enter: the one before",still()["hit"]==h+1); [key(ENTER,shift=True) for _ in range(h+1)]; ck("goes around at the top",still()["hit"]==n)
s=still(); hit=max(i for i,l in enumerate(src) if "self.invalidate" in l); ck("it is on screen",s["top"][0]-1<=hit<s["top"][0]-1+s["page"],(s["top"],hit)); key(ESC)
key(0x47,ctrl=True); gt.send(cmd="type",text="1500"); s=still(); ck("Ctrl+G goes to a line",s["line"]==1500 and s["top"][0]<1500<s["top"][0]+s["page"],s["top"]); key(ENTER)

# --- the disk changes ---
top=state()["top"][0]; new=src[:]; new[9:9]=["// one","// two","// three"]; new[1600]+=" // changed"; put("src/app.rs",new); t0=time.time()
s=wait(lambda s:s["lines"]==n_lines+3); dt=time.time()-t0; ck("a change on disk shows up",s["lines"]==n_lines+3 and dt<2.6,dt); print(f"     after {dt:.1f} s")
ck("the same text stays on screen",s["top"][0]==top+3 and s["line"]==1503,(top,s["top"],s["line"])); ck("only the changed lines glow",s["fresh"]==[[10,12],[1601,1601]],s["fresh"])
s=wait(lambda s:s["marks"]); ck("marks: what changed since the commit",s["marks"]==[[10,3,"Added"],[1601,1,"Changed"]],s["marks"])
key(HOME); still(); key(DOWN,alt=True); a=still()["line"]; key(DOWN,alt=True); b=still()["line"]; ck("Alt+Down goes from change to change",(a,b)==(10,1601),(a,b))
subprocess.run(["git","-C",str(W),"commit","-qam","second"],check=True,creationflags=0x08000000); s=wait(lambda s:not s["marks"]); ck("after a commit the marks go",not s["marks"],s["marks"])
(W/"src/app.rs").unlink(); s=wait(lambda s:s["gone"]); ck("deleted: says so, keeps the text",s["gone"] and s["lines"]==n_lines+3); put("src/app.rs",src); s=wait(lambda s:not s["gone"] and s["lines"]==n_lines); ck("back again",not s["gone"])

# --- pictures and others ---
s=opened(W/"logo.png"); s=wait(lambda s:s["size"]!=[0,0]); ck("a picture",s["kind"]=="image" and s["size"]==[900,560],s["size"])
s=opened(W/"data.bin"); ck("a binary file: a message and a button",s["kind"]=="binary" and any(b[0]=="App" for b in s["buttons"]),s)
s=opened(W/"empty.txt"); ck("an empty file",s["kind"]=="text" and s["lines"]==1)
s=opened(W/"README.md"); ck("Markdown wraps",s["wrap"] and s["left"]==0); key(0x5A,alt=True); ck("Alt+Z does not",not state()["wrap"]); key(RIGHT); ck("then arrows go sideways",state()["left"]==8); key(0x5A,alt=True)

# --- to Claude and back ---
s=opened(W/"src/auth/index.ts",6); x,y=at(s,5,0); m("down",s["x0"]-30,y); m("up",s["x0"]-30,y); key(0x4C,ctrl=True); time.sleep(.5)
d=" ".join(gt.send(cmd="dump",tab=t)["lines"]); ck("Ctrl+L puts the lines into the chat","src/auth/index.ts, line 6" in d and "retries: 3" in d,d[:300]); ck("and goes there",not state()["focused"])
r=gt.send(cmd="list")["tabs"][t-1]; s=opened(W/"src/auth/index.ts"); key(ESC); key(ESC); ck("Esc goes back to the chat",not state()["focused"])
gt.send(cmd="send",tab=t,text="\rsee src/app.rs:42 now\r"); time.sleep(.5); rows=gt.send(cmd="dump",tab=t)["lines"]
i=max((i for i,l in enumerate(rows) if "src/app.rs:42" in l),default=None)
if i is None: ck("a path in the chat",False,rows[:6])
else:
    side=gt.send(cmd="side"); px=(side["width"] if side["open"] else 8)*side["scale"]
    c=rows[i].index("src/app.rs"); s=state(); X=px+14+(c+3)*s["cw"]; Y=s["head"][1]+10+(i+.5)*18
    r=next((r for r in (gt.send(cmd="link",x=X,y=Y+dy,label="Open in Grace") for dy in (0,-8,8,16,-16)) if r["ok"]),{}); ck("a clicked path: Open in Grace first",(r.get("items") or [""])[0]=="Open in Grace [Ctrl+Click]",r); s=still(); ck("opens at its line",s["files"][s["cur"]]=="src\\app.rs" and s["line"]==42,(s["cur"],s["line"]))
new=src[:]; new[700]+=" // from the diff"; put("src/app.rs",new); time.sleep(.3)
r=gt.send(cmd="diff",tab=t); key(ENTER); s=still(); ck("Enter in the diff opens the file there",s["line"]==701,(r,s["line"]))
subprocess.run([str(gt.EXE),"--dev",str(W/"README.md")+":12"],env=dict(__import__("os").environ,USERNAME=gt.USER,APPDATA=str(gt.ROOT/"appdata")),timeout=20); s=still(); ck("grace.exe README.md:12 shows it in the open window",s["files"][s["cur"]]=="README.md" and s["line"]==12,s["files"])

# --- the menu ---
s=opened(W/"src/auth/index.ts"); r=gt.send(cmd="menu_pick",tab=t,label="Wrap long lines"); l=" | ".join(map(str,r.get("items",[])))
ck("the right-click menu of a file",all(x in l for x in ("Ask Claude about this file","Find","Go to line","Open in "+gt.ROOT.as_posix(),"Copy path","Show in File Explorer","Close file")),r); ck("a pick from it works",state()["wrap"])
gt.send(cmd="menu_pick",tab=t,label="Do not wrap"); ck("and back",not state()["wrap"])

# --- file tabs ---
s=opened(W/"src/shop/index.ts"); n=len(s["files"]); c=s["tabs"][s["cur"]][1]; click(c[0]+c[2]/2,c[1]+c[3]/2); s=state(); ck("× closes one file",len(s["files"])==n-1 and "src\\shop\\index.ts" not in s["files"],s["files"])
i=s["files"].index("data.bin"); r=s["tabs"][i][0]
if r[2]==0: gt.size(1900,800); s=state(); r=s["tabs"][i][0]
click(r[0]+8,r[1]+8,button=1); ck("so does a middle click",r[2]>0 and "data.bin" not in state()["files"],state()["files"])
c=state()["cur"]; key(PGDN,ctrl=True); ck("Ctrl+PageDown: the next file",state()["cur"]==(c+1)%len(state()["files"])); gt.size(1280,780)

# --- keys never go where you cannot see them ---
s=opened(W/"src/auth/index.ts"); click(*at(s,2,3)); key(ESC); ck("Esc after a click goes straight to the chat",not state()["focused"])
s=opened(W/"src/auth/index.ts"); w0=s["text"][2]; gt.send(cmd="zoom"); time.sleep(.1); w1=state()["text"][2]; key(ESC); time.sleep(.1); s=still(); ck("Esc in a big file: the chat shows again",w1>w0+200 and abs(s["text"][2]-w0)<2 and not s["focused"],(w0,w1,s["text"],s["focused"]))
s=opened(W/"src/auth/index.ts",6); gt.send(cmd="zoom"); key(0x4C,ctrl=True); time.sleep(.1); s=state(); ck("so does Ctrl+L",abs(s["text"][2]-w0)<2 and not s["focused"],(s["text"],w0))
t2=chat(W,"Second chat"); time.sleep(1.5); gt.send(cmd="focus",tab=t); s=opened(W/"src/auth/index.ts",6); x,y=at(s,5,0); click(s["x0"]-30,y)
r=gt.send(cmd="menu_pick",tab=t,label=f"{t2}  "); time.sleep(.5); d=" ".join(gt.send(cmd="dump",tab=t2)["lines"]); ck("another chat gets the path and the lines","src/auth/index.ts, line 6" in d and "retries: 3" in d,(r,d[:300])); gt.send(cmd="close_tab",tab=t2); gt.send(cmd="focus",tab=t)
with wave.open(str(gt.ROOT/"quiet.wav"),"wb") as f: f.setnchannels(1); f.setsampwidth(2); f.setframerate(16000); f.writeframes(bytes(96000))
s=opened(W/"src/auth/index.ts"); v=gt.send(cmd="voice",wav=str(gt.ROOT/"quiet.wav")); ck("the mic writes into the chat next to the file, and you see it",v.get("listening") and v["pane"]!=s["pane"] and not state()["focused"],v); gt.send(cmd="voice",wav=""); wait(lambda _:not gt.send(cmd="voice_state")["listening"])

# --- find with a colon, places, missing files ---
s=opened(W/"src/app.rs"); key(HOME); y0=still()["text"][1]; key(0x46,ctrl=True); gt.send(cmd="type",text="::new("); s=still(); n="\n".join(src).count("::new("); ck("a search that starts with a colon",s["hits"]==n and s["hit"],(s["hits"],n))
ck("the text makes room for the find box",38<=s["text"][1]-y0<=62,(s["text"],y0)); key(ESC); s=still(); ck("and goes back",s["text"][1]==y0,(s["text"],y0))
subprocess.run([str(gt.EXE),"--dev",str(W/"README.md")+":14:5"],env=dict(__import__("os").environ,USERNAME=gt.USER,APPDATA=str(gt.ROOT/"appdata")),timeout=20); s=still(); ck("grace.exe README.md:14:5 works too",s["files"][s["cur"]]=="README.md" and s["line"]==14,(s["files"],s["line"]))
n=len(s["files"]); gt.send(cmd="open_file",path=str(W/"nope.txt")); ck("a file that is not there opens nothing",len(state()["files"])==n)

# --- pictures: new versions, broken ones ---
from PIL import Image
Image.new("RGBA",(400,300),(20,20,20,90)).save(W/"pic.png"); s=opened(W/"pic.png"); s=wait(lambda s:s["size"]==[400,300]); ck("a see-through picture",s["size"]==[400,300],s["size"])
Image.new("RGB",(200,150),(90,20,20)).save(W/"pic.png"); s=wait(lambda s:s["size"]==[200,150]); ck("its new version",s["size"]==[200,150],s["size"])
(W/"broken.png").write_bytes(b"\x89PNG nothing"); s=opened(W/"broken.png"); time.sleep(.3); gt.send(cmd="list")
for i in range(20): m("move",s["text"][0]+20+i*5,s["text"][1]+50); time.sleep(.02)
r=gt.send(cmd="list"); ck("a broken one: a message, and quick frames",any(b[0]=="App" for b in state()["buttons"]) and r["frame_avg_ms"]<4,(r["frame_avg_ms"],state()["buttons"]))

# --- a broken link, and a very low pane (each closed Grace before) ---
s=state(); i=gt.send(cmd="new_tab",profile="PowerShell",cwd=str(W))["index"]; time.sleep(2.5)
gt.send(cmd="send",tab=i,text="$e=[char]27; Write-Host \"$e]8;;file:///C:/%a$([char]233).txt$e\\BROKEN-LINK$e]8;;$e\\\"\r"); row=None
for _ in range(40):
    row=next((k for k,l in enumerate(gt.send(cmd="dump",tab=i)["lines"]) if l.startswith("BROKEN-LINK")),None)
    if row is not None: break
    time.sleep(.1)
side=gt.send(cmd="side"); px=(side["width"] if side["open"] else 8)*side["scale"]; Y=s["head"][1]+10+((row or 0)+.5)*18
r=[gt.send(cmd="link",x=px+14+3*s["cw"],y=Y+dy) for dy in (0,-8,8)]; ck("the mouse over a broken file link",any("%aé.txt" in (q.get("hover") or "") for q in r),r); key(ESC); gt.send(cmd="close_tab",tab=i); gt.send(cmd="focus",tab=t)
opened(W/"README.md")
while state()["files"]: key(0x57,ctrl=True)
gt.size(700,620); time.sleep(.3); s=opened(W/"src/app.rs",500); x,y=s["head"][0]+s["head"][2]/2,s["head"][1]-3; m("down",x,y); m("move",x,y+200); m("move",x,2000); m("up",x,2000); time.sleep(.3)
key(0x46,ctrl=True); gt.send(cmd="type",text="self"); time.sleep(.4); key(ESC); key(END,ctrl=True)
for f in ("logo.png","data.bin","README.md","broken.png","src/app.rs"): opened(W/f)
s=state(); m("down",s["text"][0]+s["text"][2]-5,s["text"][1]); m("move",10,900); m("up",10,900); m("down",*at(s,0,3)); m("move",300,2000); m("up",300,2000)
ck("a pane of 60 pixels",gt.send(cmd="list")["ok"] and s["head"][3]+s["text"][3]<75,(s["head"],s["text"]))
key(0x57,ctrl=True)
while state()["files"]: key(0x57,ctrl=True)
gt.size(1280,780); time.sleep(.3); opened(W/"README.md")

# --- speed ---
opened(W/"src/app.rs"); key(HOME); still(); gt.send(cmd="list"); s=state(); x,y=at(s,5,5)
for _ in range(40): m("wheel",x,y,delta=-240); time.sleep(.03)
r=gt.send(cmd="list"); print(f"     scrolling: {r['frame_avg_ms']:.2f} ms a frame, slowest {r['frame_max_ms']:.2f} ms, {r['frames']} frames"); ck("frames are quick",r["frame_avg_ms"]<4,r["frame_avg_ms"])
m("move",x,y); still(); time.sleep(2.2); a,mb=idle(); print(f"     idle with a file open: {a} frames in 2.5 s each, {mb} MB"); ck("nothing more is drawn while idle than without a file",max(a)<=max(base),(base,a))

# --- after a restart ---
opened(W/"README.md"); s=opened(W/"src/app.rs",900); keep=(s["files"],s["cur"],s["top"][0]); gt.stop(); gt.start(); gt.send(cmd="focus",tab=t); s=still()
ck("the files are back, at the same place",(s["files"],s["cur"],s["top"][0])==keep,(keep,s["files"],s["cur"],s["top"]))
ck("next to the sleeping chat",tabs()[t-1]["status"]=="sleeping",tabs()[t-1])
k=0
while (s:=state()).get("files") and k<20:
    x=s["tabs"][s["cur"]][0]; click(x[0]+12,x[1]+10); key(0x57,ctrl=True); k+=1
ck("Ctrl+W closes them, the last one takes the pane along",not state()["files"] and len(tabs())==len(now),k); time.sleep(1.5)
gt.stop(); print(f"{ok} ok, {bad} failed"); sys.exit(bad>0)
