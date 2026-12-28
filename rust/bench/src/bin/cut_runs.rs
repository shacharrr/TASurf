//! Cut what the tests and the benchmark need out of runs the game played.
//!
//!   cut_runs fixture RUN.csv MAP.bsp OUT.json [MAXSPEED]   then: gzip -9n OUT.json
//!   cut_runs scenes RUNS_DIR MAPS_DIR                      writes rust/bench/scenes
//!
//! A fixture holds what the game did each tick, as exact floats, and the map's brushes within reach of that path (not the
//! map): tests/predict.test.js plays the same inputs through the editor's movement and compares every tick. MAXSPEED is
//! the speed the run really had (runs before plugin 0.16 say 260 with a knife out, which is 250). A scene is a stretch of
//! a run a person played, for comparing ways to steer.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use serde_json::{json, Map, Value};
use tasurf::bspmap::read_clip;
use tasurf::editor::move_settings;
use tasurf::runcsv::{read_run, RunCsv};

type Res<T> = Result<T, String>;
type Point = [f64; 3];

/// Units round a fixture's path: the player's box, a tick's fall at terminal speed and the ground checks.
const FIXTURE_REACH: f64 = 96.0;
/// Units a solver may stray from the person's path and still meet the real map.
const SCENE_REACH: f64 = 700.0;
const STATE: [&str; 9] = ["x", "y", "z", "vx", "vy", "vz", "yaw", "forwardmove", "sidemove"];
const SETTINGS: [&str; 11] =
    ["dt", "gravity", "airaccelerate", "accelerate", "friction", "stopspeed", "maxspeed", "maxvelocity", "stepsize", "bounce", "bunnyhop"];

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["fixture", run, map, out] => fixture(run.as_ref(), map.as_ref(), out.as_ref(), None),
        ["fixture", run, map, out, maxspeed] => {
            fixture(run.as_ref(), map.as_ref(), out.as_ref(), Some(maxspeed.parse().map_err(|_| "MAXSPEED isn't a number")?))
        }
        ["scenes", runs, maps] => scenes(runs.as_ref(), maps.as_ref()),
        _ => Err("cut_runs fixture RUN.csv MAP.bsp OUT.json [MAXSPEED], or cut_runs scenes RUNS_DIR MAPS_DIR".into()),
    }
}

fn write(path: &Path, data: impl AsRef<[u8]>) -> Res<()> {
    fs::write(path, data).map_err(|e| format!("{}: {e}", path.display()))
}

fn fixture(run_path: &Path, map: &Path, out: &Path, maxspeed: Option<f64>) -> Res<()> {
    let run = read_run(run_path)?;
    let mut doc = Map::new();
    doc.insert("name".into(), json!(run_path.file_stem().and_then(|s| s.to_str())));
    doc.insert("map".into(), json!(run.get("map")));
    doc.insert("move".into(), move_settings(&run));
    if let Some(speed) = maxspeed {
        doc["move"]["maxspeed"] = json!(speed);
    }
    for column in ["x", "y", "z", "vx", "vy", "vz", "base_vx", "base_vy", "base_vz", "yaw"] {
        doc.insert(column.into(), json!(run.floats(column)?));
    }
    doc.insert("fwd".into(), json!(run.floats("forwardmove")?));
    doc.insert("side".into(), json!(run.floats("sidemove")?));
    for column in ["buttons", "on_ground", "ducked"] {
        doc.insert(column.into(), json!(run.ints(column)?));
    }
    let brushes = near_path(&read_clip(map)?, &positions(&run)?, FIXTURE_REACH);
    doc.insert("clip".into(), json!(base64(&brushes)));
    write(out, Value::Object(doc).to_string())
}

fn scenes(runs: &Path, maps: &Path) -> Res<()> {
    // name, run, map, first tick, last tick, what it is
    let list = [
        ("ramp_entry", "surf_beginner_rec_001", "surf_beginner", 1345, 1400, "onto a ramp at 860 u/s"),
        ("full_ramp", "surf_beginner_rec_001", "surf_beginner", 3437, 3600, "a long ramp from its top to its end"),
        ("ramp_to_ramp", "surf_leet_xl_beta7z_rec_001", "surf_leet_xl_beta7z", 200, 385, "three ramps in a row"),
    ];
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("scenes");
    let clip = |map: &str| read_clip(&maps.join(format!("{map}.bsp")));
    for (name, run_name, map, first, last, what) in list {
        let run = read_run(&runs.join(format!("{run_name}.csv")))?;
        write(&out.join(format!("{name}.tacl")), near_path(&clip(map)?, &positions(&run)?[first - 1..=last], SCENE_REACH))?;
        let mut columns: Vec<Vec<Value>> = Vec::new();
        for column in STATE {
            columns.push(run.floats(column)?.into_iter().map(Value::from).collect());
        }
        for column in ["buttons", "on_ground", "ducked"] {
            columns.push(run.ints(column)?.into_iter().map(Value::from).collect());
        }
        let settings = move_settings(&run);
        let from = first.saturating_sub(200); // the ticks before tell its stamina and any duck under way
        let doc = json!({
            "what": format!("{what} ({map}, ticks {first} to {last} of {run_name})"),
            "first": first - from,
            "settings": SETTINGS.map(|k| settings[k].clone()),
            "ticks": (from..=last).map(|t| columns.iter().map(|c| c[t].clone()).collect()).collect::<Vec<Vec<Value>>>(),
        });
        write(&out.join(format!("{name}.json")), format!("{doc}\n"))?;
    }
    // surf_goliath's stage 1: off its platform and along the first ramp
    let path: Vec<Point> = (0..30).map(|i| 200.0 * i as f64).map(|x| [4352.0 - x, -5184.0, 1104.0 - x * 0.6]).collect();
    write(&out.join("goliath.tacl"), near_path(&clip("surf_goliath")?, &path, 1500.0))
}

