// The editor's movement (tasurf/editor_static/predict.js) against runs CS:S played: node --test tests/predict.test.js
// Each fixture is a run's own inputs and states with the map's brushes round its path (tests/make_run_fixture.py).
"use strict";
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs"), path = require("node:path"), vm = require("node:vm"), zlib = require("node:zlib");

const PAGE = path.join(__dirname, "..", "tasurf", "editor_static");
const PREDICT = fs.readFileSync(path.join(PAGE, "predict.js"), "utf8"), MOVEMENT = fs.readFileSync(path.join(PAGE, "movement.wasm"));
const TICK_ERROR = 0.03125;  // units: the game's own collision distance
const RUN_ERROR = 0.25;      // units, over a whole run played from its first tick

async function simulator(fixture) {
  const clip = Buffer.from(fixture.clip, "base64");
  const page = { S: { norm: { map: fixture.map, length: 1, yaw: [], keys: [], move_speed: 400 }, doc: null, ver: 0, pv: null, run: null },
    valueAt: () => 0, render() {}, performance, TextDecoder, setTimeout, clearTimeout, requestAnimationFrame: () => 0, cancelAnimationFrame() {},
    WebAssembly, fetch: async url => ({ ok: true, arrayBuffer: async () => new Uint8Array(url === "/movement.wasm" ? MOVEMENT : clip).buffer }) };
  page.window = page;
  vm.createContext(page);
  vm.runInContext(PREDICT, page);
  page.Predict.update();
  while (!page.Predict.world.ready) {
    assert.equal(page.Predict.world.error, null);
    await new Promise(r => setTimeout(r, 5));
  }
  return page.Predict;
}
const load = name => JSON.parse(zlib.gunzipSync(fs.readFileSync(path.join(__dirname, "fixtures", name + ".json.gz"))));

// wrong: single ticks known to come out wrong, each a surface the box ends a rounding away from (the game counts in float32)
for (const [name, what, wrong] of [
  ["beginner_full_run", "4263 ticks: ramps, walls, jumps, ducking on the ground and in the air", [3514]],
  ["devs_ramp_wall", "a ramp's end and a wall", []],
  ["devs_teleports", "ramps and teleports", []],
  ["leet_ramps", "long ramps", []],
]) {
  test(`${name}: ${what}`, async () => {
    const run = load(name), sim = await simulator(run), n = run.x.length;
    const bad = [];
    for (let t = 1; t < n; t++) {
      const [o] = sim.replay(run, t, 1);
      const dv = Math.hypot(o.vel[0] - run.vx[t], o.vel[1] - run.vy[t], o.vel[2] - run.vz[t]);
      if (o.err > TICK_ERROR || dv > 0.1) bad.push(t);
    }
    assert.deepEqual(bad, wrong, "ticks that don't end where the game's did");
    const whole = sim.replay(run, 1, n), worst = Math.max(...whole.map(o => o.err));
    assert.ok(worst < RUN_ERROR, `played from the first tick, the run strays ${worst.toFixed(3)} u`);
  });
}
