//! What the back end's tests share: small timelines, and run CSVs in the plugin's format (plugin/scripting/tasurf/record.sp).
#![allow(dead_code)]

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};
use tasurf::bake::{bake_inputs, render_baked, TickInput};
use tasurf::editdoc::{apply_edits, apply_op, normalized, Edits};
use tasurf::physics::{air_tick, AirParams};
use tasurf::py::{bits_to_float, float_to_bits};
use tasurf::timeline::{parse_timeline, Timeline};
use tasurf_movement::{math::Vec3, player::Command, world::World};

pub const SURF: AirParams = AirParams { dt: 0.015, gravity: 800.0, airaccelerate: 150.0, maxspeed: 250.0, maxvelocity: 3500.0 };

pub const COLUMNS: &str = "tick,yaw,pitch,forwardmove,sidemove,buttons,x,y,z,vx,vy,vz,hspeed,on_ground,ground_entity,\
ducked,base_vx,base_vy,base_vz,x_bits,y_bits,z_bits,vx_bits,vy_bits,vz_bits,yaw_bits,pitch_bits";

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

/// A plugin source file, by its path under plugin/scripting.
pub fn plugin(rel: &str) -> String {
    let path = repo().join("plugin").join("scripting").join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).replace("\r\n", "\n")
}

/// A new empty folder, removed when dropped.
pub struct Temp(pub PathBuf);

impl Temp {
    pub fn new() -> Temp {
        let dir = std::env::temp_dir().join(format!("tasurf-test-{}-{}", std::process::id(), tasurf::editor::random_id()));
        std::fs::create_dir_all(&dir).unwrap();
        Temp(dir)
    }

    pub fn write(&self, rel: &str, data: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, data).unwrap();
        path
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// ---- timelines -----------------------------------------------------------

/// `doc` with these fields set.
pub fn with(doc: &Value, fields: Value) -> Value {
    let mut out = doc.clone();
    for (k, v) in fields.as_object().unwrap() {
        out[k] = v.clone();
    }
    out
}

pub fn without(doc: &Value, field: &str) -> Value {
    let mut out = doc.clone();
    out.as_object_mut().unwrap().remove(field);
    out
}

pub fn parse(doc: &Value) -> Timeline {
    parse_timeline(doc, None, &[]).unwrap()
}

/// Why this timeline is refused.
pub fn refused(doc: &Value) -> String {
    parse_timeline(doc, None, &[]).expect_err(&format!("accepted: {doc}")).0
}

pub fn inputs(doc: &Value) -> Vec<TickInput> {
    bake_inputs(&parse(doc))
}

pub fn baked(doc: &Value) -> String {
    let tl = parse(doc);
    render_baked(&tl, &bake_inputs(&tl))
}

/// 120 ticks with a curve, a pitch and keys, for the tick operations.
pub fn ops_doc() -> Value {
    json!({
        "_comment": "keep me", "format": "tasurf-timeline", "version": 1, "name": "ed", "map": "surf_test", "length": 120,
        "settings": {"sv_airaccelerate": 150},
        "start": {"origin": [0.0, 0.0, 0.0], "angles": [0.0, 90.0, 0.0]},
        "yaw": {"keys": [[0, 90.0], [30, 120.0], [60, 100.0, "smooth"], [100, 150.0]]},
        "pitch": {"keys": [[0, 0.0], [80, 10.0]]},
        "keys": [{"key": "W", "from": 0, "to": 25}, {"key": "D", "from": 20, "to": 70}, {"key": "jump", "from": 40, "to": 41}],
    })
}

/// What the editor page sends as its edits.
pub fn edits_of(doc: &Value) -> Value {
    let norm = normalized(&parse(doc));
    let sent = ["length", "yaw", "pitch", "keys", "strafe", "view_pitch"];
    Value::Object(sent.iter().filter_map(|k| Some((k.to_string(), norm.get(*k)?.clone()))).collect())
}

pub fn try_op(edits: &Value, op: Value) -> Result<(Value, String), String> {
    let edits = Edits::from_json(edits).map_err(|e| e.0)?;
    let (new, message) = apply_op(&edits, op.as_object().unwrap()).map_err(|e| e.0)?;
    Ok((new.to_json(), message))
}

pub fn op(edits: &Value, op: Value) -> Value {
    try_op(edits, op).unwrap().0
}

pub fn edited(doc: &Value, edits: &Value) -> Value {
    apply_edits(doc, edits).unwrap()
}

/// The edited timeline's inputs.
pub fn play(doc: &Value, edits: &Value) -> Vec<TickInput> {
    inputs(&edited(doc, edits))
}

/// The same JSON whether numbers are written 2 or 2.0.
pub fn loose(v: &Value) -> Value {
    match v {
        Value::Number(n) => json!(n.as_f64().unwrap() + 0.0),
        Value::Array(a) => a.iter().map(loose).collect(),
        Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), loose(v))).collect::<Map<_, _>>()),
        _ => v.clone(),
    }
}

