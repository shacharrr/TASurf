//! The movement as the editor page's WebAssembly module (`tasurf/editor_static/predict.js` is the other side).
//!
//! Numbers go through buffers of f64 the page fills or reads: `buffer(len)` makes room for them, `out()` is where the answers are. A page
//! has one thread, one map and one prediction, so they live in one place here.

use std::cell::RefCell;
use std::collections::HashMap;

use crate::math::{heading, Vec3};
use crate::path::{Path, Tick};
use crate::player::{Command, Event, Player, Settings};
use crate::strafe::{Before, Input, Strafe};
use crate::world::World;

/// Numbers per tick in what the page sends and gets.
const PATH_ROW: usize = 15; // pos, vel, base, yaw, forward, side, buttons, ground, ducked
const INPUT_ROW: usize = 8; // yaw, forward, side, buttons, strafe offset, heading, swing, smooth (NaN: none)
const OUT_ROW: usize = 12; // pos, vel, ground, speed lost, yaw, side, buttons, event (0 none, 1 push, 2 teleport)

#[derive(Default)]
struct Page {
    buffer: Vec<f64>,
    out: Vec<f64>,
    world: Option<World>,
    paths: HashMap<u32, Path>,
    inputs: Vec<Input>,
    autobhop: bool,
    run: Option<Prediction>,
}

struct Prediction {
    player: Player,
    before: Before,
    set: Settings,
    next: usize,
}

thread_local!(static PAGE: RefCell<Page> = RefCell::default());

fn page<T>(f: impl FnOnce(&mut Page) -> T) -> T {
    PAGE.with(|p| f(&mut p.borrow_mut()))
}

fn vec3(v: &[f64]) -> Vec3 {
    [v[0], v[1], v[2]]
}

fn settings(v: &[f64]) -> Settings {
    Settings {
        dt: v[0],
        gravity: v[1],
        airaccelerate: v[2],
        accelerate: v[3],
        friction: v[4],
        stopspeed: v[5],
        maxspeed: v[6],
        maxvelocity: v[7],
        stepsize: v[8],
        bounce: v[9],
        bunnyhop: v[10],
    }
}

fn command(v: &[f64]) -> Command {
    Command { yaw: v[0], forward: v[1], side: v[2], buttons: v[3] as i32 }
}

fn row(player: &Player, cmd: &Command, event: Event, lost: f64) -> [f64; OUT_ROW] {
    let ([x, y, z], [vx, vy, vz]) = (player.pos, player.vel);
    [x, y, z, vx, vy, vz, player.ground as u8 as f64, lost, cmd.yaw, cmd.side, cmd.buttons as f64, event as u8 as f64]
}

/// Room for `len` numbers for the page to fill before the next call.
#[no_mangle]
pub extern "C" fn buffer(len: usize) -> *mut f64 {
    page(|p| {
        p.buffer.clear();
        p.buffer.resize(len, 0.0);
        p.buffer.as_mut_ptr()
    })
}

/// Where the last call's numbers are.
#[no_mangle]
pub extern "C" fn out() -> *const f64 {
    page(|p| p.out.as_ptr())
}

/// The map, from `bytes` bytes of collision data in the buffer. 0 when it isn't.
#[no_mangle]
pub extern "C" fn load_world(bytes: usize) -> i32 {
    page(|p| {
        let data: Vec<u8> = p.buffer.iter().flat_map(|v| v.to_bits().to_le_bytes()).take(bytes).collect();
        p.world = World::parse(&data).ok();
        p.run = None;
        p.world.is_some() as i32
    })
}

/// Keep a path under `id`: its settings, then a row per tick.
#[no_mangle]
pub extern "C" fn load_path(id: u32) {
    page(|p| {
        let (set, rows) = p.buffer.split_at(11);
        let tick = |r: &[f64]| Tick {
            pos: vec3(r),
            vel: vec3(&r[3..]),
            base: vec3(&r[6..]),
            cmd: command(&r[9..]),
            ground: r[13] != 0.0,
            ducked: r[14] != 0.0,
        };
        p.paths.insert(id, Path { set: settings(set), ticks: rows.chunks_exact(PATH_ROW).map(tick).collect() });
    })
}

