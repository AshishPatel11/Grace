/* The moving Grace logo: an intro and a loading animation.
 *
 *   const m = GraceMotion.play(canvas, "intro", { onEnd() {} });    // about 5 seconds, then it rests
 *   const m = GraceMotion.play(canvas, "loading");                  // a loop of 6 seconds without a seam
 *   m.replay(); m.stop();
 *
 * How it works: every picture is a pure function of the time `t` (no state from frame to frame), so
 * the loop closes exactly and each moment can be drawn alone. A 2D canvas draws the sharp things
 * ("scene") and, at half size, everything that shines ("light"). WebGL then makes the glow, the
 * light rays, the bent air of the shock waves and the film grain. Without WebGL2 a simpler glow is
 * used. With "reduce motion" on, one still picture is shown. Off screen, nothing is drawn.
 */
(() => {
  "use strict";
  const { PI, sin, cos, min, max, abs, exp, sqrt, hypot, atan2, floor, round } = Math;
  const TAU = PI * 2, D = PI / 180;

  // ---- the logo: the same numbers as assets/make_icon.py, measured from its middle ----
  const R = 164, W = 42, SPAN = 166, DISC = 116;
  const BG = "#0B0D11", COPPER = "#EDBB90", MONO = '"Cascadia Code","Cascadia Mono",Consolas,ui-monospace,monospace';
  const SANS = '"Segoe UI Variable Display","Segoe UI",system-ui,sans-serif';
  const TAILS = [
    { at: 300, rgb: [143, 180, 230], tip: [207, 226, 255], c: ["58,79,112", "95,140,203", "166,200,245"] },
    { at: 120, rgb: [98, 194, 185], tip: [198, 244, 236], c: ["34,88,84", "47,163,155", "133,221,210"] },
  ];
  const ORBS = [
    { rgb: [230, 160, 192], a: 262, tilt: 0.34, turn: -24, n: 2, u: 0.4 },
    { rgb: [237, 187, 144], a: 296, tilt: 0.26, turn: 38, n: -1, u: 2.6 },
    { rgb: [150, 190, 245], a: 322, tilt: 0.42, turn: 82, n: 1, u: 4.4 },
  ];

  // ---- small helpers ----
  const c01 = (x) => (x < 0 ? 0 : x > 1 ? 1 : x);
  const span01 = (t, a, b) => c01((t - a) / (b - a));
  const mix = (a, b, k) => a + (b - a) * k;
  const soft = (x) => ((x = c01(x)), x * x * (3 - 2 * x));
  const outCubic = (x) => 1 - (1 - c01(x)) ** 3;
  const outQuint = (x) => 1 - (1 - c01(x)) ** 5;
  const inOut = (x) => ((x = c01(x)), x < 0.5 ? 16 * x ** 5 : 1 - (-2 * x + 2) ** 5 / 2);
  const wrap = (x, n) => ((x % n) + n) % n;
  const rgba = (c, a) => `rgba(${c[0]},${c[1]},${c[2]},${a})`;
  const random = (seed) => () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const layer = (w, h, opts) => {
    const c = document.createElement("canvas");
    (c.width = w), (c.height = h);
    return c.getContext("2d", opts);
  };
  const squircle = (() => {
    const p = new Path2D();
    for (let i = 0; i <= 160; i++) {
      const a = cos((TAU * i) / 160), b = sin((TAU * i) / 160);
      p.lineTo(256 * Math.sign(a) * abs(a) ** 0.4, 256 * Math.sign(b) * abs(b) ** 0.4);
    }
    return p.closePath(), p;
  })();
  const sprites = new Map();
  function sprite(rgb) {
    const key = rgb.join();
    if (!sprites.has(key)) {
      const c = layer(128, 128), g = c.createRadialGradient(64, 64, 0, 64, 64, 64);
      for (const [o, a] of [[0, 1], [0.08, 0.86], [0.2, 0.46], [0.42, 0.15], [0.7, 0.035], [1, 0]]) g.addColorStop(o, rgba(rgb, a));
      (c.fillStyle = g), c.fillRect(0, 0, 128, 128), sprites.set(key, c.canvas);
    }
    return sprites.get(key);
  }
  function glow(c, x, y, r, rgb, a) {
    if (a <= 0.003) return;
    c.globalAlpha = min(1, a);
    c.drawImage(sprite(rgb), x - r, y - r, r * 2, r * 2);
    c.globalAlpha = 1;
  }
  const lights = (c, fn) => (c.save(), (c.globalCompositeOperation = "lighter"), fn(), c.restore());

  /** Many short lines, sorted by colour and strength, so that thousands cost only a few draw calls. */
  class Streaks {
    constructor(colours) {
      this.b = colours.map((rgb) => ({ rgb, lv: Array.from({ length: 6 }, () => []) }));
    }
    add(ci, x0, y0, x1, y1, a) {
      if (a > 0.02) this.b[ci].lv[min(5, floor(a * 6))].push(x0, y0, x1, y1);
    }
    draw(c, width, power = 1, from = 0) {
      c.lineCap = "round";
      for (const { rgb, lv } of this.b)
        lv.forEach((p, k) => {
          if (!p.length || k < from) return;
          c.beginPath();
          for (let i = 0; i < p.length; i += 4) c.moveTo(p[i], p[i + 1]), c.lineTo(p[i + 2] + 0.01, p[i + 3]);
          (c.strokeStyle = rgba(rgb, min(1, ((k + 0.7) / 6) * power))), (c.lineWidth = width * (0.6 + k * 0.12)), c.stroke();
        });
    }
  }

  // ---- the parts of the logo ----
  function tail(c, k, head, span, alpha, w = W) {
    if (alpha <= 0 || span < 1) return;
    const s = TAILS[k].c, f = span / 360, g = c.createConicGradient((head - span) * D, 0, 0);
    g.addColorStop(0, `rgba(${s[0]},0)`), g.addColorStop(f * 0.3, `rgba(${s[0]},.95)`), g.addColorStop(f * 0.7, `rgb(${s[1]})`);
    g.addColorStop(min(0.999, f), `rgb(${s[2]})`), g.addColorStop(min(1, f + 0.001), `rgba(${s[2]},0)`);
    (c.globalAlpha = min(1, alpha)), (c.strokeStyle = g), (c.lineWidth = w), (c.lineCap = "butt");
    c.beginPath(), c.arc(0, 0, R, (head - span) * D, head * D), c.stroke(), (c.globalAlpha = 1);
  }
  function rim(c, head, span, alpha) {
    if (alpha <= 0 || span < 20) return;
    const g = c.createConicGradient((head - span) * D, 0, 0), f = span / 360;
    g.addColorStop(f * 0.35, "rgba(255,255,255,0)"), g.addColorStop(min(0.999, f), `rgba(255,255,255,${0.6 * alpha})`);
    (c.strokeStyle = g), (c.lineWidth = 3), (c.lineCap = "butt"), c.beginPath(), c.arc(0, 0, R + W / 2 - 4, (head - span * 0.65) * D, head * D), c.stroke();
  }
  function headDot(c, k, head, alpha) {
    if (alpha <= 0) return;
    const x = cos(head * D) * R, y = sin(head * D) * R;
    c.globalAlpha = alpha;
    for (const q of [2, 4, 6]) (c.fillStyle = "rgba(5,7,10,.1)"), c.beginPath(), c.arc(x, y, W / 2 + q, 0, TAU), c.fill();
    (c.fillStyle = `rgb(${TAILS[k].c[2]})`), c.beginPath(), c.arc(x, y, W / 2, 0, TAU), c.fill();
    (c.fillStyle = "#fff"), c.beginPath(), c.arc(x, y, 9, 0, TAU), c.fill(), (c.globalAlpha = 1);
  }
  function tileShape(c, heads, alpha) {
    if (alpha <= 0) return;
    c.save(), (c.globalAlpha = alpha), c.clip(squircle);
    let g = c.createLinearGradient(-256, -256, -76, 256);
    g.addColorStop(0, "#323843"), g.addColorStop(0.5, "#1E222A"), g.addColorStop(1, "#121419");
    (c.fillStyle = g), c.fillRect(-256, -256, 512, 512);
    heads.forEach((a, k) => {
      const x = cos(a * D) * R, y = sin(a * D) * R;
      (g = c.createRadialGradient(x, y, 0, x, y, 250)), g.addColorStop(0, rgba(TAILS[k].rgb, 0.27)), g.addColorStop(1, rgba(TAILS[k].rgb, 0));
      (c.fillStyle = g), c.fillRect(-256, -256, 512, 512);
    });
    (g = c.createLinearGradient(0, -256, 0, 256)), g.addColorStop(0, "rgba(255,255,255,.52)"), g.addColorStop(0.4, "rgba(255,255,255,.09)"), g.addColorStop(1, "rgba(255,255,255,.05)");
    (c.strokeStyle = g), (c.lineWidth = 7), c.stroke(squircle), c.restore();
  }
  function plate(c, heads, alpha, track = 1) {
    if (alpha <= 0) return;
    c.save(), (c.globalAlpha = alpha * track);
    (c.strokeStyle = "#2B303A"), (c.lineWidth = W), c.beginPath(), c.arc(0, 0, R, 0, TAU), c.stroke();
    (c.strokeStyle = "rgba(255,255,255,.07)"), (c.lineWidth = 2.5), c.beginPath(), c.arc(0, 0, R + W / 2, 0, TAU), c.stroke();
    c.restore();
  }
  function disc(c, heads, alpha) {
    if (alpha <= 0) return;
    c.save(), (c.globalAlpha = alpha);
    let g = c.createRadialGradient(0, 6, 0, 0, 6, 134);
    g.addColorStop(0, "rgba(5,7,10,.6)"), g.addColorStop(0.84, "rgba(5,7,10,.6)"), g.addColorStop(1, "rgba(5,7,10,0)");
    (c.fillStyle = g), c.fillRect(-140, -134, 280, 280);
    (g = c.createLinearGradient(-66, -106, 64, 106)), g.addColorStop(0, "#232832"), g.addColorStop(1, "#0F1115");
    (c.fillStyle = g), c.beginPath(), c.arc(0, 0, DISC, 0, TAU), c.fill();
    heads.forEach((a, k) => {
      const x = cos(a * D) * DISC, y = sin(a * D) * DISC;
      (g = c.createRadialGradient(x, y, 0, x, y, 145)), g.addColorStop(0, rgba(TAILS[k].rgb, 0.3)), g.addColorStop(1, rgba(TAILS[k].rgb, 0));
      (c.fillStyle = g), c.beginPath(), c.arc(0, 0, DISC, 0, TAU), c.fill();
    });
    (g = c.createLinearGradient(0, -DISC, 0, DISC)), g.addColorStop(0, "rgba(255,255,255,.34)"), g.addColorStop(0.5, "rgba(255,255,255,.1)"), g.addColorStop(1, "rgba(255,255,255,.16)");
    (c.strokeStyle = g), (c.lineWidth = 3), c.beginPath(), c.arc(0, 0, DISC - 1.5, 0, TAU), c.stroke(), c.restore();
  }
  const SIGN = [[-54, -52], [-6, -6], [-54, 40]], LEG = hypot(48, 46);
  const signAt = (k) => (k < 0.5 ? [mix(-54, -6, k * 2), mix(-52, -6, k * 2)] : [mix(-6, -54, k * 2 - 1), mix(-6, 40, k * 2 - 1)]);
  function sign(c, k, alpha = 1, shadow = true) {
    if (k <= 0 || alpha <= 0) return;
    const line = (dy, w, col) => {
      c.beginPath(), c.moveTo(SIGN[0][0], SIGN[0][1] + dy);
      const [x, y] = signAt(k);
      if (k > 0.5) c.lineTo(SIGN[1][0], SIGN[1][1] + dy);
      c.lineTo(x, y + dy), (c.strokeStyle = col), (c.lineWidth = w), c.stroke();
    };
    c.save(), (c.globalAlpha = alpha), (c.lineCap = c.lineJoin = "round");
    if (shadow) for (const q of [2, 4, 6]) line(q, 29 + q * 2, "rgba(5,7,10,.12)");
    const g = c.createLinearGradient(-56, -66, 44, 64);
    g.addColorStop(0, "#fff"), g.addColorStop(1, "#D9E4F5"), line(0, 29, g), c.restore();
  }
  function cursor(c, k, alpha) {
    if (k <= 0 || alpha <= 0) return;
    const g = c.createLinearGradient(6, 0, 78, 0);
    g.addColorStop(0, "#F0C299"), g.addColorStop(1, "#D08F5E");
    (c.globalAlpha = alpha), (c.fillStyle = g), c.beginPath(), c.roundRect(6, 30, max(23, 72 * k), 23, 11.5), c.fill(), (c.globalAlpha = 1);
  }
  const blink = (x) => (x < 0.5 ? 1 : x < 0.6 ? 1 - 0.85 * soft((x - 0.5) / 0.1) : x < 0.88 ? 0.15 : mix(0.15, 1, soft((x - 0.88) / 0.12)));

  // ==== the intro ====
  const ENTER = 1.2, FIRE = 2.92, WORD = 4.02, REST = 8.0;
  const headIn = (k, t) => TAILS[k].at - 2100 * (1 - outCubic(span01(t, ENTER, 3.95)));
  const spanIn = (t) => SPAN * outCubic(span01(t, 1.78, 2.86));
  const intro = {
    seconds: REST, still: 5.7, warm: [1.3, 2.1, 2.6, 2.95, 3.1, 3.6, 4.3], view: (w, h) => min(w / 1500, h / 820), make() {
      const rnd = random(7), text = "> grace", size = 132, m = layer(1000, 240, { willReadFrequently: true });
      m.font = `600 ${size}px ${MONO}`;
      const cw = m.measureText("0").width, x0 = (-cw * text.length) / 2, dots = [];
      (m.fillStyle = "#fff"), (m.textBaseline = "middle"), [...text].forEach((ch, i) => m.fillText(ch, 500 + x0 + i * cw, 120));
      const px = m.getImageData(0, 0, 1000, 240).data;
      for (let y = 0; y < 240; y += 2) for (let x = 0; x < 1000; x += 2) if (px[(y * 1000 + x) * 4 + 3] > 120) dots.push([x - 500, y - 120]);
      for (let i = dots.length - 1; i > 0; i--) { const j = floor(rnd() * (i + 1)); [dots[i], dots[j]] = [dots[j], dots[i]]; }
      const parts = dots.slice(0, 3000).map(([x, y]) => {
        const k = rnd() < 0.5 ? 0 : 1, wait = 0.34 * c01((-x0 - x) / (-2 * x0)) + rnd() * 0.1, life = 0.95 + rnd() * 0.75, end = ENTER + wait + life;
        const a0 = atan2(y, x) / D, back = rnd() ** 1.7 * max(20, spanIn(end));
        const to = headIn(k, end) - back;
        return { k, x, y, wait, life, r0: hypot(x, y), a0, turn: wrap(to - a0, 360) + (rnd() < 0.55 ? 360 : 0), r1: R + (rnd() + rnd() - 1) * 24, out: 40 + rnd() ** 2 * 330, wob: rnd() * TAU, big: rnd() };
      });
      const sparks = Array.from({ length: 900 }, (_, i) => {
        const when = 1.85 + (i / 900) ** 0.9 * 1.75;
        return { k: i % 2, when, life: 0.3 + rnd() * 0.75, v: 240 + rnd() * 620, out: -60 + rnd() * 330, j: (rnd() - 0.5) * W };
      });
      const burst = Array.from({ length: 260 }, () => ({ a: rnd() * 360, v: 420 + rnd() ** 2 * 1500, life: 0.45 + rnd() * 0.9, k: rnd() < 0.5 ? 0 : 1, r: 40 + rnd() * 150 }));
      const chips = Array.from({ length: 200 }, () => ({ at: rnd(), vx: -40 + rnd() * 190, vy: -130 + rnd() * 260, life: 0.35 + rnd() * 0.7, y: rnd() - 0.5 }));
      const dust = Array.from({ length: 150 }, () => ({ x: (rnd() - 0.5) * 1700, y: (rnd() - 0.5) * 1000, z: 0.3 + rnd() * 0.9, p: rnd() * TAU }));
      const word = layer(8, 8);
      word.font = `600 196px ${SANS}`;
      return { text, size, cw, x0, parts, sparks, burst, chips, dust, ww: word.measureText("Grace").width };
    },
    draw(s, e, t, o) {
      const heads = [headIn(0, t), headIn(1, t)], span = spanIn(t), born = soft(span01(t, 1.72, 2.25));
      const lock = inOut(span01(t, WORD - 0.12, WORD + 0.86)), fire = t - FIRE, wave = fire > 0 ? 1050 * outCubic(fire / 1.15) : 0;
      const small = 0.66, wide = 512 * small + 52 + o.ww, size = mix(0.94 + 0.05 * soft(span01(t, 1.6, FIRE)) - 0.05 * outCubic(fire / 0.9), small, lock), lx = lock * (-wide / 2 + 256 * small);
      const flash = fire > 0 ? exp(-fire * 5.2) : soft(span01(t, FIRE - 0.16, FIRE)) * 0.55, hot = born * (0.35 + 0.65 * (1 - span01(t, 3, 4))), wx = -wide / 2 + 512 * small + 52;

      // the room: far light that follows the heads, and dust in the air
      lights(s, () => {
        const far = soft(span01(t, 1.5, 2.6)) * (0.13 + 0.05 * sin(t)) + flash * 0.25;
        heads.forEach((a, k) => glow(s, lx + cos(a * D) * 230, sin(a * D) * 200, 620, TAILS[k].rgb, far));
        for (const d of o.dust) {
          const push = fire > 0 ? 70 * d.z * outCubic(fire / 1.6) : 0, r = hypot(d.x, d.y) || 1;
          glow(s, d.x + sin(t * 0.32 + d.p) * 26 * d.z + (d.x / r) * push, d.y - t * 9 * d.z + (d.y / r) * push, 3.2 + 5 * d.z, [190, 212, 245], (0.1 + 0.3 * flash + 0.12 * sin(t * 1.3 + d.p)) * d.z * soft(t / 0.8));
        }
      });

      // 1. somebody types the name
      if (t < ENTER + 0.5) {
        const keys = [0.44, 0.55, 0.64, 0.76, 0.87], n = 2 + keys.filter((k) => t >= k).length, gone = span01(t, ENTER, ENTER + 0.34), edge = -o.x0 - gone * -2 * o.x0;
        for (const c of [s, e]) {
          c.save(), c.beginPath(), c.rect(-900, -160, 900 + edge, 320), c.clip();
          (c.font = `600 ${o.size}px ${MONO}`), (c.textBaseline = "middle");
          for (let i = 0; i < n; i++) {
            const age = i < 2 ? t - 0.1 : t - keys[i - 2], fresh = exp(-max(0, age) * 9);
            c.globalAlpha = (i < 2 ? soft(t / 0.3) : 1) * (c === e ? 0.1 + 0.75 * fresh + gone * 0.6 : 1);
            (c.fillStyle = i === 0 ? "#fff" : "#E8EEF8"), c.fillText(o.text[i], o.x0 + i * o.cw, 0);
          }
          c.restore();
        }
        const x = o.x0 + min(n, 7) * o.cw, on = t < 0.44 ? blink(wrap(t / 0.44 + 0.2, 1)) : 1, press = soft(span01(t, 1.02, ENTER)), leave = 1 - span01(t, ENTER, ENTER + 0.12);
        if (leave > 0) for (const c of [s, e]) (c.globalAlpha = on * leave * soft(t / 0.15)), (c.fillStyle = c === e ? "#FFD9B5" : COPPER), c.beginPath(), c.roundRect(x + 8, 34 - press * 2, o.cw * 0.86, 15 + press * 4, 7), c.fill(), (c.globalAlpha = 1);
        // Enter: a line of light runs through the word
        const q = span01(t, ENTER - 0.03, ENTER + 0.42);
        if (q > 0 && q < 1) lights(e, () => {
          const fx = -o.x0 + 2 * o.x0 * min(1, q * 1.25), a = sin(PI * q);
          glow(e, fx, 0, 190, [240, 190, 146], a * 0.55), glow(e, fx, 0, 44, [255, 255, 255], a);
          const g = e.createLinearGradient(fx - 700, 0, fx + 700, 0);
          g.addColorStop(0, "rgba(160,196,255,0)"), g.addColorStop(0.5, `rgba(255,240,225,${a * 0.85})`), g.addColorStop(1, "rgba(120,220,208,0)");
          (e.fillStyle = g), e.fillRect(fx - 700, -2.5, 1400, 5);
        });
      }

      const tiny = new Streaks([[255, 255, 255], TAILS[0].tip, TAILS[1].tip]);
      // the name slides out from behind the logo
      if (t > WORD) {
        const q = outCubic(span01(t, WORD + 0.12, WORD + 1.0)), front = max(lx + 250 * size, wx - 40 + (o.ww + 190) * q), live = sin(PI * c01(q * 1.02)) ** 0.6;
        const put = (c, a, b, alpha, col) => { c.save(), c.beginPath(), c.rect(a, -200, max(0, b - a), 400), c.clip(), (c.globalAlpha = alpha), (c.font = `600 196px ${SANS}`), (c.textBaseline = "alphabetic"), (c.fillStyle = col), c.fillText("Grace", wx, 66), c.restore(); };
        const cut = max(wx - 40, front - 130);
        put(s, wx - 60, cut, 1, "#F4F6FA");
        for (let i = 0; i < 13; i++) put(s, cut + i * 10, min(front, cut + i * 10 + 10), 1 - i / 13, "#FFFFFF");
        lights(e, () => {
          const edge = lx + 252 * size;
          for (let i = 0; i < 9; i++) put(e, max(edge, front - 150 + i * 16), front - 134 + i * 16, live * (i / 9) * 0.75, "#CFE2FF");
          glow(e, front, 4, 150, [150, 190, 250], live * 0.4), glow(e, front, 4, 46, [255, 226, 200], live * 0.8);
          (e.globalAlpha = live * 0.9), (e.fillStyle = "#fff"), e.fillRect(front - 1.6, -96, 3.2, 200), (e.globalAlpha = 1);
          const g = span01(t, 5.35, 6.35); // one last shine over the name
          if (g > 0 && g < 1) { const x = wx - 60 + (o.ww + 120) * soft(g); for (let i = -4; i < 5; i++) put(e, x + i * 13, x + i * 13 + 13, 0.3 * (1 - abs(i) / 5), "#fff"); }
        });
        for (const p of o.chips) {
          const at = WORD + 0.12 + 0.88 * (1 - (1 - p.at) ** (1 / 3)), z = t - at;
          const x = wx - 40 + (o.ww + 190) * p.at;
          if (z <= 0 || z >= p.life || x < lx + 256 * size || x > wx + o.ww + 40) continue;
          const f = (z) => [x + p.vx * z, p.y * 170 + p.vy * z * (1 - z * 0.5)], [a, b] = f(z), [u, v] = f(max(0, z - 0.03));
          tiny.add(p.y > 0 ? 1 : 2, u, v, a, b, (1 - z / p.life) ** 1.5);
        }
      }
      // the logo, moving left when the name comes
      for (const c of [s, e]) c.save(), c.translate(lx, 0), c.scale(size, size);
      if (fire > 0) { // the tile becomes real where the wave has been
        s.save(), s.beginPath(), s.arc(0, 0, wave / size, 0, TAU), s.clip(), tileShape(s, heads, outCubic(fire / 0.35)), plate(s, heads, outCubic(fire / 0.3)), s.restore();
        const lit = 0.6 * exp(-fire * 2.6);
        lights(e, () => { (e.globalAlpha = lit), (e.strokeStyle = "#BFD6F7"), (e.lineWidth = 7), e.stroke(squircle), (e.globalAlpha = 1); });
      }
      if (born > 0) {
        for (const k of [0, 1]) tail(s, k, heads[k], span, born), rim(s, heads[k], span, born);
        lights(e, () => { for (const k of [0, 1]) tail(e, k, heads[k], span * 0.62, born * (0.13 + hot * 0.34), W * 0.8); });
        for (const k of [0, 1]) {
          headDot(s, k, heads[k], born);
          const x = cos(heads[k] * D) * R, y = sin(heads[k] * D) * R, p = 0.34 + hot * 0.4 + flash * 0.5 + 0.05 * sin(t * 2.4 + k * 2);
          lights(e, () => { glow(e, x, y, 96, TAILS[k].rgb, born * p), glow(e, x, y, 26, [255, 255, 255], born * p); });
        }
      }
      if (fire > 0) disc(s, heads, outCubic((fire - 0.05) / 0.4));
      if (flash > 0.01) lights(e, () => { glow(e, 0, 0, 330, [150, 196, 245], flash * 0.62), glow(e, 0, 0, 96, [255, 255, 255], flash * 0.9); });

      // the prompt is written with a point of light, then the cursor
      const w1 = inOut(span01(t, 3.2, 3.66)), w2 = outQuint(span01(t, 3.62, 3.92)), beat = t < 4.6 ? 1 : blink(wrap((t - 4.6) / 1.1, 1));
      sign(s, w1), cursor(s, w2, w2 > 0 ? beat : 0);
      if (w1 > 0) lights(e, () => {
        const cool = 1 - soft(span01(t, 3.6, 4.3));
        if (cool > 0) (e.globalAlpha = cool * 0.8), sign(e, w1, cool * 0.42, false), (e.globalAlpha = 1);
        if (w1 < 1) { const [x, y] = signAt(w1); glow(e, x, y, 52, [255, 255, 255], 0.9), glow(e, x, y, 150, [150, 190, 250], 0.42); }
        if (w2 > 0) cursor(e, w2, (0.24 + 0.76 * exp(-(t - 3.66) * 3.4)) * beat), glow(e, 42, 41, 130, [237, 187, 144], 0.9 * exp(-max(0, t - 3.64) * 3.8));
      });
      // glass: a band of light runs over the tile
      const sw = span01(t, 3.35, 4.25);
      if (sw > 0 && sw < 1) s.save(), s.clip(squircle), lights(s, () => {
        const x = mix(-560, 560, soft(sw)), g = s.createLinearGradient(x - 120, -60, x + 120, 60);
        g.addColorStop(0, "rgba(255,255,255,0)"), g.addColorStop(0.5, "rgba(214,230,255,.17)"), g.addColorStop(0.56, "rgba(255,255,255,.05)"), g.addColorStop(1, "rgba(255,255,255,0)");
        (s.fillStyle = g), s.fillRect(-256, -256, 512, 512);
      }), s.restore();
      s.restore(), e.restore();

      // 2. the letters break into light and fly into the ring
      const st = new Streaks([[238, 244, 255], TAILS[0].rgb, TAILS[1].rgb, TAILS[0].tip, TAILS[1].tip]);
      if (t > ENTER && t < 3.4) {
        const pos = (p, q) => {
          const z = soft(q), r = mix(p.r0, p.r1 * size, z) + p.out * sin(PI * min(1, q * 1.15)) * (1 - q), a = (p.a0 + p.turn * z ** 1.35 + 9 * sin(p.wob + q * 7) * (1 - q)) * D;
          return [cos(a) * r, sin(a) * r];
        };
        for (const p of o.parts) {
          const q = (t - ENTER - p.wait) / p.life;
          if (q <= 0 || q >= 1) continue;
          const [x, y] = pos(p, q), [u, v] = pos(p, max(0, q - 0.03 / p.life)), a = (q > 0.8 ? (1 - q) / 0.2 : 1) * (0.2 + 0.72 * p.big ** 2.2);
          st.add(q < 0.13 ? 0 : p.big > 0.93 ? 3 + p.k : 1 + p.k, u, v, x, y, a);
        }
      }
      // 3. sparks from the heads, and the burst when the ring ignites
      if (t > 1.8 && t < 4.7) for (const p of o.sparks) {
        const q = t - p.when;
        if (q <= 0 || q >= p.life) continue;
        const a = headIn(p.k, p.when) * D, cx = cos(a), cy = sin(a), r = (R + p.j) * size;
        const f = (z) => { const m = (1 - exp(-3.2 * z)) / 3.2; return [cx * (r + p.out * m) - cy * p.v * m, cy * (r + p.out * m) + cx * p.v * m + 70 * z * z]; };
        const [x, y] = f(q), [u, v] = f(max(0, q - 0.03));
        tiny.add(1 + p.k, u, v, x, y, (1 - q / p.life) ** 1.4);
      }
      if (fire > 0 && fire < 1.5) for (const p of o.burst) {
        if (fire >= p.life) continue;
        const f = (z) => p.r + (p.v * (1 - exp(-3.6 * z))) / 3.6, a = (p.a + 26 * (1 - exp(-2 * fire))) * D, r0 = f(max(0, fire - 0.035)), r1 = f(fire);
        tiny.add(p.k + 1, cos(a) * r0, sin(a) * r0, cos(a) * r1, sin(a) * r1, (1 - fire / p.life) ** 1.3);
      }

      lights(s, () => { st.draw(s, 2, 0.85), tiny.draw(s, 2.1); });
      lights(e, () => { st.draw(e, 3.2, 0.29, 2), tiny.draw(e, 3.6, 0.6, 1); });
      if (fire > 0 && fire < 1.1) lights(e, () => { const a = (1 - fire / 1.1) ** 2; (e.strokeStyle = `rgba(190,216,255,${a * 0.75})`), (e.lineWidth = 3 + 16 * a), e.beginPath(), e.arc(0, 0, wave, 0, TAU), e.stroke(); });

      const ent = t - ENTER;
      return {
        eye: [lx, 0], bloom: 0.95 + flash * 0.35, rays: 0.22 * born + 0.95 * flash + 0.3 * (ent > 0 ? exp(-ent * 3) : 0) + 0.12 * hot, flare: 0.16 * born + flash * 1.1 + (ent > -0.03 ? 0.8 * exp(-abs(ent) * 6) : 0), split: 0.5 + flash * 5,
        waves: [{ r: wave, w: 90, a: fire > 0 ? 46 * (1 - c01(fire / 1.1)) ** 1.5 : 0 }, { r: ent > 0 ? 700 * outCubic(ent / 0.8) : 0, w: 60, a: ent > 0 ? 14 * (1 - c01(ent / 0.8)) : 0 }],
      };
    },
  };

  // ==== loading: 6 seconds, all speeds are whole turns, so the end meets the start ====
  const T = 6, BEATS = 6;
  const headLoop = (k, t) => TAILS[k].at + 1080 * (t / T) + 30 * sin((TAU * 3 * t) / T);
  const orbAt = (o, t) => {
    const u = o.u + TAU * o.n * (t / T), turn = (o.turn + 9 * sin((TAU * t) / T + o.u)) * D, x = cos(u) * o.a, y = sin(u) * o.a * o.tilt;
    return [x * cos(turn) - y * sin(turn), x * sin(turn) + y * cos(turn), sin(u)];
  };
  const loading = {
    seconds: T, still: 0.4, loop: true, view: (w, h) => min(w, h) / (min(w, h) > 150 ? 800 : 450), make() {
      const rnd = random(21);
      return {
        spiral: Array.from({ length: 1700 }, () => ({ n: rnd() < 0.6 ? 1 : 2, p: rnd(), a: rnd() * 360, turn: 250 + rnd() * 260, from: 300 + rnd() * 130, to: R + (rnd() - 0.5) * W, b: rnd() })),
        sparks: Array.from({ length: 560 }, (_, i) => ({ k: i % 2, when: (i / 560) * T, life: 0.35 + rnd() * 0.8, v: 150 + rnd() * 380, out: -30 + rnd() * 220, j: (rnd() - 0.5) * W })),
      };
    },
    draw(s, e, t, o, px) {
      const heads = [headLoop(0, t), headLoop(1, t)], pace = cos((TAU * 3 * t) / T), span = 118 + 50 * pace, rich = px > 150, tiny = px < 64;
      const both = (fn) => (fn(s), fn(e));
      lights(s, () => heads.forEach((a, k) => glow(s, cos(a * D) * 180, sin(a * D) * 180, 400, TAILS[k].rgb, 0.13)));

      // small worlds on their orbits: the half behind the ring first
      const orbit = (front) => ORBS.forEach((b, i) => {
        for (const c of [s]) {
          c.beginPath();
          for (let j = 0; j <= 48; j++) { const u = (front ? 0 : PI) + (PI * j) / 48, turn = (b.turn + 9 * sin((TAU * t) / T + b.u)) * D, x = cos(u) * b.a, y = sin(u) * b.a * b.tilt; c.lineTo(x * cos(turn) - y * sin(turn), x * sin(turn) + y * cos(turn)); }
          (c.strokeStyle = rgba(b.rgb, front ? 0.24 : 0.09)), (c.lineWidth = front ? 1.6 : 1.1), c.stroke();
        }
        const [x, y, z] = orbAt(b, t);
        if (z >= 0 !== front) return;
        const near = 0.62 + 0.38 * z;
        both((c) => lights(c, () => {
          for (let j = 1; j < 34; j++) { const [u, v] = orbAt(b, t - j * 0.012), f = (1 - j / 34) ** 2; glow(c, u, v, 11 * near * f + 2, b.rgb, 0.36 * f); }
          glow(c, x, y, 34 * near, b.rgb, 0.95), glow(c, x, y, 12 * near, [255, 255, 255], 1);
        }));
        (s.fillStyle = rgba(b.rgb, 1)), s.beginPath(), s.arc(x, y, 7.5 * near, 0, TAU), s.fill(), (s.fillStyle = "rgba(255,255,255,.92)"), s.beginPath(), s.arc(x - 1.6 * near, y - 1.8 * near, 3 * near, 0, TAU), s.fill();
      });
      if (rich) {
        orbit(false);
        const st = new Streaks([TAILS[0].rgb, TAILS[1].rgb, [235, 243, 255]]); // light falls into the ring, in two arms that follow the heads
        for (const p of o.spiral) {
          const q = wrap((p.n * t) / T + p.p, 1), f = (z) => { const r = mix(p.from, p.to, z ** 1.6), a = (p.a + p.turn * z ** 1.8) * D; return [cos(a) * r, sin(a) * r]; };
          const [x, y] = f(q), [u, v] = f(max(0, q - 0.012 - 0.012 * q));
          const lead = cos(atan2(y, x) - heads[0] * D + (hypot(x, y) - R) * 0.0125), arm = lead * lead;
          st.add(p.b > 0.95 ? 2 : lead > 0 ? 0 : 1, u, v, x, y, sin(PI * q ** 1.25) * (0.12 + 0.88 * arm * arm) * (0.3 + 0.7 * p.b));
        }
        lights(s, () => st.draw(s, 1.8)), lights(e, () => st.draw(e, 2.8, 0.42, 1));
        // a scale around the ring: its lines grow when a head passes
        for (let i = 0; i < 120; i++) {
          const a = i * 3, d = heads.map((h) => wrap(h - a, 360)), k = d[0] < d[1] ? 0 : 1, p = exp(-d[k] / 34), r0 = R + W / 2 + 14, r1 = r0 + (i % 10 ? 5 : 9) + 15 * p;
          (s.strokeStyle = p > 0.04 ? rgba(TAILS[k].tip, 0.13 + 0.8 * p) : "rgba(190,205,230,.13)"), (s.lineWidth = 2), (s.lineCap = "round"), s.beginPath(), s.moveTo(cos(a * D) * r0, sin(a * D) * r0), s.lineTo(cos(a * D) * r1, sin(a * D) * r1), s.stroke();
          if (p > 0.3) (e.strokeStyle = rgba(TAILS[k].rgb, p * 0.6)), (e.lineWidth = 3), e.beginPath(), e.moveTo(cos(a * D) * r0, sin(a * D) * r0), e.lineTo(cos(a * D) * r1, sin(a * D) * r1), e.stroke();
        }
      }

      plate(s, heads, 1, 0.75), disc(s, heads, 1);
      for (const k of [0, 1]) tail(s, k, heads[k], span, 1, tiny ? W * 1.5 : W), tiny || rim(s, heads[k], span, 1);
      lights(e, () => { for (const k of [0, 1]) tail(e, k, heads[k], span * 0.6, 0.75, W * 0.8); });
      for (const k of [0, 1]) {
        const x = cos(heads[k] * D) * R, y = sin(heads[k] * D) * R, p = 0.75 + 0.3 * pace;
        tiny || headDot(s, k, heads[k], 1), lights(e, () => { glow(e, x, y, 96, TAILS[k].tip, p), glow(e, x, y, 32, [255, 255, 255], p); });
      }

      // every second one small world sends a message to the prompt, and the cursor answers
      let answer = 0;
      if (rich) {
        s.save(), s.beginPath(), s.arc(0, 0, DISC - 3, 0, TAU), s.clip();
        for (let b = 0; b < BEATS; b++) {
          const z = wrap(t - (b * T) / BEATS - 0.55, T), c = ORBS[b % 3].rgb;
          if (z < 1.3) { answer = max(answer, exp(-z * 3.2)); for (const lag of [0, 0.14]) { const q = (z - lag) / 1.1; if (q > 0 && q < 1) (s.strokeStyle = rgba(c, 0.55 * (1 - q) ** 1.5)), (s.lineWidth = 7 * (1 - q) + 1), s.beginPath(), s.arc(42, 41, 10 + 190 * outCubic(q), 0, TAU), s.stroke(); } }
        }
        s.restore();
      } else answer = blink(wrap(t, 1));
      sign(s, 1), cursor(s, 1, 0.34 + 0.66 * answer);
      lights(e, () => { sign(e, 1, 0.07, false), cursor(e, 1, 0.12 + 0.88 * answer), glow(e, 42, 41, 120, [237, 187, 144], 0.55 * answer); });
      if (rich) {
        for (let b = 0; b < BEATS; b++) {
          const at = (b * T) / BEATS, q = wrap(t - at, T) / 0.55;
          if (q >= 1.12) continue;
          const orb = ORBS[b % 3], [x0, y0] = orbAt(orb, at), bend = 0.45, mx = x0 * 0.55 - y0 * bend, my = y0 * 0.55 + x0 * bend;
          const f = (z) => { z = c01(z); z = z * z * (1.6 - 0.6 * z); return [(1 - z) ** 2 * x0 + 2 * z * (1 - z) * mx + z * z * 42, (1 - z) ** 2 * y0 + 2 * z * (1 - z) * my + z * z * 41]; };
          both((c) => lights(c, () => { for (let j = 0; j < 26; j++) { const z = q - j * 0.022; if (z < 0 || z > 1) continue; const [x, y] = f(z), g = (1 - j / 26) ** 2; glow(c, x, y, 20 * g + 3, j ? orb.rgb : [255, 255, 255], 0.85 * g); } }));
        }
        const st = new Streaks(TAILS.map((x) => x.tip));
        for (const p of o.sparks) {
          const q = wrap(t - p.when, T);
          if (q >= p.life) continue;
          const a = headLoop(p.k, p.when) * D, cx = cos(a), cy = sin(a), r = R + p.j;
          const f = (z) => { const m = (1 - exp(-3 * z)) / 3; return [cx * (r + p.out * m) - cy * p.v * m, cy * (r + p.out * m) + cx * p.v * m]; }, [x, y] = f(q), [u, v] = f(max(0, q - 0.028));
          st.add(p.k, u, v, x, y, (1 - q / p.life) ** 1.5);
        }
        lights(s, () => st.draw(s, 2)), lights(e, () => st.draw(e, 3.8, 0.85)), orbit(true);
      }
      const z = wrap(t, T / 2), wave = 150 + 420 * outCubic(z / 1.5), wa = z < 1.5 ? (1 - z / 1.5) ** 2 * soft(z / 0.3) * 1.5 : 0;
      if (rich && wa > 0) lights(e, () => { (e.strokeStyle = `rgba(170,205,250,${wa * 0.4})`), (e.lineWidth = 2 + 8 * wa), e.beginPath(), e.arc(0, 0, wave, 0, TAU), e.stroke(); });
      return { eye: [0, 0], bloom: rich ? 0.95 : 0.6, rays: rich ? 0.2 + 0.1 * pace + 0.16 * wa : 0, flare: 0, split: rich ? 0.8 : 0, waves: [{ r: wave, w: 64, a: rich ? 15 * wa : 0 }, { r: 0, w: 1, a: 0 }] };
    },
  };

  // ==== WebGL: glow, rays, bent air ====
  const VS = "#version 300 es\nout vec2 v;void main(){vec2 p=vec2((gl_VertexID<<1)&2,gl_VertexID&2);v=p;gl_Position=vec4(p*2.-1.,0,1);}";
  const HEAD = "#version 300 es\nprecision highp float;in vec2 v;out vec4 o;uniform sampler2D a,b,c,d;uniform vec2 px;";
  const FS = {
    down: "uniform float turn;void main(){vec2 u=vec2(v.x,mix(v.y,1.-v.y,turn));vec3 s=texture(a,u).rgb*4.;s+=texture(a,u+px*vec2(1,1)).rgb+texture(a,u+px*vec2(-1,1)).rgb+texture(a,u+px*vec2(1,-1)).rgb+texture(a,u-px).rgb;o=vec4(s/8.,1);}",
    // the long flat streak of a camera lens
    flare: "void main(){vec3 k=vec3(0);for(int i=-14;i<=14;i++){float z=float(i);k+=texture(a,v+vec2(z*z*sign(z)*.0021,0)).rgb*exp(-abs(z)*.17);}o=vec4(k*vec3(.55,.8,1.15)*.085,1);}",
    up: "uniform float k;void main(){vec3 s=texture(a,v).rgb*4.;for(int i=0;i<4;i++){float t=float(i)*1.5708;vec2 e=vec2(cos(t),sin(t));s+=texture(a,v+px*e*1.6).rgb*2.;s+=texture(a,v+px*(e+vec2(-e.y,e.x))*1.2).rgb;}o=vec4(s/16.*k+texture(b,v).rgb,1);}",
    rays: "uniform vec2 eye;uniform float seed;float h(vec2 p){return fract(sin(dot(p,vec2(12.9898,78.233)))*43758.5453);}void main(){vec2 s=(eye-v)/30.;vec2 p=v+s*h(gl_FragCoord.xy+seed);vec3 c=vec3(0);float w=1.;for(int i=0;i<30;i++){c+=texture(a,p).rgb*w;w*=.935;p+=s*.9;}o=vec4(c/12.4,1);}",
    mix: `uniform vec2 size,eye;uniform vec3 w0,w1;uniform vec3 ground;uniform float bloom,rays,flare,split,seed,melt;
      float h(vec2 p){return fract(sin(dot(p,vec2(12.9898,78.233)))*43758.5453);}
      vec2 bend(vec2 p,vec3 w,float r){float q=(r-w.x)/max(w.y,1.);return normalize(p+1e-4)*w.z*exp(-q*q)*(q*1.5-.35);}
      void main(){vec2 p=(v-eye)*size;float r=length(p);vec2 f=bend(p,w0,r)+bend(p,w1,r);vec2 n=p/size.y;
        vec2 ca=n*split*2.2+f*.16;vec2 at=v-f/size;
        vec2 y=vec2(1,-1),z=vec2(0,1);vec3 s=vec3(texture(a,(at-ca/size)*y+z).r,texture(a,at*y+z).g,texture(a,(at+ca/size)*y+z).b);
        vec3 l=vec3(texture(b,at-ca/size).r,texture(b,at).g,texture(b,at+ca/size).b)*bloom+texture(c,at).rgb*rays;
        if(flare>.002)l+=texture(d,at).rgb*flare;
        vec2 g=abs(v*2.-1.);float edge=smoothstep(1.,.55,pow(pow(g.x,5.)+pow(g.y,5.),.2));l*=edge;
        float m=max(l.r,max(l.g,l.b))+1e-5,q=1.-exp(-m*1.15);vec3 g2=mix(l/m*q,vec3(q),.8*(1.-exp(-max(m-.8,0.)*.5)));vec3 x=1.-(1.-s)*(1.-g2);
        x+=(h(gl_FragCoord.xy+seed)-.5)*(.011+.02*max(l.r,l.g));
        if(melt>0.)x=mix(ground,x,smoothstep(1.,.83,pow(pow(g.x,4.)+pow(g.y,4.),.25)));o=vec4(x,1);}`, // melt: no visible square around the loader
  };
  function light(canvas) {
    const gl = canvas.getContext("webgl2", { alpha: false, antialias: false, powerPreference: "high-performance" });
    if (!gl) return null;
    const half = gl.getExtension("EXT_color_buffer_float") || gl.getExtension("EXT_color_buffer_half_float"), progs = {};
    const vs = gl.createShader(gl.VERTEX_SHADER);
    gl.shaderSource(vs, VS), gl.compileShader(vs);
    for (const n in FS) {
      const f = gl.createShader(gl.FRAGMENT_SHADER), p = gl.createProgram(), u = {};
      gl.shaderSource(f, HEAD + FS[n]), gl.compileShader(f), gl.attachShader(p, vs), gl.attachShader(p, f), gl.linkProgram(p);
      if (!gl.getProgramParameter(p, gl.LINK_STATUS)) return console.error(n, gl.getShaderInfoLog(f), gl.getProgramInfoLog(p)), null;
      progs[n] = { use(set) { gl.useProgram(p); for (const k in set) { u[k] ??= gl.getUniformLocation(p, k); const x = set[k]; Array.isArray(x) ? gl[`uniform${x.length}fv`](u[k], x) : gl.uniform1f(u[k], x); } }, tex(list) { "abcd".slice(0, list.length).split("").forEach((k, i) => { gl.activeTexture(gl.TEXTURE0 + i), gl.bindTexture(gl.TEXTURE_2D, list[i]), gl.uniform1i((u[k] ??= gl.getUniformLocation(p, k)), i); }); } };
    }
    gl.bindVertexArray(gl.createVertexArray());
    const texture = () => { const t = gl.createTexture(); gl.bindTexture(gl.TEXTURE_2D, t); for (const [k, x] of [[gl.TEXTURE_MIN_FILTER, gl.LINEAR], [gl.TEXTURE_MAG_FILTER, gl.LINEAR], [gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE], [gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE]]) gl.texParameteri(gl.TEXTURE_2D, k, x); return t; };
    const target = (w, h) => { const t = texture(), f = gl.createFramebuffer(); gl.texImage2D(gl.TEXTURE_2D, 0, half ? gl.RGBA16F : gl.RGBA8, w, h, 0, gl.RGBA, half ? gl.HALF_FLOAT : gl.UNSIGNED_BYTE, null), gl.bindFramebuffer(gl.FRAMEBUFFER, f), gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, t, 0); return { t, f, w, h }; };
    const pass = (to, w, h) => (gl.bindFramebuffer(gl.FRAMEBUFFER, to), gl.viewport(0, 0, w, h), gl.drawArrays(gl.TRIANGLES, 0, 3));
    const sceneT = texture(), lightT = texture();
    let D_ = [], U = [], ray, streak, W_ = 0, H_ = 0;
    return {
      size(w, h) {
        [...D_, ...U, ray, streak].forEach((x) => x && (gl.deleteTexture(x.t), gl.deleteFramebuffer(x.f)));
        (W_ = w), (H_ = h), (D_ = []), (U = []);
        // glow is soft: a quarter of the size is enough, and rays need only an eighth
        const part = min(w, h) > 300 ? 2 : 1;
        for (let i = 0, a = w >> part, b = h >> part; i < 6 && (!i || min(a, b) > 6); i++, a >>= 1, b >>= 1) D_.push(target(max(1, a), max(1, b))), U.push(target(max(1, a), max(1, b)));
        (ray = target(max(1, w >> 3), max(1, h >> 3))), (streak = target(max(1, w >> 3), max(1, h >> 3)));
      },
      show(scene, shine, fx, k, seed, ground, melt) {
        for (const [t, c] of [[sceneT, scene], [lightT, shine]]) gl.bindTexture(gl.TEXTURE_2D, t), gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, c);
        let from = lightT, w = shine.width, h = shine.height;
        for (const x of D_) progs.down.use({ px: [1 / w, 1 / h], turn: from === lightT ? 1 : 0 }), progs.down.tex([from]), pass(x.f, x.w, x.h), ({ t: from, w, h } = x);
        let last = D_[D_.length - 1];
        for (let i = D_.length - 2; i >= 0; i--) progs.up.use({ px: [1 / last.w, 1 / last.h], k: 0.82 }), progs.up.tex([last.t, D_[i].t]), pass(U[i].f, U[i].w, U[i].h), (last = U[i]);
        const eye = [0.5 + (fx.eye[0] * k) / W_, 0.5 - (fx.eye[1] * k) / H_], wave = (x) => [x.r * k, x.w * k, x.a * k];
        if (fx.rays > 0.002) progs.rays.use({ eye, seed }), progs.rays.tex([D_[0].t]), pass(ray.f, ray.w, ray.h);
        if (fx.flare > 0.002) progs.flare.use({}), progs.flare.tex([(D_[1] || D_[0]).t]), pass(streak.f, streak.w, streak.h);
        progs.mix.use({ size: [W_, H_], eye, w0: wave(fx.waves[0]), w1: wave(fx.waves[1]), bloom: fx.bloom * 0.62, rays: fx.rays, flare: fx.flare, split: fx.split, seed, ground, melt });
        progs.mix.tex([sceneT, last.t, ray.t, streak.t]), pass(null, W_, H_);
      },
    };
  }

  // ==== the player ====
  function play(canvas, name, opts = {}) {
    const clip = { intro, loading }[name], bag = clip.make(), gpu = light(canvas), out = gpu ? null : canvas.getContext("2d");
    const s = layer(2, 2, { alpha: false }), e = layer(2, 2, { alpha: false }), calm = matchMedia("(prefers-reduced-motion:reduce)").matches;
    const paper = layer(1, 1);
    (paper.fillStyle = opts.background || BG), paper.fillRect(0, 0, 1, 1);
    const ground = [...paper.getImageData(0, 0, 1, 1).data].slice(0, 3).map((x) => x / 255);
    let quality = 1, k = 1, start = null, raf = 0, seen = true, done = false, slow = 0, count = 0, last = 0, warm = false;
    const fit = () => {
      const box = canvas.getBoundingClientRect(), most = sqrt((opts.maxPixels || 1.5e6) / max(1, (opts.width || box.width) * (opts.height || box.height)));
      const dpr = min(2, devicePixelRatio || 1, most) * quality, w = max(2, round((opts.width || box.width) * dpr)), h = max(2, round((opts.height || box.height) * dpr));
      if (canvas.width === w && canvas.height === h && s.canvas.width === w) return;
      (canvas.width = s.canvas.width = w), (canvas.height = s.canvas.height = h), (e.canvas.width = max(1, w >> 1)), (e.canvas.height = max(1, h >> 1)), gpu && gpu.size(w, h);
    };
    const frame = (t) => {
      fit();
      const w = canvas.width, h = canvas.height;
      k = clip.view(w, h);
      for (const [c, f] of [[s, 1], [e, 0.5]]) c.setTransform(1, 0, 0, 1, 0, 0), (c.globalAlpha = 1), (c.globalCompositeOperation = "source-over"), (c.fillStyle = f === 1 ? opts.background || BG : "#000"), c.fillRect(0, 0, w, h), c.setTransform(k * f, 0, 0, k * f, (w * f) / 2, (h * f) / 2);
      const fx = clip.draw(s, e, t, bag, min(w, h));
      if (gpu) return gpu.show(s.canvas, e.canvas, fx, k, wrap(t * 61.7, 97), ground, clip.loop ? 1 : 0);
      out.globalCompositeOperation = "source-over", out.drawImage(s.canvas, 0, 0), (out.globalCompositeOperation = "lighter");
      for (const q of [4, 16]) { const c = layer(max(1, w / q), max(1, h / q)); c.drawImage(e.canvas, 0, 0, c.canvas.width, c.canvas.height), (out.globalAlpha = 0.55), out.drawImage(c.canvas, 0, 0, w, h); }
      out.globalAlpha = 1;
    };
    const tick = (now) => {
      raf = 0;
      if (done || !seen) return;
      if (!warm) for (const x of (warm = true) && [clip.still, ...(clip.warm || [])]) frame(x); // builds shaders and pictures before the clock starts
      if (start === null) return (start = now + 60), frame(0), (raf = requestAnimationFrame(tick));
      const t = max(0, (now - start) / 1000);
      // A slow computer gets fewer pixels, not fewer pictures. One short stop does not count: only
      // when most of 24 pictures came late, and at most three times.
      if (last) count++, now - last > 21 && slow++;
      if (count === 24) slow > 15 && quality > 0.55 && (quality *= 0.8), (count = slow = 0);
      last = now;
      if (!clip.loop && t >= clip.seconds) return frame(clip.still), (done = true), opts.onEnd && opts.onEnd();
      frame(clip.loop ? t % clip.seconds : t), (raf = requestAnimationFrame(tick));
    };
    const go = () => { if (!raf && !done && seen && !calm) raf = requestAnimationFrame(tick); };
    if (opts.manual) return { frame, seconds: clip.seconds, gpu: !!gpu };
    const eyeOn = new IntersectionObserver(([x]) => { (seen = x.isIntersecting), (last = count = slow = 0), go(); }), onSize = new ResizeObserver(() => (calm || done) && frame(clip.still));
    eyeOn.observe(canvas), onSize.observe(canvas);
    if (calm) frame(clip.still), opts.onEnd && opts.onEnd();
    return { replay() { (start = null), (last = 0), (done = false), go(); }, stop() { (done = true), cancelAnimationFrame(raf), eyeOn.disconnect(), onSize.disconnect(); }, gpu: !!gpu };
  }
  window.GraceMotion = { play };
})();
