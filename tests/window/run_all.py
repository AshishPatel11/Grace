"""All window tests: python tests/window/run_all.py [t2 t5 ...]   (build with --release first)

Each group has its own window and folders. At most three run at the same time, because too
much load makes the timing checks fail. Takes about 2 minutes. Needs Python 3 with Pillow.
"""
import os, re, subprocess, sys, threading, time
from concurrent.futures import ThreadPoolExecutor

# t2 and t3 go on with the window that t1 opened. The others start their own.
# t19 and t22 have a clipboard of their own, and it is the same one: one after the other.
# The long ones first. t9 last and alone: it checks that nothing is drawn at rest, and the RAM
# number in the title bar changes while other tests start and stop programs.
GROUPS = {"share": ["t10"], "view": ["t4"], "main": ["t1", "t2", "t3", "t1", "idle"], "accounts": ["t6"], "find": ["t5"], "menu": ["t11"], "save": ["t12"], "status": ["t13", "t14"], "setup": ["t15"], "first": ["t16"], "pictures": ["t17"], "asleep": ["t18"], "clipboard": ["t19", "t22", "t24"], "ask": ["t20"], "size": ["t21"], "update": ["t23"], "scripts": ["t25"], "settings": ["t26"], "welcome": ["t27"], "frames": ["t28"], "links": ["t29"], "chrome": ["t7"], "bar": ["t8"], "side": ["t9"]}
only = set(sys.argv[1:])
sys.stdout.reconfigure(errors="replace")  # a check can print Hindi, and not every console shows that
here = os.path.dirname(os.path.abspath(__file__))
failed, say = [], threading.Lock()

def run(name, script):
    env = dict(os.environ, GT_NAME=name, PYTHONUTF8="1", PYTHONPATH=here)
    p = subprocess.run([sys.executable, *script], env=env, cwd=here, capture_output=True, text=True, encoding="utf-8", errors="replace")
    return p.returncode, p.stdout + p.stderr

def group(name, scripts):
    stop = ["-c", "import gt; gt.stop()"]
    run(name, stop)
    for t in scripts:
        t0 = time.time()
        code, out = run(name, [t + ".py"])
        sums = re.findall(r"(\d+) ok, *(\d+) failed", out)
        good = code == 0 and (t in ("t1", "idle") or bool(sums) and sums[-1][1] == "0")
        with say:
            print(f"{'ok  ' if good else 'FAIL'} {t}  {sums[-1][0] + ' checks' if sums else ''}  {time.time() - t0:.0f} s", flush=True)
            if t == "idle" or not good:
                print("\n".join("     " + l for l in out.splitlines() if t == "idle" or re.search(r"FAIL|rror|does not|already|line \d+, in <module>", l)), flush=True)
        if not good:
            failed.append(t)
    run(name, stop)

import gt  # one time, before the groups start: the stand-ins are shared
gt.stand_in("fake_claude"); gt.stand_in("fake_claude_accounts"); gt.stand_in("fake_devtunnel", "devtunnel")
todo = {n: g for n, g in GROUPS.items() if not only or only & set(g)}
with ThreadPoolExecutor(3) as pool:
    for f in [pool.submit(group, n, g) for n, g in todo.items()]:
        f.result()
print("all passed" if not failed else f"failed: {', '.join(failed)}")
sys.exit(bool(failed))
