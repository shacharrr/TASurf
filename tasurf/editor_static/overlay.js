// The overlays TASurf draws on an exported video: keys, speed graph, mini map, timer and stage text. The Export page's
// preview and the video itself (rust/src/compose.rs puts the frames on it) are drawn by the same code here.
// (The speed number is SVR's, and the path is drawn in the game by the plugin.)
//
// Sizes are in units of 1/1080 of the frame's height, so a 1440p video looks as a 1080p one does. A place is
// { ax, ay, x, y, s }: the point of the box (0 left or top, 0.5 middle, 1 right or bottom) that stays put at x, y (0..1
// of the frame), and how large it is. So a mini map in the right corner grows to the left when a stage is wide.
"use strict";
const Overlay = (() => {
  const St = typeof Stages !== "undefined" ? Stages : require("./stages.js");
  const NAMES = ["timer", "map", "stage", "keys", "graph"];
  const TITLE = { timer: "Timer", map: "Mini map", stage: "Stage text", keys: "Keys", graph: "Speed graph" };
  const MARGIN = 40, H = 1080, X0 = MARGIN / 1920, Y0 = MARGIN / H;
  const PLACES = {
    timer: { ax: 0, ay: 0, x: X0, y: Y0, s: 1 }, map: { ax: 1, ay: 0, x: 1 - X0, y: Y0, s: 1 },
    stage: { ax: 0.5, ay: 0.5, x: 0.5, y: 0.28, s: 1 },
    keys: { ax: 0, ay: 1, x: X0, y: 1 - Y0, s: 1 }, graph: { ax: 1, ay: 1, x: 1 - X0, y: 1 - Y0, s: 1 },
  };
  const C = { ahead: "#ff9a2a", done: "rgba(200,204,210,.6)", plate: "rgba(12,14,17,.52)" };
  const KEYS = { W: 8, A: 512, S: 16, D: 1024, JUMP: 2, DUCK: 4 };
  const WINDOW = 8;      // seconds shown before and after, where a map has no stages
  const TEXT_FOR = 2.6;  // seconds the stage text stays
  const MAP_W = 600, MAP_H = 380, CAPTION = 34;
  const FONT = '"Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif';

  // ---------------------------------------------------------------- a run, ready to draw
  /**
   * run: x, y, z, vx, vy, yaw, buttons by tick; info: Stages.read; events: { map: fixes by id, timeline: { timer0, timer1,
   * move: { "id#n": tick }, marks: fixes by id } }. Fixes for the map hold for every run on it.
   */
  function model(run, info, events) {
    const n = run.x.length, dt = run.tick_interval || 0.015, tl = (events && events.timeline) || {};
    const stages = St.split(run, info, { ...((events && events.map) || {}), ...(tl.marks || {}) });
    const seen = {};
    for (const s of stages) { const k = seen[s.id] = (seen[s.id] || 0) + 1; s.move = `${s.id}#${k}`; s.found = s.from; }
    const inner = stages.flatMap(s => [...s.tries.map(t => ({ tick: t, retry: true })), ...s.jumps]);
    stages.forEach((s, i) => {  // the changes you moved, each between its neighbours
      const to = (tl.move || {})[s.move];
      if (i && to != null) s.from = Math.max(stages[i - 1].from + 1, Math.min((i + 1 < stages.length ? stages[i + 1].from : n) - 1, to));
    });
    stages.forEach((s, i) => { s.to = i + 1 < stages.length ? stages[i + 1].from : n; s.tries = []; s.jumps = []; });
    for (const e of inner) { const s = St.at(stages, e.tick); if (e.retry) s.tries.push(e.tick); else s.jumps.push(e); }
    const end = St.endTick(run, info), clamp = t => Math.max(0, Math.min(n - 1, t));
    const t0 = clamp(tl.timer0 ?? 0), t1 = Math.max(t0, clamp(tl.timer1 ?? end ?? n - 1));
    const hs = new Float32Array(n), yaw = new Float32Array(n), cut = new Uint8Array(n);
    for (let i = 0; i < n; i++) {
      hs[i] = Math.hypot(run.vx[i], run.vy[i]);
      yaw[i] = i ? yaw[i - 1] + ((((run.yaw[i] - yaw[i - 1]) % 360) + 540) % 360) - 180 : run.yaw[0];
      cut[i] = i && Math.hypot(run.x[i] - run.x[i - 1], run.y[i] - run.y[i - 1], run.z[i] - run.z[i - 1]) > St.FAR ? 1 : 0;
    }
    // how many stages: the map's own count, unless you changed what counts
    const numbers = [...info.places, ...info.zones].map(p => p.mark).filter(m => m && m.kind === "stage" && m.n != null).map(m => m.n);
    const edited = Object.values((events && events.map) || {}).concat(Object.values(tl.marks || {})).some(f => f.as);
    const own = stages.filter(s => s.kind === "stage").length;
    const total = !edited && numbers.length ? Math.max(own, new Set(numbers).size, ...numbers) : 0;
    // a map without stages: the mini map shows this much, about as far as the run gets in 3 seconds
    const reach = Math.round(3 / dt), far = [];
    for (let i = 0; i + reach < n; i += 10) far.push(Math.hypot(run.x[i + reach] - run.x[i], run.y[i + reach] - run.y[i]));
    far.sort((a, b) => a - b);
    const m = { run, n, dt, stages, t0, t1, end, hs, yaw, cut, total, half: Math.max(700, Math.min(9000, far[Math.floor(far.length * 0.8)] || 2000)), ground: null, cache: new Map() };
    for (const s of stages) s.box = bounds(m, s.from, s.to);
    return m;
  }
  function bounds(m, from, to) {
    const r = m.run, b = [1e9, 1e9, -1e9, -1e9];
    for (let i = from; i < to; i++) { b[0] = Math.min(b[0], r.x[i]); b[1] = Math.min(b[1], r.y[i]); b[2] = Math.max(b[2], r.x[i]); b[3] = Math.max(b[3], r.y[i]); }
    return b;
  }
  const at = (m, c, t) => {
    const i = Math.max(0, Math.min(m.n - 1, Math.floor(t))), j = Math.min(m.n - 1, i + 1), a = c[i];
    return m.cut[j] ? a : a + (c[j] - a) * Math.max(0, Math.min(1, t - i));
  };
  const clock = s => { const m = Math.floor(s / 60); return `${m}:${(s - m * 60).toFixed(3).padStart(6, "0")}`; };
  const elapsed = (m, t) => Math.max(0, Math.min(t, m.t1) - m.t0) * m.dt;
  const inStage = (m, s, t) => Math.max(0, Math.min(t, m.t1) - Math.max(s.from, m.t0)) * m.dt;

  // ---------------------------------------------------------------- the ground under the path, for the mini map
  /** The faces you can surf or stand on, from /api/map's data: x, y, z of three corners each, and how steep. */
  function ground(buf) {
    const h = new DataView(buf, 0, 40), nv = h.getUint32(8, true), ni = h.getUint32(12, true);
    const v = new Float32Array(buf, 40, nv * 3), ix = new Uint32Array(buf, 40 + nv * 12, ni), out = [];
    for (let i = 0; i + 2 < ni; i += 3) {
      const a = ix[i] * 3, b = ix[i + 1] * 3, c = ix[i + 2] * 3;
      const ux = v[b] - v[a], uy = v[b + 1] - v[a + 1], uz = v[b + 2] - v[a + 2], wx = v[c] - v[a], wy = v[c + 1] - v[a + 1], wz = v[c + 2] - v[a + 2];
      const nx = uy * wz - uz * wy, ny = uz * wx - ux * wz, nz = ux * wy - uy * wx, l = Math.hypot(nx, ny, nz);
      if (l < 1 || nz / l < 0.15) continue;  // walls and ceilings (faces go counter-clockwise seen from their front)
      out.push(v[a], v[a + 1], v[a + 2], v[b], v[b + 1], v[b + 2], v[c], v[c + 1], v[c + 2], nz / l < 0.7 ? 1 : 0);
    }
    return { v: new Float32Array(out) };
  }
  const NEAR = 350, UNDER = 700, OVER = 40;  // how far beside, below and above the path a face still counts
  /** The faces near the path of ticks from..to, drawn once: a canvas of `k` pixels a unit over box. */
  function groundOf(m, from, to, box, k) {
    const key = [from, to, k.toFixed(5)].join("|");
    if (m.cache.has(key)) return m.cache.get(key);
    const w = Math.max(1, Math.min(4096, Math.ceil((box[2] - box[0]) * k))), h = Math.max(1, Math.min(4096, Math.ceil((box[3] - box[1]) * k)));
    const c = document.createElement("canvas"); c.width = w; c.height = h;
    const x = c.getContext("2d"), v = m.ground.v, r = m.run, pts = [];
    const step = Math.max(4, Math.ceil((to - from) / 400));
    for (let i = from; i < to; i += step) pts.push(r.x[i], r.y[i], r.z[i]);
    for (const steep of [0, 1]) {
      x.beginPath();
      for (let i = 0; i < v.length; i += 10) {
        if (v[i + 9] !== steep) continue;
        const x0 = Math.min(v[i], v[i + 3], v[i + 6]) - NEAR, x1 = Math.max(v[i], v[i + 3], v[i + 6]) + NEAR;
        if (x1 < box[0] || x0 > box[2]) continue;
        const y0 = Math.min(v[i + 1], v[i + 4], v[i + 7]) - NEAR, y1 = Math.max(v[i + 1], v[i + 4], v[i + 7]) + NEAR;
        if (y1 < box[1] || y0 > box[3]) continue;
        const z0 = Math.min(v[i + 2], v[i + 5], v[i + 8]) - OVER, z1 = Math.max(v[i + 2], v[i + 5], v[i + 8]) + UNDER;
        let near = false;
        for (let p = 0; p < pts.length && !near; p += 3) near = pts[p] >= x0 && pts[p] <= x1 && pts[p + 1] >= y0 && pts[p + 1] <= y1 && pts[p + 2] >= z0 && pts[p + 2] <= z1;
        if (!near) continue;
        for (let q = 0; q < 9; q += 3) x[q ? "lineTo" : "moveTo"]((v[i + q] - box[0]) * k, (box[3] - v[i + q + 1]) * k);
        x.closePath();
      }
      x.fillStyle = steep ? "#ffffff" : "#8d939b"; x.fill("nonzero");
    }
    if (m.cache.size > 12) m.cache.delete(m.cache.keys().next().value);
    m.cache.set(key, c);
    return c;
  }

  // ---------------------------------------------------------------- pieces
  let family = FONT;
  const font = (x, size, w = 600) => { x.font = `${w} ${size}px ${family}`; };
  function txt(x, s, X, Y, size, o = {}) {  // o: a: align, w: weight, c: colour, mono: digits all as wide
    font(x, size, o.w); x.textBaseline = "alphabetic"; x.fillStyle = o.c || "#fff";
    x.shadowColor = "rgba(0,0,0,.75)"; x.shadowBlur = size * 0.16 * x.getTransform().a; x.shadowOffsetY = size * 0.03 * x.getTransform().a;
    if (o.mono) {
      const dw = x.measureText("0").width, cw = [...s].map(ch => /\d/.test(ch) ? dw : x.measureText(ch).width), W = cw.reduce((a, b) => a + b, 0);
      let q = o.a === "right" ? X - W : o.a === "center" ? X - W / 2 : X;
      x.textAlign = "center"; [...s].forEach((ch, i) => { x.fillText(ch, q + cw[i] / 2, Y); q += cw[i]; });
    } else { x.textAlign = o.a || "left"; x.fillText(s, X, Y); }
    x.shadowColor = "transparent"; x.shadowBlur = 0; x.shadowOffsetY = 0;
  }
  function plate(x, X, Y, W, Hh, r, c) { x.fillStyle = c || C.plate; x.beginPath(); x.roundRect(X, Y, W, Hh, r); x.fill(); }
  function polyline(x, a, b, px, py, colour, w, skip) {
    x.strokeStyle = colour; x.lineWidth = w; x.lineJoin = x.lineCap = "round"; x.beginPath();
    for (let i = a, pen = false; i <= b; i++) { x[pen && !(skip && skip[i]) ? "lineTo" : "moveTo"](px(i), py(i)); pen = true; }
    x.stroke();
  }

  // Each overlay: size(m, s, t) in units, and draw(x, m, s, t, w, h) in a box of that size. s: the stage at tick t.
  const loose = s => s.kind === "map";  // no stage to fit: what's around the player instead
  const fit = s => {
    const b = s.box, pad = Math.max(b[2] - b[0], b[3] - b[1]) * 0.06 + 140, w = b[2] - b[0] + 2 * pad, h = b[3] - b[1] + 2 * pad;
    return { k: Math.min(MAP_W / w, MAP_H / h), w, h, cx: (b[0] + b[2]) / 2, cy: (b[1] + b[3]) / 2 };
  };
  const caption = (m, s) => loose(s) ? "" : m.total && s.kind === "stage" && /^Stage \d+$/.test(s.label) ? `${s.label} of ${m.total}` : s.label;
  const PARTS = {
    timer: {
      size: (m, s) => [elapsed(m, m.n) >= 600 ? 324 : 290, loose(s) ? 60 : 92],
      draw(x, m, s, t, w, h, p) {
        const X = p.ax === 1 ? w : p.ax === 0.5 ? w / 2 : 0, a = ["left", "center", "right"][p.ax * 2];
        txt(x, clock(elapsed(m, t)), X, 50, 60, { mono: 1, w: 700, a });
        if (!loose(s)) txt(x, `${s.kind === "bonus" ? "Bonus" : "Stage"} ${inStage(m, s, t).toFixed(3)}`, X, 86, 28, { mono: 1, c: "rgba(255,255,255,.85)", w: 550, a });
      },
    },
    map: {
      size(m, s) {
        if (loose(s)) return [340, 340];
        const g = fit(s);
        return [Math.max(240, g.w * g.k), Math.max(150, g.h * g.k) + CAPTION];
      },
      draw(x, m, s, t, w, h, p) {
        const follow = loose(s), hh = follow ? h : h - CAPTION, r = m.run, T = Math.max(s.from, Math.min(s.to - 1, Math.floor(t)));
        const g = follow ? { k: w / 2 / m.half, cx: at(m, r.x, t), cy: at(m, r.y, t) } : fit(s);
        const PX = a => w / 2 + (a - g.cx) * g.k, PY = a => hh / 2 - (a - g.cy) * g.k;
        const span = Math.round(WINDOW / m.dt), from = follow ? Math.max(s.from, T - span) : s.from, to = follow ? Math.min(s.to, T + span + 1) : s.to;
        plate(x, 0, 0, w, hh, 12);
        x.save(); x.beginPath(); x.roundRect(0, 0, w, hh, 12); x.clip();
        if (m.ground) {
          let a = s.from, b = s.to, box = [g.cx - w / 2 / g.k, g.cy - hh / 2 / g.k, g.cx + w / 2 / g.k, g.cy + hh / 2 / g.k];
          if (follow) {  // in pieces of a few seconds, each with what's in view during it
            const piece = Math.round(4 / m.dt), i = Math.floor((T - s.from) / piece);
            a = Math.max(s.from, s.from + i * piece - span); b = Math.min(s.to, s.from + (i + 1) * piece + span);
            const q = bounds(m, s.from + i * piece, Math.min(s.to, s.from + (i + 1) * piece));
            box = [q[0] - m.half, q[1] - m.half, q[2] + m.half, q[3] + m.half];
          }
          const px = x.getTransform().a, c = groundOf(m, a, b, box, g.k * px);
          x.globalAlpha *= 0.2; x.drawImage(c, PX(box[0]), PY(box[3]), (box[2] - box[0]) * g.k, (box[3] - box[1]) * g.k); x.globalAlpha /= 0.2;
        }
        const X = i => PX(r.x[i]), Y = i => PY(r.y[i]);
        polyline(x, T, to - 1, X, Y, "rgba(0,0,0,.45)", 7, m.cut);
        polyline(x, from, T, X, Y, C.done, 3.5, m.cut);
        polyline(x, T, to - 1, X, Y, C.ahead, 4, m.cut);
        if (to === s.to) { x.fillStyle = C.ahead; x.beginPath(); x.arc(X(to - 1), Y(to - 1), 5.5, 0, 7); x.fill(); }
        x.save(); x.translate(PX(at(m, r.x, t)), PY(at(m, r.y, t))); x.rotate(-at(m, m.yaw, t) * Math.PI / 180);
        x.fillStyle = "#fff"; x.strokeStyle = "rgba(0,0,0,.8)"; x.lineWidth = 2; x.lineJoin = "round";
        x.beginPath(); x.moveTo(13, 0); x.lineTo(-8, 8); x.lineTo(-4, 0); x.lineTo(-8, -8); x.closePath(); x.stroke(); x.fill(); x.restore();
        x.restore();
        const c = caption(m, s);
        if (c) txt(x, c, p.ax === 1 ? w : p.ax === 0.5 ? w / 2 : 0, h - 4, 24, { a: ["left", "center", "right"][p.ax * 2], c: "rgba(255,255,255,.9)" });
      },
    },
    stage: {
      size: (m, s) => [Math.max(420, 60 * (s.label || "Stage 1").length), 140],
      draw(x, m, s, t, w, h, p, ghost) {
        const sec = (t - s.from) * m.dt;
        if (!s.label && !ghost) return;
        const a = ghost && (sec > TEXT_FOR || !s.label) ? 0.35 : Math.min(1, sec / 0.25 + (ghost ? 0.35 : 0)) * Math.min(1, Math.max(ghost ? 0.35 : 0, (TEXT_FOR - sec) / 0.8));
        if (!(a > 0)) return;
        x.globalAlpha *= a;
        txt(x, (s.label || "Stage text").toUpperCase(), w / 2, 88, 92, { a: "center", w: 750 });
        const i = m.stages.indexOf(s), q = m.stages[i - 1];
        if (q && q.label) txt(x, `${q.label} in ${inStage(m, q, s.from).toFixed(3)}`, w / 2, 134, 30, { a: "center", c: "rgba(255,255,255,.85)", w: 550 });
        x.globalAlpha /= a;
      },
    },
    keys: {
      size: () => [162, 150],
      draw(x, m, s, t) {
        const S = 50, G = 6, T = Math.max(0, Math.min(m.n - 1, Math.floor(t))), b = m.run.buttons;
        const key = (l, X, Y, W, Hh) => {
          let on = false; for (let j = Math.max(0, T - 3); j <= T; j++) if (b[j] & KEYS[l]) on = true;  // a one-tick press shows for four
          plate(x, X, Y, W, Hh, 8, on ? "rgba(255,255,255,.94)" : "rgba(12,14,17,.50)");
          x.strokeStyle = on ? "rgba(255,255,255,.95)" : "rgba(255,255,255,.35)"; x.lineWidth = 2; x.beginPath(); x.roundRect(X, Y, W, Hh, 8); x.stroke();
          font(x, l.length > 1 ? 17 : 26, 650); x.textAlign = "center"; x.textBaseline = "middle"; x.fillStyle = on ? "#111" : "rgba(255,255,255,.72)"; x.fillText(l, X + W / 2, Y + Hh / 2 + 1);
        };
        key("W", S + G, 0, S, S); key("A", 0, S + G, S, S); key("S", S + G, S + G, S, S); key("D", 2 * (S + G), S + G, S, S);
        key("DUCK", 0, 2 * (S + G), 78, 38); key("JUMP", 84, 2 * (S + G), 78, 38);
      },
    },
    graph: {
      size: () => [430, 170],
      draw(x, m, s, t, w, h) {
        plate(x, 0, 0, w, h, 12);
        const T = Math.max(s.from, Math.min(s.to - 1, Math.floor(t))), span = Math.round(WINDOW / m.dt), follow = loose(s);
        const from = follow ? Math.max(s.from, T - span) : s.from, to = follow ? Math.min(s.to - 1, T + span) : s.to - 1;
        const a0 = follow ? t - span : from, a1 = follow ? t + span : Math.max(from + 1, to);
        if (s.top == null) { let top = 0; for (let i = s.from; i < s.to; i++) top = Math.max(top, m.hs[i]); s.top = Math.max(500, Math.ceil(top / 500) * 500); }
        const gx = 16, gw = w - 32, gy = 16, gh = h - 32, PX = i => gx + gw * (i - a0) / (a1 - a0), PY = v => gy + gh * (1 - v / s.top);
        x.lineWidth = 1.5;
        const step = s.top > 2500 ? 1000 : 500;
        for (let v = step; v <= s.top; v += step) {
          x.strokeStyle = "rgba(255,255,255,.13)"; x.beginPath(); x.moveTo(gx, PY(v)); x.lineTo(gx + gw, PY(v)); x.stroke();
          if (v % 1000 === 0 || s.top <= 1000) { font(x, 17, 550); x.textAlign = "left"; x.textBaseline = "top"; x.fillStyle = "rgba(255,255,255,.5)"; x.fillText(v, gx + 2, PY(v) + 3); }
        }
        x.save(); x.beginPath(); x.rect(gx - 3, 0, gw + 6, h); x.clip();
        polyline(x, from, T, PX, i => PY(m.hs[i]), C.done, 3.5); polyline(x, T, to, PX, i => PY(m.hs[i]), C.ahead, 3.5); x.restore();
        const c = Math.max(from, Math.min(to, t));
        x.strokeStyle = "rgba(255,255,255,.8)"; x.lineWidth = 2; x.beginPath(); x.moveTo(PX(c), gy); x.lineTo(PX(c), gy + gh); x.stroke();
        x.fillStyle = "#fff"; x.beginPath(); x.arc(PX(c), PY(at(m, m.hs, c)), 7, 0, 7); x.fill();
      },
    },
  };

  // ---------------------------------------------------------------- places and frames
  const place = (places, name) => (places && places[name]) || PLACES[name];
  /** An overlay's box in units, in a frame W units wide: { x, y, w, h, s }. */
  function box(m, name, t, W, places) {
    const p = place(places, name), s = St.at(m.stages, Math.floor(t)), [w, h] = PARTS[name].size(m, s, t).map(v => v * p.s);
    return { x: p.x * W - p.ax * w, y: p.y * H - p.ay * h, w, h, s: p.s };
  }
  /** The place that keeps a box where it is: held at the side of the frame its middle is nearest. */
  function placeOf(b, W) {
    const side = (a, l, full) => { const c = (a + l / 2) / full; return c < 0.36 ? 0 : c > 0.64 ? 1 : 0.5; };
    const ax = side(b.x, b.w, W), ay = side(b.y, b.h, H), r = v => Math.round(Math.max(0, Math.min(1, v)) * 1e4) / 1e4;
    return { ax, ay, x: r((b.x + ax * b.w) / W), y: r((b.y + ay * b.h) / H), s: Math.round(b.s * 100) / 100 };
  }
  /** Draw the overlays in `on` ({ keys: true, … }) as they are at tick t, over a w×h frame. ghost: a name to show even where it's hidden. */
  function draw(x, w, h, m, t, o) {
    const k = h / H, W = w / k;
    t = Math.max(0, Math.min(m.n - 1, t)); family = o.font || FONT;
    const s = St.at(m.stages, Math.floor(t));
    for (const name of NAMES) {
      if (!o.on[name]) continue;
      const p = place(o.places, name), b = box(m, name, t, W, o.places);
      x.save(); x.scale(k, k); x.translate(b.x, b.y); x.scale(b.s, b.s);
      PARTS[name].draw(x, m, s, t, b.w / b.s, b.h / b.s, p, o.ghost === name || o.ghost === true);
      x.restore();
    }
  }
  /** The tick shown in frame i of a video: SVR's picture is `lag` seconds behind the game's ticks. */
  const tickOf = (i, fps, lag, dt) => (i / fps - lag) / dt;

  /**
   * A frame's pixels, packed for the way to FFmpeg (compose.rs unpacks): most of it is empty, and sending it whole takes
   * most of the time. Words of 32 bits: n, then the pixel that n repeat; or n with its top bit set, then n pixels as they are.
   */
  function pack(rgba) {
    const p = new Uint32Array(rgba.buffer, rgba.byteOffset, rgba.byteLength / 4), n = p.length, out = new Uint32Array(n + 2 + (n >> 1));
    let o = 0, lit = -1;  // where the pixels sent as they are started
    for (let i = 0; i < n;) {
      const v = p[i]; let j = i + 1;
      while (j < n && p[j] === v) j++;
      if (j - i < 3) { if (lit < 0) { lit = o; out[o++] = 0x80000000; } for (; i < j; i++) { out[o++] = v; out[lit]++; } } else { out[o++] = j - i; out[o++] = v; lit = -1; i = j; }
    }
    return new Uint8Array(out.buffer, 0, o * 4);
  }

  // ---------------------------------------------------------------- what the event track shows
  /** The run's events in order: { type: "stage" | "retry" | "inside" | "timer0" | "timer1", tick, … }. */
  function events(m) {
    const out = [];
    m.stages.forEach((s, i) => {
      out.push({ type: "stage", tick: s.from, id: s.id, move: s.move, label: s.label, kind: s.kind, first: i === 0, from: s.from, to: s.to, found: s.found });
      for (const t of s.tries) out.push({ type: "retry", tick: t, label: s.label });
      for (const j of s.jumps) out.push({ type: "inside", tick: j.tick, id: j.id });
    });
    out.push({ type: "timer0", tick: m.t0 }, { type: "timer1", tick: m.t1 });
    return out;
  }
  return { NAMES, TITLE, PLACES, MARGIN, H, model, ground, draw, box, placeOf, tickOf, pack, clock, events };
})();
if (typeof module !== "undefined") module.exports = Overlay;
