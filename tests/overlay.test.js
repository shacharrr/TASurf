// The overlays on exported videos (tasurf/editor_static/stages.js and overlay.js): node --test tests/overlay.test.js
// The stages of runs the game played, from what the maps' authors named things, and what corrections make of them.
"use strict";
const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs"), path = require("node:path"), zlib = require("node:zlib");

const PAGE = path.join(__dirname, "..", "tasurf", "editor_static");
const Stages = require(path.join(PAGE, "stages.js")), Overlay = require(path.join(PAGE, "overlay.js"));

/** A recorded run, and what /api/mapmarks says of its map (from the entities kept with it). */
function load(name) {
  const run = JSON.parse(zlib.gunzipSync(fs.readFileSync(path.join(__dirname, "fixtures", name + ".json.gz"))));
  const c = Buffer.from(run.clip, "base64"), text = c.subarray(20 + c.readUInt32LE(8) * 16 + c.readUInt32LE(12) * 16).toString("latin1");
  const es = [...text.matchAll(/\{([^{}]*)\}/g)].map(m => Object.fromEntries([...m[1].matchAll(/"([^"]*)"\s+"([^"]*)"/g)].map(a => [a[1], a[2]])));
  return { run, info: Stages.read({
    places: es.filter(e => /^info_teleport_dest/.test(e.classname)).map(e => ({ name: e.targetname, at: e.origin.split(" ").map(Number) })),
    teleports: es.filter(e => e.classname === "trigger_teleport" && !e.landmark).map(e => e.target || ""), zones: [] }) };
}
const says = stages => stages.map(s => `${s.label}@${s.from}`).join(" ");
/** A run along x, 10 units a tick, with teleports: { tick: [x, y, z] }. */
function along(n, teleports = {}) {
  const run = { x: [], y: [], z: [], vx: [], vy: [], yaw: [], buttons: [], tick_interval: 0.015 };
  for (let i = 0, p = [0, 0, 0]; i < n; i++) {
    p = teleports[i] || [p[0] + (i ? 10 : 0), p[1], p[2]];
    run.x.push(p[0]); run.y.push(p[1]); run.z.push(p[2]); run.vx.push(660); run.vy.push(0); run.yaw.push(0); run.buttons.push(0);
  }
  return run;
}
const place = (name, ...at) => ({ name, at });
const three = { places: [place("stage1", 0, 0, 0), place("stage2", 0, 5000, 0), place("stage3", 0, 9000, 0), place("b1_start", 0, 0, 3000), place("ladder_top", 0, 5000, 900)],
  teleports: ["stage1", "stage2", "stage2", "stage3", "b1_start", "ladder_top"], zones: [] };

test("stages of recorded runs", () => {
  const { run, info } = load("beginner_full_run"), s = Stages.split(run, info);
  assert.equal(says(s), "Stage 1@0 Stage 2@275 Stage 3@605 Stage 4@971 Stage 5@1487 Stage 6@2033 Stage 7@3279");
  assert.deepEqual(s.map(x => x.tries), [[], [], [], [], [], [2603], [3833, 4085]]);
  // played before the December 2026 update: fine for stages, not for the prediction
  const d = load("devs_teleports"); assert.equal(says(Stages.split(d.run, d.info)), "Stage 1@0 Stage 2@936");
  const l = load("year3000_ramps"); assert.equal(l.info.by, "linear"); assert.equal(Stages.split(l.run, l.info).length, 1);
});

test("bonuses, tries and teleports inside a stage", () => {
  const info = Stages.read(three), run = along(700, { 100: [0, 5000, 0], 200: [0, 5000, 900], 300: [0, 5000, 0], 400: [0, 0, 3000], 500: [0, 9000, 0] });
  const s = Stages.split(run, info);
  assert.equal(says(s), "Stage 1@0 Stage 2@100 Bonus 1@400 Stage 3@500");
  assert.deepEqual([s[1].tries, s[1].jumps], [[300], [{ tick: 200, id: "d:ladder_top" }]]);
});