fn positions(run: &RunCsv) -> Res<Vec<Point>> {
    let (x, y, z) = (run.floats("x")?, run.floats("y")?, run.floats("z")?);
    Ok(x.into_iter().zip(y).zip(z).map(|((x, y), z)| [x, y, z]).collect())
}

/// The TACL data (rust/src/bspmap.rs) with only the brushes within reach of the points, and the entities those belong to.
fn near_path(clip: &[u8], points: &[Point], reach: f64) -> Vec<u8> {
    let word = |at: usize| u32::from_le_bytes(clip[at..at + 4].try_into().unwrap());
    let (brushes, planes, text) = (word(8) as usize, word(12) as usize, word(16) as usize);
    let planes_at = 20 + 16 * brushes;
    let text_at = planes_at + 16 * planes;
    let text: String = clip[text_at..text_at + text].iter().map(|b| *b as char).collect(); // any bytes, one char each
    let entities: Vec<&str> = text.split('{').skip(1).filter_map(|e| e.split_once('}')).map(|(e, _)| e).collect();
    let model = |e: &str| value(e, "model").and_then(|m| m.strip_prefix('*')).and_then(|m| m.parse::<u32>().ok());
    let origin = |of: u32| -> Point {
        let own = entities.iter().find(|e| model(e) == Some(of)).and_then(|e| value(e, "origin"));
        let v: Vec<f64> = own.unwrap_or("0 0 0").split_whitespace().map(|v| v.parse().unwrap()).collect();
        [v[0], v[1], v[2]]
    };

    let (mut table, mut kept, mut n_kept, mut models) = (Vec::new(), Vec::new(), 0u32, BTreeSet::new());
    for brush in 0..brushes {
        let [first, count, contents, of] = [0, 4, 8, 12].map(|o| word(20 + 16 * brush + o));
        let sides = &clip[planes_at + 16 * first as usize..][..16 * count as usize];
        let (lo, hi) = bounds(sides, origin(of));
        if points.iter().any(|p| (0..3).all(|a| lo[a] - reach <= p[a] && p[a] <= hi[a] + reach)) {
            table.extend([n_kept, count, contents, of].iter().flat_map(|v| v.to_le_bytes()));
            kept.extend(sides);
            n_kept += count;
            models.insert(of);
        }
    }

    let (mut wanted, rest): (Vec<&str>, Vec<&str>) = entities.iter().partition(|e| model(e).is_some_and(|m| models.contains(&m)));
    let targets: Vec<&str> = wanted.iter().flat_map(|e| [value(e, "target"), value(e, "landmark")]).flatten().collect();
    wanted.extend(rest.iter().filter(|e| value(e, "targetname").is_some_and(|n| targets.contains(&n))));
    let text = wanted.iter().map(|e| format!("{{{e}}}")).collect::<Vec<_>>().join("\n");
    let mut text: Vec<u8> = text.chars().map(|c| c as u8).collect();
    text.resize(text.len().next_multiple_of(4), 0);

    let head = [word(4), (table.len() / 16) as u32, n_kept, text.len() as u32];
    [b"TACL".to_vec(), head.iter().flat_map(|v| v.to_le_bytes()).collect(), table, kept, text].concat()
}

/// A brush's extent along each axis, from its axis-aligned sides.
fn bounds(sides: &[u8], origin: Point) -> (Point, Point) {
    let (mut lo, mut hi) = ([-1e9; 3], [1e9; 3]);
    for side in sides.chunks(16) {
        let v: Vec<f64> = side.chunks(4).map(|c| f32::from_le_bytes(c.try_into().unwrap()) as f64).collect();
        for a in 0..3 {
            if v[a] == 1.0 {
                hi[a] = f64::min(hi[a], v[3] + origin[a]);
            } else if v[a] == -1.0 {
                lo[a] = f64::max(lo[a], origin[a] - v[3]);
            }
        }
    }
    (lo, hi)
}

/// What an entity's text gives a key.
fn value<'a>(entity: &'a str, key: &str) -> Option<&'a str> {
    let quoted: Vec<&str> = entity.split('"').skip(1).step_by(2).collect();
    quoted.chunks_exact(2).find(|pair| pair[0] == key).map(|pair| pair[1])
}

fn base64(data: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for three in data.chunks(3) {
        let bits = (0..3).fold(0u32, |n, i| n << 8 | *three.get(i).unwrap_or(&0) as u32);
        for i in 0..4 {
            out.push(if i <= three.len() { DIGITS[(bits >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}
