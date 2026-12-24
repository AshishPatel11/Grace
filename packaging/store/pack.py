"""Makes the package of Grace for the Microsoft Store: target/store/Grace-<version>-x64.msix

    cargo build --release
    python packaging/store/pack.py

It needs Pillow and the Windows SDK (makeappx.exe and makepri.exe). It signs nothing: the Store does
that, after Microsoft looked at the package. The same files also lie loose in target/store/app, to
try them on your own PC (see docs/DEVELOPING.md, "The Microsoft Store").

A version in the Store may not begin with 0, and its last number belongs to the Store. So 0.1.0 is
1.1.0.0 there: the first number is always one higher.
"""
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path
from xml.sax.saxutils import escape

from PIL import Image

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
OUT = REPO / "target" / "store"
APP = OUT / "app"
EXE = Path(os.environ.get("GRACE_EXE") or REPO / "target" / "release" / "grace.exe")


def tool(name):
    """The newest one of the Windows SDK."""
    kits = Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits" / "10" / "bin"
    found = sorted(kits.glob(f"10.*/x64/{name}"), key=lambda p: [int(n) for n in p.parts[-3].split(".")])
    if not found:
        sys.exit(f"{name} is missing. Install the Windows SDK.")
    return found[-1]


def run(*cmd):
    r = subprocess.run([str(c) for c in cmd], capture_output=True, text=True, errors="replace")
    if r.returncode:
        sys.exit(f"{Path(str(cmd[0])).name} failed:\n{r.stdout}\n{r.stderr}")


def version():
    text = (REPO / "Cargo.toml").read_text(encoding="utf-8")
    major, minor, patch = re.search(r'^version = "(\d+)\.(\d+)\.(\d+)"', text, re.M).groups()
    return f"{int(major) + 1}.{minor}.{patch}.0"


def images():
    """The logo in every size Windows asks for. Small ones come from the icon, where each size was
    drawn on its own (assets/make_icon.py)."""
    logo = REPO / "assets" / "logo"
    big = Image.open(logo / "grace-512.png").convert("RGBA")
    ico = Image.open(logo / "grace.ico")
    own = {w for w, _ in ico.info["sizes"]}

    def square(px):
        if px in own:
            ico.size = (px, px)
            return ico.copy().convert("RGBA")
        return big.resize((px, px), Image.LANCZOS)

    def tile(w, h, part):
        """The logo in the middle, with air around it."""
        px = round(h * part)
        pic = Image.new("RGBA", (w, h), (0, 0, 0, 0))
        pic.alpha_composite(square(px), ((w - px) // 2, (h - px) // 2))
        return pic

    to = APP / "Images"
    to.mkdir(parents=True)
    for scale in (100, 125, 150, 200, 400):
        s = lambda n: round(n * scale / 100)
        square(s(50)).save(to / f"StoreLogo.scale-{scale}.png")
        square(s(44)).save(to / f"Square44x44Logo.scale-{scale}.png")
        tile(s(150), s(150), 0.62).save(to / f"Square150x150Logo.scale-{scale}.png")
        tile(s(310), s(150), 0.62).save(to / f"Wide310x150Logo.scale-{scale}.png")
    # Taskbar and Start menu. "unplated": without a coloured square behind it, on dark and light.
    for px in (16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 256):
        for form in ("", "_altform-unplated", "_altform-lightunplated"):
            square(px).save(to / f"Square44x44Logo.targetsize-{px}{form}.png")


def main():
    if not EXE.exists():
        sys.exit(f"{EXE} is missing. Run: cargo build --release")
    # Only this script writes here. A folder that Windows runs Grace from cannot be made new.
    if APP.exists():
        shutil.rmtree(APP)
    APP.mkdir(parents=True)
    shutil.copy2(EXE, APP / "grace.exe")
    shutil.copy2(REPO / "LICENSE", APP / "LICENSE.txt")
    images()

    who = json.loads((HERE / "identity.json").read_text(encoding="utf-8"))
    text = (HERE / "AppxManifest.xml").read_text(encoding="utf-8")
    text = re.sub(r"<!--.*?-->\n?", "", text, flags=re.S)
    for word, value in {**who, "version": version()}.items():
        text = text.replace("{" + word + "}", escape(value, {'"': "&quot;"}))
    if left := re.findall(r"\{\w+\}", text):
        sys.exit(f"Nothing to fill in for {left}")
    (APP / "AppxManifest.xml").write_text(text, encoding="utf-8")

    # The list that tells Windows which picture is for which size.
    makepri, conf = tool("makepri.exe"), OUT / "priconfig.xml"
    run(makepri, "createconfig", "/cf", conf, "/dq", "en-US", "/pv", "10.0.0", "/o")
    # Without this it wants to split the pictures over several packages.
    conf.write_text(re.sub(r"<packaging>.*?</packaging>", "", conf.read_text(encoding="utf-8"), flags=re.S), encoding="utf-8")
    run(makepri, "new", "/pr", APP, "/cf", conf, "/mn", APP / "AppxManifest.xml", "/of", APP / "resources.pri", "/o")

    file = OUT / f"Grace-{version()}-x64.msix"
    run(tool("makeappx.exe"), "pack", "/d", APP, "/p", file, "/o")
    print(f"{file}  ({file.stat().st_size / 1e6:.1f} MB)")
    # Rust writes the paths of the PC that built it into the exe.
    if b":\\Users\\" in EXE.read_bytes().replace(b":\\Users\\runneradmin", b""):
        print("Only for a test: a Windows user name is in this grace.exe. The Store gets the one that GitHub builds (GRACE_EXE).")


if __name__ == "__main__":
    main()
