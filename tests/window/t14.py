"""The Rich input box: opens, grows, Send by click and by Enter, narrow, in a shell."""
import gt,re,time
from t4_help import chat,fresh_start
s=gt.send; ok=0; bad=[]
def check(n,c,e=""):
    global ok
    if c: ok+=1
    else: bad.append(n); print("FAIL",n,e)
def wait(f,sec=4):
    t=time.time()
    while time.time()-t<sec:
        if f(): return True
        time.sleep(.05)
    return False
def box(): return s(cmd="box")
def key(vk,**k): s(cmd="key",vk=vk,**k)
def mv(x,y): s(cmd="mouse",do="move",x=x,y=y)
def click(r): x,y=r[0]+r[2]/2,r[1]+r[3]/2; mv(x,y); s(cmd="mouse",do="down",x=x,y=y); s(cmd="mouse",do="up",x=x,y=y)
def screen(i): return "\n".join(s(cmd="dump",tab=i)["lines"])
def inside(a,b): return b[0]<=a[0] and b[1]<=a[1] and a[0]+a[2]<=b[0]+b[2] and a[1]+a[3]<=b[1]+b[3]
if gt.hwnd(): gt.stop()
fresh_start(1280,640); W=gt.ROOT/"work"
try:
    a=chat(W/"storefront","Fix the login redirect"); time.sleep(.4); check("closed at first",not box()["shown"])
    key(0x49,ctrl=True,shift=True); time.sleep(.3); b=box(); check("Ctrl+Shift+I opens it",b["shown"] and b["takes_keys"],b); mv(700,200); gt.shot("r1_empty")
    check("mic and send are inside, side by side",inside(b["mic"],b["box"]) and inside(b["send"],b["box"]) and b["mic"][0]+b["mic"][2]<=b["send"][0],b); one=b["box"][3]; check("one line stays low",one<=44,one)
    click(b["send"]); time.sleep(.2); check("Send with nothing in it does nothing",box()["shown"] and box()["text"]=="",box())
    s(cmd="type",text="hello from the box"); check("it takes the words",box()["text"]=="hello from the box",box()); mv(700,200); gt.shot("r2_text"); x=box()["send"]; mv(x[0]+9,x[1]+9); time.sleep(.3); gt.shot("r3_hover")
    click(box()["send"]); check("a click on Send sends it",wait(lambda:"hello from the box" in screen(a)) and box()["text"]=="",box()); check("the box stays open",box()["shown"])
    s(cmd="type",text="sent with Enter"); key(13); check("Enter sends too",wait(lambda:"sent with Enter" in screen(a)) and box()["text"]=="")
    for i in range(3): s(cmd="type",text=f"line {i+1} of a longer message"); key(13,shift=True)
    b=box(); check("it grows with the text",b["lines"]==4 and b["box"][3]>one+40,b); check("the buttons stay at the bottom",abs(b["box"][1]+b["box"][3]-b["send"][1]-b["send"][3]-7)<=1,b); mv(700,200); gt.shot("r4_lines")
    for i in range(9): key(13,shift=True)
    b=box(); check("not higher than 8 lines",b["lines"]==8,b["lines"]); key(0x41,ctrl=True); key(8); check("empty again",box()["text"]=="" and abs(box()["box"][3]-one)<=1,box())
    gt.size(620,500); time.sleep(.2); b=box(); check("narrow: everything inside",inside(b["mic"],b["box"]) and inside(b["send"],b["box"]) and b["mic"][0]>b["box"][0],b); gt.shot("r5_narrow"); gt.size(1280,640)
    s(cmd="scale",to=1.5); time.sleep(.3); s(cmd="type",text="at 150%"); gt.shot("r6_150"); s(cmd="scale",to=1.0); key(0x41,ctrl=True); key(8)
    key(0x49,ctrl=True,shift=True); time.sleep(.2); check("Ctrl+Shift+I closes it",not box()["shown"])
    r=s(cmd="new_tab",profile="PowerShell",cwd=str(W/"notes")); time.sleep(1.5); key(0x49,ctrl=True,shift=True); time.sleep(.3); check("in a shell too",box()["shown"]); mv(700,200); gt.shot("r7_shell")
    s(cmd="type",text="echo from-$(40+2)"); click(box()["send"]); check("and Send runs the line",wait(lambda:"from-42" in screen(r["index"]),8),screen(r["index"])[-200:])
finally: gt.stop()
print(ok,"ok,",len(bad),"failed",bad)
