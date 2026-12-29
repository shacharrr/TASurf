// Which stage, bonus or part of the map a run is in, tick by tick, for the exported video's overlays (overlay.js).
//
// A map doesn't say it outright, so this reads what its author left in it (/api/mapmarks, rust/src/bspmap.rs), best first:
//   1. timer zones: triggers named like s2_startzone, stage3_start, zone_b1_start, map_startzone;
//   2. the names of the places teleports go to: stage04, s3_reset, to_b2, failman5. A family of names with one word and
//      different numbers counts as stages when they are where failing sends you (several teleports each).
// With neither, the map counts as one long stage (linear). Guessing stages from teleports alone was wrong more often than right.
// Bonuses are told by their names. A teleport to anywhere else is inside the stage it's in, and one back to the start of
// the stage is another try. What you correct (fixes) wins over all of it and is kept for the map.
"use strict";
const Stages = (() => {
  const SHORT = "(?:^|_)";
  const BONUS = new RegExp(`(?:bonus|bouns|boner)|${SHORT}b(?:fail|failspawn|spawn)_?\\d|${SHORT}b\\d*(?![a-z]{2})(?=_|$|\\d|\\.|[a-z](?:_|$))`);
  const NOISE = /(?:^|_)(?:tp|tele|teleport|dest|desti|destination|destinate|info|to|spawn|start|begin(?!\d)|fail|failed|fallback|reset|restart|zone|startzone|timer|mod|tm|map|enter|room|left|right|ct|t(?!\d)|stopper|trigger|triggermult)(?=_|$)/g;
  const NOT_STAGE = /jail|secret|scrub|box|hub|trail|credit|knife|mid_|lobby|sky|trick/;
  const ZONE_NO = /hop|jump|allow|check|filter|cp_?\d|falldmg|completed|zone_?end|end(?:_?zone)?s?(?:_|$)|_end|end$/;
  const FAR = 131;  // units in one tick: more than any speed, so a teleport

  /** A name in lower case with its words apart: "DestiFallback2-1" -> "desti_fallback2_1". */
  const words = s => String(s || "").replace(/([a-z])([A-Z])/g, "$1_$2").toLowerCase().replace(/[^a-z0-9.]+/g, "_").replace(/^_+|_+$/g, "");
  const num = (w, re) => { const m = re.exec(w); return m ? parseInt(m[1], 10) : null; };
  const BSTART = "_?(?:(?:start|spawn|fail|failspawn|restart|room|zone|stage)_?)*0*(\\d+)";
  const bonusOf = w => num(w, new RegExp("(?:bonus|bouns|boner)" + BSTART)) ?? num(w, new RegExp("(?:^|_)b" + BSTART));
  /** Whose bonus it is, from a name without a number: "TaiiKii_Bonus_Startzone" -> "taiikii". */
  const bonusWord = w => stem(w).replace(/bonus|bouns|boner|(?:re)?start|zone|spawn|reset|level|stage|(?:^|_)b(?=_|$)|(?:^|_)s\d+(?=_|$)/g, "").replace(/_/g, "");
  const stem = w => { let s = w; for (let i = 0; i < 3; i++) s = s.replace(NOISE, "_"); return s.replace(/^_+|_+$|(?<=_)_+/g, ""); };

  /** The words that could stand for "stage" in a name, with the number each has: [["stage", 4]]. */
  function families(w) {
    const out = [];
    const put = (f, re) => { const n = num(w, re); if (n !== null) out.push([f, n]); };
    put("stage", /(?:stage|stg)_?0*(\d+)/); put("level", /(?:level|lvl)_?0*(\d+)/);
    put("s", /(?:^|_)s_?0*(\d+)/); put("l", /(?:^|_)l_?0*(\d+)/);
    if (!out.length && !NOT_STAGE.test(w)) {
      const m = /^([a-z_]*?)_?0*(\d+)/.exec(stem(w)) || /^([a-z_]*?)_?0*(\d+)/.exec(w);
      if (m) out.push(["~" + (m[1] || "n"), parseInt(m[2], 10)]);
    }
    return out;
  }

  /** The family this map's stages are named by, or null: { name, sure }. */
  function family(names) {  // names: [{ w, count }]
    const all = new Map();
    for (const { w, count } of names) {
      if (BONUS.test(w)) continue;
      for (const [f, n] of families(w)) {
        const e = all.get(f) || { ns: new Set(), count: 0 };
        e.ns.add(n); e.count += count; all.set(f, e);
      }
    }
    let best = null;
    for (const [name, e] of all) {
      const known = name[0] !== "~", n = e.ns.size, top = Math.max(...e.ns);
      if (top > 2 * n + 1 || n < (known ? 2 : 3)) continue;
      if (!known && (e.count < 2 * n || !(e.ns.has(1) || e.ns.has(2)))) continue;
      const score = n + (name === "stage" || name === "level" ? 100 : known ? 50 : 0);
      if (!best || score > best.score) best = { name, score };
    }
    return best && best.name;
  }

  const LABEL = { stage: "Stage", bonus: "Bonus" };
  const title = s => s.replace(/_/g, " ").trim();
  function mark(kind, n, word) {
    return { kind, n: n ?? null, word: word || "", key: `${kind}:${n ?? word ?? ""}`,
      label: kind === "map" ? "" : `${LABEL[kind]}${n != null ? " " + n : word ? " " + title(word) : ""}` };
  }

  /** What a name says it is, on a map whose stages are named by `fam`: a mark, or null. */
  function says(w, fam, zone) {
    if (!w) return null;
    if (BONUS.test(w)) {
      const n = bonusOf(w);
      return mark("bonus", n, n == null ? bonusWord(w) : "");
    }
    if (fam) { const hit = families(w).find(([f]) => f === fam); if (hit) return mark("stage", hit[1]); }
    const m = /stage_?([a-z]{3,})/.exec(w);  // stage_pumpkin
    if (!fam && m && !/^(?:start|spawn|zone|fail|end)/.test(m[1])) return mark("stage", null, m[1]);
    if (zone && /^(?:zone_)?(?:map|main|game|timer)?_?(?:main_map_?)?(?:zone_?)?start(?:_?zone)?$/.test(w)) return mark("map");
    return null;
  }

  /** The map's marks, by: what they come from ("zones", "names", or "linear": no stages): { zones: [{ mark, lo, hi }], ends: [...], places: [{ at, name, count, mark }], by }. facts: /api/mapmarks. */
  function read(facts) {
    const f = facts || {}, count = new Map();
    for (const t of f.teleports || []) if (t) count.set(t.toLowerCase(), (count.get(t.toLowerCase()) || 0) + 1);
    const places = (f.places || []).map(p => ({ name: p.name || "", at: p.at, count: count.get((p.name || "").toLowerCase()) || 0, w: words(p.name) }));
    const all = (f.zones || []).map(z => ({ ...z, w: words(z.name) })).filter(z => z.w);
    const starts = all.filter(z => !ZONE_NO.test(z.w) && /start|stage_?\d+(?:_?zone)?$|(?:^|_)[sb]\d+(?:_|$)/.test(z.w));
    const zfam = family(starts.map(z => ({ w: z.w, count: 9 })));
    const zones = starts.map(z => ({ name: z.name, lo: z.lo, hi: z.hi, mark: says(z.w, zfam || (families(z.w).some(([f]) => f[0] !== "~") ? families(z.w)[0][0] : null), true) })).filter(z => z.mark);
    const ends = all.filter(z => /end/.test(z.w) && /map|stage|^(?:zone_)?end/.test(z.w) && !BONUS.test(z.w) && !/hop|jump|allow/.test(z.w));
    const pfam = family(places.map(p => ({ w: p.w, count: p.count })));
    for (const p of places) p.mark = says(p.w, pfam, false);
    const many = l => new Set(l.filter(x => x.mark && x.mark.kind === "stage").map(x => x.mark.key)).size;
    if (!pfam && many(places) < 3) for (const p of places) if (p.mark && p.mark.kind === "stage") p.mark = null;  // a word or two after "stage": not a set
    const nz = many(zones), np = many(places), zoned = nz > 0 && nz >= np - 1, named = np > 0;
    return { zones, ends, places, staged: zoned || named, by: zoned ? "zones" : named ? "names" : "linear" };
  }

  const inside = (z, x, y, h) => z.lo[0] <= x + 16 && z.hi[0] >= x - 16 && z.lo[1] <= y + 16 && z.hi[1] >= y - 16 && z.lo[2] <= h + 72 && z.hi[2] >= h;
  const spot = (x, y, z) => "p:" + [x, y, z].map(v => Math.round(v / 64)).join(",");

  /**
   * A run's stages in order: [{ label, kind, from, to, id, tries: [tick], jumps: [{ tick, id }] }], to is exclusive.
   * id is what a fix is kept under; tries are teleports back to the stage's start, jumps everything else inside it that
   * could have been a change (other teleports, and what a fix says isn't one).
   * fixes: { id: { as: "stage" | "bonus" | "same", name } }, and what you marked yourself: a place, { id: { as, name,
   * at: [x, y, z] } }, or a tick of this run, { id: { as, name, tick } }.
   */
  function split(run, info, fixes = {}) {
    const n = run && run.x ? run.x.length : 0;
    if (!n) return [];
    const at = i => [run.x[i], run.y[i], run.z[i]];
    const put = Object.entries(fixes).filter(([, f]) => (f.at || f.tick != null) && f.as !== "same");
    const label = (m, id) => (fixes[id] && fixes[id].name) || m.label;
    const as = (id, m) => {  // what your fix makes of a mark (or of a plain teleport)
      const f = fixes[id];
      if (!f || !f.as || (m && f.as === m.kind)) return m;
      return f.as === "same" ? null : { ...mark(f.as, null, id), label: "", key: id };
    };
    // where the run starts: in a start zone, else near where a stage's teleports land, else the map's first stage
    const place = p => { let b = null, d = 64; for (const q of info.places) { const e = Math.hypot(q.at[0] - p[0], q.at[1] - p[1], q.at[2] - p[2]); if (e < d) { d = e; b = q; } } return b; };
    const zoneAt = (p, tele) => info.zones.find(z => (tele || z.mark.kind !== "bonus") && inside(z, ...p));
    const p0 = at(0), z0 = zoneAt(p0, true);
    let first = z0 && z0.mark, near = 1024;
    if (!first) for (const q of info.places) if (q.mark) { const e = Math.hypot(q.at[0] - p0[0], q.at[1] - p0[1], q.at[2] - p0[2]); if (e < near) { near = e; first = q.mark; } }
    if (!first || (first.kind === "map" && info.staged)) first = info.staged ? mark("stage", 1) : mark("map");
    if (first.kind === "map" && put.some(([, f]) => f.as === "stage")) first = mark("stage", 1);  // yours: what's before the first is stage 1
    first = as("start", first) || first;
    const out = [{ kind: first.kind, key: first.key, n: first.n, from: 0, id: "start", mark: first, tries: [], jumps: [] }];
    let was = z0 || null;
    const used = new Set(), off = (q, i) => Math.hypot(q[0] - run.x[i], q[1] - run.y[i], q[2] - run.z[i]);
    const reached = (q, i) => { const d = off(q, i); return d < 96 && !(i + 1 < n && off(q, i + 1) < d); };  // as near as it gets
    for (let i = 1; i < n; i++) {
      const a = at(i - 1), p = at(i), tele = Math.hypot(p[0] - a[0], p[1] - a[1], p[2] - a[2]) > FAR, cur = out[out.length - 1];
      let m = null, id = null;
      if (tele) {
        const q = place(p);
        id = q && q.name ? "d:" + q.name.toLowerCase() : spot(...p);
        m = q && q.mark;
      }
      const z = zoneAt(p, tele);
      if (z && z !== was && (!m || z.mark.kind !== "map")) { m = z.mark; if (!tele || !id) id = "z:" + z.name.toLowerCase(); }
      was = z || null;
      if (!m && !tele && info.by === "names" && cur.kind === "stage" && cur.n != null)  // the next stage, reached without a teleport
        for (const q of info.places) if (q.mark && q.mark.kind === "stage" && q.mark.n === cur.n + 1 && Math.hypot(q.at[0] - p[0], q.at[1] - p[1], q.at[2] - p[2]) < 256) { m = q.mark; id = "d:" + q.name.toLowerCase(); break; }
      for (const [k, f] of put) if (!used.has(k) && (f.tick != null ? f.tick === i : reached(f.at, i))) { used.add(k); id = k; m = { ...mark(f.as, null, k), label: "" }; }
      if (!id) continue;
      if (m && m.kind === "map" && info.staged) m = mark("stage", 1);
      const found = m; m = as(id, m);
      if (m && m.key !== cur.key) out.push({ kind: m.kind, key: m.key, n: m.n, from: i, id, mark: m, tries: [], jumps: [] });
      else if (m && tele) cur.tries.push(i);
      else if (tele || (found && !m)) cur.jumps.push({ tick: i, id });
    }
    // labels: the map's number, else counted in the order they come
    let stage = 0, bonus = 0;
    out.forEach((s, i) => {
      s.to = i + 1 < out.length ? out[i + 1].from : n;
      if (s.kind === "stage") { stage = s.n ?? stage + 1; } else if (s.kind === "bonus") bonus = s.n ?? bonus + 1;
      s.label = label(s.mark, s.id) || (s.kind === "stage" ? `Stage ${stage}` : s.kind === "bonus" ? `Bonus ${bonus}` : "");
      delete s.mark;
    });
    return out;
  }
  /** The first tick in the map's end zone, or null. */
  function endTick(run, info) {
    if (!run || !run.x || !info.ends.length) return null;
    for (let i = 1; i < run.x.length; i++) if (info.ends.some(z => inside(z, run.x[i], run.y[i], run.z[i]))) return i;
    return null;
  }
  const at = (list, t) => { for (let i = list.length - 1; i >= 0; i--) if (t >= list[i].from) return list[i]; return list[0] || null; };
  return { read, split, at, endTick, words, says, family, spot, FAR };
})();
if (typeof module !== "undefined") module.exports = Stages;
