// The editor's movement (tasurf/editor_static/predict.js) against runs CS:S played: node --test tests/predict.test.js
// Each fixture is a run's own inputs and states with the map's brushes round its path (rust/bench/src/bin/cut_runs.rs).
"use strict";
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs"), path = require("node:path"), vm = require("node:vm"), zlib = require("node:zlib");

const PAGE = path.join(__dirname, "..", "tasurf", "editor_static");
const PREDICT = fs.readFileSync(path.join(PAGE, "predict.js"), "utf8"), MOVEMENT = fs.readFileSync(path.join(PAGE, "movement.wasm"));
const TICK_ERROR = 0.03125;  // units: the game's own collision distance
const RUN_ERROR = 0.25;      // units, over a whole run played from its first tick

async function simulator(fixture, timeline) {
  const clip = Buffer.from(fixture.clip, "base64");
  const page = { S: { norm: timeline || { map: fixture.map, length: 1, yaw: [0], keys: [], move_speed: 400 }, doc: null, ver: 0, pv: null, run: timeline ? fixture : null },
    valueAt: (yaw, t) => yaw[t], render() {}, performance, TextDecoder, setTimeout, clearTimeout, requestAnimationFrame: () => 0, cancelAnimationFrame() {},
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

// the timeline that plays a run
function timelineOf(run) {
  const names = { moveleft: 512, moveright: 1024, duck: 4, jump: 2, forward: 8, back: 16 };
  const keys = Object.entries(names).flatMap(([key, bit]) => run.buttons.flatMap((b, t) => b & bit ? [{ key, from: t, to: t + 1 }] : []));
  return { map: run.map, length: run.x.length, yaw: [...run.yaw], keys, move_speed: 400 };
}

test("a faster yaw over a ramp ends where the run did, sooner", async () => {
  const run = load("beginner_full_run"), sim = await simulator(run, timelineOf(run));
  const r = sim.improve(1345, 1401);  // the ramp entry of rust/bench
  assert.equal(r.error, undefined);
  assert.ok(r.after.speed > r.before.speed + 10 && r.after.ticks < r.before.ticks, JSON.stringify([r.before, r.after]));
  assert.deepEqual([r.points[0][0], r.points.at(-1)[0]], [1345, 1400]);
  assert.ok(sim.improve(0, 100).error && sim.improve(100, 105).error);
});

// Yaw keys are absolute angles, so a change early on spoils the ticks after it, which nobody touched: the root of
// "yaw changes feel unpredictable" (docs/research/back-to-your-line.md)
test("after a small yaw edit, a stretch brings the rest of the run back to its line", async () => {
  const run = load("beginner_full_run"), timeline = timelineOf(run), edit = 2360;
  for (let t = edit - 19; t < edit + 20; t++) {  // a key dragged 3 degrees
    const u = 1 - Math.abs(t - edit) / 20;
    timeline.yaw[t] += 3 * u * u * (3 - 2 * u);
  }
  const straysAfter = async () => {  // the first tick more than 64 u from the run
    const sim = await simulator(run, timeline);
    sim.update();
    while (!sim.result().done) await new Promise(r => setTimeout(r, 5));
    const p = sim.result(), i = p.x.findIndex((x, i) => Math.hypot(x - run.x[p.from + i], p.y[i] - run.y[p.from + i], p.z[i] - run.z[p.from + i]) > 64);
    return i < 0 ? run.x.length : p.from + i;
  };
  const spoiled = await straysAfter();
  assert.ok(spoiled < edit + 200, `left as it is, it strays at tick ${spoiled}`);
  const from = edit + 20, to = from + 100, r = (await simulator(run, timeline)).rejoin(from, to, run);
  assert.equal(r.error, undefined);
  assert.ok(r.after < 1 && r.after < r.before, JSON.stringify(r));
  r.points.forEach(([t, yaw], i) => {  // as the editor writes them: straight in between
    const [next, there] = r.points[i + 1] || [t + 1, yaw];
    for (let k = t; k < next; k++) timeline.yaw[k] = yaw + (there - yaw) * (k - t) / (next - t);
  });
  const back = await straysAfter();
  assert.ok(back > edit + 1500, `with those ticks aimed again, it strays at tick ${back}`);
});

test("a turn ends going the way it was asked to, with one key held", async () => {
  const run = load("beginner_full_run"), sim = await simulator(run, timelineOf(run)), wrap = d => ((d + 180) % 360 + 360) % 360 - 180;
  // in open air; at 221 and 569 a wall is near enough for a hard turn to hit it, which an easy one doesn't
  for (const from of [221, 569, 820, 1436, 3613, 4108]) for (const degrees of [12, -12]) {
    const to = from + 30, r = sim.turn(from, to, degrees);
    assert.equal(r.error, undefined, `tick ${from}`);
    const timeline = timelineOf(run);  // as the editor writes it
    assert.ok(Math.abs(r.points[0][1] - timeline.yaw[from]) <= 180, `tick ${from}: no whole turns from the yaw there before`);
    r.points.forEach(([t, yaw], i) => {
      const [next, there] = r.points[i + 1] || [t + 1, yaw];
      for (let k = t; k < next; k++) timeline.yaw[k] = yaw + (there - yaw) * (k - t) / (next - t);
    });
    timeline.keys = timeline.keys.flatMap(k => !/^(forward|back|move)/.test(k.key) || k.from < from || k.from >= to ? [k] : []);
    timeline.keys.push({ key: degrees > 0 ? "moveleft" : "moveright", from, to });
    const after = await simulator(run, timeline);
    after.update();
    while (!after.result().done) await new Promise(r => setTimeout(r, 5));
    const p = after.result(), i = to - 1 - p.from, heading = (x, y) => Math.atan2(y, x) * 180 / Math.PI;
    const turned = wrap(heading(p.vx[i], p.vy[i]) - heading(run.vx[from - 1], run.vy[from - 1]));
    assert.ok(Math.abs(turned - degrees) < 0.1, `tick ${from}: turned ${turned}, asked ${degrees}`);
    assert.ok(Math.abs(p.hspeed[i] - r.after) < 0.1);
  }
  assert.ok(sim.turn(1436, 1446, 120).error);
  // going nearly straight on hits a wall here, which turns you as far too, at a third of the speed
  for (const degrees of [-78, -85, -95]) assert.ok(sim.turn(487, 527, degrees).after > 850, `${degrees}: not off the wall`);
});

function movesOf(run) {
  const page = {};
  page.window = page;
  vm.runInNewContext(fs.readFileSync(path.join(__dirname, "../tasurf/editor_static/moves.js"), "utf8"), page);
  return [...page.Moves.find({ n: run.x.length, ground: t => !!run.on_ground[t], vz: t => run.vz[t] }, 12)];
}

test("a run's moves are its ramps and the air between them", () => {
  const run = load("beginner_full_run"), moves = movesOf(run);
  assert.deepEqual(moves.slice(-6).map(m => `${m.kind} ${m.from}`), ["air 3706", "ramp 3939", "air 4007", "ramp 4082", "air 4098", "ground 4173"]);
  assert.equal(moves[0].from, 0);
  moves.slice(1).forEach((m, i) => assert.equal(m.from, moves[i].to, "no gaps"));
  assert.equal(moves.at(-1).to, run.x.length);
  assert.ok(moves.every(m => m.to - m.from >= 14));
});
