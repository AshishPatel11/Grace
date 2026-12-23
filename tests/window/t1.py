"""Opens a window with 8 tabs in 5 projects, and leaves it open for t2, t3 or idle.py."""
import json,re,time,gt
for f in ('session.json','session.copy.json','projects.json'): (gt.ROOT/'appdata'/'Grace-dev'/f).unlink(missing_ok=True)
for f in (gt.CLAUDE/'sessions').glob('*.json'): f.unlink()
W=gt.ROOT/"work"
gt.start()
def tab(prof,folder,name=None,status=None,waiting="",sid=None):
    r=gt.send(cmd="new_tab",profile=prof,cwd=str(W/folder)); assert r["ok"],r
    if prof=="Claude":
        for _ in range(60):
            m=re.search(r"pid (\d+)"," ".join(gt.send(cmd="dump",tab=r["index"])["lines"]))
            if m: break
            time.sleep(.05)
        sid=sid or f"00000000-0000-0000-0000-{int(m[1]):012d}"
        d=gt.CLAUDE/"projects"/"x"; d.mkdir(parents=True,exist_ok=True); (d/f"{sid}.jsonl").write_text("{}\n")
        (gt.CLAUDE/"sessions"/f"{m[1]}.json").write_text(json.dumps(dict(sessionId=sid,name=name,status=status,waitingFor=waiting,cwd=str(W/folder))))
        if name: gt.send(cmd='send',tab=r['index'],text=name+'\r')
        return m[1]
pids={}
# opened in a mixed-up order on purpose
pids["fix"]=tab("Claude","Classpulse","Fix the login redirect","busy")
pids["cart"]=tab("Claude","storefront","Cart totals are wrong","idle")
tab("PowerShell","Classpulse/src")
pids["side"]=tab("Claude","pulse-term","Project sidebar for Grace","busy")
pids["wt"]=tab("Claude","classpulse-fix","Webhook retry tests","busy","permission to run npm test")
tab("PowerShell","storefront")
tab("Claude","notes","Release notes draft","idle")
(gt.ROOT/"pids.json").write_text(json.dumps(pids))
time.sleep(2.5)
r=gt.send(cmd="side")
for x in r["rows"]: print(("  tab %d %-28s %s"%(x["tab"],x["title"],x["status"])) if "tab" in x else x["project"])
print({k:r[k] for k in("open","width","need_you","scale")})
print([ (t["index"],t["project"],t["active"],t["rect"][2]>0) for t in gt.send(cmd="list")["tabs"]])
gt.send(cmd="mouse",do="move",x=700,y=400); time.sleep(.6)
print(gt.shot("s1"))
