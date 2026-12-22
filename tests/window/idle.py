"""How much Grace draws at rest, and how long a frame takes. Run t1.py first. No pass or fail."""
import gt,time
s=gt.send
tabs=lambda:s(cmd="list")
s(cmd="mouse",do="move",x=900,y=400); time.sleep(1)
out=[]
for i in (1,2,4,7):
    s(cmd="focus",tab=i); time.sleep(.8); tabs(); time.sleep(2); l=tabs(); out.append((next(t["title"] for t in l["tabs"] if t["active"]),l["frames"]))
print("idle frames in 2 s:",out)
def mid(r): x,y,w,h=r["rect"]; return x+w*.45,y+h/2
R=[mid(r) for r in s(cmd="side")["rows"]]; tabs()
for k in range(3):
    for p in R: s(cmd="mouse",do="move",x=p[0],y=p[1]); time.sleep(.05)
l=tabs(); print("hover over the rows: frame avg/max ms",l["frame_avg_ms"],l["frame_max_ms"],"n",l["frames"])
s(cmd="mouse",do="move",x=900,y=400); time.sleep(.3); tabs()
for i in (1,4,7,1,6,3): s(cmd="focus",tab=i); time.sleep(.35)
l=tabs(); print("switching projects: frame avg/max ms",l["frame_avg_ms"],l["frame_max_ms"],"n",l["frames"])
gt.stop()
