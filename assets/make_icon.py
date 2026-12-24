"""Draws the Grace logo and makes every file that uses it.

    assets/grace.ico               the icon inside grace.exe (see build.rs)
    assets/logo/grace.svg          the logo, standing still
    assets/logo/grace-intro.svg    draws itself once, then only the cursor blinks
    assets/logo/grace-loop.svg     the ring turns without an end
    assets/logo/grace-512.png, grace-intro.webp, grace-loop.webp   the same for places without SVG

The logo is the ring that turns while a chat works, with a prompt in the middle. It uses the
colours of the app: graphite, project blue and teal, and copper for the cursor. There are no blur
filters in it, so that a browser can play the animations cheaply.

Sizes up to 40 pixels are drawn on their own (not shrunk), so that they stay sharp.

Run:  python assets/make_icon.py     (needs Pillow and Microsoft Edge, which draws the SVG)
"""

import io
import math
import os
import subprocess
import tempfile
import time
from pathlib import Path

from PIL import Image

HERE = Path(__file__).resolve().parent
OUT = HERE / "logo"
SIZES = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256]

C = 256  # the middle of the 512 x 512 picture
R, W = 164, 42  # the ring: radius and line width
SPAN = 166  # how long a tail is, in degrees
AHEAD = 24  # how far the light reaches in front of a head
TRACK = "#2B303A"
#        where the head is, the light it throws, the head, and the tail from its end to its head
TAILS = [
    (300, "#8FB4E6", "#CFE2FF", [(0, TRACK), (0.3, "#3A4F70"), (0.7, "#5F8CCB"), (1, "#A6C8F5")]),
    (120, "#62C2B9", "#C6F4EC", [(0, TRACK), (0.3, "#225854"), (0.7, "#2FA39B"), (1, "#85DDD2")]),
]
TURN = 4.0  # seconds for one turn of the loop
INTRO = 3.6  # seconds of the intro that go into the WebP


def at(deg, r):
    a = math.radians(deg)
    return C + r * math.cos(a), C + r * math.sin(a)


def arc(r, a0, a1):
    (x0, y0), (x1, y1) = at(a0, r), at(a1, r)
    big, way = int(abs(a1 - a0) > 180), int(a1 > a0)
    return f"M{x0:.2f} {y0:.2f}A{r} {r} 0 {big} {way} {x1:.2f} {y1:.2f}"


def ramp(stops, t):
    for (t0, c0), (t1, c1) in zip(stops, stops[1:]):
        if t <= t1:
            k = (t - t0) / (t1 - t0)
            pairs = ((int(c0[i : i + 2], 16), int(c1[i : i + 2], 16)) for i in (1, 3, 5))
            return "#%02X%02X%02X" % tuple(round(a + (b - a) * k) for a, b in pairs)
    return stops[-1][1]


def squircle():
    pts = []
    for i in range(120):
        a, b = math.cos(math.tau * i / 120), math.sin(math.tau * i / 120)
        pts.append(f"{C + C * math.copysign(abs(a) ** 0.4, a):.1f} {C + C * math.copysign(abs(b) ** 0.4, b):.1f}")
    return "M" + "L".join(pts) + "Z"


def linear(name, x1, y1, x2, y2, *stops):
    s = "".join(f'<stop offset="{o}" stop-color="{c}" stop-opacity="{a}"/>' for o, c, a in stops)
    return f'<linearGradient id="{name}" gradientUnits="userSpaceOnUse" x1="{x1:.0f}" y1="{y1:.0f}" x2="{x2:.0f}" y2="{y2:.0f}">{s}</linearGradient>'


def radial(name, x, y, r, *stops):
    s = "".join(f'<stop offset="{o}" stop-color="{c}" stop-opacity="{a}"/>' for o, c, a in stops)
    return f'<radialGradient id="{name}" gradientUnits="userSpaceOnUse" cx="{x:.0f}" cy="{y:.0f}" r="{r}">{s}</radialGradient>'


def stroke(d, colour, width, alpha=1.0, cap="butt"):
    return f'<path d="{d}" fill="none" stroke="{colour}" stroke-opacity="{alpha}" stroke-width="{width}" stroke-linecap="{cap}" stroke-linejoin="round"/>'


def tile(inner):
    shape = squircle()
    defs = (
        linear("tile", 0, 0, 180, 512, (0, "#323843", 1), (0.5, "#1E222A", 1), (1, "#121419", 1))
        + linear("edge", 0, 0, 0, 512, (0, "#fff", 0.52), (0.4, "#fff", 0.09), (1, "#fff", 0.05))
        + f'<clipPath id="clip"><path d="{shape}"/></clipPath>'
    )
    return (
        f'<defs>{defs}</defs><g class="tile"><path d="{shape}" fill="url(#tile)"/><g clip-path="url(#clip)">{inner}'
        f'<path d="{shape}" fill="none" stroke="url(#edge)" stroke-width="7"/></g></g>'
    )


