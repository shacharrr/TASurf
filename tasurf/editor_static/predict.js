// The instant prediction: where edited inputs take the run, worked out here in the editor within a frame or
// two of the edit, while the game's exact preview is on its way (as Bunnymod XT's TAS editor does: predict
// at once, then replace the prediction with the exact path).
//
// It finds the first tick whose inputs differ from the newest exact path (the preview or the last run), starts from
// that path's exact state the tick before, and plays the new inputs with TASurf's copy of CS:S's movement: the Rust
// crate rust/movement, here as WebAssembly (movement.wasm, see its page.rs). This file gives it the map, the paths and
// the timeline, a few milliseconds a frame, nearest ticks first, so a drag shows its effect at once.
//
// It can't see displacements, props, moving brushes or map logic, so the game's preview replaces it.
//
// It reads the page's state (S) and calls valueAt, render and later-style scheduling of its own.
"use strict";
(() => {
  const IN = { attack: 1, jump: 2, duck: 4, forward: 8, back: 16, use: 32, turnleft: 128, turnright: 256,
    moveleft: 512, moveright: 1024, attack2: 2048, reload: 8192, walk: 131072 };
  const SIGN = { forward: [1, 0], back: [-1, 0], moveleft: [0, -1], moveright: [0, 1] };
  const DEFAULT_MOVE = { dt: 0.015, gravity: 800, airaccelerate: 150, accelerate: 5, friction: 4, stopspeed: 75,
    maxspeed: 250, maxvelocity: 3500, stepsize: 18, bounce: 0, bunnyhop: 1 };  // bunnyhop: sv_enablebunnyhopping
  const OUT_ROW = 12, EVENTS = [null, "push", "teleport"];

  const W = { name: null, ready: false, loading: false, error: null };  // the map: what the player collides with
  const J = { key: null, job: null, wait: null };                         // the prediction being worked out
  let R = null;  // its result so far

  // ---------------------------------------------------------------- the movement (rust/movement/src/page.rs)
  let C = null, compiling = null;  // the module's functions, once it's there
  async function compile() {
    const r = await fetch("/movement.wasm");
    if (!r.ok) throw new Error(`movement.wasm: HTTP ${r.status}`);
    C = (await WebAssembly.instantiate(await r.arrayBuffer(), {})).instance.exports;
  }
  const view = (at, n) => new Float64Array(C.memory.buffer, at, n);  // a call can move the memory: always a new view
  const settings = r => { const M = Object.assign({}, DEFAULT_MOVE, r.move || {}); return Object.keys(DEFAULT_MOVE).map(k => +M[k]); };
  function send(numbers) { view(C.buffer(numbers.length), numbers.length).set(numbers); }
  const PATHS = new Map();  // the exact paths the module holds: run -> id
  let nextPath = 1;
  function pathId(r) {
    if (PATHS.has(r)) return PATHS.get(r);
    for (const [old, id] of PATHS) if (old !== S.pv && old !== S.run && old !== S.line) { C.drop_path(id); PATHS.delete(old); }
    const cols = [r.x, r.y, r.z, r.vx, r.vy, r.vz, r.base_vx, r.base_vy, r.base_vz, r.yaw, r.fwd, r.side, r.buttons, r.on_ground, r.ducked];
    const set = settings(r), n = r.x.length, w = cols.length, out = view(C.buffer(set.length + n * w), set.length + n * w);
    out.set(set);
    cols.forEach((c, i) => { for (let t = 0, at = set.length + i; t < n; t++, at += w) out[at] = c[t]; });
    const id = nextPath++;
    C.load_path(id); PATHS.set(r, id);
    return id;
  }

  async function load(name) {
    Object.assign(W, { name, ready: false, loading: true, error: null });
    try {
      if (!C) await (compiling = compiling || compile().catch(e => { compiling = null; throw e; }));
      const r = await fetch("/api/mapclip?name=" + encodeURIComponent(name));
      if (!r.ok) {
        let msg = `HTTP ${r.status}`;
        try { msg = (await r.json()).error || msg; } catch (e) { /* not JSON */ }
        throw new Error(msg);
      }
      const data = new Uint8Array(await r.arrayBuffer());
      if (W.name !== name) return;
      const at = C.buffer(Math.ceil(data.length / 8));
      new Uint8Array(C.memory.buffer, at, data.length).set(data);
      if (!C.load_world(data.length)) throw new Error("not the map's collision data");
      W.ready = true; W.gen = (W.gen || 0) + 1;  // a new world: what was worked out with the old one is stale
    } catch (e) {
      if (W.name === name) W.error = String(e.message || e);
    }
    if (W.name === name) { W.loading = false; J.key = null; render(); }
  }

  // ---------------------------------------------------------------- the inputs and where to start
  // this timeline's inputs, a row a tick, as the baker makes them: yaw (unwrapped), forward, side, buttons, then an
  // auto-strafe range's offset, heading and swing (NaN: none)
  const IN_ROW = 7;
  function inputsNow() {
    const n = S.norm.length, rows = new Float64Array(n * IN_ROW);
    const each = (r, f) => { for (let t = Math.max(0, r.from); t < Math.min(n, r.to); t++) f(t * IN_ROW); };
    for (let t = 0; t < n; t++) { rows[t * IN_ROW] = valueAt(S.norm.yaw, t); rows.fill(NaN, t * IN_ROW + 4, (t + 1) * IN_ROW); }
    for (const r of S.norm.keys) {
      const bit = IN[r.key] !== undefined ? IN[r.key] : /^bit\d+$/.test(r.key) ? 2 ** +r.key.slice(3) | 0 : 0;
      const sg = SIGN[r.key] || [0, 0], mag = r.value !== undefined && r.value !== null ? +r.value : S.norm.move_speed;
      each(r, at => { rows[at + 1] += sg[0] * mag; rows[at + 2] += sg[1] * mag; rows[at + 3] |= bit; });
    }
    const given = v => v !== undefined && v !== null;
    for (const r of S.norm.strafe || []) {
      each(r, at => {
        rows[at + 4] = +r.offset || 0;
        if (given(r.heading)) rows[at + 5] = +r.heading;
        if (given(r.swing)) rows[at + 6] = +r.swing;
      });
    }
    return { n, rows };
  }
  // from tick 0: the timeline's own start (when it's written in it). False when it isn't.
  function startAtZero(r) {
    const s = S.doc && S.doc.start;
    if (!s || typeof s !== "object" || !Array.isArray(s.origin)) return false;
    send([...settings(r), ...s.origin.map(Number), ...(Array.isArray(s.velocity) ? s.velocity.map(Number) : [0, 0, 0]), s.on_ground !== false ? 1 : 0]);
    C.start_at();
    return true;
  }
  // what changed since the prediction was made: the inputs (S.ver), the exact paths, the map, whether it's wanted
  const keyNow = simulate => [S.norm, S.ver, S.pv, S.run, W.ready, W.name, simulate, !!C];
  function begin(simulate) {
    R = null; J.job = null; J.best = null; J.changed = new Map(); J.n = S.norm.length;
    if (!C) return;
    const inp = inputsNow(), startsInAir = !!(S.doc && S.doc.start && S.doc.start.on_ground === false);
    let best = null;
    const paths = [S.pv, S.run].filter(r => r && r.fwd && r.x && r.x.length).map(r => [r, pathId(r)]);
    send(inp.rows);
    C.load_inputs(S.norm.autobhop ? 1 : 0);
    for (const [r, id] of paths) {
      const k = C.first_change(id, startsInAir ? 1 : 0);
      J.changed.set(r, k);
      if (!best || k > best.k) best = { r, id, k };
    }
    J.best = best;
    if (!simulate || !W.ready || !best || best.k >= inp.n) return;  // not wanted, no map, nothing to go on, or nothing changed
    if (best.k > 0) C.start_from_path(best.id, best.k); else if (!startAtZero(best.r)) return;
    R = { from: best.k, ref: best.r, x: [], y: [], z: [], vx: [], vy: [], vz: [], hspeed: [], ground: [], lost: [], events: [], done: false,
      yaw: [], side: [], buttons: [] };  // what it plays (auto-strafe: its own aim, straight: its A or D, auto bhop: its jumps)
    J.job = { t: best.k, n: inp.n };
  }
  function work(budget) {
    const j = J.job; if (!j || !R) return;
    const stop = performance.now() + budget;
    while (j.t < j.n) {
      const played = C.advance(64), o = view(C.out(), played * OUT_ROW);
      if (!played) break;
      for (let i = 0; i < o.length; i += OUT_ROW, j.t++) {
        R.x.push(o[i]); R.y.push(o[i + 1]); R.z.push(o[i + 2]);
        R.vx.push(o[i + 3]); R.vy.push(o[i + 4]); R.vz.push(o[i + 5]);
        R.hspeed.push(Math.hypot(o[i + 3], o[i + 4])); R.ground.push(o[i + 6]); R.lost.push(o[i + 7]);
        R.yaw.push(o[i + 8]); R.side.push(o[i + 9]); R.buttons.push(o[i + 10]);
        if (o[i + 11]) R.events.push([j.t, EVENTS[o[i + 11]]]);
      }
      if (performance.now() > stop) break;
    }
    R.done = j.t >= j.n;
    R.version = (R.version || 0) + 1;
  }
  function schedule() {
    if (J.wait) return;
    let raf, to;
    const go = () => {
      cancelAnimationFrame(raf); clearTimeout(to); J.wait = null;
      if (!R || R.done) return;
      work(6);
      render();
      if (R && !R.done) schedule();
    };
    J.wait = true; raf = requestAnimationFrame(go); to = setTimeout(go, 40);
  }
  // The page calls this whenever it draws: start again when something changed, carry on otherwise. Without
  // simulate (the prediction turned off) it still tells which exact paths these inputs differ from.
  function update(simulate = true) {
    if (!S.norm) return;
    if (simulate && W.name !== S.norm.map && !W.loading) load(S.norm.map);
    const key = keyNow(simulate);
    if (J.key && key.every((k, i) => k === J.key[i])) return;
    J.key = key;
    begin(simulate);
    if (R) { work(8); schedule(); }  // the first ticks now, in this frame
  }

  // A faster yaw for ticks from..to - 1, their keys as they are, that ends in the same place going the same way (rust/movement's
  // Problem::best_yaw). { points: [[tick, yaw]], before, after: { speed, ticks } }, or { error } saying why not.
  const TRIES = 6000;  // under two seconds for a long ramp (docs/research/steering-benchmark.md)
  function improve(from, to) {
    const error = cantSolve(from, to);
    if (error) return { error };
    const n = C.improve(J.best.id, J.best.k, from, to, TRIES);
    if (!n) return { error: "found nothing faster that ends in the same place" };
    const o = view(C.out(), 4);
    return { points: keysFound(4, n), before: { speed: o[0], ticks: o[1] }, after: { speed: o[2], ticks: o[3] } };
  }
  // A yaw for ticks from..to - 1, their keys as they are, that ends where run r was on that tick, going the same way as
  // fast (rust/movement's yaw_back). { points: [[tick, yaw]], before, after: how far from it they end }, or { error }.
  const BACK_TRIES = 2000, NEAR = 16;  // docs/research/back-to-your-line.md; units that still count as back
  function rejoin(from, to, r) {
    const error = cantSolve(from, to);
    if (error) return { error };
    if (to > r.x.length) return { error: `your line ends at tick ${r.x.length - 1}: select ticks before that` };
    const n = C.rejoin(J.best.id, J.best.k, from, to, pathId(r), BACK_TRIES), [before, after] = n ? view(C.out(), 2) : [];
    if (!n) return { error: "these ticks already end as near your line as they can" };
    if (after > NEAR) return { error: `can't get back to your line in these ticks (${Math.round(after)} u off): select more, or undo the edit` };
    return { points: keysFound(2, n), before, after };
  }
  // A yaw for ticks from..to - 1 that turns by so many degrees (left positive) with A held, D to the right, evenly, which
  // loses the least (rust/movement's turn_by). { points: [[tick, yaw]], before, after: the speed they end with, most: the
  // turn that gains the most }, or { error, most }.
  const SHORTEST_TURN = 5;
  function turn(from, to, degrees) {
    const error = cantSolve(from, to, SHORTEST_TURN);
    if (error) return { error };
    const n = C.turn(J.best.id, J.best.k, from, to, S.norm.move_speed, degrees), [before, after, most] = view(C.out(), 3);
    if (!n) return { error: `can't turn ${Math.round(Math.abs(degrees))}° in these ticks`, most };
    return { points: keysFound(3, n), before, after, most };
  }
  function cantSolve(from, to, fewest = 20) {
    update(false); J.key = null;  // the module holds the inputs as they are now; what was predicted is worked out again
    if (!W.ready || !J.best || J.best.k < 1) return "it needs the map and a preview or run of this timeline first";
    return from < 1 || to - from < fewest ? `select at least ${fewest} ticks, after the first one` : null;
  }
  function keysFound(at, n) {
    const o = view(C.out(), at + 2 * n);
    return Array.from({ length: n }, (_, i) => [o[at + 2 * i], Math.round(o[at + 2 * i + 1] * 1e4) / 1e4]);
  }

  // For checking the movement against the game (from the console): replay a run's own inputs from tick k (1 or later)
  // on, with err how far each tick ends from where the game put the player.
  function replay(r, k, ticks) {
    if (!W.ready || k < 1 || k >= r.x.length) return null;
    const id = pathId(r), n = C.replay(id, k, ticks), o = view(C.out(), n * OUT_ROW).slice();
    return Array.from({ length: n }, (_, i) => {
      const t = k + i, q = o.subarray(i * OUT_ROW, (i + 1) * OUT_ROW);
      return { t, pos: [q[0], q[1], q[2]], vel: [q[3], q[4], q[5]], ground: !!q[6], lost: q[7], ev: EVENTS[q[11]],
        err: Math.hypot(q[0] - r.x[t], q[1] - r.y[t], q[2] - r.z[t]) };
    });
  }

  // The speed an exact path (a run or a preview) lost hitting things, per tick: each tick played again from the
  // state the game left after the tick before, with the inputs it played. A tick that doesn't come out where
  // the game put the player, at the game's velocity (something here the game doesn't have, or the other way,
  // or a rounding the game didn't make), counts as nothing.
  // Worked out a slice at a time, the page drawn again as it goes: { lost, t: ticks done so far, done }.
  const LOSS = new WeakMap();
  function losses(r) {
    if (!S.norm || !r || !r.fwd || !r.x || !r.x.length) return null;
    if (W.name !== S.norm.map) { if (!W.loading) load(S.norm.map); return null; }
    if (!W.ready) return null;
    let c = LOSS.get(r);
    if (!c || c.world !== W.gen) { c = { lost: new Float32Array(r.x.length), t: 0, stamina: 0, world: W.gen, done: false }; LOSS.set(r, c); }
    if (!c.done && !c.wait) {
      const go = () => { c.wait = false; lossWork(r, c, 6); if (!c.done) { c.wait = true; setTimeout(go, 16); } render(); };
      lossWork(r, c, 4);
      if (!c.done) { c.wait = true; setTimeout(go, 16); }
    }
    return c;
  }
  function lossWork(r, c, budget) {
    const stop = performance.now() + budget, n = r.x.length, id = pathId(r);
    while (c.t < n) {
      const to = Math.min(n, c.t + 64);
      c.stamina = C.losses(id, c.t, to, c.stamina);
      c.lost.set(view(C.out(), to - c.t), c.t);
      c.t = to;
      if (performance.now() > stop) break;
    }
    c.done = c.t >= n;
  }

  window.Predict = {
    update, losses, improve, rejoin, turn,
    result: () => R,
    // what to say about it: loading, why there's none, or where it starts
    status: () => W.loading ? "loading the map's brushes…" : W.error ? `no prediction: ${W.error}` : !R ? "" :
      `predicted from tick ${R.from}${R.done ? "" : "…"}`,
    // whether these inputs differ from what an exact path played (so it isn't their result, whatever the hash says yet)
    differs: r => !!(r && J.changed && J.changed.has(r) && J.changed.get(r) < Math.min(r.x.length, J.n)),
    // whether an exact path played these very inputs (all of them it covers), whatever its hash says
    matches: r => !!(r && J.changed && J.changed.has(r) && J.changed.get(r) >= Math.min(r.x.length, J.n)),
    world: W, replay,
  };
})();
