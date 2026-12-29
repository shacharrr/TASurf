// The Moves panel: the run as a list of moves (moves.js), and a card to change the selected one or any ticks: which side
// key, how far it turns, the most speed, back to the line. A change shows on the path at once, as a new line you keep or
// discard. Uses the page's globals (index.html): S, applyOp, pathNow, Predict.
"use strict";
(() => {
  const KIND = { ground: "Ground", air: "Air", ramp: "Ramp" };
  const NEAR = 6;            // ticks: a selection this close to a move's ends is that move (moves.js finds them to about this)
  const SWING = 3;           // degrees an auto-strafe swings past its direction, until you say otherwise
  const ADDED = 66;          // ticks a new move starts with: a second
  const FEWEST = 5;          // ticks a turn needs
  const nice = v => Math.round(v).toLocaleString("en-US");
  const seconds = ticks => (ticks * dtTick()).toFixed(3);
  const wrapped = deg => deg - 360 * Math.round(deg / 360);

  // ---------------------------------------------------------------- the moves of the path these inputs take
  const LIST = { key: null, moves: [], path: null };
  function moves() {
    const p = pathNow();
    if (!p) { LIST.key = null; LIST.path = null; return LIST.moves = []; }
    // while the prediction runs the last list stays: half a path would make the rows jump
    if (!p.done || (LIST.key && p.key.every((k, i) => k === LIST.key[i]))) return LIST.moves;
    LIST.key = p.key; LIST.path = p;
    return LIST.moves = Moves.find(p, gravityTick());
  }
  const nameOf = (m, i) => (i === 0 && m.kind === "ground" ? "Start" : KIND[m.kind]);
  function picked() {  // the index of the move that is the selection, or -1
    if (!S.range) return -1;
    if (open() && P.what !== "back") return LIST.moves.findIndex(m => Math.abs(m.from - P.from) <= NEAR);  // its end moves with the new line
    return LIST.moves.findIndex(m => Math.abs(m.from - S.range[0]) <= NEAR && Math.abs(m.to - 1 - S.range[1]) <= NEAR);
  }
  function select(i) {
    const m = LIST.moves[i]; if (!m) return;
    S.range = [m.from, m.to - 1]; S.sel = null; S.tick = clampTick(m.from);
    const v = S.view, len = m.to - m.from;
    if (m.from < v.start || m.to > v.start + v.span) {
      const span = Math.max(v.span, len * 1.3);
      S.view = { start: m.from - (span - len) / 2, span };
    }
    showOnPath(m);
    render();
  }
  // The top view closer in, when the move is too small to see in it or outside it
  function showOnPath(m) {
    const p = LIST.path, w = PV.el.clientWidth, h = PV.el.clientHeight, box = [Infinity, Infinity, -Infinity, -Infinity];
    if (!p || !w || !h) return;
    for (let t = m.from; t < Math.min(m.to, p.n); t++) {
      box[0] = Math.min(box[0], p.x(t)); box[1] = Math.min(box[1], p.y(t)); box[2] = Math.max(box[2], p.x(t)); box[3] = Math.max(box[3], p.y(t));
    }
    const [x0, y0, x1, y1] = box, size = Math.max(x1 - x0, y1 - y0, 200);
    if (!Number.isFinite(size)) return;
    const seen = Math.abs((x0 + x1) / 2 - PV.cx) * PV.scale < w / 2 && Math.abs((y0 + y1) / 2 - PV.cy) * PV.scale < h / 2;
    if (seen && size * PV.scale > 0.25 * h) return;
    PV.cx = (x0 + x1) / 2; PV.cy = (y0 + y1) / 2;
    PV.scale = 0.5 * Math.min(w, h) / size;
  }
  function step(by) {
    if (!moves().length) return;
    const i = picked(), at = S.range ? (i >= 0 ? i : Moves.at(LIST.moves, S.range[0])) + by : Moves.at(LIST.moves, S.tick);
    select(Math.max(0, Math.min(LIST.moves.length - 1, at)));
  }
  // The ticks to work on, [from, to): the selection, else the move at the cursor, which gets selected
  function chosen() {
    if (!S.norm) return null;
    if (!S.range) select(Moves.at(moves(), S.tick));
    if (!S.range) { status("select some ticks first (drag over the yaw row)", "warn"); return null; }
    return [S.range[0], S.range[1] + 1];
  }

  // ---------------------------------------------------------------- the path's numbers
  function headingBefore(t) {  // the direction of travel before tick t, else the yaw there
    const p = pathNow(), i = Math.max(0, t - 1);
    if (p && i < p.n && p.hspeed(i) >= 1) return Math.atan2(p.vy(i), p.vx(i)) * 180 / Math.PI;
    return wrapped(yawAt(Math.min(t, S.norm.length - 1)));
  }
  const speedAt = t => { const p = pathNow(); return p && t >= 0 && t < p.n ? p.hspeed(t) : null; };
  function turned(from, to) {  // how far the direction of travel turns over the ticks (null: not known)
    const p = pathNow(); if (!p || to > p.n) return null;
    let sum = 0, last = null;
    for (let t = Math.max(0, from - 1); t < to; t++) {
      if (p.hspeed(t) < 1) continue;
      const h = Math.atan2(p.vy(t), p.vx(t)) * 180 / Math.PI;
      if (last !== null) sum += wrapped(h - last);
      last = h;
    }
    return sum;
  }
  // The turn that gains the most in open air: atan(30 / speed) a tick
  function bestTurn(from, to) {
    const v = speedAt(Math.max(0, from - 1));
    return v ? Math.atan(30 / v) * 180 / Math.PI * (to - from) : 90;
  }
  function onRamp(from, to) {
    let n = 0;
    for (const m of LIST.moves) if (m.kind === "ramp") n += Math.max(0, Math.min(to, m.to) - Math.max(from, m.from));
    return n * 2 > to - from;
  }

  // ---------------------------------------------------------------- a new line, until you keep or discard it
  // { what: "turn" | "faster" | "back" | "add", from, to, start: the inputs before it, base: the inputs its turn starts from,
  //   line: S.line before it, was: { speed, ticks }, heading, deg, how, swing, note, ver: S.ver it left the inputs at }
  let P = null;
  const open = () => P !== null && P.ver === S.ver;
  function propose(what, from, to) {
    const start = snapshot();
    return { what, from, to, start, base: start, line: S.line, heading: headingBefore(from), how: null, swing: SWING,
      was: { speed: speedAt(what === "add" ? from - 1 : to - 1), ticks: to - from }, note: "", ver: null };
  }
  function keep() {
    if (!open()) return;
    if (P.what === "faster") S.line = null;  // the faster line is yours now: back to my line means this one
    P = null; render(); status("kept", "good");
  }
  function discard() {
    if (!open()) return false;
    const { start, line } = P;
    P = null;
    if (S.undo[S.undo.length - 1] === start) S.undo.pop();
    restore(start); S.line = line;
    if (S.range) S.range = S.range.map(clampTick);
    status("back to how it was");
    return true;
  }

  // Works the yaw out from the inputs of a snapshot, not the ones shown now
  function solveFrom(snap, search) {
    const shown = snapshot();
    Object.assign(S.norm, JSON.parse(snap));
    try { return search(); } finally { Object.assign(S.norm, JSON.parse(shown)); }
  }
  // Turn: one key and an even turn, or swings between A and D. Swings when the turn is gentler than half the one that gains
  // the most (one key would lose over a quarter of the speed), never on a ramp by itself: there a key holds you on.
  // (docs/research/moves.md)
  async function applyTurn(p, deg) {
    const n = p.to - p.from;
    const r = solveFrom(p.base, () => Predict.turn(p.from, p.to, deg));
    const most = r.most ? Math.abs(r.most) : bestTurn(p.from, p.to);
    const how = p.how || (!onRamp(p.from, p.to) && Math.abs(deg) < most / 2 ? "swing" : "key");
    const blind = r.most === undefined && !p.how && p.what !== "add";  // no map or path to work it out from
    if (r.error && (how === "key" || blind)) { p.note = r.error; status(r.error, "warn"); render(); return false; }
    const op = how === "key" ? { op: "yaw", from: p.from, to: p.to, points: r.points, hold: deg >= 0 ? "A" : "D" }
      : { op: "strafe", from: p.from, to: p.to, heading: Math.round((p.heading + deg) * 100) / 100, swing: p.swing };
    const first = P !== p && p.what !== "add";
    if (!await applyOp(op, { quiet: true, over: first ? null : p.base })) return false;
    p.deg = deg; p.playing = how; p.ver = S.ver;
    if (how === "key" && p.what !== "add") S.adMoved = sidesChanged(JSON.parse(p.base).keys);
    p.note = [most <= 180 ? `${Math.round(most)}° gains the most here` : "", how === "key" ? sidesText() : ""].filter(Boolean).join(". ");
    P = p;
    S.range = [p.from, p.from + n - 1];
    render();
    return true;
  }
  // One solve at a time, the latest wish next: the slider can move faster than the answers come
  let wish = null, working = false;
  async function turnTo(deg, change = {}) {
    wish = { deg, change };
    if (working) return;
    working = true;
    try {
      while (wish) {
        const { deg: d, change: c } = wish; wish = null;
        let p = open() && (P.what === "turn" || P.what === "add") ? P : null;
        if (!p) {
          const range = chosen(); if (!range) return;
          if (range[0] < 1 || range[1] - range[0] < FEWEST) { status(`a turn needs at least ${FEWEST} ticks, after the first one`, "warn"); return; }
          await flush();
          p = propose("turn", ...range);
        }
        Object.assign(p, c);
        await applyTurn(p, d);
      }
    } finally { working = false; }
  }
  // Add a move: a second more at the end, straight on, the card open to turn it
  async function add() {
    if (!S.norm || working) return;
    working = true;
    try {
      await flush();
      const p = propose("add", S.norm.length, S.norm.length + ADDED);
      if (!await grow(p, 0) && S.norm.length !== p.from) undo();  // longer, but nothing to play there
    } finally { working = false; }
  }
  async function grow(p, deg) {  // the timeline as long as the new move wants it, then its turn again
    if (!await applyOp({ op: "length", length: p.to }, { quiet: true, over: P === p ? p.start : null })) return false;
    p.base = snapshot(); p.was.ticks = 0;
    if (!await applyTurn(p, deg)) return false;
    S.tick = p.from;
    if (p.to > S.view.start + S.view.span) S.view = { start: p.to + S.view.span * 0.05 - S.view.span, span: S.view.span };
    render();
    return true;
  }
  async function setLength(n) {
    n = Math.round(n); if (!(n >= FEWEST) || !S.range || working) { render(); return; }
    const from = S.range[0];
    if (open() && P.what === "add") {
      working = true;
      try { P.to = P.from + n; await grow(P, P.deg); } finally { working = false; }
    } else if (await applyOp({ op: "length", length: from + n })) { S.range = [from, from + n - 1]; render(); }
  }

  // Most speed and Back to my line search over the keys as they are; both hold the page while they look
  function searchable() {
    const range = chosen(); if (!range) return null;
    const from = range[0], to = Math.min(range[1], S.norm.length - 1);
    if ((S.norm.strafe || []).some(r => r.from < to && r.to > from)) {
      status("auto-strafe aims some of these ticks: write it as keys first", "warn"); return null;
    }
    return [from, to];
  }
  async function search(what, doing, find, done) {
    const range = searchable(); if (!range || working) return;
    working = true;
    try {
      await flush();
      const [from, to] = range, p = propose(what, from, to);
      status(doing);
      await new Promise(ok => setTimeout(ok, 30));  // so that it's seen
      const r = find(from, to);
      if (r.error) { status(r.error, "warn"); render(); return; }
      const cut = what === "faster" ? Math.max(0, Math.round(r.before.ticks - r.after.ticks)) : 0;  // sooner there: so is what comes after
      if (!await applyOp({ op: "yaw", from, to, points: r.points, cut }, { quiet: true })) return;
      p.to = to - cut; p.note = done(r); p.ver = S.ver; P = p;
      S.range = [from, p.to - 1]; render(); status(p.note, "good");
    } finally { working = false; }
  }
  // docs/research/steering-benchmark.md
  const faster = () => search("faster", "looking for a faster yaw…", (from, to) => Predict.improve(from, to),
    r => `${((r.before.ticks - r.after.ticks) * dtTick()).toFixed(3)} s sooner, ending in the same place`);
  const myLine = () => S.line || (S.run && S.norm && S.run.x.length === S.norm.length ? S.run : null);  // of another length, its ticks aren't these
  // docs/research/back-to-your-line.md
  function back() {
    const line = myLine();
    if (!line) { status("it needs the path from before your edit: a preview or a run", "warn"); return; }
    return search("back", "looking for a way back to your line…", (from, to) => Predict.rejoin(from, to, line),
      r => `ends ${r.after.toFixed(1)} u from your line, it was ${r.before.toFixed(1)} u off`);
  }
  // Hold A, or D, on all of the ticks, the yaw as it is
  function setSide(key) {
    const range = chosen(); if (!range) return;
    const [from, to] = range, before = keysNow(), out = [];
    pushUndo();
    for (const r of S.norm.keys) {
      if ((r.key !== "moveleft" && r.key !== "moveright") || r.to <= from || r.from >= to) { out.push(r); continue; }
      if (r.from < from) out.push({ ...r, to: from });
      if (r.to > to) out.push({ ...r, from: to });
    }
    S.norm.keys = [...out, { key, from, to }];
    mergeRanges(); markByHand(before); changed();
  }
  function removeStrafe() {
    const r = S.range && strafeAt(S.range[0]); if (!r) return;
    pushUndo(); S.norm.strafe = S.norm.strafe.filter(o => o !== r); changed();
    status("auto-strafe removed: your own yaw plays there");
  }

  // ---------------------------------------------------------------- drawing it
  const speeds = (a, b) => `${a === null ? "–" : nice(a)} <i>→</i> ${b === null ? "–" : nice(b)}`;
  let drawn = null;
  function drawRows(list, on, after) {
    const here = list.length ? Moves.at(list, S.tick) : -1, key = [LIST.key, on, after, here, list.length];
    if (drawn && key.every((k, i) => k === drawn[i])) return;
    const jump = !drawn || drawn[1] !== on || drawn[2] !== after || drawn[3] !== here;
    drawn = key;
    const p = LIST.path, speed = t => (t < p.n ? p.hspeed(t) : null);
    const rows = list.map((m, i) => `<button class="mv ${m.kind}${i === on ? " on" : ""}${i === here ? " here" : ""}" data-move="${i}" ` +
      `title="${nameOf(m, i)}, ticks ${m.from}–${m.to - 1}"><i class="sq"></i><span>${nameOf(m, i)}</span>` +
      `<span class="len">${((m.to - m.from) * dtTick()).toFixed(2)} s</span><span class="sp">${speeds(speed(Math.max(0, m.from - 1)), speed(m.to - 1))}</span></button>`);
    $("moverows").innerHTML = rows.slice(0, after + 1).join("") ||
      (list.length ? "" : `<div class="note">The moves show once the game has played this timeline: press P for a preview.</div>`);
    $("moverows2").innerHTML = rows.slice(after + 1).join("");
    if (!jump) return;
    const row = document.querySelector(!S.range ? ".mv.here" : on >= 0 ? ".mv.on" : "#moverows .mv:last-child");
    if (row) row.scrollIntoView({ block: "nearest" });
    if (S.range) $("movecard").scrollIntoView({ block: "nearest" });
  }
  const setValue = (id, v) => { const el = $(id); if (document.activeElement !== el && el.value !== String(v)) el.value = v; };
  function drawCard(on) {
    const card = $("movecard"), show = !!S.range && S.range[1] > S.range[0];
    card.hidden = !show;
    if (!show) return;
    const from = S.range[0], to = S.range[1] + 1, mine = open(), n = to - from, aimed = strafeAt(from);
    card.classList.toggle("joined", on >= 0);
    $("cardhead").hidden = on >= 0;
    insText("cardhead", mine && P.what === "add" ? "New move" : `Selected ticks ${from}–${to - 1}`);
    // side
    const bits = adBits(S.norm.keys); let a = 0, d = 0;
    for (let t = from; t < to; t++) { if (bits[t] & 1) a++; if (bits[t] & 2) d++; }
    $("cardside").querySelectorAll("button").forEach(b => {
      b.disabled = !!aimed;
      b.classList.toggle("on", !aimed && (b.dataset.side === "moveleft" ? a === n && !d : d === n && !a));
    });
    insText("sidetxt", aimed ? "the game picks" : a && d ? `A ${Math.round(a / n * 100)}%, D ${Math.round(d / n * 100)}%` : !a && !d ? "neither" : a === n || d === n ? "" : "part of it");
    // turn
    const turning = mine && (P.what === "turn" || P.what === "add"), deg = turning ? P.deg : turned(from, to) || 0;
    const most = Math.min(180, Math.max(20, Math.ceil(2 * bestTurn(from, to)), Math.ceil(Math.abs(deg))));
    $("turnby").min = -most; $("turnby").max = most;
    setValue("turnby", Math.round(deg)); setValue("turnin", Math.round(deg)); fillSlider($("turnby"));
    const how = turning ? P.playing : aimed ? "swing" : "";
    $("turnhow").querySelectorAll("button").forEach(b => b.classList.toggle("on", b.dataset.how === how));
    $("swingf").hidden = how !== "swing";
    setValue("swingin", turning ? P.swing : (aimed && aimed.swing) || SWING);
    // what to know about it
    const line = mine ? null : myLine(), p = pathNow();
    let off = null;
    if (line && p && to <= p.n && to <= line.x.length) off = Math.hypot(p.x(to - 1) - line.x[to - 1], p.y(to - 1) - line.y[to - 1], p.z(to - 1) - line.z[to - 1]);
    const hit = mine ? pathHits().reduce((sum, h) => (h.t >= from && h.t < to ? sum + h.lost : sum), 0) : 0;
    insText("turnnote", mine ? [hit >= 50 ? `Hits something: −${nice(hit)} u/s` : "", P.note].filter(Boolean).join(". ") : off > 1 ? `After your edit these ticks end ${nice(off)} u from your line.` : "");
    $("turnnote").hidden = !$("turnnote").textContent;
    $("aimedrow").hidden = !aimed || turning;
    $("backbtn").disabled = !myLine() || !!aimed; $("fasterbtn").disabled = !!aimed;
    // length: of what's at the end
    $("lenrow").hidden = to !== S.norm.length;
    setValue("movelen", n); insText("movelentxt", `${seconds(n)} s`);
    // before and after
    const now = speedAt(to - 1), was = mine ? P.was : null;
    insHTML("cmpspeed", was ? `${speeds(was.speed, now)} u/s${was.speed !== null && now !== null ? insDelta(now - was.speed, 0) : ""}` : now === null ? "–" : `${nice(now)} u/s`);
    insHTML("cmptime", was && was.ticks && was.ticks !== n ? `${seconds(was.ticks)} → ${seconds(n)} s` : `${seconds(n)} s`);
    $("cardfoot").hidden = !mine;
  }
  function draw() {
    if (!S.norm) return;
    const list = moves(), on = picked();
    // the card sits under its move, or under the one the selected ticks begin in
    const after = !S.range || !list.length ? list.length - 1 : on >= 0 ? on : Moves.at(list, S.range[0]);
    drawCard(on); drawRows(list, on, after);
  }
  function moveText() {  // which move the cursor is in, for the transport bar
    const list = LIST.moves; if (!list.length) return "";
    const i = Moves.at(list, S.tick);
    return `${nameOf(list[i], i)}, move ${i + 1} of ${list.length}`;
  }

  // ---------------------------------------------------------------- what you press
  $("movelist").addEventListener("click", e => {
    const row = e.target.closest("[data-move]"); if (!row) return;
    if (row.classList.contains("on")) { S.range = null; render(); } else select(+row.dataset.move);
  });
  $("cardside").onclick = e => { const b = e.target.closest("button"); if (b) setSide(b.dataset.side); };
  const degNow = () => +$("turnin").value || 0;
  $("turnby").oninput = e => { $("turnin").value = e.target.value; fillSlider(e.target); turnTo(+e.target.value); };
  $("turnby").onpointerup = e => e.target.blur();  // the shortcuts work again
  $("turnin").onchange = () => turnTo(Math.max(-180, Math.min(180, degNow())));
  $("turnhow").onclick = e => { const b = e.target.closest("button"); if (b) turnTo(degNow(), { how: b.dataset.how }); };
  $("swingin").onchange = e => turnTo(degNow(), { how: "swing", swing: Math.max(0.5, Math.min(90, +e.target.value || SWING)) });
  $("movelen").onchange = e => setLength(+e.target.value);
  $("fasterbtn").onclick = faster;
  $("backbtn").onclick = back;
  $("aimkeys").onclick = () => applyOp({ op: "freeze", tick: S.range[0] });
  $("aimoff").onclick = removeStrafe;
  $("keepbtn").onclick = keep;
  $("discardbtn").onclick = discard;
  $("addmove").onclick = add;
  $("movecard").addEventListener("keydown", e => {  // the page's shortcuts are off while a field has the keyboard
    if (e.key === "Enter" && e.target.tagName === "INPUT") { e.preventDefault(); e.target.blur(); }
    else if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); e.target.blur(); discard(); }
  });
  function focusTurn() {
    if (!chosen()) return;
    requestAnimationFrame(() => requestAnimationFrame(() => { $("turnin").focus(); $("turnin").select(); }));
  }

  window.Panel = { render: draw, moveText, add, focusTurn, faster, back, keep, discard, step };
})();