def logo(grow=False):
    """The logo from 48 pixels up. `grow` adds the masks that let the tails draw themselves."""
    defs, light, tails, heads, shine = "", "", "", "", ""
    for n, (head, glow, tip, stops) in enumerate(TAILS):
        x, y = at(head, R)
        dx, dy = at(head, 116)
        start = head - SPAN
        defs += radial(f"far{n}", x, y, 250, (0, glow, 0.26), (1, glow, 0))
        defs += radial(f"near{n}", dx, dy, 145, (0, glow, 0.26), (1, glow, 0))
        defs += radial(f"halo{n}", x, y, 58, (0, tip, 0.42), (0.45, glow, 0.2), (1, glow, 0))
        light += f'<circle cx="{C}" cy="{C}" r="380" fill="url(#far{n})"/>'
        shine += f'<circle cx="{C}" cy="{C}" r="116" fill="url(#near{n})"/>'
        t = "".join(  # a soft light around the last third: wide and faint lines on top of each other
            stroke(arc(R, head - SPAN * part, head), stops[-2][1], W + wide, 0.055, "round")
            for part, wide in ((0.42, 8), (0.37, 18), (0.32, 30), (0.27, 42), (0.21, 56), (0.15, 70))
        )
        steps = 84
        for j in range(steps):
            a = start + SPAN * j / steps
            t += stroke(arc(R, a, min(head, a + SPAN / steps + 0.9)), ramp(stops, (j + 0.5) / steps), W)
        (xa, ya) = at(start + SPAN * 0.35, R)
        defs += linear(f"rim{n}", xa, ya, x, y, (0, "#fff", 0), (1, "#fff", 0.55))
        t += stroke(arc(R + W / 2 - 4, start + SPAN * 0.35, head), f"url(#rim{n})", 3)
        if grow:
            # Many lines that start a little after each other: so the end of the tail is soft.
            lines = "".join(
                f'<path class="grow" style="--late:{late * 0.02:.2f}s" pathLength="100" d="{arc(R, head + AHEAD, start)}" fill="none" stroke="#fff"'
                f' stroke-opacity="{1 if late == 17 else 0.15}" stroke-width="{W + 80}" stroke-dasharray="100 200"/>'
                for late in range(18)
            )
            defs += f'<mask id="grow{n}" maskUnits="userSpaceOnUse" x="0" y="0" width="512" height="512">{lines}</mask>'
            t = f'<g mask="url(#grow{n})">{t}</g>'
        tails += t
        heads += f'<circle cx="{x:.1f}" cy="{y:.1f}" r="58" fill="url(#halo{n})"/>'
        heads += "".join(f'<circle cx="{x:.1f}" cy="{y:.1f}" r="{W / 2 + q}" fill="#05070A" fill-opacity=".09"/>' for q in (2, 4, 6))
        heads += f'<circle cx="{x:.1f}" cy="{y:.1f}" r="{W / 2}" fill="{stops[-1][1]}"/><circle cx="{x:.1f}" cy="{y:.1f}" r="9" fill="#fff"/>'
    defs += (
        linear("disc", 190, 150, 320, 362, (0, "#232832", 1), (1, "#0F1115", 1))
        + linear("discedge", 0, 140, 0, 372, (0, "#fff", 0.34), (0.5, "#fff", 0.1), (1, "#fff", 0.16))
        + linear("sign", 200, 190, 300, 320, (0, "#fff", 1), (1, "#D9E4F5", 1))
        + linear("cursor", 262, 0, 334, 0, (0, "#F0C299", 1), (1, "#D08F5E", 1))
        + radial("under", C, 262, 132, (0, "#05070A", 0.6), (0.84, "#05070A", 0.6), (1, "#05070A", 0))
    )
    sign = "M202 204L250 250L202 296"
    shadow = "".join(f'<g transform="translate(0 {q})">{stroke(sign, "#05070A", 29 + q * 2, 0.12, "round")}</g>' for q in (2, 4, 6))
    glow = "".join(
        f'<rect x="{262 - q}" y="{286 - q}" width="{72 + 2 * q}" height="{23 + 2 * q}" rx="{11.5 + q}" fill="#E9B285" fill-opacity=".07"/>'
        for q in (2, 5, 8, 12, 16)
    )
    return f"<defs>{defs}</defs>" + tile(
        f'<g class="ring">{light}</g>'
        f'<g class="plate"><circle cx="{C}" cy="{C}" r="{R}" fill="none" stroke="{TRACK}" stroke-width="{W}"/>'
        f'<circle cx="{C}" cy="{C}" r="{R + W / 2}" fill="none" stroke="#fff" stroke-opacity=".07" stroke-width="2.5"/>'
        f'<circle cx="{C}" cy="{C}" r="{R - W / 2}" fill="none" stroke="#000" stroke-opacity=".28" stroke-width="2.5"/></g>'
        f'<g class="ring">{tails}<g class="heads">{heads}</g></g>'
        f'<g class="plate"><circle cx="{C}" cy="262" r="132" fill="url(#under)"/><circle cx="{C}" cy="{C}" r="116" fill="url(#disc)"/>'
        f'<g class="ring">{shine}</g><circle cx="{C}" cy="{C}" r="114.5" fill="none" stroke="url(#discedge)" stroke-width="3"/></g>'
        f'<g class="sign">{shadow}{stroke(sign, "url(#sign)", 29, 1, "round")}</g>'
        f'<g class="cursor"><g class="blink">{glow}<rect x="262" y="286" width="72" height="23" rx="11.5" fill="url(#cursor)"/></g></g>'
    )


