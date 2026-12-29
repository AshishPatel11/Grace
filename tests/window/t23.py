"""Updates: the row in the sidebar, the dot when it is closed, the card, GitHub's answer and a played
Store. Nothing asks the internet: GRACE_UPDATE stands in for it."""
import json, os, sys, time
import gt
from t4_help import chat, fresh_start
s = gt.send; ok = 0; bad = []
def check(name, cond, extra=""):
    global ok
    if cond: ok += 1; print("ok  ", name)
    else: bad.append(name); print("FAIL", name, extra)
def wait(f, secs=5):
    end = time.time() + secs
    while time.time() < end:
        if r := f(): return r
        time.sleep(.04)
    return f()
U = lambda: s(cmd="update")
key = lambda vk, **m: s(cmd="key", vk=vk, **m)
mid = lambda r: dict(x=r[0] + r[2] / 2, y=r[1] + r[3] / 2)
def btn(name): return wait(lambda: (U()["card"] or {}).get("buttons", {}).get(name))
def press(name): s(cmd="click", **mid(btn(name)))
def menu(): return s(cmd="menu_pick", menu="new", label="Update to Grace")
ANSWER = gt.ROOT / "answer.json"; CFG = gt.ROOT / "appdata" / "Grace-dev" / "config.toml"; KEPT = CFG.parent / "update.json"
def answer(tag, *lines): ANSWER.write_text(json.dumps({"tag_name": tag, "body": "What is new:\r\n\r\n" + "\r\n".join("- " + l for l in lines)}), encoding="utf-8")
def begin(what, w=1180, h=760):
    if gt.hwnd(): gt.stop()
    os.environ["GRACE_UPDATE"] = str(what); fresh_start(w, h)
ESC, ENTER, TAB, B = 27, 13, 9, 0x42
gt.ROOT.mkdir(parents=True, exist_ok=True)

# ---- nothing new, no answer
KEPT.unlink(missing_ok=True); answer("v" + "0.0.1", "old"); begin(ANSWER); w = gt.ROOT / "work"
check("an older one: no row", wait(lambda: U()["asked"]) and U()["new"] is None and U()["row"][2] == 0, U()); check("and not in the menu", not any("Update to" in i for i in menu()["items"]))
mine = U()["mine"]
ANSWER.write_text("<html>busy</html>"); begin(ANSWER); check("a broken answer: quiet", wait(lambda: U()["asked"]) and U()["new"] is None and not s(cmd="find_file").get("toast"), U())

