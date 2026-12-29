// The Export page's overlays: drawing them on the preview (overlay.js), dragging and sizing them there, the track of
// events under it (stage changes, tries, the timer) with what you correct, and drawing them for the finished video.
//
// Corrections are kept in tasurf.local.json (render.rs): what a place on the map is (a stage, a bonus, no change, its
// name) holds for every run on that map; when something happens in this run (the timer, a change you moved, a try you
// made a stage) for this timeline only.
"use strict";
const ExportView = (() => {
  const DRAWN = Overlay.NAMES, BY_EVENTS = ["map", "graph", "timer", "stage"];
  const E = { key: "", info: null, map: {}, timeline: {}, version: 0, model: null, modelKey: "", ground: null, groundFor: "", drag: null, sel: null, why: "", composing: "" };
  const on = () => Object.fromEntries(DRAWN.map(n => [n, $("r_ov_" + n).checked]));
  const any = names => names.some(n => $("r_ov_" + n).checked);
  const mapName = () => (S.norm && S.norm.map) || "";
  const copy = o => JSON.parse(JSON.stringify(o));

  // ---------------------------------------------------------------- what's needed to draw: the map's marks and ground, your corrections
  async function load() {
    const map = mapName(), key = map + "|" + S.name;
    if (key === E.key || !map) return;
    Object.assign(E, { key, info: null, map: {}, timeline: {}, model: null, sel: null, why: "" });
    const [marks, ev] = await Promise.all([api("/api/mapmarks?name=" + encodeURIComponent(map)).catch(e => ({ error: e.message })),
      api(`/api/render/events?map=${encodeURIComponent(map)}&timeline=${encodeURIComponent(S.name)}`).catch(() => ({}))]);
    if (E.key !== key) return;
    E.info = Stages.read(marks.error ? {} : marks); E.why = marks.error ? `the map can't be read, so its stages aren't known: ${marks.error}` : "";
    E.map = ev.map || {}; E.timeline = ev.timeline || {}; E.version++;
    pvDraw();
    if (E.groundFor !== map) {
      E.groundFor = map; E.ground = null;
      try { const r = await fetch("/api/map?name=" + encodeURIComponent(map)); if (r.ok) { const g = Overlay.ground(await r.arrayBuffer()); if (E.groundFor === map) { E.ground = g; E.version++; pvDraw(); } } }
      catch (e) { /* the mini map without the ground */ }
    }
  }
  const playable = r => r && r.x && r.x.length > 1;
  function model(r) {
    if (!E.info || !playable(r)) return null;
    const key = [r.file, r.mtime, r.x.length, E.version].join("|");
    if (key !== E.modelKey) { E.modelKey = key; E.model = Overlay.model(r, E.info, { map: E.map, timeline: E.timeline }); E.model.ground = E.ground; }
    return E.model;
  }
  function changedEvents() {  // draw them, and keep them
    E.version++; pvDraw();
    clearTimeout(E.save);
    const body = { map: mapName(), map_events: copy(E.map), timeline: S.name, timeline_events: copy(E.timeline) };
    E.save = setTimeout(() => api("/api/render/events", body).then(r => { if (r.error) status(r.error, "bad"); }).catch(e => status(e.message, "bad")), 250);
  }

  // ---------------------------------------------------------------- the preview
  function draw(ctx, w, h, r, t) {
    if (any(DRAWN)) load();
    const m = any(DRAWN) ? model(r) : null, W = w / (h / Overlay.H);
    const ghost = E.drag || (!PV3.playing && $("pvframe").matches(":hover")) ? true : null;  // the stage text, to place it, where it isn't showing
    if (m) Overlay.draw(ctx, w, h, m, t, { on: on(), places: api_.places, font: UI_FONT, ghost });
    boxes(m, t, W); track(m, t);
  }
  function show() {  // what the ticked boxes bring with them
    const placed = Object.keys(api_.places).length || $("r_velo_x").value !== "0" || $("r_velo_y").value !== "90" || $("r_velo_size").value !== "48";
    $("ovplaces").hidden = !(any(DRAWN) || $("r_velo").checked); $("ovreset").style.visibility = placed ? "" : "hidden";
  }
  // one box over each overlay, to drag and size it by: { x, y, w, h } in Overlay's units
  function boxes(m, t, W) {
    const layer = $("ovlayer"), all = {}, H = Overlay.H;
    if (m) for (const n of DRAWN) if ($("r_ov_" + n).checked) all[n] = { ...Overlay.box(m, n, t, W, api_.places), title: Overlay.TITLE[n] };
    if (PV3.velo) { const v = PV3.velo; all.speed = { x: v.x * W, y: v.y * H, w: v.w * W, h: v.h * H, s: 1, title: "Speed" }; }
    for (const el of [...layer.querySelectorAll(".ovbox")]) if (!all[el.dataset.ov]) el.remove();
    for (const [n, b] of Object.entries(all)) {
      let el = layer.querySelector(`[data-ov=${n}]`);
      if (!el) {
        el = document.createElement("div"); el.className = "ovbox"; el.dataset.ov = n; el.tabIndex = 0; el.innerHTML = "<i></i>";
        el.title = `${b.title}: drag to move it, its corner to size it; double-click puts it back`; layer.append(el);
      }
      const c = corner(n, b, W);
      el.style.cssText = `left:${b.x / W * 100}%;top:${b.y / H * 100}%;width:${b.w / W * 100}%;height:${b.h / H * 100}%`;
      el.firstChild.style.cssText = `${c[0] ? "right" : "left"}:-7px;${c[1] ? "bottom" : "top"}:-7px;cursor:${c[0] === c[1] ? "nwse" : "nesw"}-resize`;
      el.classList.toggle("on", !!(E.drag && E.drag.name === n)); el.box = b;
    }
    E.W = W;
  }
  // the corner to size a box by: the one away from the side it's held at
  const corner = (n, b, W) => { const p = Overlay.placeOf(b, W); return n === "speed" ? [1, b.y + b.h / 2 < Overlay.H / 2 ? 1 : 0] : [p.ax === 1 ? 0 : 1, p.ay === 1 ? 0 : 1]; };
  function snapTo(b, W) {  // to the margins and the middle, within a few units
    const M = Overlay.MARGIN, lines = [];
    const one = (a, l, full, name) => {
      for (const [to, line] of [[M, M], [(full - l) / 2, full / 2], [full - M - l, full - M]]) if (Math.abs(a - to) < 9) { lines.push([name, line / full]); return to; }
      return Math.max(0, Math.min(full - l, a));
    };
    return { b: { ...b, x: one(b.x, b.w, W, "x"), y: one(b.y, b.h, Overlay.H, "y") }, lines };
  }
  function put(n, b, W, sized) {
    if (n !== "speed") { api_.places = { ...api_.places, [n]: Overlay.placeOf(b, W) }; return; }
    if (sized) { $("r_velo_size").value = Math.max(4, Math.min(400, Math.round(E.drag.size * b.s))); return; }
    const a = { left: 0, right: 1 }[$("r_velo_anchor").value] ?? 0.5, pc = v => Math.max(-100, Math.min(100, Math.round(v * 200 - 100)));  // SVR's place: from the middle, in whole percents
    $("r_velo_x").value = pc((b.x + a * b.w) / W); $("r_velo_y").value = pc((b.y + b.h / 2) / Overlay.H);
  }
  function guides(lines) {
    for (const g of [...$("ovlayer").querySelectorAll(".ovsnap")]) g.remove();
    for (const [ax, at] of lines) {
      const g = document.createElement("div"); g.className = "ovsnap";
      g.style.cssText = ax === "x" ? `left:${at * 100}%;top:0;bottom:0;width:1px` : `top:${at * 100}%;left:0;right:0;height:1px`;
      $("ovlayer").append(g);
    }
  }
  function placed() { show(); pvDraw(); renderSave(); }
  function putBack(n) {
    if (n === "speed") { $("r_velo_x").value = 0; $("r_velo_y").value = 90; $("r_velo_size").value = 48; } else { const p = { ...api_.places }; delete p[n]; api_.places = p; }
  }
  function listen() {
    const layer = $("ovlayer"), units = e => Overlay.H / $("pvframe").clientHeight * e;
    layer.addEventListener("pointerdown", e => {
      const el = e.target.closest(".ovbox"); if (!el || e.button) return;
      e.preventDefault(); el.focus(); el.setPointerCapture(e.pointerId); if (PV3.playing) pvPlay(false);
      E.drag = { name: el.dataset.ov, size: +$("r_velo_size").value, sizing: e.target.tagName === "I", px: e.clientX, py: e.clientY, b: { ...el.box }, c: corner(el.dataset.ov, el.box, E.W), moved: false };
    });
    layer.addEventListener("pointermove", e => {
      const d = E.drag; if (!d) return;
      const dx = units(e.clientX - d.px), dy = units(e.clientY - d.py); let lines = [];
      if (!d.moved && Math.hypot(dx, dy) < 3) return;
      d.moved = true;
      if (d.sizing) {
        const sx = d.c[0] ? 1 : -1, sy = d.c[1] ? 1 : -1, b = d.b;
        const f = Math.max((b.w + sx * dx) / b.w, (b.h + sy * dy) / b.h), s = Math.max(0.25, Math.min(4, b.s * f)), g = s / b.s;
        put(d.name, { ...b, s, w: b.w * g, h: b.h * g, x: d.c[0] ? b.x : b.x + b.w * (1 - g), y: d.c[1] ? b.y : b.y + b.h * (1 - g) }, E.W, true);
      } else { const r = snapTo({ ...d.b, x: d.b.x + dx, y: d.b.y + dy }, E.W); lines = r.lines; put(d.name, r.b, E.W); }
      pvDraw(); guides(lines);
    });
    const drop = () => { const d = E.drag; if (!d) return; E.drag = null; guides([]); if (d.moved) placed(); else pvDraw(); };
    layer.addEventListener("pointerup", drop); layer.addEventListener("pointercancel", drop);
    layer.addEventListener("dblclick", e => { const el = e.target.closest(".ovbox"); if (el) { putBack(el.dataset.ov); placed(); } });
    layer.addEventListener("keydown", e => {  // the arrows move the one in focus, a unit at a time (Shift: 10)
      const el = e.target.closest(".ovbox"), k = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key]; if (!el || !k) return;
      e.preventDefault(); e.stopPropagation();
      const by = el.dataset.ov === "speed" ? 12 : e.shiftKey ? 10 : 1, b = { ...el.box };
      b.x = Math.max(0, Math.min(E.W - b.w, b.x + k[0] * by)); b.y = Math.max(0, Math.min(Overlay.H - b.h, b.y + k[1] * by));
      put(el.dataset.ov, b, E.W); show(); pvDraw(); clearTimeout(E.nudge); E.nudge = setTimeout(renderSave, 400);
    });
    $("pvframe").addEventListener("pointerenter", () => { if (!PV3.playing) pvDraw(); }); $("pvframe").addEventListener("pointerleave", () => { if (!PV3.playing && !E.drag) pvDraw(); });
    $("ovreset").onclick = () => { api_.places = {}; putBack("speed"); placed(); };
    listenTrack();
  }

  // ---------------------------------------------------------------- the event track
  const NAME = { stage: "Stage change", retry: "Another try", inside: "Teleport inside the stage", timer0: "Timer starts", timer1: "Timer stops" };
  const keyOf = e => e.type + ":" + (e.move || (e.type.startsWith("timer") ? "" : e.tick));
  function track(m, t) {
    const box = $("ovtrack"), was = box.hidden;
    box.hidden = !any(BY_EVENTS) || !m;
    if (box.hidden !== was) requestAnimationFrame(pvDraw);  // the preview has more or less room now
    if (box.hidden) return;
    const strip = $("evstrip"), n = Math.max(1, m.n - 1), pc = v => (v / n * 100).toFixed(3) + "%", key = E.modelKey + "|" + (E.sel || "");
    if (strip.dataset.key !== key) {
      strip.dataset.key = key; E.events = Overlay.events(m);
      const segs = m.stages.map(s => `<span class="evseg of-${s.kind}" style="left:${pc(s.from)};width:${pc(s.to - s.from)}">${esc(s.label)}</span>`).join("");
      const dots = E.events.map((e, i) => `<button type="button" tabindex="-1" data-ev="${i}" class="${e.type}${e.first ? " first" : ""}${keyOf(e) === E.sel ? " on" : ""}" style="left:${pc(e.tick)}"
        title="${esc(e.type === "stage" ? e.label || "The start" : NAME[e.type])}, tick ${e.tick}"></button>`);
      const rank = { inside: 0, retry: 1, timer0: 3, timer1: 3 };
      strip.innerHTML = segs + dots.map((d, i) => [rank[E.events[i].type] ?? 2, d]).sort((a, b) => a[0] - b[0]).map(d => d[1]).join("") + `<span class="now"></span>`;
      edit(m);
    }
    strip.querySelector(".now").style.left = pc(t);
  }
  const selected = () => (E.events || []).find(e => keyOf(e) === E.sel) || null;
  function edit(m) {
    const e = selected(), el = $("evedit"), kept = [], opt = (v, l, cur) => `<option value="${v}"${v === cur ? " selected" : ""}>${l}</option>`;
    let h = "";
    if (!e) h = `<span class="note">${E.why ? esc(E.why) : m.stages.length > 1 ? "Click an event to change or remove it, drag it to move it." : "No stages were found on this map. Mark one where the preview is:"}</span>`;
    else if (e.type.startsWith("timer")) {
      h = `<b>${NAME[e.type]}</b><span class="field"><input type="number" id="ev_tick" min="0" max="${m.n - 1}" value="${e.tick}"><span class="u">tick</span></span>`;
      if (E.timeline[e.type] != null) h += `<button type="button" data-do="reset">Reset</button>`;
      kept.push("this timeline only");
    } else {
      const f = fixOf(e) || {}, mine = e.id && /^[mt]:/.test(e.id);
      const now = e.type === "stage" ? e.kind : "same", none = e.first ? opt("map", "No stage", now) : opt("same", e.type === "retry" ? "Another try" : e.type === "inside" ? "Inside the stage" : mine ? "Remove it" : "Not a change", now);
      h = `<b>${e.type === "stage" ? esc(e.label || "The start") : NAME[e.type]}</b><select id="ev_as">${opt("stage", "Stage", now)}${opt("bonus", "Bonus", now)}${none}</select>`;
      if (e.type === "stage") {
        h += `<input type="text" id="ev_name" maxlength="40" placeholder="${esc(f.name ? "the map's name" : e.label || "Name")}" value="${esc(f.name || "")}" title="Its name in the video; empty: found from the map">`;
        if (!e.first) h += `<span class="field"><input type="number" id="ev_tick" min="1" max="${m.n - 1}" value="${e.tick}"><span class="u">tick</span></span>`;
      }
      if (f.as || f.name || (E.timeline.move || {})[e.move] != null) h += `<button type="button" data-do="reset"${mine ? ' title="Remove what you added"' : ""}>${mine ? "Remove" : "Reset"}</button>`;
      if (e.type !== "retry") kept.push(e.first || /^t:/.test(e.id || "") ? "this timeline only" : `every run on ${mapName()}${e.type === "stage" ? "; its tick for this timeline only" : ""}`);
    }
    h += `<span class="push"></span>${kept.length ? `<span class="note">Kept for ${esc(kept[0])}</span>` : ""}` +
      `<button type="button" data-do="stage" title="A stage starts where the preview is">Stage here</button><button type="button" data-do="timer0" title="The timer starts where the preview is">Timer start here</button><button type="button" data-do="timer1" title="The timer stops where the preview is">Timer stop here</button>`;
    el.innerHTML = h;
  }
  // where an event's correction is kept: this timeline (its start, and ticks you marked) or the map
  const store = id => id === "start" || /^t:/.test(id) ? (E.timeline.marks = E.timeline.marks || {}) : E.map;
  const fixOf = e => e.id ? store(e.id)[e.id] : null;
  function tidy() { for (const k of ["marks", "move"]) if (E.timeline[k] && !Object.keys(E.timeline[k]).length) delete E.timeline[k]; }
  function fix(id, change) {
    const s = store(id), f = { ...(s[id] || {}), ...change };
    for (const k of Object.keys(f)) if (f[k] === undefined || f[k] === "") delete f[k];
    if (Object.keys(f).length) s[id] = f; else delete s[id];
  }
  function drop(e) {  // take back what you did to it
    if (e.id) delete store(e.id)[e.id];
    if (e.move && E.timeline.move) delete E.timeline.move[e.move];
  }
  function move(e, tick) {
    tick = Math.max(0, Math.min(E.model.n - 1, Math.round(tick)));
    if (e.type.startsWith("timer")) E.timeline[e.type] = tick;
    else if (e.type === "stage" && !e.first) (E.timeline.move = E.timeline.move || {})[e.move] = tick;
  }
  function setAs(e, as) {
    if (e.type === "retry") { if (as !== "same") { const id = "t:" + e.tick; fix(id, { as, tick: e.tick }); E.sel = `stage:${id}#1`; } }
    else if (as === "same" && /^[mt]:/.test(e.id)) { drop(e); E.sel = null; }
    else {
      fix(e.id, { as });
      if (as === "same" && e.move && E.timeline.move) delete E.timeline.move[e.move];
      E.sel = as === "same" ? `inside:${e.found ?? e.tick}` : e.type === "stage" ? E.sel : null;
    }
    tidy(); changedEvents();
    if (!E.sel) { const i = Overlay.events(model(pvRun())).find(x => x.type === "stage" && x.tick === e.tick); if (i) { E.sel = keyOf(i); pvDraw(); } }
  }
  function addStage() {
    const r = pvRun(), t = Math.round(PV3.t); if (!playable(r) || t < 1) return;
    const p = [r.x[t], r.y[t], r.z[t]];
    let before = false;  // it came by here already: the place alone would say the first time
    for (let i = 0; i < t - 50 && !before; i++) before = Math.hypot(r.x[i] - p[0], r.y[i] - p[1], r.z[i] - p[2]) < 96;
    const id = before ? "t:" + t : "m:" + p.map(v => Math.round(v)).join(",");
    fix(id, before ? { as: "stage", tick: t } : { as: "stage", at: p.map(v => Math.round(v * 10) / 10) });
    E.sel = `stage:${id}#1`; changedEvents();
  }
  function listenTrack() {
    const strip = $("evstrip"), el = $("evedit");
    const tickAt = e => { const b = strip.getBoundingClientRect(); return (e.clientX - b.left) / b.width * (E.model.n - 1); };
    const go = t => { if (PV3.playing) pvPlay(false); PV3.t = Math.max(0, Math.min(E.model.n - 1, Math.round(t))); };
    let d = null;
    strip.addEventListener("pointerdown", e => {
      if (e.button || !E.model) return;
      strip.focus(); e.preventDefault(); strip.setPointerCapture(e.pointerId);
      const b = e.target.closest("[data-ev]"), ev = b && E.events[+b.dataset.ev];
      E.sel = ev ? keyOf(ev) : null; go(ev ? ev.tick : tickAt(e)); d = { ev, x: e.clientX, moved: false }; pvDraw();
    });
    strip.addEventListener("pointermove", e => {
      if (!d) return;
      if (!d.moved && Math.abs(e.clientX - d.x) < 4) return;
      d.moved = true;
      if (!d.ev) { go(tickAt(e)); pvDraw(); return; }
      if (!["stage", "timer0", "timer1"].includes(d.ev.type) || d.ev.first) return;
      move(d.ev, tickAt(e)); E.version++; model(pvRun());
      const now = Overlay.events(E.model).find(x => keyOf(x) === E.sel); if (now) go(now.tick);
      pvDraw();
    });
    const up = () => { if (d && d.moved && d.ev) { tidy(); changedEvents(); } d = null; };
    strip.addEventListener("pointerup", up); strip.addEventListener("pointercancel", up);
    strip.addEventListener("keydown", e => {
      const ev = selected();
      if ((e.key === "Delete" || e.key === "Backspace") && ev && ev.type === "stage" && !ev.first) { e.preventDefault(); e.stopPropagation(); setAs(ev, "same"); }
      else if (e.key === "ArrowLeft" || e.key === "ArrowRight") {  // to the next event
        e.preventDefault(); e.stopPropagation();
        const l = [...(E.events || [])].sort((a, b) => a.tick - b.tick), i = l.findIndex(x => keyOf(x) === E.sel), to = l[Math.max(0, Math.min(l.length - 1, i + (e.key === "ArrowLeft" ? -1 : 1)))];
        if (to) { E.sel = keyOf(to); go(to.tick); pvDraw(); }
      }
    });
    el.addEventListener("change", e => {
      const ev = selected(); if (!ev) return;
      if (e.target.id === "ev_as") setAs(ev, e.target.value);
      else if (e.target.id === "ev_name") { fix(ev.id, { name: e.target.value.trim() }); tidy(); changedEvents(); }
      else if (e.target.id === "ev_tick") { move(ev, +e.target.value || 0); go(+e.target.value || 0); changedEvents(); }
    });
    el.addEventListener("click", e => {
      const what = e.target.dataset.do, ev = selected(); if (!what) return;
      if (what === "stage") addStage();
      else if (what === "reset") { if (ev.type.startsWith("timer")) delete E.timeline[ev.type]; else drop(ev); if (/^[mt]:/.test(ev.id || "")) E.sel = null; tidy(); changedEvents(); }
      else { E.timeline[what] = Math.round(PV3.t); if (E.timeline.timer1 != null && E.timeline.timer0 > E.timeline.timer1) delete E.timeline[what === "timer0" ? "timer1" : "timer0"]; E.sel = what + ":"; changedEvents(); }
    });
  }

  // ---------------------------------------------------------------- the video
  /** Everything the finished video's overlays go by, as it is now. */
  const snap = () => ({ map: mapName(), info: E.info, events: { map: copy(E.map), timeline: copy(E.timeline) }, ground: E.ground, on: on(), places: copy(api_.places), fps: +$("r_fps").value, lag: +$("r_lagcomp").value });
  /** Draw every frame of a recorded movie's overlays and send them (rust/src/compose.rs puts them on). job: /api/render's. */
  async function compose(job, was) {
    if (E.composing === job.request) return;
    E.composing = job.request;
    const o = job.overlay, over = error => api("/api/render/overlaid", { id: job.request, error });
    try {
      if (!was || was.id !== job.request) { await load(); was = snap(); }  // the page was loaded again meanwhile: as they are now
      if (!was.info) was.info = Stages.read(await api("/api/mapmarks?name=" + encodeURIComponent(was.map)).then(r => r.error ? {} : r));
      const run = await api("/api/runfile?name=" + encodeURIComponent(o.csv));
      if (run.error || !playable(run)) throw new Error(run.error || "the run is empty");
      const m = Overlay.model(run, was.info, was.events); m.ground = was.ground;
      const c = document.createElement("canvas"); c.width = o.width; c.height = o.height;
      const x = c.getContext("2d", { willReadFrequently: true });
      const send = async data => {
        const r = await (await fetch("/api/render/frame?id=" + encodeURIComponent(job.request), { method: "POST", headers: { "Content-Type": "application/octet-stream" }, body: data })).json();
        if (r.error) throw new Error(r.error);
      };
      let sent = null;  // the frame before, on its way while this one is drawn
      for (let i = 0; i < o.frames; i++) {
        x.clearRect(0, 0, o.width, o.height);
        Overlay.draw(x, o.width, o.height, m, Overlay.tickOf(i, was.fps, was.lag, m.dt), { on: was.on, places: was.places, font: UI_FONT });
        const data = Overlay.pack(x.getImageData(0, 0, o.width, o.height).data);
        await sent; sent = send(data);
      }
      await sent;
      await over(undefined);
    } catch (e) { await over(e.message).catch(() => {}); }
  }
  const api_ = { places: {}, draw, show, snap, compose, state: E };
  listen();
  return api_;
})();
