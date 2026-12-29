"""Writes THIRD-PARTY-LICENSES.md: the licences of everything that ends up inside grace.exe.

It asks `cargo metadata` which crates the program uses, leaves out the ones that only run while
building (build scripts, tests, macros), and copies their licence files from cargo's own folder.
The Rust standard library is in the exe too: its notices come from the installed Rust.

It needs no internet and changes only that one file. It stops with an error when a crate has a
licence it does not know, so a new one is never missed.

Run:  python docs/make_licenses.py            (after every change of Cargo.lock)
      python docs/make_licenses.py --check    (only says if the file is up to date)
"""

import html
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "THIRD-PARTY-LICENSES.md"
TARGET = "x86_64-pc-windows-msvc"
# Most crates let you choose. The first one of these that a crate offers is the one Grace uses.
KNOWN = ["MIT", "Apache-2.0"]

MICROSOFT = """\
Microsoft's C runtime is inside `grace.exe` too (`crt-static` in `.cargo/config.toml`). It comes with the
Visual C++ build tools and is not open source. See Microsoft's
[licence terms](https://visualstudio.microsoft.com/license-terms/) and its
[redistribution page](https://learn.microsoft.com/visualstudio/releases/2022/redistribution).
"""

# Not a crate: two finished files (vendor/conpty/README.md).
CONSOLE = "Microsoft's console host (conpty.dll, OpenConsole.exe)"

NOT_INSIDE = """\
## Not inside Grace

Grace downloads or starts these. They are not part of `grace.exe`, and each has its own licence.

| What | When | Licence |
|---|---|---|
| [whisper.cpp](https://github.com/ggml-org/whisper.cpp), build b5454: the speech engine | downloaded for the mic | [MIT](https://github.com/ggml-org/whisper.cpp/blob/master/LICENSE). The zip also holds `SDL2.dll` ([zlib](https://www.libsdl.org/license.php)), which Grace does not use |
| [Whisper speech models](https://huggingface.co/ggerganov/whisper.cpp) `base.en` and `small.en`, by OpenAI, in the format of whisper.cpp | downloaded for the mic | [MIT](https://github.com/openai/whisper/blob/main/LICENSE) |
| [Silero VAD](https://huggingface.co/ggml-org/whisper-vad) v5.1.2, which finds the parts with speech | downloaded for the mic | [MIT](https://github.com/snakers4/silero-vad/blob/master/LICENSE) |
| Microsoft dev tunnels (`devtunnel.exe`) | only when you share a dev server. You install it yourself, with winget | [Microsoft's own terms](https://aka.ms/devtunnels/tos). Not open source |
| Claude Code (`claude`) | in every Claude tab. You install it yourself | [Anthropic's terms](https://code.claude.com/docs/en/legal-and-compliance). Not open source |

Grace also starts programs that are already on your PC: git, your shells, your browser, your
editor, Google Chrome, and Windows' own `curl` and `tar`.
"""


def run(*cmd):
    return subprocess.run(cmd, cwd=ROOT, check=True, capture_output=True, encoding="utf-8").stdout