test("corrections: by place for the map, by tick for the timeline", () => {
  const info = Stages.read(three), run = along(700, { 100: [0, 5000, 0], 200: [0, 5000, 900], 300: [0, 5000, 0], 500: [0, 9000, 0] });
  const by = (map, timeline) => Overlay.model(run, info, { map, timeline });
  assert.equal(says(by({ "d:stage2": { as: "same" } }).stages), "Stage 1@0 Stage 3@500");
  assert.equal(by({ "d:stage2": { as: "same" } }).stages[0].jumps[0].id, "d:stage2", "still there to bring back");
  assert.equal(says(by({ "d:ladder_top": { as: "bonus", name: "Ladder" } }).stages), "Stage 1@0 Stage 2@100 Ladder@200 Stage 2@300 Stage 3@500");
  assert.equal(says(by({}, { marks: { "t:300": { as: "stage", tick: 300, name: "Again" } } }).stages), "Stage 1@0 Stage 2@100 Again@300 Stage 3@500");
  assert.equal(says(by({}, { marks: { start: { name: "Warm up" } } }).stages), "Warm up@0 Stage 2@100 Stage 3@500");
  assert.equal(says(by({}, { move: { "d:stage2#1": 90, "d:stage3#1": 50 } }).stages), "Stage 1@0 Stage 2@90 Stage 3@91", "never past its neighbour");
  const m = by({}, { timer0: 100, timer1: 400 }); assert.deepEqual([m.t0, m.t1], [100, 400]);
  assert.deepEqual(Overlay.events(m).map(e => e.type + e.tick), ["stage0", "stage100", "retry300", "inside200", "stage500", "timer0100", "timer1400"]);
});

test("a map without stages takes yours", () => {
  const run = along(500), info = Stages.read({}), m = Overlay.model(run, info, { map: { "m:2000,0,0": { as: "stage", at: [2000, 0, 0] } } });
  assert.equal(says(m.stages), "Stage 1@0 Stage 2@200");
  assert.equal(says(Overlay.model(run, info, {}).stages), "@0");
});

test("the timer stops in the map's end zone", () => {
  const info = Stages.read({ zones: [{ name: "map_start", lo: [-50, -50, 0], hi: [50, 50, 90] }, { name: "map_endzone", lo: [3000, -50, 0], hi: [3200, 50, 90] }] });
  assert.equal(Overlay.model(along(500), info, {}).t1, 299);
});

test("a dragged overlay stays where it's put, at the side it's near", () => {
  const { run, info } = load("beginner_full_run"), m = Overlay.model(run, info, {});
  for (const W of [1920, 1440, 2520]) for (const name of Overlay.NAMES) for (const [x, y] of [[50, 60], [W / 2 - 40, 500], [W - 700, 640]]) {
    const b = { ...Overlay.box(m, name, 1400, W), x, y }, p = Overlay.placeOf(b, W), c = Overlay.box(m, name, 1400, W, { [name]: p });
    assert.ok(Math.abs(c.x - x) < 0.3 && Math.abs(c.y - y) < 0.3, `${name} ${W} ${x},${y}: ${c.x},${c.y}`);
  }
});

test("frames are packed as compose.rs unpacks them", () => {
  const px = [[0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0], [1, 2, 3, 4], [5, 6, 7, 8], [9, 9, 9, 9], [9, 9, 9, 9], [9, 9, 9, 9]];
  assert.deepEqual([...Overlay.pack(new Uint8ClampedArray(px.flat()))], [4, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0x80, 1, 2, 3, 4, 5, 6, 7, 8, 3, 0, 0, 0, 9, 9, 9, 9]);
  const noise = new Uint8ClampedArray(4000).map((_, i) => (i * 7919) % 251); assert.equal(Overlay.pack(noise).length, 4004);  // hardly larger at worst
});