# ---- a new one on GitHub
answer("v9.8.7", "**Fast:** opens in half the time", "A [guide](https://example.com/x) for `grace`", "A long line that needs more room than one line of this card has, so it goes on in the next one"); begin(ANSWER)
one = chat(w / "notes", "Release notes", "busy"); chat(w / "storefront", "Cart totals are wrong"); s(cmd="focus", tab=one)
u = wait(lambda: (x := U())["row"][2] and x); check("the row says it", u and u["new"] == "9.8.7" and u["says"] == "Update ready", u); check("plain words", u["lines"][:2] == ["Fast: opens in half the time", "A guide for grace"], u["lines"])
side = s(cmd="side"); check("the projects end above it", all(r["rect"][1] + r["rect"][3] <= u["row"][1] + 1 for r in side["rows"] if "rect" in r), side["rows"][-1])
check("no card by itself", u["card"] is None); time.sleep(.4); gt.shot("u1_row")
s(cmd="click", **mid(u["row"])); c = btn("Main") and U()["card"]; check("a click opens the card", c and set(c["buttons"]) == {"Main", "Later"}, c); time.sleep(.4); gt.shot("u2_card")
check("inside the window", c["rect"][0] > 0 and c["rect"][1] > 0 and c["rect"][1] + c["rect"][3] < 760, c)
s(cmd="mouse", do="wheel", x=700, y=300, delta=120); key(ESC); check("Esc closes it, the row stays", U()["card"] is None and U()["row"][2] > 0)
s(cmd="click", **mid(u["row"])); press("Later"); check("Later too", U()["card"] is None and not U()["did"])
s(cmd="click", **mid(u["row"])); btn("Main"); s(cmd="click", x=900, y=600); check("a click beside it too", U()["card"] is None)
s(cmd="click", **mid(u["row"])); btn("Main"); key(TAB); check("Tab picks Later first", U()["card"]["picked"] == "Later", U()["card"]); key(TAB); key(ENTER); check("Download opens the page of the releases", U()["did"] == ["https://github.com/AshishPatel11/Grace/releases/latest"] and U()["card"] is None, U())
s(cmd="click", **mid(u["row"])); btn("Main"); s(cmd="type", text="x"); check("typing goes on in the chat", True)
key(ESC); key(B, ctrl=True, shift=True); time.sleep(.5); check("sidebar closed: no row", U()["row"][2] == 0); gt.shot("u3_dot")
m = menu(); check("the menu has it", m["picked"] and any("Update to Grace 9.8.7" in i for i in m["items"]), m); check("the card is under the title bar", btn("Main") and U()["card"]["rect"][0] < 20, U()["card"]); time.sleep(.4); gt.shot("u4_no_sidebar"); key(ESC); key(B, ctrl=True, shift=True)
gt.size(1180, 330); time.sleep(.3); check("a low window: the projects come first", U()["row"][2] == 0, U()["row"]); gt.size(600, 420); time.sleep(.3); menu(); c = btn("Main") and U()["card"]; check("a small window: the card fits", c["rect"][0] >= 0 and c["rect"][0] + c["rect"][2] <= 600 and c["rect"][1] + c["rect"][3] <= 420, c); time.sleep(.3); gt.shot("u5_small"); key(ESC); gt.size(1180, 760)
t = CFG.read_text(encoding="utf-8"); CFG.write_text("check_updates = false\n" + t, encoding="utf-8"); s(cmd="menu_pick", menu="new", id=105); check("switched off in the settings: gone", wait(lambda: U()["new"] is None and U()["row"][2] == 0), U()); CFG.write_text(t, encoding="utf-8")

# ---- the same version, never asked with the setting off
gt.stop(); CFG.write_text("check_updates = false\n" + t, encoding="utf-8"); begin(ANSWER); time.sleep(2.5); check("off from the start: nobody is asked", not U()["asked"] and U()["new"] is None, U()); gt.stop(); CFG.write_text(t, encoding="utf-8")

# ---- the Store
begin("store:9.8.7"); one = chat(w / "notes", "Release notes", "busy"); s(cmd="focus", tab=one); u = wait(lambda: (x := U())["row"][2] and x); s(cmd="click", **mid(u["row"])); c = btn("Main") and U()["card"]
check("the Store does not say what is new: a button does", set(c["buttons"]) == {"Main", "Later", "News"}, c); time.sleep(.4); gt.shot("u6_store")
press("Main"); check("it loads", wait(lambda: U()["step"].startswith("Loads"), 1), U()); check("and shows how far", wait(lambda: U()["step"] == "Loads(30)") and "Main" not in U()["card"]["buttons"], U()); gt.shot("u7_loads"); check("then it waits for the end of Grace", wait(lambda: U()["step"] == "Waits") and U()["says"] == "Close Grace to finish", U()); btn("Main"); time.sleep(.3); gt.shot("u8_waits")
check("a chat still works", wait(lambda: any(t["status"] == "busy" for t in s(cmd="list")["tabs"]), 8)); press("Main"); q = wait(gt.asked); check("Close Grace asks when a chat works", q and "Close Grace" in q["title"], q); gt.answer_box(False); check("and stays", gt.hwnd() and U()["step"] == "Waits")
begin("storefail:9.8.7"); u = wait(lambda: (x := U())["row"][2] and x); s(cmd="click", **mid(u["row"])); press("Main"); check("the Store fails: it says so", wait(lambda: U()["step"] == "Failed") and U()["says"] == "The update stopped", U()); time.sleep(.3); gt.shot("u9_failed"); press("Main"); check("and opens Grace's page there", U()["did"] == ["ms-windows-store://pdp/?ProductId=9NCCGH7N733S"], U())
check("a test never keeps an answer", not KEPT.exists())
print(f"{ok} ok, {len(bad)} failed", bad); gt.stop(); sys.exit(bool(bad))
