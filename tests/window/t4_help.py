import json,re,time,subprocess,gt
from pathlib import Path
W=gt.ROOT/"work"/"viewer"
def setup():
    if W.exists(): subprocess.run(["cmd","/c","rmdir","/s","/q",str(W)])
    (W/"src"/"auth").mkdir(parents=True); (W/"src"/"shop").mkdir(); (W/"docs").mkdir(); (W/"my notes").mkdir()
    src=gt.REPO/"src"
    for a,b in (("app.rs","src/app.rs"),("render.rs","src/render.rs"),("../README.md","README.md")): (W/b).write_bytes((src/a).read_bytes().replace(b"\r\n",b"\n"))  # git may have made them CRLF
    (W/"src/auth/index.ts").write_text("import { verify } from './token';\n\nexport async function login(user: string, pass: string): Promise<Session> {\n  // The old check let empty passwords through.\n  if (!pass) throw new Error(`no password for ${user}`);\n  const token = await verify(user, pass, { retries: 3 });\n  return { user, token, at: Date.now() };\n}\n",encoding="utf-8")
    (W/"src/shop/index.ts").write_text("export const cart = [];\n")
    (W/"my notes/plan.md").write_text("# Plan\n\nShip it.\n")
    (W/"data.bin").write_bytes(bytes(range(256))*64)
    (W/"empty.txt").write_text("")
    from PIL import Image,ImageDraw
    im=Image.new("RGB",(900,560),(38,52,92)); d=ImageDraw.Draw(im); d.ellipse((300,130,600,430),fill=(240,180,90)); d.rectangle((60,60,220,220),fill=(90,200,170)); im.save(W/"logo.png")
    g=lambda *a:subprocess.run(["git","-C",str(W),*a],capture_output=True,check=True,creationflags=0x08000000)
    g("init","-q"); g("config","user.email","t@t"); g("config","user.name","t"); g("config","core.autocrlf","false"); g("add","-A"); g("commit","-qm","first")
def chat(folder,name,status="idle"):
    r=gt.send(cmd="new_tab",profile="Claude",cwd=str(folder)); assert r["ok"],r
    for _ in range(80):
        m=re.search(r"pid (\d+)"," ".join(gt.send(cmd="dump",tab=r["index"])["lines"]))
        if m: break
        time.sleep(.05)
    sid=f"00000000-0000-0000-0000-{int(m[1]):012d}"
    d=gt.CLAUDE/"projects"/"x"; d.mkdir(parents=True,exist_ok=True); (d/f"{sid}.jsonl").write_text("{}\n")
    (gt.CLAUDE/"sessions"/f"{m[1]}.json").write_text(json.dumps(dict(sessionId=sid,name=name,status=status,waitingFor="",cwd=str(folder))))
    return r["index"]
def fresh_start(w=1280,h=780):
    for f in ('session.json','session.copy.json','projects.json'): (gt.ROOT/'appdata'/'Grace-dev'/f).unlink(missing_ok=True)
    for f in (gt.CLAUDE/'sessions').glob('*.json'): f.unlink()
    gt.start(w,h)
def state():
    # When a file opens or closes, the places of the file tabs are unknown until the next frame.
    for _ in range(50):
        s=gt.send(cmd="file")
        if not s.get("files") or s.get("tabs"): break
        time.sleep(.02)
    return s
def wait(f,secs=5):
    t=time.time()
    while time.time()-t<secs:
        s=state()
        if f(s): return s
        time.sleep(.05)
    return state()
def still(): return wait(lambda s:s.get("kind") not in (None,"loading") and not s["moving"])
def opened(path,line=None):
    gt.send(cmd="open_file",path=str(path),line=line); time.sleep(.15); return still()