def crates():
    """The packages that are linked into the exe."""
    # --locked: never changes Cargo.lock.
    meta = json.loads(run("cargo", "metadata", "--offline", "--locked", "--format-version", "1", "--filter-platform", TARGET))
    packages = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    root = meta["resolve"]["root"]
    seen, todo = set(), [root]
    while todo:
        at = todo.pop()
        # A macro crate runs in the compiler. It and what it needs are not in the exe.
        macro = any("proc-macro" in t["kind"] for t in packages[at]["targets"])
        if at in seen or macro:
            continue
        seen.add(at)
        # kind None = a normal dependency (the others are "build" and "dev").
        todo += [d["pkg"] for d in nodes[at]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
    seen.remove(root)
    return sorted((packages[i] for i in seen), key=lambda p: (p["name"], p["version"]))


def choose(name, expression):
    """The licence Grace uses, from "MIT OR Apache-2.0"."""
    offered = re.split(r"\s+OR\s+|/", expression or "")
    for licence in KNOWN:
        if licence in offered:
            return licence
    raise SystemExit(f"{name}: look at its licence first: {expression!r}")


def licence_text(p, licence):
    folder = Path(p["manifest_path"]).parent
    files = {f.name.upper(): f for f in folder.iterdir() if f.is_file()}
    for start in [f"LICENSE-{licence}", f"LICENSE-{licence.split('-')[0]}", "LICENSE", "COPYING"]:
        for name, f in sorted(files.items()):
            # A plain LICENSE file only counts when there is nothing to choose.
            if name.split(".")[0] == start.upper().split(".")[0] and ("-" in start or p["license"] == licence):
                return f.read_text(encoding="utf-8")
    # Some small crates have it only at the top of their code.
    top = re.match(r"\s*/\*(.*?)\*/", (folder / "src" / "lib.rs").read_text(encoding="utf-8"), re.S)
    if top and "Permission is hereby granted" in top[1]:
        return re.sub(r"(?m)^ \* ?", "", top[1])
    raise SystemExit(f"{p['name']}: no licence file found")


def extra_notices(p):
    """Notices that must go along with the licence."""
    folder = Path(p["manifest_path"]).parent
    return [f.read_text(encoding="utf-8") for f in sorted(folder.iterdir()) if re.search(r"^NOTICE|THIRD-PARTY", f.name.upper())]


def rust_library():
    """The parts of the Rust standard library: (name, version, licence, text)."""
    root = Path(run("rustc", "--print", "sysroot").strip())
    docs = root / "share" / "doc" / "rust"
    version = run("rustc", "--version").split()[1]
    mit = (docs / "licenses" / "MIT.txt").read_text(encoding="utf-8")
    holder = "The Rust Project Developers (see https://thanks.rust-lang.org)"
    out = [("Rust standard library", version, "MIT", mit.replace("<year> <copyright holders>", holder))]
    page = (docs / "COPYRIGHT-library.html").read_text(encoding="utf-8")
    # What the library is made of on this kind of PC: the files it is linked from.
    names = {f.name[3:].rsplit("-", 1)[0] for f in (root / "lib" / "rustlib" / TARGET / "lib").glob("lib*.rlib")}
    names -= {"getopts", "test", "proc_macro", "profiler_builtins", "rustc_literal_escaper"}  # not in a normal program
    for part in re.split(r"<h3>", page.split('id="out-of-tree-dependencies"')[1])[1:]:
        name, number = re.match(r"\W*([\w-]+?)-(\d[^<]*)</h3>", part).groups()
        if name.replace("-", "_") not in names:
            continue
        texts = {k: html.unescape(v) for k, v in re.findall(r"<summary><code>(.*?)</code></summary>\s*<pre>(.*?)</pre>", part, re.S)}
        licence = choose(name, html.unescape(re.search(r"<b>License:</b>\s*(.*?)</p>", part)[1]))
        text = next(v for k, v in sorted(texts.items()) if licence.split("-")[0].lower() in k.lower())
        out.append((name, number, licence, text))
    return out, (docs / "licenses" / "Unicode-3.0.txt").read_text(encoding="utf-8")


def words(text):
    return re.sub(r"\W+", " ", text).strip().lower()


def split_mit(text):
    """An MIT licence: (its copyright lines, the rest). The rest is the same for nearly all."""
    at = text.index("Permission is hereby granted")
    head = [line.strip() for line in text[:at].splitlines()]
    return [line for line in head if "copyright" in line.lower()], text[at:]


def tidy(text):
    lines = [line.rstrip() for line in text.expandtabs(4).strip("\r\n").splitlines()]
    margin = min((len(line) - len(line.lstrip()) for line in lines if line), default=0)
    return "\n".join(line[margin:] for line in lines).strip("\n")


def make():
    entries, notices = [], []
    for p in crates():
        licence = choose(p["name"], p["license"])
        entries.append((p["name"], p["version"], licence, licence_text(p, licence)))
        notices += [(p["name"], n) for n in extra_notices(p)]
    library, unicode_text = rust_library()
    version = re.search(r'VERSION: &str = "([\d.]+)"', (ROOT / "src" / "console.rs").read_text(encoding="utf-8"))[1]
    console = [(CONSOLE, version, "MIT", (ROOT / "vendor" / "conpty" / "LICENSE").read_text(encoding="utf-8"))]

    out = [
        "# Licences of other people's work",
        "",
        "Grace itself has the [MIT licence](LICENSE). It is built with the open source parts below.",
        "",
        "This file is made by `docs/make_licenses.py`. Do not change it by hand.",
        "",
        "## Inside grace.exe",
        "",
        "Many of these offer a choice of licences. The table shows the one Grace uses.",
        "",
        "| Part | Version | Licence |",
        "|---|---|---|",
    ]
    out += [f"| [{n}](https://crates.io/crates/{n}/{v}) | {v} | {l} |" for n, v, l, _ in entries]
    out += [f"| [{n}](https://github.com/microsoft/terminal) | {v} | {l} |" for n, v, l, _ in console]
    out += ["", f"And the Rust standard library, which is part of every Rust program (its notices as of Rust {library[0][1]}):", ""]
    out += ["| Part | Version | Licence |", "|---|---|---|"]
    out += [f"| {n} | {v} | {l} |" for n, v, l, _ in library]
    out += ["| Unicode data in the standard library | | Unicode-3.0 |", "", MICROSOFT, NOT_INSIDE]

    # The same text is shown once, with the names of all parts that use it.
    mit, texts = {}, {}
    for name, version, licence, text in entries + console + library:
        if licence == "MIT":
            who, body = split_mit(text)
            mit.setdefault(words(body), (body, []))[1].append((f"{name} {version}", who))
        else:
            texts.setdefault((licence, words(text)), (text, []))[1].append(f"{name} {version}")
    out += ["## MIT licence", ""]
    for i, (body, users) in enumerate(sorted(mit.values(), key=lambda m: -len(m[1]))):
        out += ["These parts use this text:" if i == 0 else "The words differ a little in:", ""]
        out += [f"- {name}" + (": " + "; ".join(who) if who else "") for name, who in users]
        out += ["", "```text", tidy(body), "```", ""]
    for (licence, _), (text, users) in sorted(texts.items()):
        out += [f"## {licence}", "", "Used by " + ", ".join(users) + ".", "", "```text", tidy(text), "```", ""]
    out += ["## Unicode-3.0", "", "Used by the Unicode data in the Rust standard library.", "", "```text", tidy(unicode_text), "```", ""]
    if notices:
        out += ["## More notices", ""]
        for name, text in notices:
            out += [f"From {name}:", "", "```text", tidy(text), "```", ""]
    return "\n".join(out).rstrip() + "\n"


if __name__ == "__main__":
    text = make()
    if "--check" in sys.argv:
        same = OUT.exists() and OUT.read_text(encoding="utf-8") == text
        print("up to date" if same else "THIRD-PARTY-LICENSES.md is old: run python docs/make_licenses.py")
        sys.exit(not same)
    OUT.write_text(text, encoding="utf-8", newline="\n")
    print(f"wrote {OUT.name}: {len(text) // 1024} KB")