#[track_caller]
pub fn same_json(got: &Value, want: Value) {
    assert_eq!(loose(got), loose(&want));
}

/// Exactly the same command.
pub fn bits(t: &TickInput) -> (String, String, f64, f64, i64) {
    (float_to_bits(t.yaw), float_to_bits(t.pitch), t.forwardmove, t.sidemove, t.buttons)
}

pub fn f32(x: f64) -> f64 {
    bits_to_float(&float_to_bits(x)).unwrap()
}

#[track_caller]
pub fn near(a: f64, b: f64, by: f64) {
    assert!((a - b).abs() <= by, "{a} isn't within {by} of {b}");
}

// ---- runs ----------------------------------------------------------------

#[derive(Clone)]
pub struct Row {
    pub tick: usize,
    pub yaw: f64,
    pub side: f64,
    pub buttons: i64,
    pub pos: Vec3,
    pub vel: Vec3,
    pub ground: bool,
}

impl Row {
    fn line(&self) -> String {
        let xyz = |v: Vec3| v.map(f32);
        let (pos, vel) = (xyz(self.pos), xyz(self.vel));
        let six = |v: &[f64]| v.iter().map(|c| format!("{c:.6}")).collect::<Vec<_>>().join(",");
        let hex = |v: &[f64]| v.iter().map(|c| float_to_bits(*c)).collect::<Vec<_>>().join(",");
        let moves = six(&[self.yaw, 0.0, 0.0, self.side]);
        let ground = if self.ground { "1,0" } else { "0,-1" };
        let speed = vel[0].hypot(vel[1]);
        format!(
            "{},{moves},{},{},{},{speed:.6},{ground},0,0.000000,0.000000,0.000000,{},{},{}",
            self.tick,
            self.buttons,
            six(&pos),
            six(&vel),
            hex(&pos),
            hex(&vel),
            hex(&[self.yaw, 0.0])
        )
    }
}

pub fn run_csv(rows: &[Row], header: &[(&str, &str)]) -> String {
    let dt = float_to_bits(0.015);
    let mut head = vec![
        ("tasurf-run", "1"),
        ("name", "t"),
        ("baked_hash", "0123456789abcdef"),
        ("map", "surf_test"),
        ("status", "complete"),
        ("settle_ticks", "1"),
        ("tick_interval", "0.015000"),
        ("tick_interval_bits", dt.as_str()),
        ("cvar.sv_gravity", "800"),
        ("cvar.sv_airaccelerate", "150"),
        ("cvar.sv_maxspeed", "320"),
        ("cvar.sv_maxvelocity", "3500"),
        ("player.maxspeed", "250.000000"),
        ("start.gravity", "1.000000"),
        ("start.lagged_movement", "1.000000"),
    ];
    for (key, value) in header {
        match head.iter_mut().find(|(k, _)| k == key) {
            Some(slot) => slot.1 = value,
            None => head.push((key, value)),
        }
    }
    let mut text: String = head.iter().map(|(k, v)| format!("# {k} {v}\n")).collect();
    text += COLUMNS;
    text.push('\n');
    for row in rows {
        text += &row.line();
        text.push('\n');
    }
    text
}

/// `n` free-flight ticks holding D, as TASurf's movement plays them (rounded to float32 like the game's). `event` can
/// change the state after a tick, as a map trigger would.
pub fn simulate(n: usize, yaw: impl Fn(f64) -> f64, event: impl Fn(usize, Vec3, Vec3) -> (Vec3, Vec3)) -> Vec<Row> {
    let air = World::empty();
    let (mut pos, mut vel) = ([0.0, 0.0, 500.0], [600.0, 0.0, 0.0]);
    (0..n)
        .map(|tick| {
            if tick > 0 {
                let cmd = Command { yaw: yaw(tick as f64), side: 400.0, ..Command::default() };
                let player = air_tick(&air, &SURF, pos, vel, &cmd, 1.0);
                (pos, vel) = event(tick, player.pos, player.vel);
                (pos, vel) = (pos.map(f32), vel.map(f32));
            }
            Row { tick, yaw: yaw(tick as f64), side: 400.0, buttons: 1024, pos, vel, ground: false }
        })
        .collect()
}

pub fn nothing(_: usize, pos: Vec3, vel: Vec3) -> (Vec3, Vec3) {
    (pos, vel)
}
