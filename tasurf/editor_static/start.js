// The start screen: every timeline, newest first, the maps they're on, and the one you picked with what you can do with it.
// Opening one can start the game too, on that timeline's map. Below it, folded away until something is missing: where the
// game, SVR and the project are, and the game's window (rust/src/launch.rs). Also the New timeline window.
"use strict";
const Start = (() => {
  const ST = { list: null, starts: null, map: null, picked: null };  // map: the one the list is narrowed to
  const NEW = { copy: null, source: null, named: false };
  const SETUP = { st: null, poll: null, busy: false, log: [], error: "" };
  const newest = (a, b) => (b.mtime || 0) - (a.mtime || 0);

  // ---------------------------------------------------------------- the timelines
  async function loadList() { ST.list = await api("/api/list"); return ST.list; }
  async function refresh() {
    try { const [, starts] = await Promise.all([loadList(), api("/api/starts")]); ST.starts = starts; }
    catch (e) { $("filelist").innerHTML = `<div class="empty">Can't reach the editor server: ${esc(e)}</div>`; return; }
    render(); renderSources();
  }
  async function show() {
    $("filesearch").value = ""; ST.map = null;
    if (S.name) ST.picked = S.name;
    render();
    await Promise.all([refresh(), setupRefresh()]);
    if (PAGE.cur === "start") $("filesearch").focus();
  }
  const SORTS = { newest, name: (a, b) => a.name.localeCompare(b.name), longest: (a, b) => (b.length || 0) - (a.length || 0) };
  function shown() {
    const q = $("filesearch").value.trim().toLowerCase();
    return ST.list.info.filter(t => (ST.map === null || (t.map || "") === ST.map) &&
      (!q || t.name.toLowerCase().includes(q) || (t.map || "").toLowerCase().includes(q))).sort(SORTS[$("filesort").value]);
  }
  const picked = () => ST.list && ST.list.info.find(t => t.name === ST.picked);
  function render() {
    if (!ST.list) return;
    renderMaps();
    const items = shown();
    if (!items.some(t => t.name === ST.picked)) ST.picked = items.length ? items[0].name : null;
    $("filelist").innerHTML = items.length ? items.map(card).join("")
      : `<div class="empty">${ST.list.info.length ? "No timeline matches." : "No timelines yet. Press New to make one."}</div>`;
    renderPicked();
    drawThumbs($("startpage"));
  }
  const thumb = t => `<canvas class="thumb" data-thumb="${esc(t.name)}" data-key="${t.runs}:${t.mtime}"></canvas>`;
  function card(t) {
    const about = t.error ? t.error : [t.length != null ? secs(t.length) : "", ago(t.mtime)].filter(Boolean).join(" · ");
    return `<button class="tcard${t.error ? " bad" : ""}${t.name === ST.picked ? " on" : ""}" data-file="${esc(t.name)}">${thumb(t)}` +
      `<span class="tcb"><b>${esc(t.name)}</b><span>${esc(t.map || "map unknown")}</span><span>${esc(about)}</span></span></button>`;
  }
  function renderMaps() {
    const count = new Map(), gm = gameMap();
    for (const t of ST.list.info) count.set(t.map || "", (count.get(t.map || "") || 0) + 1);
    const row = (map, label, n) => `<button class="maprow${ST.map === map ? " on" : ""}" data-map="${map === null ? "" : esc("=" + map)}">` +
      `<span class="ell">${esc(label)}</span>${map && map === gm ? '<i class="dot good" title="Loaded in the game"></i>' : ""}<span class="n">${n}</span></button>`;
    $("maplist").innerHTML = row(null, "All maps", ST.list.info.length) +
      [...count].sort((a, b) => a[0].localeCompare(b[0])).map(([m, n]) => row(m, m || "map unknown", n)).join("");
  }

  // ---------------------------------------------------------------- the picked one, and opening it
  /** What its big button does now: { play: start the game as well, why: what keeps the game from being started }. */
  function gameWay(t) {
    const st = SETUP.st;
    if (S.game && S.game.ok || !st || SETUP.busy) return { play: false, why: "" };  // it's up (it follows the timeline's map), or on its way
    if (st.game_running) return { play: false, why: "CS:S is running without TASurf. Close it to start it from here." };
    const need = st.checks.filter(c => !c.ok && c.id !== "svr").map(c => c.label);  // without SVR it can start too: launch() asks
    if (need.length) return { play: false, why: `To start the game, TASurf needs: ${need.join(", ")}. See Game setup.` };
    if (!mapInGame(t.map)) return { play: false, why: `The game doesn't have ${t.map || "this timeline's map"}.` };
    return { play: true, why: "" };
  }
  const mapInGame = map => map && SETUP.st && SETUP.st.maps.find(m => m.toLowerCase() === map.toLowerCase());
  function renderPicked() {
    const t = picked();
    $("picked").hidden = !t;
    if (!t) return;
    const way = gameWay(t), here = t.name === S.name && !!S.norm;
    if ($("pickthumb").dataset.of !== t.name + t.mtime) { $("pickthumb").innerHTML = thumb(t); $("pickthumb").dataset.of = t.name + t.mtime; }
    $("pickname").textContent = t.name;
    $("pickmap").textContent = t.map || "unknown";
    $("picklen").textContent = t.length != null ? secs(t.length) : "–";
    $("pickedit").textContent = ago(t.mtime) || "–";
    const open = here ? "Back to editing" : "Open";
    $("openplay").innerHTML = way.play ? `${icon("play")}${here ? "Start the game" : "Open and start the game"}` : open;
    $("openonly").hidden = !way.play;
    $("openonly").textContent = here ? open : "Open without the game";
    for (const id of ["openplay", "exportfile", "dupfile"]) $(id).disabled = !!t.error;
    $("pickwhy").textContent = t.error ? `Can't open it: ${t.error}` : way.why;
  }
  /** Opens a timeline, unless there are changes you'd rather keep. True once it's on screen. */
  async function open(name) {
    if (name === S.name && S.norm) { showPage("edit"); return true; }
    if (S.dirty && !confirm("Discard unsaved changes?")) return false;
    const ok = await openTimeline(name);
    if (!ok) $("pickwhy").textContent = $("status").textContent;  // the start screen stays, with why
    return ok && !!S.norm;
  }
  async function openPicked(withGame) {
    const t = picked(); if (!t || t.error) return;
    const play = withGame && gameWay(t).play;
    if (await open(t.name) && play) launch(t.map);
  }

  // Pictures of the timelines: each one's newest run from above (/api/thumb), north up, in the top view's speed colours,
  // from green (where it starts) to white (where it ends). Kept until the timeline or its runs change.
  const THUMBS = new Map();  // name -> { key, points }
  async function drawThumbs(root) {
    for (const c of root.querySelectorAll("canvas[data-thumb]")) {
      const name = c.dataset.thumb, key = c.dataset.key;
      let t = THUMBS.get(name);
      if (!t || t.key !== key) {
        try { t = { key, points: (await api(`/api/thumb?name=${encodeURIComponent(name)}`)).points || null }; }
        catch (e) { t = { key, points: null }; }
        THUMBS.set(name, t);
      }
      if (c.isConnected) drawThumb(c, t.points);
    }
  }
  function drawThumb(c, pts) {
    const dpr = window.devicePixelRatio || 1, w = c.clientWidth, h = c.clientHeight;
    if (!w || !h) return;
    c.width = Math.round(w * dpr); c.height = Math.round(h * dpr);
    const ctx = c.getContext("2d");
    ctx.scale(dpr, dpr); ctx.fillStyle = ink("field"); ctx.fillRect(0, 0, w, h);
    // the stretches between teleports, but not a lone point (a teleport on the last tick, to the end zone)
    const segs = [];
    for (const p of pts || []) { if (!p) segs.push([]); else { if (!segs.length) segs.push([]); segs[segs.length - 1].push(p); } }
    const kept = segs.filter(sg => sg.length > 1);
    pts = kept.flatMap((sg, i) => i ? [null, ...sg] : sg);
    const P = kept.flat();
    if (P.length < 2) {
      ctx.fillStyle = ink("faint"); ctx.font = `12px ${UI_FONT}`; ctx.textAlign = "center"; ctx.textBaseline = "middle";
      ctx.fillText("not run yet", w / 2, h / 2); return;
    }
    let x0 = Infinity, x1 = -Infinity, y0 = Infinity, y1 = -Infinity, v0 = Infinity, v1 = -Infinity;
    for (const [x, y, v] of P) { x0 = Math.min(x0, x); x1 = Math.max(x1, x); y0 = Math.min(y0, y); y1 = Math.max(y1, y); v0 = Math.min(v0, v); v1 = Math.max(v1, v); }
    const pad = 16, k = Math.min((w - 2 * pad) / Math.max(1, x1 - x0), (h - 2 * pad) / Math.max(1, y1 - y0));
    const ox = (w - (x1 - x0) * k) / 2, oy = (h - (y1 - y0) * k) / 2;
    const X = x => ox + (x - x0) * k, Y = y => h - oy - (y - y0) * k;
    ctx.lineWidth = 2; ctx.lineCap = "round"; ctx.lineJoin = "round";
    for (let i = 1; i < pts.length; i++) {
      const a = pts[i - 1], b = pts[i];
      if (!a || !b) continue;
      ctx.strokeStyle = speedColor((a[2] + b[2]) / 2, v0, v1);
      ctx.beginPath(); ctx.moveTo(X(a[0]), Y(a[1])); ctx.lineTo(X(b[0]), Y(b[1])); ctx.stroke();
    }
    for (const [p, col] of [[P[0], ink("good")], [P[P.length - 1], ink("played")]]) {
      ctx.fillStyle = col; ctx.beginPath(); ctx.arc(X(p[0]), Y(p[1]), 3.5, 0, Math.PI * 2); ctx.fill();
    }
  }

  // ---------------------------------------------------------------- the New timeline window
  // What one can start from: a start position or a recording made in the game, or (Duplicate) another timeline.
  function sources() {
    const starts = ((ST.starts && ST.starts.starts) || []).map(s => ({ id: "start:" + s.name, kind: "start", name: s.name, map: s.map, mtime: s.mtime, error: s.error,
      about: "Start position", base: s.name + "_tas" }));
    const recs = ((ST.list && ST.list.recording_info) || []).map(r => ({ id: "rec:" + r.name, kind: "rec", name: r.name, map: r.map, mtime: r.mtime,
      about: `Recording${r.ticks != null ? `, ${secs(r.ticks)}` : ""}`, base: r.name.replace(/_rec(_\d+)?$/, "") + "_edit" }));
    return [...starts, ...recs].sort(newest);
  }
  const source = () => sources().find(s => s.id === NEW.source);
  function openNew(copy = null) {
    Object.assign(NEW, { copy, source: null, named: false });
    $("newtitle").textContent = copy ? `Duplicate ${copy}` : "New timeline";
    $("newgo").textContent = copy ? "Duplicate and open" : "Create and open";
    newError("");
    renderSources();
    if (!$("newdlg").open) $("newdlg").showModal();
    if (copy) { $("newname").focus(); $("newname").select(); }
    refresh(); setupRefresh();
  }
  // The row on top: getting the game onto a map, to capture a start or a recording there.
  function renderGameRow() {
    $("newgame").hidden = !!NEW.copy || !SETUP.st;
    if ($("newgame").hidden) return;
    const sel = $("newon"), maps = SETUP.st.maps, up = !!(S.game && S.game.ok), gm = gameMap(), t = picked();
    if (sel.dataset.maps !== maps.join()) {
      sel.dataset.maps = maps.join();
      sel.innerHTML = maps.map(m => `<option>${esc(m)}</option>`).join("") || `<option value="">no maps: see Game setup</option>`;
      const first = mapInGame(gm || (t && t.map)); if (first) sel.value = first;
    }
    const there = up && gm && sel.value.toLowerCase() === gm.toLowerCase(), way = gameWay({ map: sel.value });
    $("newgogame").textContent = there ? "Game is there" : up ? "Switch map" : SETUP.busy ? "Starting…" : "Start the game";
    $("newgogame").disabled = !sel.value || there || (!up && !way.play);
    $("newgogame").title = way.why;
  }
  function newError(text) { $("newmsg").textContent = text; }
  function renderSources() {
    renderGameRow();
    const list = sources(), usable = list.filter(s => !s.error);
    if (!usable.some(s => s.id === NEW.source)) NEW.source = usable.length ? usable[0].id : null;
    const src = source();
    $("newsources").hidden = !!NEW.copy;
    $("newsources").innerHTML = list.length ? list.map(s => `<button class="maprow${s.id === NEW.source ? " on" : ""}" data-source="${esc(s.id)}"${s.error ? " disabled" : ""}` +
      ` title="${esc(s.error || "")}">${icon(s.kind === "start" ? "flag" : "record")}<b class="ell">${esc(s.name)}</b><span class="ell">${esc(s.error || s.about)}</span>` +
      `<span class="ell">${esc(s.map || "")}</span><span class="n">${ago(s.mtime)}</span></button>`).join("")
      : `<div class="empty">${ST.starts && !ST.starts.game ? "TASurf can't find the game: pick its folder under Game setup, on the start screen."
        : "Nothing to start from yet. In the game, fly to where the run should begin and type <code>tas_setstart name</code>, or record yourself with <code>tas_record</code>. It shows up here."}</div>`;
    const start = !NEW.copy && !!src && src.kind === "start";
    $("newlenrow").hidden = !start;
    $("newmaprow").hidden = !start || !!src.map;  // a start position that doesn't say its map
    if (start && !src.map && !$("newmap").value) $("newmap").value = gameMap() || "";
    if (!NEW.named) $("newname").value = NEW.copy ? uniqueName(NEW.copy + "_copy") : src ? uniqueName(src.base) : "";
    $("newgo").disabled = !NEW.copy && !src;
  }
  function uniqueName(base) {
    const taken = new Set((ST.list && ST.list.timelines) || []);
    let name = base, i = 2;
    while (taken.has(name)) name = `${base}_${i++}`;
    return name;
  }
  async function create() {
    const name = $("newname").value.trim(), src = source();
    if (!name) { newError("Give it a name."); return; }
    if (S.dirty && !confirm("Discard unsaved changes?")) return;
    const body = NEW.copy ? { name, copy: NEW.copy } : src.kind === "rec" ? { name, recording: src.name }
      : { name, start: src.name, length: Math.max(1, Math.round(+$("newlen").value / dtTick())) };
    if (body.start && !src.map) body.map = $("newmap").value.trim();
    const r = await api(body.recording ? "/api/import" : "/api/create", body);
    if (r.error) { newError(r.error); return; }
    $("newdlg").close();
    await loadList();
    await openTimeline(r.name);
    const rep = r.report;
    if (rep) status(`imported ${rep.ticks} ticks: ${rep.yaw_keys} yaw keys, ${rep.key_ranges} key ranges, ${rep.exact ? "exact" : rep.differing_ticks + " ticks differ"}`, rep.exact ? "good" : "warn");
    else status(`created ${r.name}`, "good");
  }

  // ---------------------------------------------------------------- the game: where it is, its window, starting it
  const linkify = t => esc(t).replace(/https?:\/\/[^\s)]+/g, u => `<a href="${u}" target="_blank">${u}</a>`);
  function screenSize() { return [Math.round(screen.width * devicePixelRatio), Math.round(screen.height * devicePixelRatio)]; }
  function presetOf(w, h) {
    const [sw, sh] = screenSize();
    if (w === sw && h === sh) return "screen";
    const v = `${w}x${h}`;
    return [...$("su_preset").options].some(o => o.value === v) ? v : "custom";
  }
  async function setupRefresh() {
    let st = null;
    try { const r = await fetch("/api/setup"); if (r.ok) st = await r.json(); } catch (e) { /* server gone: the game's state says so */ }
    if (st) setupFill(st);
    return st;
  }
  function setupFill(st) {
    const first = !SETUP.st, s = st.settings;
    SETUP.st = st;
    for (const [id, k] of [["su_game", "cstrike_dir"], ["su_svr", "svr_dir"], ["su_project", "project_dir"]]) {
      if (document.activeElement !== $(id)) $(id).value = s[k] ? s[k].replace(/\/cstrike$/i, "") : "";
    }
    if (!$("su_width").value) {
      $("su_width").value = s.width; $("su_height").value = s.height; $("su_borderless").checked = s.borderless;
      $("su_preset").value = presetOf(s.width, s.height); $("su_sessions").checked = s.sessions_only;
    }
    $("su_size").hidden = $("su_preset").value !== "custom";
    const ok = st.checks.every(c => c.ok);
    $("su_checks").innerHTML = st.checks.map(c => `<div class="check"><i class="${c.ok ? "ok" : "bad"}">${icon(c.ok ? "check" : "x")}</i>` +
      `<span><b>${esc(c.label)}</b> ${linkify(c.detail)}${c.id === "svr" && !c.ok ? `<button type="button" data-svr>${svrNeed(st.svr).button}</button>` : ""}</span></div>`).join("");
    $("su_sum").innerHTML = ok ? `<span class="pos">ready</span>` : `<span class="neg">needs you</span>`;
    if (!ok && (first || SETUP.ok)) $("gamesetup").classList.remove("closed");
    SETUP.ok = ok;
    if (first && !st.svr.newest) setTimeout(setupRefresh, 4000);  // GitHub is being asked for the newest SVR
    renderPicked(); renderGameRow();
  }
  function setupForm() {
    const v = id => $(id).value.trim() || undefined;
    return { cstrike_dir: v("su_game"), svr_dir: v("su_svr"), project_dir: v("su_project"),
      width: +$("su_width").value, height: +$("su_height").value, borderless: $("su_borderless").checked, sessions_only: $("su_sessions").checked };
  }
  function setupError(msg) { $("su_msg").innerHTML = msg ? linkify(msg) : ""; }
  async function ask(path, body) { const r = await api(path, body); if (r.error) throw new Error(r.error); return r; }
  async function setupSave() {
    try { setupFill(await ask("/api/setup", setupForm())); setupError(""); await refresh(); }  // another project: other timelines
    catch (e) { setupError(e.message); }
  }
  // SVR records the videos, and an old one can stop the game from starting: installed or updated here, after a yes.
  const mb = n => Math.round(n / 1048576);
  /** What's wrong with SVR (the status' svr), in words, or null. */
  function svrNeed(svr) {
    const v = svr.newest ? ` ${svr.newest}` : "", more = " It goes in TASurf's own folder.";
    return { missing: { title: "SVR isn't installed", button: "Install SVR", short: "Videos need SVR, which isn't installed",
        text: `SVR records your videos. Install version${v || " the newest"} now? It's about 50 MB.${more}` },
      incomplete: { title: "SVR has files missing", button: "Install again", short: "SVR has files missing",
        text: `Install SVR${v} again? It's about 50 MB.${more}` },
      outdated: { title: `SVR ${svr.newest} is out`, button: "Update SVR", short: `SVR ${svr.version} is old: ${svr.newest} is out`,
        text: `You have version ${svr.version}. An old SVR can stop the game from starting after a game update. Install version ${svr.newest} now? It's about 50 MB.${more} The one you have stays as it is.` } }[svr.state] || null;
  }
  /** Asks about SVR. skip: starting the game without it is a choice. Gives "ok" (installed), "skip", "old" (start with the one there is) or "" (no). */
  function askSvr(svr, skip) {
    const need = svrNeed(svr), d = $("svrdlg"); if (!need) return Promise.resolve("ok");
    if (d.open) return Promise.resolve("");
    const text = (msg, bad) => { $("svrmsg").textContent = msg; $("svrmsg").className = "note" + (bad ? " bad" : ""); };
    $("svrtitle").textContent = need.title; $("svrtext").textContent = need.text + (skip ? " Without it you can edit, but not record." : ""); text("");
    $("svrgo").textContent = need.button; $("svrgo").disabled = false; $("svrskip").hidden = !skip;
    $("svrold").hidden = !skip || svr.state !== "outdated"; $("svrold").textContent = `Start with ${svr.version}`;
    return new Promise(done => {
      let how = "", poll = 0;
      const look = async () => {
        const st = await setupRefresh(), i = st && st.svr.install; if (!i || !d.open) return;
        if (i.state === "downloading") text(`Downloading… ${mb(i.bytes)} MB`);
        else if (i.state === "extracting") text("Extracting…");
        else {
          clearInterval(poll); poll = 0; $("svrgo").disabled = false;
          if (i.state === "done") { how = "ok"; d.close(); status(`SVR ${st.svr.version || ""} is installed`, "good"); }
          else { text(i.error || "It didn't install.", true); $("svrgo").textContent = "Try again"; }
        }
      };
      const follow = () => { $("svrgo").disabled = true; clearInterval(poll); poll = setInterval(look, 500); };
      $("svrgo").onclick = async () => { text("Downloading…"); follow(); try { await ask("/api/svr/install", {}); } catch (e) { clearInterval(poll); $("svrgo").disabled = false; text(e.message, true); } };
      $("svrskip").onclick = () => { how = "skip"; d.close(); };
      $("svrold").onclick = () => { how = "old"; d.close(); };
      $("svrcancel").onclick = () => d.close();
      d.onclose = () => { clearInterval(poll); done(how); };
      if (["downloading", "extracting"].includes(svr.install.state)) follow();  // closed meanwhile: it went on
      d.showModal();
    });
  }
  /** Starts the game on a map, through SVR, with SourceMod on for that session only. The game's chip follows it. */
  async function launch(map) {
    if (!await setupRefresh()) return;
    let how = "ok";
    if (svrNeed(SETUP.st.svr)) {
      const was = SETUP.st.svr.state;  // asked once while TASurf is open
      how = SETUP.svrFor === was ? SETUP.svrHow : await askSvr(SETUP.st.svr, true);
      if (!how) return;
      if (how !== "ok") Object.assign(SETUP, { svrFor: was, svrHow: how });
    }
    Object.assign(SETUP, { busy: true, error: "", log: ["getting ready"] });
    renderGameChips(); renderPicked();
    const failed = msg => { Object.assign(SETUP, { busy: false, error: msg }); setupError(msg); status(`the game didn't start: ${msg}`, "bad"); renderGameChips(); renderPicked(); };
    try { setupFill(await ask("/api/launch", { ...setupForm(), map: mapInGame(map) || map, without_svr: how === "skip" })); }
    catch (e) { failed(e.message); return; }
    clearInterval(SETUP.poll);
    SETUP.poll = setInterval(async () => {
      const st = await setupRefresh(); if (!st) return;
      SETUP.log = st.launch.log;
      if (st.launch.state !== "starting") {
        clearInterval(SETUP.poll);
        if (st.launch.error) { failed(st.launch.error); return; }
        SETUP.busy = false;
        status("the game is starting: join a team when it's in", "good");
      }
      renderGameChips(); renderPicked();
    }, 700);
  }
  /** The game's button in the top bar: straight there if nothing is missing, else the start screen says what is. */
  async function startGame() {
    await setupRefresh();
    const t = PAGE.cur === "start" ? picked() : S.norm;
    if (t && gameWay(t).play) { launch(t.map); return; }
    if (PAGE.cur !== "start") showPage("start");
    if (SETUP.st && !SETUP.st.checks.every(c => c.ok)) $("gamesetup").classList.remove("closed");
    else openNew();  // no timeline to go by, or the game lacks its map: pick one
  }

  // ---------------------------------------------------------------- what's clicked and typed
  $("startpage").addEventListener("click", e => {
    const b = e.target.closest("button"); if (!b) return;
    if (b.dataset.map !== undefined) { ST.map = b.dataset.map ? b.dataset.map.slice(1) : null; render(); }
    else if (b.dataset.file) {
      ST.picked = b.dataset.file;
      $("filelist").querySelectorAll(".tcard").forEach(c => c.classList.toggle("on", c === b));
      renderPicked(); drawThumbs($("pickthumb"));
    }
  });
  $("filelist").addEventListener("dblclick", e => { if (e.target.closest(".tcard")) openPicked(true); });
  $("filesearch").oninput = render; $("filesort").onchange = render;
  $("filesearch").onkeydown = e => { if (e.key === "Enter") openPicked(true); };
  $("newbtn").onclick = () => openNew();
  $("openplay").onclick = () => openPicked(true);
  $("openonly").onclick = () => openPicked(false);
  $("exportfile").onclick = async () => { if (await open(ST.picked)) showPage("export"); };
  $("dupfile").onclick = () => openNew(ST.picked);
  $("su_checks").onclick = e => { if (e.target.dataset.svr !== undefined) askSvr(SETUP.st.svr, false); };
  $("gamesetup").querySelector("header").onclick = () => $("gamesetup").classList.toggle("closed");
  $("newsources").addEventListener("click", e => { const b = e.target.closest("[data-source]"); if (b) { NEW.source = b.dataset.source; renderSources(); } });
  $("newname").oninput = () => { NEW.named = true; newError(""); };
  $("newform").addEventListener("submit", e => { e.preventDefault(); create().catch(err => newError(err.message)); });
  $("newon").onchange = renderGameRow;
  $("newgogame").onclick = () => { if (S.game && S.game.ok) switchMap($("newon").value); else launch($("newon").value); renderGameRow(); };
  $("newcancel").onclick = () => $("newdlg").close();
  document.querySelectorAll("#gamesetup [data-browse]").forEach(b => {
    b.onclick = async () => {
      const id = b.dataset.browse, titles = { su_game: "Pick Counter-Strike Source's folder", su_svr: "Pick SVR's folder (with svr_launcher64.exe)",
        su_project: "Pick your TASurf project folder" };
      b.disabled = true;
      try { const r = await ask("/api/browse", { title: titles[id], start: $(id).value }); if (r.path) { $(id).value = r.path; await setupSave(); } }
      catch (e) { setupError(e.message); }
      b.disabled = false;
    };
  });
  for (const id of ["su_game", "su_svr", "su_project", "su_borderless", "su_sessions", "su_width", "su_height"]) $(id).onchange = setupSave;
  $("su_preset").onchange = () => {
    const v = $("su_preset").value;
    $("su_size").hidden = v !== "custom";
    if (v === "custom") return;
    [$("su_width").value, $("su_height").value] = v === "screen" ? screenSize() : v.split("x");
    setupSave();
  };
  window.addEventListener("resize", () => { if (PAGE.cur === "start") drawThumbs($("startpage")); });
  setInterval(() => { if ($("newdlg").open) refresh(); }, 3000);  // what you capture in the game meanwhile shows up
  setInterval(() => { if (PAGE.cur !== "start") loadList().catch(() => { /* the game's state says so */ }); }, 15000);

  return { show, loadList, refresh, setupRefresh, startGame, svrNeed, askSvr, openNew, copy: name => openNew(name), setup: SETUP };
})();
