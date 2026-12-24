"""The "open a file" box (Ctrl+P). Starts and stops its own window; needs no other script."""
import json,os,re,shutil,stat,subprocess,sys,time,gt
from pathlib import Path
s=gt.send; ok=0; bad=[]
CTRL,ESC,ENTER,UP,DOWN,PGDN,BACK,P,V=17,27,13,38,40,34,8,0x50,0x56
BIG=os.environ.get("GT_BIG_REPO","none")  # optional: a git repo with 50,000 files, for the speed checks
LOG=gt.ROOT/"editor.log"; RECENT=gt.ROOT/"appdata"/"Grace-dev"/"recent_files.json"
def check(n,c,e=""):
    global ok
    if c: ok+=1
    else: bad.append(n); print("FAIL",n,e)
def box(**k): return s(cmd="find_file",**k)
def key(vk,**k): return s(cmd="key",vk=vk,**k)["used"]
def ready(sec=15):
    for _ in range(int(sec/.05)):
        b=box()
        if not b["open"] or (b["files"] is not None and b["changed"] is not None and b["fresh"]): return b
        time.sleep(.05)
    raise SystemExit("the list never came")
def ask(q): box(query=q); return ready()
def names(b): return [h[0] for h in b["hits"]]
def shown(name,line=None,sec=3):
    """Is this file in front in the file pane, at this line?"""
    def f():
        r=s(cmd="file"); return bool(r["files"]) and r["files"][r["cur"]].replace("\\","/").endswith(name) and (line is None or r["line"]==line) and r["kind"]!="loading"
    return wait(f,sec)
def edited():
    """What the stand-in editor was asked to open since the last call."""
    for _ in range(40):
        if LOG.exists() and LOG.stat().st_size:
            time.sleep(.05); t=LOG.read_text(encoding="mbcs").strip(); LOG.unlink(); return t
        time.sleep(.05)
    return None
def lines(tab): return " ".join(s(cmd="dump",tab=tab)["lines"])
def wait(f,sec=5):
    for _ in range(int(sec/.05)):
        if f(): return True
        time.sleep(.05)
    return False

# ---- two projects: one with git, one without
W=gt.ROOT/"work"/"filebox"; L=gt.ROOT/"work"/"loose"
def rm(p):
    def fix(f,path,_): os.chmod(path,stat.S_IWRITE); f(path)
    if p.exists(): shutil.rmtree(p,onerror=fix)
rm(W); rm(L)
def put(root,files):
    for f in files: q=root/f; q.parent.mkdir(parents=True,exist_ok=True); q.write_text("".join(f"line {i}\n" for i in range(200)),encoding="utf-8")
put(W,["src/app.rs","src/login/index.ts","src/pages/LoginForm.tsx","src/pages/login.ts","src/lib/logging.ts","docs/my notes.md","docs/guide.pdf","docs/kept.md","src/todo.txt","src/a&hostname&%PATH%^.md",
       "src/features/billing/components/invoices/table/InvoiceTableRowActions.tsx","package.json","README.md"]+[f"src/widgets/Widget{i:02}.tsx" for i in range(40)])