def small(n):
    """Up to 40 pixels: only the ring and a big prompt. The numbers are real pixels."""
    k = 512 / n
    ring, line, sign, width, bar = {
        16: (5.95, 1.9, "M5.5 5.6L7.9 8L5.5 10.4", 1.7, (9, 9, 3, 2)),
        20: (7.5, 2.2, "M7 7L10 10L7 13", 2.0, (11, 12, 4, 2)),
        24: (9.1, 2.5, "M8.2 8.4L11.8 12L8.2 15.6", 2.4, (13, 14, 4, 2)),
        32: (11.6, 3.0, "M11 11.2L15.6 15.8L11 20.4", 2.8, (17, 18, 5, 2)),
        40: (14.0, 3.7, "M14 14.2L19.5 19.7L14 25.2", 3.3, (21, 22, 7, 3)),
    }[n]
    r, w = ring * k, line * k
    o = stroke(arc(r, 0, 180), TRACK, w) + stroke(arc(r, 180, 360), TRACK, w)
    for head, _, _, stops in TAILS:
        for j in range(60):
            a = head - 150 + 2.5 * j
            o += stroke(arc(r, a, min(head, a + 3.4)), ramp(stops, 0.2 + 0.8 * (j + 0.5) / 60), w)
        o += stroke(arc(r, head - 4, head), stops[-1][1], w, 1, "round")
    x, y, wide, high = bar
    o += f'<g transform="scale({k})">{stroke(sign, "#fff", width, 1, "round")}<rect x="{x}" y="{y}" width="{wide}" height="{high}" rx="{high / 2.6:.2f}" fill="#F0BE92"/></g>'
    return tile(o)


# Every delay goes through --t and every state through --p, so that `frames` below can stop the
# same animation at any moment and take its picture. In a browser both are not set: it just plays.
BASE = """.ring,.plate,.sign,.cursor,.blink,.tile,.grow,.heads{animation-play-state:var(--p,running)}
.ring{transform-origin:256px 256px}
@keyframes blink{0%,46%{opacity:1}58%,88%{opacity:.12}100%{opacity:1}}
@media(prefers-reduced-motion:reduce){*{animation:none!important}}
"""
LOOP_CSS = (
    BASE
    + f""".ring{{animation:turn {TURN}s linear calc(0s - var(--t,0s)) infinite var(--p,running)}}
.blink{{animation:blink {TURN / 4}s ease-in-out calc(0s - var(--t,0s)) infinite var(--p,running)}}
@keyframes turn{{to{{transform:rotate(360deg)}}}}"""
)
INTRO_CSS = (
    BASE
    + f""".tile{{animation:show .32s ease-out calc(0s - var(--t,0s)) both var(--p,running)}}
.plate{{animation:show .4s ease-out calc(.12s - var(--t,0s)) both var(--p,running)}}
.heads{{animation:show .24s ease-out calc(.3s - var(--t,0s)) both var(--p,running)}}
.ring{{animation:arrive 1.25s cubic-bezier(.3,.05,.15,1) calc(.3s - var(--t,0s)) both var(--p,running)}}
.grow{{animation:grow 1.25s cubic-bezier(.3,.05,.15,1) calc(.3s + var(--late,0s) - var(--t,0s)) both var(--p,running)}}
.sign{{animation:glide .32s cubic-bezier(.2,.7,.2,1) calc(1.05s - var(--t,0s)) both var(--p,running)}}
.cursor{{animation:show .24s ease-out calc(1.32s - var(--t,0s)) both var(--p,running)}}
.blink{{animation:blink 1.1s ease-in-out calc(1.6s - var(--t,0s)) infinite var(--p,running)}}
@keyframes show{{from{{opacity:0}}}}
@keyframes arrive{{from{{transform:rotate(-{SPAN}deg)}}}}
@keyframes grow{{from{{stroke-dashoffset:{100 * SPAN / (SPAN + AHEAD):.2f}}}}}
@keyframes glide{{from{{opacity:0;transform:translateX(-18px)}}}}"""
)