#[no_mangle]
pub extern "C" fn drop_path(id: u32) {
    page(|p| p.paths.remove(&id));
}

/// The timeline: a row per tick.
#[no_mangle]
pub extern "C" fn load_inputs(autobhop: i32) {
    page(|p| {
        let given = |v: f64| (!v.is_nan()).then_some(v);
        let input = |r: &[f64]| Input {
            hand: command(r),
            strafe: given(r[4]).map(|offset| Strafe { offset, heading: given(r[5]), swing: given(r[6]), smooth: given(r[7]) }),
        };
        p.inputs = p.buffer.chunks_exact(INPUT_ROW).map(input).collect();
        p.autobhop = autobhop != 0;
        p.run = None;
    })
}

/// The first tick where the timeline doesn't play what the path played.
#[no_mangle]
pub extern "C" fn first_change(path: u32, starts_in_air: i32) -> usize {
    page(|p| p.paths[&path].first_change(&p.inputs, p.autobhop, starts_in_air != 0))
}

/// Get ready to play the timeline from tick `k` (1 or later), as the path left the player.
#[no_mangle]
pub extern "C" fn start_from_path(path: u32, k: usize) {
    page(|p| {
        let Some(world) = &p.world else { return };
        let path = &p.paths[&path];
        let yaw = p.inputs.get(k - 1).map_or(0.0, |i| i.hand.yaw);
        p.run = Some(Prediction { player: path.player(world, k), before: path.before(k, yaw), set: path.set, next: k });
    })
}

/// Get ready to play the timeline from tick 0. The buffer: settings, position, velocity, on the ground.
#[no_mangle]
pub extern "C" fn start_at() {
    page(|p| {
        let (set, at) = p.buffer.split_at(11);
        let player = Player::at(vec3(at), vec3(&at[3..]), at[6] != 0.0);
        let before = Before { yaw: p.inputs.first().map_or(0.0, |i| i.hand.yaw), side: 0.0, heading: None };
        p.run = Some(Prediction { player, before, set: settings(set), next: 0 });
    })
}

/// Play up to `ticks` more ticks of the timeline. Returns how many it played; `out` has a row for each.
#[no_mangle]
pub extern "C" fn advance(ticks: usize) -> usize {
    page(|p| {
        p.out.clear();
        let (Some(world), Some(run)) = (&p.world, &mut p.run) else { return 0 };
        let todo = p.inputs.iter().skip(run.next).take(ticks);
        let mut played = 0;
        for input in todo {
            let cmd = input.play(&run.player, &run.before, &run.set, p.autobhop);
            run.before = Before { yaw: input.hand.yaw, side: cmd.side, heading: Some(heading(run.player.vel)) };
            let done = run.player.tick(world, &run.set, &cmd);
            p.out.extend(row(&run.player, &cmd, done.event, done.lost));
            played += 1;
        }
        run.next += played;
        played
    })
}

/// Play a path's own commands again from its tick `k` (1 or later). `out` has a row per tick; returns how many.
#[no_mangle]
pub extern "C" fn replay(path: u32, k: usize, ticks: usize) -> usize {
    page(|p| {
        p.out.clear();
        let Some(world) = &p.world else { return 0 };
        let path = &p.paths[&path];
        let mut player = path.player(world, k);
        for tick in path.ticks.iter().skip(k).take(ticks) {
            let done = player.tick(world, &path.set, &tick.cmd);
            p.out.extend(row(&player, &tick.cmd, done.event, done.lost));
        }
        p.out.len() / OUT_ROW
    })
}

/// The speed the path's ticks `from..to` lost hitting things, one number a tick. Takes the stamina missing as `from`
/// starts, returns it as `to` does.
#[no_mangle]
pub extern "C" fn losses(path: u32, from: usize, to: usize, stamina: f64) -> f64 {
    page(|p| {
        p.out.clear();
        p.out.resize(to - from, 0.0);
        let Some(world) = &p.world else { return 0.0 };
        let out = &mut p.out;
        p.paths[&path].losses(world, from, to, stamina, |t, lost| out[t - from] = lost)
    })
}
