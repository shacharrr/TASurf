// Moves: a run cut into the stretches a surfer thinks in, on the ground, in the air, on a ramp. They are worked out
// from the path each time and stored nowhere, so every timeline has them (docs/research/moves.md).
"use strict";
(() => {
  const SHORTEST = 14;                     // ticks: anything shorter (a hop's landing, a brush with a wall) belongs to the move before it
  const REACH = 6, TOUCHES = 4, OFF = 0.5; // a tick is on a ramp when 4 of the 13 round it change the climb by more than 0.5 u/s besides gravity's pull

  // path: { n, from, ground(t), vz(t) }, ticks from .. n - 1 known; pull: what gravity takes off vz in a tick.
  // Returns [{ kind: "ground" | "air" | "ramp", from, to }], to exclusive, covering all of them.
  function find({ n, from = 0, ground, vz }, pull) {
    const touching = new Uint8Array(n + 1);
    for (let t = from + 1; t < n; t++) touching[t] = !ground(t) && Math.abs(vz(t) - vz(t - 1) + pull) > OFF ? 1 : 0;
    let near = 0;
    for (let t = from; t <= Math.min(n - 1, from + REACH - 1); t++) near += touching[t];
    const runs = [];
    for (let t = from; t < n; t++) {
      if (t + REACH < n) near += touching[t + REACH];
      if (t - REACH - 1 >= from) near -= touching[t - REACH - 1];
      const kind = ground(t) ? "ground" : near >= TOUCHES ? "ramp" : "air", last = runs[runs.length - 1];
      if (last && last.kind === kind) last.to = t + 1; else runs.push({ kind, from: t, to: t + 1 });
    }
    const moves = [];
    for (const r of runs) {
      const last = moves[moves.length - 1];
      if (last && (r.to - r.from < SHORTEST || last.kind === r.kind)) last.to = r.to;
      else if (last && moves.length === 1 && last.to - last.from < SHORTEST) Object.assign(last, { kind: r.kind, to: r.to });
      else moves.push({ ...r });
    }
    return moves;
  }
  // the index of the move tick t is in (the last one when it's past them)
  const at = (moves, t) => { const i = moves.findIndex(m => t < m.to); return i < 0 ? moves.length - 1 : i; };

  window.Moves = { find, at };
})();