(W/".gitignore").write_text("node_modules/\n.env\n"); put(W,["node_modules/left-pad/index.js",".env"])
git=lambda *a: subprocess.run(["git","-C",str(W),"-c","user.name=t","-c","user.email=t@t","-c","core.autocrlf=false",*a],check=True,capture_output=True)
git("init","-q"); git("add","-A"); git("commit","-qm","a"); git("rm","-q","--cached","docs/kept.md")
(W/"src/app.rs").write_text("new\n"*5+(W/"src/app.rs").read_text().split("\n",2)[2]); put(W,["src/fresh.ts"]); (W/"README.md").unlink()
put(L,["todo.txt","deep/er/plan.md","node_modules/x/index.js"])
RECENT.parent.mkdir(parents=True,exist_ok=True)
for f in (RECENT,LOG): f.unlink(missing_ok=True)
# Opened before, on a network drive that is away. (These addresses are reserved: nobody has them.
# Windows remembers for a while which ones did not answer, so each run takes others.)
N=int(time.time()/7)%250+1; AWAY=rf"\\192.0.2.{N}\share\away.txt"; AWAY2=rf"\\198.51.100.{N}\share\away.txt"; RECENT.write_text(json.dumps([AWAY,str(L/"todo.txt"),str(L/"was here.txt")]))
for f in ("session.json","session.copy.json","projects.json"): (gt.ROOT/"appdata"/"Grace-dev"/f).unlink(missing_ok=True)
gt.stop(); gt.start()
try:
    chat=s(cmd="new_tab",profile="Claude",cwd=str(W))["index"]; time.sleep(1.2)
    # ---- open, first rows
    t=time.time(); check("Ctrl+P is used",key(P,ctrl=True)); b=ready(); t=time.time()-t; check("a drive that is away does not hold the box up",t<2,t); print(f"   first list after {t*1000:.0f} ms")
    check("project folder",Path(b["root"]).name=="filebox",b["root"])
    check("changed first, deleted left out",names(b)[:3]==["docs/kept.md","src/app.rs","src/fresh.ts"] and "README.md" not in names(b),names(b))
    check("line counts",b["hits"][1][1]=="Changed(Some((5, 2)))" and b["hits"][2][1]=="Changed(None)",b["hits"][:3])
    check("opened before: the gone one is left out, the one not answered yet is shown",wait(lambda:not any("was here" in n for n in names(box()))) and any("away.txt" in n for n in names(box())),names(box()))
    time.sleep(.2); gt.shot("f1_empty")
    # ---- typing
    s(cmd="type",text="login"); b=box(); check("name beats folder",names(b)[:2]==["src/pages/login.ts","src/pages/LoginForm.tsx"],names(b)); gt.shot("f2_login")
    check("typing goes to the box, not the chat","login" not in lines(chat))
    # AltGr is Ctrl+Alt: the key must go on and become a letter
    n=box()["query"]; check("AltGr keys become letters",not key(0x51,ctrl=True,alt=True) and not key(0xDB,ctrl=True,alt=True) and not key(P,ctrl=True,alt=True) and not key(V,ctrl=True,alt=True) and box()["query"]==n); s(cmd="type",text="\\@[{"); check("and are typed",box()["query"]==n+"\\@[{")
    check("loose letters",names(ask("lgf"))[:1]==["src/pages/LoginForm.tsx"],names(box()))
    check("two words",names(ask("pages form"))==["src/pages/LoginForm.tsx"],names(box()))
    check("ignored single file is there",".env" in names(ask(".env"))); check("taken out of git but on the disk: there",names(ask("kept"))[:1]==["docs/kept.md"]); check("a deleted file is not","README.md" not in names(ask("readme"))); check("node_modules is not",not any("node_modules" in n for n in names(ask("left-pad"))))
    b=ask("zzzqqq"); check("nothing found",b["count"]==0); gt.shot("f3_none")
    ask("src/pages/log"); key(BACK,ctrl=True); check("Ctrl+Backspace cuts a word",box()["query"]=="src/pages/",box()["query"]); key(BACK); check("Backspace",box()["query"]=="src/pages")
    # ---- choosing: keys, wheel, mouse
    b=ask("widget"); key(DOWN); key(DOWN); check("down",box()["sel"]==2); key(PGDN); b=box(); check("page down",b["sel"]==11 ,b["sel"]); time.sleep(.15); gt.shot("f4_scrolled"); check("the choice stays in view",box()["top"]==2,box()["top"])
    key(UP); check("up",box()["sel"]==10)
    r=box()["rows"][3]; s(cmd="mouse",do="move",x=r[0]+50,y=r[1]+10); gt.shot("f5_hover"); b=box(); check("the mouse chooses",b["sel"]==b["top"]+3,b["sel"])
    s(cmd="mouse",do="wheel",x=r[0]+50,y=r[1]+10,delta=-120); check("wheel scrolls",box()["top"]==b["top"]+3,(b["top"],box()["top"]))
    # ---- open: Enter, :line, click, pasted path
    ask("app.rs:120"); check("line read",box()["line"]==120); key(ENTER); check("Enter opens at the line",shown("src/app.rs",120),s(cmd="file")); check("box closes",not box()["open"]); gt.shot("f5b_opened")
    box(query="login form"); b=ready(); gt.shot("f6"); r=box()["rows"][0]; s(cmd="click",x=r[0]+50,y=r[1]+10); check("click opens",shown("LoginForm.tsx"),s(cmd="file")); check("closed after the click",not box()["open"])
    full=str(L/"todo.txt"); b=ask(f'"{full}"'); check("pasted path with quotes",b["count"]==1 and b["hits"][0][1]=="Path",b["hits"]); gt.shot("f7_path"); key(ENTER); check("pasted path opens",shown("loose/todo.txt"),s(cmd="file"))
    b=ask(full+":7"); check("pasted path with a line",b["count"]==1 and b["line"]==7,b["hits"]); key(ESC); check("Esc closes",not box()["open"])
    b=ask(str(L/"no such.txt")); check("a path that is not there: no row",b["count"]==0,b["hits"]); key(ENTER); time.sleep(.2); check("and Enter does nothing",box()["open"]); key(ESC)
    # a path on the drive that is away: Enter waits, the window goes on
    t=time.time(); box(query=AWAY2); key(ENTER); time.sleep(.1); b=box(); s(cmd="type",text="x"); s(cmd="list"); t=time.time()-t; check("a path that gets no answer: Enter waits, nothing stops",b["waiting"] and b["count"]==0 and t<.6,(b,t)); key(ESC); check("Esc still closes",not box()["open"])
    # Ctrl+V with whatever is on the clipboard now: compared, never changed, printed or pictured
    clip=subprocess.run(["powershell","-NoProfile","-c","[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-Clipboard -Raw"],capture_output=True).stdout.decode("utf-8","replace")
    first=next((l.strip() for l in clip.splitlines() if l.strip()),"")
    ask(""); key(V,ctrl=True); check("Ctrl+V pastes the first line",box()["query"]==first); print("   clipboard had text:",bool(first)); ask(""); key(ESC)
    # typed faster than git: Enter waits for the list
    # (both projects have a todo.txt; the other one's was opened before)
    box(query="todo"); early=box(); key(ENTER); check("Enter before the list is there: this project's file",shown("src/todo.txt") and not s(cmd="file")["files"][s(cmd="file")["cur"]].startswith("C:"),s(cmd="file")["files"]); print("   list was still loading:",early["files"] is None); check("nothing from elsewhere before that",early["files"] is not None or early["count"]==0,early["hits"])
    box(query="package"); key(ENTER); check("Enter before the list is there",shown("package.json"))
    rec=json.loads(RECENT.read_text(encoding="utf-8")); check("recent files saved, newest first",[Path(x).name for x in rec][:5]==["package.json","todo.txt","todo.txt","LoginForm.tsx","app.rs"] and "src" in rec[1],rec)
    b=ask(""); n=names(b); check("recent after changed, this project's first",n[:6]==["docs/kept.md","src/app.rs","src/fresh.ts","package.json","src/todo.txt","src/pages/LoginForm.tsx"] and n[6].endswith("loose/todo.txt"),n); time.sleep(.15); gt.shot("f8_recent"); key(ESC)
    b=ask("guide"); key(ENTER); time.sleep(.2); check("a PDF goes to its own app","guide.pdf in its own app" in (box()["toast"] or ""),box()["toast"]); check("and not to the file view",not any("guide" in f for f in s(cmd="file")["files"]))
    # ---- the editor button: a name full of signs that are commands for cmd
    ask("hostname"); key(ENTER); check("odd name opens",shown("a&hostname&%PATH%^.md")); time.sleep(.2)
    r=next(r for n,r in s(cmd="file")["buttons"] if n=="Editor"); s(cmd="click",x=r[0]+r[2]/2,y=r[1]+r[3]/2); e=edited(); check("the editor gets the name as it is",e==f'"{W}\\src\\a&hostname&%PATH%^.md"',e)
    # ---- into the chat
    ask("app.rs"); key(ENTER,ctrl=True); check("closed after Ctrl+Enter",not box()["open"]); time.sleep(.3)
    st=json.dumps(s(cmd="box"),ensure_ascii=False)+lines(chat); check("@path in the chat","@src/app.rs " in st,st[:300]); gt.shot("f9_chat")
    ask("my notes"); key(ENTER,ctrl=True); time.sleep(.3); st=json.dumps(s(cmd="box"),ensure_ascii=False).replace('\\"','"')+lines(chat); check("a name with a space gets quotes",'@"docs/my notes.md" ' in st,st[:300])
    # ---- everything under it is quiet
    r=s(cmd="side"); w=r["width"]; before=(s(cmd="list")["tabs"],w)
    shell=s(cmd="new_tab",profile="PowerShell",cwd=str(L))["index"]; time.sleep(1.5); s(cmd="focus",tab=shell)
    b=ask(""); check("folder without git is walked",sorted(names(b))[:2]==["C:/x","x"] or {"todo.txt","deep/er/plan.md"}<=set(names(b)),names(b)); check("skips node_modules",b["files"]==2,b["files"])
    wait(lambda:"PS " in lines(shell),15)  # PowerShell can take a while to start
    dump0=lines(shell); act0=[t["active"] for t in s(cmd="list")["tabs"]]; W0=s(cmd="side")["width"]
    s(cmd="type",text="abc"); key(0x42,ctrl=True); key(9,ctrl=True); s(cmd="mouse",do="wheel",x=700,y=700,delta=120); s(cmd="mouse",do="down",x=700,y=730,button=2); s(cmd="mouse",do="up",x=700,y=730,button=2)
    check("a right click outside closes it",not box()["open"])
    def right(x,y): s(cmd="mouse",do="down",x=x,y=y,button=2,no_menu=1); return s(cmd="mouse",do="up",x=x,y=y,button=2,no_menu=1)["menu"]
    check("a right click opens a menu when nothing is on top",right(700,730) and right(60,90))
    for what,on in (("file box",lambda:box(query="todo")),("chat finder",lambda:s(cmd="finder",query="zz")),("Chrome note",lambda:s(cmd="chrome",account=0,label="How to set up Chrome…"))):
        for x,y in ((700,730),(60,90)): on(); time.sleep(.1); m=right(x,y); check(f"{what}: a right click beside it only closes it",not m and not box()["open"],(x,y,m)); check(f"{what}: the next one opens a menu",right(x,y))
    box(query="todo"); s(cmd="mouse",do="move",x=60,y=200); gt.shot("f10_side"); s(cmd="click",x=60,y=200); check("a click on the sidebar only closes the box",not box()["open"] and [t["active"] for t in s(cmd="list")["tabs"]]==act0)
    check("nothing reached the terminal",lines(shell)==dump0); check("sidebar as before",s(cmd="side")["width"]==W0)
    check("Ctrl+P twice closes",key(P,ctrl=True) and box()["open"] and key(P,ctrl=True) and not box()["open"])
    key(P,ctrl=True); key(P,ctrl=True,shift=True); check("Ctrl+Shift+P goes to the chats",not box()["open"]); s(cmd="finder")
    ask("todo"); key(ENTER,ctrl=True); check("no chat in this tab: says so","no running Claude chat" in (box()["toast"] or ""),box()["toast"])
    # ---- menus
    m=s(cmd="menu_pick",menu="new",label="Open a file"); check("in the ⌄ menu",m["picked"]==103 and box()["open"],m); key(ESC)
    s(cmd="focus",tab=chat); m=s(cmd="menu_pick",menu="folder",tab=chat,label="Open a file"); check("in the folder menu",m["picked"]==4 and box()["open"],m); check("for that tab's project",Path(box()["root"]).name=="filebox"); key(ESC)
    # ---- a full-screen program keeps Ctrl+P
    s(cmd="focus",tab=shell); s(cmd="send",tab=shell,text="[Console]::Write([char]27+'[?1049h'); $k=[Console]::ReadKey($true); [Console]::Write([char]27+'[?1049l'); \"got $([int]$k.KeyChar)\"\r"); time.sleep(1)
    key(P,ctrl=True); check("full-screen program: no box",not box()["open"]); s(cmd="key",vk=ESC); s(cmd="type",text="\x10"); check("it gets the key",wait(lambda:re.search(r"got \d+",lines(shell))),lines(shell)[-200:])
    check("back in the shell: the box again",key(P,ctrl=True) and box()["open"]); key(ESC)
    # ---- small window
    s(cmd="focus",tab=chat); gt.size(620,430); ask("widget"); time.sleep(.2); gt.shot("f11_small"); b=box(); check("fits a small window",b["card"][0]>=0 and b["card"][1]+b["card"][3]<=430,b["card"])
    for _ in range(20): s(cmd="mouse",do="wheel",x=300,y=200,delta=-120)
    b=box(); check("the wheel reaches the last row, no further",b["fits"]<10 and b["top"]==b["count"]-b["fits"] and b["top"]<=b["sel"]<b["count"],b["top"]); time.sleep(.15); gt.shot("f11b_end"); key(ESC)
    # ---- a very low file pane (its scrollbar had no room: Grace closed)
    s(cmd="new_tab",profile="PowerShell",cwd=str(W)); time.sleep(.8); ask("app.rs"); key(ENTER); shown("src/app.rs"); time.sleep(.2); h=s(cmd="file")["head"]
    s(cmd="mouse",do="down",x=300,y=h[1]-2); s(cmd="mouse",do="move",x=300,y=600); time.sleep(.2); s(cmd="mouse",do="up",x=300,y=600); time.sleep(.3); gt.shot("f13_low"); h2=s(cmd="file")["head"]; check("a very low file pane",h2[1]>h[1]+20,(h,h2)); gt.size(1280,780)
    # ---- 50,000 files
    if Path(BIG).exists():
        import ctypes; from ctypes import wintypes
        def mb():
            class C(ctypes.Structure): _fields_=[("cb",wintypes.DWORD),("pf",wintypes.DWORD)]+[(n,ctypes.c_size_t) for n in "a b c d e f g h private".split()]
            c=C(); c.cb=ctypes.sizeof(c); k=ctypes.windll.kernel32; k.OpenProcess.restype=wintypes.HANDLE; h=k.OpenProcess(0x1010,False,int((gt.ROOT/"pid").read_text()))
            k.K32GetProcessMemoryInfo.argtypes=[wintypes.HANDLE,ctypes.c_void_p,wintypes.DWORD]; k.K32GetProcessMemoryInfo(h,ctypes.byref(c),c.cb); k.CloseHandle(wintypes.HANDLE(h)); return c.private/1e6
        i=s(cmd="new_tab",profile="PowerShell",cwd=BIG)["index"]; time.sleep(1); s(cmd="focus",tab=i); m0=mb(); t=time.time(); key(P,ctrl=True); up=time.time()-t
        while box()["files"] is None: time.sleep(.02)
        t1=time.time()-t; b=ready(); t2=time.time()-t; m1=mb(); ms=[]
        for q in ("button sync","index.ts","src/lib form","zzqx","e","package.json:12"):
            box(query="")
            for c in q: s(cmd="type",text=c); ms.append((round(box()["search_ms"],2),q,c))
        time.sleep(.2); gt.shot("f12_big"); key(ESC); time.sleep(.5); m2=mb(); v=sorted(x[0] for x in ms)
        print(f"   {b['files']} files: box up {up*1000:.0f} ms, list {t1*1000:.0f} ms, changes {t2*1000:.0f} ms; letters: median {v[len(v)//2]} ms, slowest {max(ms)}; MB before/open/closed {m0:.0f}/{m1:.0f}/{m2:.0f}")
        check("under 15 ms a letter",v[-1]<15,max(ms)); check("the list is freed",m2-m0<4,(m0,m1,m2))
    # ---- nothing drawn while it is open and idle
    ask("widget"); time.sleep(1); s(cmd="list"); time.sleep(3); l=s(cmd="list"); print("   frames in 3 s with the box open:",l["frames"],"avg ms",round(l["frame_avg_ms"],2)); key(ESC); time.sleep(1); s(cmd="list"); time.sleep(3); print("   and closed:",s(cmd="list")["frames"]); key(ESC)
finally:
    print(ok,"ok,",len(bad),"failed",bad); gt.stop()
