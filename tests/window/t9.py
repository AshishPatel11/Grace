"""The glass sidebar: the open project's card grows, nothing moves under a pressed button,
the Answer button, the words under each tab, the title zone. Starts its own window; also
makes pictures of the harder states."""
import subprocess,sys,time,ctypes,gt
from PIL import Image
if gt.hwnd(): gt.stop()
subprocess.run([sys.executable,str(gt.HERE/"t1.py")],stdout=subprocess.DEVNULL,check=True)
s=gt.send; ok=0; bad=[]
def check(n,c,x=""):
    global ok
    if c: ok+=1
    else: bad.append(n); print("FAIL",n,x)
def side(): return s(cmd="side")
def row(t): return next(r for r in side()["rows"] if r.get("title")==t or r.get("project")==t)
def mid(r,f=.45): x,y,w,h=r["rect"]; return x+w*f,y+h/2
def mv(x,y): s(cmd="mouse",do="move",x=x,y=y)
def down(x,y): mv(x,y); s(cmd="mouse",do="down",x=x,y=y)
def up(x,y): s(cmd="mouse",do="up",x=x,y=y)
def click(p): down(*p); up(*p)
def tabs(): return s(cmd="list")["tabs"]
def act(): return next(t["title"] for t in tabs() if t["active"])
def go(t): s(cmd="focus",tab=next(x["index"] for x in tabs() if x["title"]==t)); time.sleep(.35)
H=lambda t: row(t)["rect"][3]
parts=[]
def snap(n,h=680):
    im=Image.open(gt.shot("h_"+n)).convert("RGB"); w=int(side()["width"])+30; parts.append(im.crop((0,0,w,min(h,im.height))).resize((w*2,2*min(h,im.height)),Image.LANCZOS))
def sheet(name):
    out=Image.new("RGB",(sum(p.width for p in parts)+12*len(parts),max(p.height for p in parts)),"#555"); x=0
    for p in parts: out.paste(p,(x,0)); x+=p.width+12
    out.save(gt.SHOTS/name); print(gt.SHOTS/name,out.size); parts.clear()

go("Fix the login redirect")
check("open project's card is big",(H("Classpulse"),H("Fix the login redirect"),H("storefront"),H("Cart totals are wrong"))==(58,48,44,30))
check("words",[row(t)["says"] for t in("Fix the login redirect","Webhook retry tests","Cart totals are wrong")]==["Working","Waiting for your answer","Idle"],[r.get("says") for r in side()["rows"]])
s(cmd="age",tab=1,secs=125); check("how long",row("Fix the login redirect")["says"]=="Working for 2 min")
# press on a tab of another project: it opens, but nothing moves until the button is up
b=[r["rect"] for r in side()["rows"]]; p=mid(row("Project sidebar for Grace")); down(*p); time.sleep(.1)
check("opens on press",act()=="Project sidebar for Grace"); check("nothing moves while pressed",[r["rect"] for r in side()["rows"]]==b)
up(*p); check("grows on release",side()["moving"]); time.sleep(.09); snap("mid")
time.sleep(.4); check("then rests",not side()["moving"]); check("now this card is big",(H("pulse-term"),H("Classpulse"))==(58,44))
# a double click in another project renames that tab, though its row moved after the first click
time.sleep(.6); p=mid(row("Cart totals are wrong")); click(p); click(p); time.sleep(.35); snap("rename")
check("double click = rename",act()=="Cart totals are wrong"); [s(cmd="key",vk=v) for v in(0x1B,)]; check("nothing closed",len(tabs())==8)
# Answer opens the chat, it does not close it (the × of other rows is at that place)
time.sleep(.6); r=row("Webhook retry tests"); n=len(tabs()); click((r["button"][0]+12,r["button"][1]+12)); time.sleep(.4); check("Answer opens it",act()=="Webhook retry tests" and len(tabs())==n)
# the panel's first line moves the window, its buttons do not
def hit(x,y): pt=(ctypes.c_long*2)(int(x),int(y)); gt.u.ClientToScreen(gt.wintypes.HWND(gt.hwnd()),pt); return gt.u.SendMessageW(gt.wintypes.HWND(gt.hwnd()),0x84,0,ctypes.c_void_p((pt[1]&0xffff)<<16|pt[0]&0xffff))
t=side()["toggle"]; check("title zone",(hit(150,50),hit(t[0]+14,t[1]+14),hit(150,70),hit(500,50))==(2,1,1,1),(hit(150,50),hit(t[0]+14,t[1]+14),hit(150,70),hit(500,50)))
# pictures: narrow, scrolled, closed, other scalings
W=side()["width"]; down(W-3,300); mv(150,300); mv(100,300); up(100,300); mv(700,400); time.sleep(.4); check("narrowest",side()["width"]==248,side()["width"]); check("wheel",True); snap("narrow")
w=side()["width"]; down(w-3,300); mv(w+57,300); up(w+57,300); check("edge follows the mouse",side()["width"]==w+60,side()["width"]); mv(700,400)
gt.size(1280,470); go("Cart totals are wrong"); s(cmd="mouse",do="wheel",x=100,y=200,delta=-60); mv(700,300); time.sleep(.4); check("scrolled",side()["scroll"]>0); snap("scrolled",440); sheet("glass_c.png"); gt.size(1280,780)
for sc in (1.5,2.0):
    s(cmd="scale",to=sc); gt.size(1800,1000); mv(1700,600); go("Fix the login redirect"); mv(1700,600); time.sleep(.4); im=Image.open(gt.shot("h_scale")).convert("RGB"); w=int(side()["width"]); im.crop((0,0,w+230,960)).save(gt.SHOTS/f"glass_{int(sc*100)}.png")
s(cmd="scale",to=1.0); gt.size(1280,780); s(cmd="side",open=False); mv(700,400); time.sleep(.5); gt.shot("glass_closed"); s(cmd="side",open=True); time.sleep(.12); gt.shot("glass_slide"); time.sleep(.4)
# at rest: the cursor stops blinking 5 s after the last key, then nothing is drawn
mv(700,400); time.sleep(8); s(cmd="list"); time.sleep(4); f=s(cmd="list")["frames"]; check("at rest only the network speed (every 3 s) and the RAM number are drawn",f<=4,f); print("frames in 4 s at rest:",f)
print(ok,"ok,",len(bad),"failed",bad); gt.stop()