def svg(body, css="", px=512, style=""):
    look = f"<style>{css}</style>" if css else ""
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" width="{px}" height="{px}"'
        f'{f""" style="{style}" """ if style else ""} role="img" aria-label="Grace">{look}{body}</svg>'
    )


def own_names(body, n):
    """Many copies on one page need different names for their gradients and masks."""
    return body.replace('id="', f'id="n{n}').replace("url(#", f"url(#n{n}")


def photograph(cells, wide, high):
    """Draws (x, y, svg) cells on one see-through page and returns the picture."""
    edge = next(
        p
        for p in (Path(os.environ.get(v, "")) / "Microsoft/Edge/Application/msedge.exe" for v in ("ProgramFiles(x86)", "ProgramFiles"))
        if p.is_file()
    )
    body = "".join(f'<div style="position:absolute;left:{x}px;top:{y}px;line-height:0">{s}</div>' for x, y, s in cells)
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as tmp:
        page, shot = Path(tmp, "page.html"), Path(tmp, "shot.png")
        page.write_text(f'<!doctype html><meta charset="utf-8"><body style="margin:0;background:transparent">{body}', encoding="utf-8")
        subprocess.run(
            [edge, "--headless=new", "--disable-gpu", "--no-first-run", f"--user-data-dir={Path(tmp, 'profile')}", "--hide-scrollbars",
             "--force-device-scale-factor=1", "--default-background-color=00000000", f"--window-size={wide},{high}",
             "--virtual-time-budget=1000", f"--screenshot={shot}", page.as_uri()],
            check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=120,
        )  # fmt: skip
        for _ in range(120):  # Edge can come back before the file is there
            try:
                return Image.open(shot).convert("RGBA").copy()
            except (OSError, SyntaxError):
                time.sleep(0.25)
    raise SystemExit("Edge made no picture")


def frames(body, css, seconds, fps, px):
    count, across = round(seconds * fps), 10
    rows = -(-count // across)
    cells = [
        (n % across * px, n // across * px, svg(own_names(body, n), css if n == 0 else "", px, f"--t:{n / fps:.4f}s;--p:paused"))
        for n in range(count)
    ]
    sheet = photograph(cells, across * px, rows * px)
    return [sheet.crop((x, y, x + px, y + px)) for x, y, _ in cells]


def save_webp(name, pics, fps, loop):
    # The last picture of the intro stays: loop=1 plays it once.
    pics[0].save(OUT / name, save_all=True, append_images=pics[1:], duration=round(1000 / fps), loop=loop, quality=80, method=3)


def main():
    OUT.mkdir(exist_ok=True)
    still, growing = logo(), logo(grow=True)
    (OUT / "grace.svg").write_text(svg(still), encoding="utf-8")
    (OUT / "grace-loop.svg").write_text(svg(still, LOOP_CSS), encoding="utf-8")
    (OUT / "grace-intro.svg").write_text(svg(growing, INTRO_CSS), encoding="utf-8")

    x, cells, wanted = 0, [], [*SIZES, 512]
    for n in wanted:
        cells.append((x, 0, svg(own_names(small(n) if n <= 40 else still, n), px=n)))
        x += n + 8
    sheet = photograph(cells, x, 512)
    pics = [sheet.crop((left, 0, left + n, n)) for (left, _, _), n in zip(cells, wanted)]
    pics[-1].save(OUT / "grace-512.png", optimize=True)
    save_webp("grace-loop.webp", frames(still, LOOP_CSS, TURN, 25, 240), 25, 0)
    save_webp("grace-intro.webp", frames(growing, INTRO_CSS, INTRO, 25, 240), 25, 1)
    icon, ico = pics[:-1], io.BytesIO()
    icon[-1].save(ico, format="ICO", sizes=[(n, n) for n in SIZES], append_images=icon[:-1])
    try:
        (HERE / "grace.ico").write_bytes(ico.getvalue())
    except PermissionError:
        (OUT / "grace.ico").write_bytes(ico.getvalue())
        print("assets/grace.ico is open in another program. The new icon is in assets/logo/grace.ico: move it when the file is free.")
    for f in [HERE / "grace.ico", *sorted(OUT.iterdir())]:
        print(f"{f.stat().st_size:>8}  {f.relative_to(HERE)}")


if __name__ == "__main__":
    main()
