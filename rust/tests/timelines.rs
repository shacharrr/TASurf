//! Timelines: what is read, what is refused, and the baked file the plugin plays.

mod common;

use common::*;
use serde_json::{json, Value};
use tasurf::bake::{bake_inputs, fnv1a32, fnv1a32_hash, read_baked, render_baked, render_baked_with, FNV_OFFSET};
use tasurf::buttons::*;
use tasurf::camera::{camera_yaws, view_yaw_lines, CAM_MARGIN};
use tasurf::editdoc::normalized;
use tasurf::interp::{joint_half, joint_slopes, sample, value_at, wrap_degrees, Interp, Key};
use tasurf::py::{bits_to_float, float_to_bits, fmod};
use tasurf::timeline::load_timeline;

fn doc() -> Value {
    json!({
        "format": "tasurf-timeline", "version": 1, "name": "t", "map": "surf_test", "length": 20,
        "start": {"origin": [1.0, 2.0, 3.0], "angles": [0.0, 90.0, 0.0]},
        "yaw": {"keys": [[0, 90.0]]},
    })
}

fn keys(keys: Value) -> Vec<tasurf::bake::TickInput> {
    inputs(&with(&doc(), json!({ "keys": keys })))
}

fn unreadable(text: &str) -> String {
    read_baked(text).expect_err("read").0
}

// ---- keys ----------------------------------------------------------------

#[test]
fn a_key_is_held_up_to_but_not_on_its_last_tick() {
    let played = keys(json!([{"key": "D", "from": 5, "to": 8}]));
    let held: Vec<i64> = played.iter().filter(|t| t.buttons & IN_MOVERIGHT != 0).map(|t| t.tick).collect();
    assert_eq!(held, [5, 6, 7]);
    assert_eq!(played[4..9].iter().map(|t| t.sidemove).collect::<Vec<_>>(), [0.0, 400.0, 400.0, 400.0, 0.0]);
    let short = keys(json!([["a", 2, 4]]));
    assert_eq!(short, keys(json!([{"key": "moveleft", "from": 2, "to": 4}])));
    assert_eq!(short[2].sidemove, -400.0);
    assert!(keys(json!([["D", 0, 5], ["D", 5, 10]]))[..10].iter().all(|t| t.buttons & IN_MOVERIGHT != 0));
}

#[test]
fn opposite_keys_cancel_like_a_real_client() {
    let played = keys(json!([["W", 0, 10], ["S", 5, 10], ["A", 0, 10], ["D", 0, 10]]));
    assert_eq!(played[0].forwardmove, 400.0);
    assert_eq!((played[5].forwardmove, played[5].sidemove), (0.0, 0.0));
    assert_eq!(played[5].buttons, IN_FORWARD | IN_BACK | IN_MOVELEFT | IN_MOVERIGHT);
}

#[test]
fn move_speed_values_and_other_buttons() {
    let fast = json!({"input": {"move_speed": 450}, "keys": [["W", 0, 2], {"key": "D", "from": 0, "to": 2, "value": 123.5}]});
    let played = inputs(&with(&doc(), fast));
    assert_eq!((played[0].forwardmove, played[0].sidemove), (450.0, 123.5));
    let played = keys(json!([["jump", 3, 4], ["duck", 3, 6], ["walk", 0, 1]]));
    assert_eq!([0, 3, 4].map(|t| played[t].buttons), [IN_SPEED, IN_JUMP | IN_DUCK, IN_DUCK]);
    assert_eq!(played[3].forwardmove, 0.0);
}

#[test]
fn bad_keys_are_refused() {
    for (keys, why) in [
        (json!([["D", 5, 5]]), "must be >"),
        (json!([["D", 0, 21]]), "<= length"),
        (json!([["D", -1, 3]]), "outside the timeline"),
        (json!([["X", 0, 3]]), "unknown key"),
        (json!([["D", 0, 5], ["d", 4, 8]]), "overlaps"),
        (json!([{"key": "jump", "from": 0, "to": 1, "value": 3}]), "only movement keys"),
        (json!([{"key": "D", "form": 0, "to": 1}]), "unknown field"),
    ] {
        let error = refused(&with(&doc(), json!({ "keys": keys })));
        assert!(error.contains(why), "{error}");
    }
    assert!(refused(&with(&doc(), json!({"lenght": 5}))).contains("unknown field"));
    let commented = json!({"_comment": "hi", "keys": [{"_comment": "section"}, {"key": "D", "from": 0, "to": 1, "_why": "x"}]});
    assert_eq!(parse(&with(&doc(), commented)).keys.len(), 1);
}

// ---- yaw and pitch -------------------------------------------------------

#[test]
fn yaw_turns_through_180_and_is_sent_wrapped() {
    let yaws: Vec<f64> = inputs(&with(&doc(), json!({"yaw": {"keys": [[0, 170.0], [10, 190.0]]}}))).iter().map(|t| t.yaw).collect();
    assert_eq!((yaws[0], yaws[5], yaws[10]), (170.0, 180.0, -170.0));
    let long_way = parse(&with(&doc(), json!({"yaw": {"keys": [[0, 170.0], [10, -170.0]]}})));
    assert!(long_way.warnings.iter().any(|w| w.contains("190.0")), "{:?}", long_way.warnings);
    for a in [-1080.0, -540.0, -360.0, -180.0, -0.5, 0.0, 179.999, 180.0, 359.0, 360.0, 540.0, 3600.25] {
        let w = wrap_degrees(a);
        assert!(-180.0 < w && w <= 180.0);
        near(((w - a) / 360.0).round() * 360.0, w - a, 1e-9);
    }
    // recorded yaws are float32: whole turns must not change them
    for a in [179.98348999023438, -179.98348999023438, 89.12001037597656, 0.0001234, -2.5e-05, 180.0].map(f32) {
        assert_eq!([a, a + 720.0, a - 1080.0].map(wrap_degrees), [a; 3]);
    }
}

#[test]
fn pitch_is_the_starts_unless_it_has_keys() {
    let looking_down = with(&doc(), json!({"start": {"origin": [1.0, 2.0, 3.0], "angles": [12.5, 90.0, 0.0]}}));
    assert!(inputs(&looking_down).iter().all(|t| t.pitch == 12.5));
    let track = json!({"pitch": {"keys": [{"tick": 0, "value": 0.0}, {"tick": 10, "value": 10.0}]}});
    assert_eq!(inputs(&with(&doc(), track))[5].pitch, 5.0);
}

#[test]
fn bad_tracks_are_refused() {
    for (yaw, why) in [
        (json!({"keys": []}), "non-empty"),
        (json!({"keys": [[0, 1.0], [0, 2.0]]}), "greater than"),
        (json!({"keys": [[25, 1.0]]}), "outside"),
        (json!({"keys": [[0, 1.0, "bezier"]]}), "interp must be"),
        (json!({"keys": [[0, 1.0]], "default_interp": "nope"}), "default_interp"),
        (json!({"keys": [[0, 1.0, "cubic", "x"]]}), "keys[0][3]"),
        (json!({"keys": [[0, 1.0, "cubic", 1.0, 2, 3]]}), "expected [tick, value]"),
        (json!({"keys": [{"tick": 0, "value": 1.0, "slope": null}]}), "keys[0].slope"),
        (json!({"keys": [[0, 1.0, "joint", null, -1]]}), "can't be negative"),
    ] {
        let error = refused(&with(&doc(), json!({ "yaw": yaw })));
        assert!(error.contains(why), "{error}");
    }
}

// ---- curves --------------------------------------------------------------

fn key(tick: i64, value: f64, interp: Interp) -> Key {
    Key::new(tick, value, interp)
}

fn rates(v: &[f64]) -> Vec<f64> {
    v.windows(2).map(|w| w[1] - w[0]).collect()
}

fn sharpest(r: &[f64]) -> f64 {
    r.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f64::max)
}

#[test]
fn each_kind_of_curve() {
    use Interp::*;
    let held = [key(10, 5.0, Linear), key(20, 15.0, Linear)];
    assert_eq!((value_at(&held, 0), value_at(&held, 25)), (5.0, 15.0));
    let mixed = [key(0, 0.0, Hold), key(4, 4.0, Linear), key(8, 8.0, Linear)];
    assert_eq!(sample(&mixed, 9), [0.0, 0.0, 0.0, 0.0, 4.0, 5.0, 6.0, 7.0, 8.0]);
    let smooth = [key(0, 0.0, Smooth), key(10, 10.0, Linear)];
    assert_eq!((value_at(&smooth, 0), value_at(&smooth, 10)), (0.0, 10.0));
    near(value_at(&smooth, 5), 5.0, 1e-9);
    assert!(value_at(&smooth, 1) < 1.0, "eases in");
    let cubic = [key(0, 0.0, Cubic), key(10, 30.0, Cubic), key(25, 10.0, Cubic), key(40, 50.0, Linear)];
    cubic.iter().for_each(|k| near(value_at(&cubic, k.tick), k.value, 1e-9));
    let line = [key(0, 0.0, Cubic), key(10, 20.0, Cubic), key(30, 60.0, Linear)];
    (0..31).for_each(|t| near(value_at(&line, t), 2.0 * t as f64, 1e-9));
}

#[test]
fn a_keys_own_slope_is_the_curves_there() {
    use Interp::*;
    let keys = [Key { slope: Some(3.0), ..key(0, 0.0, Cubic) }, Key { slope: Some(-1.0), ..key(10, 10.0, Cubic) }];
    for t in 0..11 {
        let s = t as f64 / 10.0; // the cubic Hermite with slopes 3 and -1 over 10 ticks
        let want = (-2.0 * s.powi(3) + 3.0 * s * s) * 10.0 + (s.powi(3) - 2.0 * s * s + s) * 30.0 - (s.powi(3) - s * s) * 10.0;
        near(value_at(&keys, t), want, 1e-9);
    }
    // a line of slope 2 into a cubic that starts with it: no corner. Without the slope, there is one
    let slope = |i, slope| Key { slope: Some(slope), ..i };
    let joined = [key(0, 0.0, Linear), slope(key(10, 20.0, Cubic), 2.0), slope(key(20, 20.0, Linear), 0.0), key(30, 20.0, Linear)];
    let plain = [key(0, 0.0, Linear), key(10, 20.0, Cubic), key(20, 20.0, Linear), key(30, 20.0, Linear)];
    assert!(rates(&sample(&joined, 31))[10] > 1.6);
    assert!(rates(&sample(&plain, 31))[10] < 1.0);
}

#[test]
fn joints_are_straight_lines_rounded_at_the_keys() {
    use Interp::*;
    let keys = [key(0, 0.0, Joint), key(40, -80.0, Joint), key(80, 0.0, Joint), key(100, 30.0, Joint)];
    let v = sample(&keys, 101);
    let r = rates(&v);
    assert!(keys.iter().all(|k| v[k.tick as usize] == k.value));
    assert_eq!(joint_half(&keys, 1), 10.0); // a quarter of the shorter segment beside it
    for steady in [&r[..30], &r[50..70]] {
        assert!(steady.iter().all(|x| (x - steady[0]).abs() < 1e-9));
    }
    assert!(r[0] < -2.0, "tilted past key to key, so the rounded joint reaches -80");
    assert!(r[29..51].windows(2).all(|w| w[0] < w[1] + 1e-12), "turns round evenly");
    assert!(sharpest(&r) < 0.35);
    assert_eq!(v.iter().copied().fold(0.0, f64::min), -80.0);

    let width = |joint| [keys[0], Key { joint: Some(joint), ..keys[1] }, keys[2]];
    assert_eq!(rates(&sample(&width(0.0), 81))[38..42], [-2.0, -2.0, 2.0, 2.0]);
    assert!(sharpest(&rates(&sample(&width(40.0), 81))) < sharpest(&rates(&sample(&keys[..3], 81))));

    let mut long = keys.to_vec();
    long.extend([key(130, 10.0, Cubic), key(150, 40.0, Joint), key(160, 0.0, Linear)]);
    assert_eq!((0..170).map(|t| value_at(&long, t)).collect::<Vec<_>>(), sample(&long, 170));

    let into_cubic = [key(0, 0.0, Joint), key(30, 60.0, Cubic), key(60, 60.0, Joint), key(90, 0.0, Linear)];
    let r = rates(&sample(&into_cubic, 91));
    assert_eq!(r[28], 2.0);
    assert!((r[30] - r[29]).abs() < 0.1 && (r[60] - r[59]).abs() < 0.1);
}

#[test]
fn moving_a_joint_reshapes_the_curve_near_it_only() {
    let keys: Vec<Key> = (0..30).map(|i| key(10 * i, if i % 2 == 0 { 20.0 } else { -20.0 } + i as f64, Interp::Joint)).collect();
    let mut moved = keys.clone();
    moved[25].value += 15.0;
    let (a, b) = (sample(&keys, 300), sample(&moved, 300));
    assert_eq!(a[..150], b[..150]);
    assert_ne!(a[240..250], b[240..250]);
}

#[test]
fn a_slope_a_smooth_curve_left_on_a_joint_key_is_ignored() {
    use Interp::*;
    let first = Key { slope: Some(11.3), ..key(0, 2.6, Cubic) };
    let clean = [first, key(5, 62.5, Joint), key(15, 36.8, Joint), key(25, 37.5, Joint), key(30, 37.0, Linear)];
    let mut left = clean;
    for (k, slope) in left[1..4].iter_mut().zip([11.98, -2.57, 11.98]) {
        k.slope = Some(slope);
    }
    let v = sample(&left, 31);
    assert_eq!(v, sample(&clean, 31));
    assert!(v[5..13].windows(2).all(|w| w[0] > w[1]));
    assert!(v[5..25].iter().all(|x| *x > 35.5));
    let mut said = clean; // only with a width is a slope the joint's line
    said[1] = Key { slope: Some(-1.0), joint: Some(2.5), ..clean[1] };
    assert_eq!(joint_slopes(&said, 1, 1)[&1], -1.0);
}

// ---- the start -----------------------------------------------------------

fn start(changes: Value) -> Value {
    with(&doc(), json!({"start": with(&doc()["start"], changes)}))
}

#[test]
fn a_captured_starts_exact_bits() {
    let bits = |v: [f64; 3]| json!(v.map(float_to_bits));
    parse(&start(json!({"origin_bits": bits([1.0, 2.0, 3.0])})));
    let stale = start(json!({"origin_bits": bits([1.0, 2.0, 3.0]), "origin": [1.0, 2.0, 4.0]}));
    assert!(refused(&stale).contains("delete the matching"));
    let next = 3.0000002384185791; // the next float32 above 3
    let read = read_baked(&baked(&start(json!({"origin_bits": bits([1.0, 2.0, next])})))).unwrap();
    assert_eq!(read.start_get("origin_bits").unwrap()[2], float_to_bits(next));
    for x in [0.0, 1.0, -31.0, 3616.0, 0.1, -1234.5678, 1e-7] {
        assert_eq!(float_to_bits(bits_to_float(&float_to_bits(x)).unwrap()), float_to_bits(x));
    }
    assert_eq!(float_to_bits(-0.0), "00000000");
}

/// A start without stamina once let a jump just before tas_run slow the next run's walking.
#[test]
fn the_games_slowdowns_are_always_reset() {
    let read = read_baked(&baked(&doc())).unwrap();
    assert_eq!(read.start_get("stamina").unwrap(), &["0.000000"]);
    assert_eq!(read.start_get("velocity_modifier").unwrap(), &["1.000000"]);
    assert!(refused(&start(json!({"ducked": true}))).contains("ducked"));
    assert!(refused(&start(json!({"map": "surf_other"}))).contains("captured on map"));
}

#[test]
fn a_start_file_is_found_beside_the_timeline_or_in_the_game() {
    let tmp = Temp::new();
    let spot = json!({"format": "tasurf-start", "version": 1, "map": "surf_test", "origin": [5.0, 6.0, 7.0],
                      "angles": [0.0, 45.0, 0.0], "on_ground": true, "ground_entity": 0, "maxspeed": 250.0});
    tmp.write("game_starts/surf_test.json", spot.to_string());
    let path = tmp.write("timelines/t.json", with(&doc(), json!({"start": "surf_test"})).to_string());
    assert!(load_timeline(&path, &[]).unwrap_err().0.contains("could not find start file"));
    let tl = load_timeline(&path, &[tmp.0.join("game_starts")]).unwrap();
    assert_eq!((tl.start.origin, tl.start.on_ground.as_str()), ([5.0, 6.0, 7.0], "yes"));
    let read = read_baked(&render_baked(&tl, &bake_inputs(&tl))).unwrap();
    assert_eq!(read.start_get("on_ground").unwrap(), &["yes"]);
    assert_eq!(read.start_get("maxspeed").unwrap(), &["250.000000"]);
}

// ---- the baked file ------------------------------------------------------

#[test]
fn the_example_bakes_and_reads_back() {
    let load = || load_timeline(&repo().join("timelines").join("example_surf.json"), &[]).unwrap();
    let tl = load();
    let played = bake_inputs(&tl);
    let text = render_baked(&tl, &played);
    assert_eq!(text, render_baked(&load(), &bake_inputs(&load())), "the same every time");
    let read = read_baked(&text).unwrap();
    assert_eq!((read.name.as_str(), read.map.as_str(), read.inputs.len() as i64), ("example_surf", "surf_beginner", tl.length));
    let setting = |name: &str| read.settings.iter().find(|(k, _)| k == name).unwrap().1.clone();
    assert_eq!((setting("sv_airaccelerate"), setting("tickrate")), ("150".into(), "66.6667".into()));
    for (a, b) in played.iter().zip(&read.inputs) {
        assert_eq!((float_to_bits(a.yaw), a.buttons), (float_to_bits(b.yaw), b.buttons));
    }
}

#[test]
fn the_hash_tells_edits() {
    let hash = |to: i64| read_baked(&baked(&with(&doc(), json!({"keys": [["D", 0, to]]})))).unwrap().hash;
    assert_ne!(hash(5), hash(6));
    assert!(unreadable(&baked(&doc()).replacen("\n3,", "\n3,1", 1)).contains("hash"));
    let text = baked(&with(&doc(), json!({"yaw": {"keys": [[0, -0.0]]}})));
    let rows: Vec<&str> = text.lines().filter(|l| l.starts_with(|c: char| c.is_ascii_digit())).collect();
    assert_eq!(rows.len(), 20);
    assert!(rows.iter().all(|r| r.split(',').count() == 6 && !r.contains("-0.000000")));
}

#[test]
fn a_recording_is_read_to_the_bit() {
    // small angles need more than 6 decimals: the bits columns carry them
    let sent = [(0.000123, -1.5e-05, 400.0, 0.0, 8), (89.12001037597656, 21.29598045, 0.0, -400.0, 512 | 2)];
    let mut lines: Vec<String> = [
        "@format tasurf-baked 1",
        "@name surf_test_rec",
        "@map surf_test",
        "@ticks 2",
        "@setting tickrate 66.6667",
        "@start origin 1.000000 2.000000 3.000000",
        "@start origin_bits 3F800000 40000000 40400000",
        "@start angles 4.312500 89.120010 0.000000",
        "@start angles_bits 408A0000 42B23D72 00000000",
        "@start velocity 0.000000 0.000000 0.000000",
        "@start on_ground yes",
        "@start maxspeed 260.000000",
        "tick,yaw,pitch,forwardmove,sidemove,buttons,yaw_bits,pitch_bits,forwardmove_bits,sidemove_bits",
    ]
    .map(String::from)
    .to_vec();
    for (i, (y, p, f, s, b)) in sent.iter().enumerate() {
        lines.push(format!("{i},{y:.6},{p:.6},{f:.6},{s:.6},{b},{}", [y, p, f, s].map(|x| float_to_bits(*x)).join(",")));
    }
    let hash = fnv1a32_hash(&lines);
    lines.insert(2, format!("@hash {hash}"));
    let text = format!("# TASurf recording\r\n{}\r\n", lines.join("\r\n")); // SourceMod writes CRLF on Windows
    let read = read_baked(&text).unwrap();
    assert!(read.hash.starts_with("fnv1a32:"));
    for (got, (y, p, f, s, b)) in read.inputs.iter().zip(sent) {
        assert_eq!((got.yaw, got.pitch), (f32(y), f32(p)));
        assert_eq!((got.forwardmove, got.sidemove, got.buttons), (f, s, b));
    }
    assert!(unreadable(&text.replacen(",8,", ",9,", 1)).contains("hash"));
    assert_eq!(fnv1a32(b"foobar", FNV_OFFSET), 0xBF9CF968);
}

// ---- auto-strafe, auto bhop ----------------------------------------------

#[test]
fn auto_strafe_ranges_bake_to_the_oldest_version_that_plays_them() {
    let strafe = |ranges: Value| with(&ops_doc(), json!({ "strafe": ranges }));
    for (ranges, version, lines, read) in [
        (
            json!([{"from": 40, "to": 70}, [80, 90, 3.5]]),
            2,
            "@strafe 40 70 0.000000\n@strafe 80 90 3.500000\n",
            vec![(40, 70, 0.0, None, None), (80, 90, 3.5, None, None)],
        ),
        (
            json!([{"from": 40, "to": 70, "heading": 87.5}, [80, 90, 3.5]]),
            3,
            "@strafe 40 70 0.000000 87.500000\n@strafe 80 90 3.500000\n",
            vec![(40, 70, 0.0, Some(87.5), None), (80, 90, 3.5, None, None)],
        ),
        (
            json!([{"from": 40, "to": 70, "heading": 87.5, "swing": 6}]),
            5,
            "@strafe 40 70 0.000000 87.500000 6.000000\n",
            vec![(40, 70, 0.0, Some(87.5), Some(6.0))],
        ),
    ] {
        let text = baked(&strafe(ranges));
        assert!(text.contains(&format!("@format tasurf-baked {version}\n")) && text.contains(lines), "{text}");
        assert_eq!(read_baked(&text).unwrap().strafe, read);
    }
    assert!(baked(&ops_doc()).contains("@format tasurf-baked 1\n"));
    let swing = baked(&strafe(json!([{"from": 40, "to": 70, "heading": 87.5, "swing": 6}])));
    assert!(unreadable(&swing.replace("tasurf-baked 5", "tasurf-baked 4")).contains("@strafe with a swing needs tasurf-baked 5"));
    for (bad, why) in [
        (json!([[60, 50]]), "must be >"),
        (json!([[0, 10], [5, 20]]), "overlaps"),
        (json!([[0, 10, 120]]), "offset"),
        (json!([{"from": 40, "to": 70, "heading": "north"}]), "heading"),
        (json!([{"from": 40, "to": 70, "swing": 6}]), "only for a straight range"),
        (json!([{"from": 40, "to": 70, "heading": 1, "swing": 0}]), "more than 0"),
        (json!([{"from": 40, "to": 70, "heading": 1, "swing": 91}]), "at most 90"),
    ] {
        let error = refused(&strafe(bad));
        assert!(error.contains(why), "{error}");
    }
}

#[test]
fn a_range_that_gave_up_speed_to_turn_smoothly_opens_as_a_plain_swing() {
    for old in ["gain", "smooth"] {
        let mut range = json!({"from": 40, "to": 70, "heading": 87.5, "swing": 6});
        range[old] = json!(90);
        let tl = parse(&with(&ops_doc(), json!({"strafe": [range]})));
        assert!(tl.warnings[0].contains("strafe[0]: auto-strafe no longer gives up speed"));
        same_json(&normalized(&tl)["strafe"], json!([{"from": 40, "to": 70, "offset": 0, "heading": 87.5, "swing": 6}]));
        assert!(render_baked(&tl, &bake_inputs(&tl)).contains("@strafe 40 70 0.000000 87.500000 6.000000\n"));
    }
}

#[test]
fn auto_bhop_is_written_only_when_on() {
    let hop = |on: Value| with(&ops_doc(), json!({ "autobhop": on }));
    let text = baked(&hop(json!(true)));
    assert!(text.contains("@format tasurf-baked 4\n"));
    assert_eq!(text.matches("\n@autobhop\n").count(), 1);
    assert!(read_baked(&text).unwrap().autobhop);
    assert_eq!(baked(&hop(json!(false))), baked(&ops_doc()));
    assert!(refused(&hop(json!("yes"))).contains("autobhop"));
    assert!(unreadable(&text.replace("tasurf-baked 4", "tasurf-baked 3")).contains("@autobhop needs tasurf-baked 4"));
    let straight = with(&hop(json!(true)), json!({"strafe": [{"from": 40, "to": 70, "heading": 87.5}]}));
    assert!(baked(&straight).contains("@format tasurf-baked 4\n"));
}

// ---- what replays show ---------------------------------------------------

fn viewed() -> Value {
    json!({"keys": [[0, 2.0], [10, 18.25, "smooth"], [25, -12.5], [39, -0.004]]})
}

#[test]
fn the_view_pitch_is_shown_but_not_hashed() {
    let plain = with(&doc(), json!({"length": 40, "keys": [{"key": "W", "from": 0, "to": 30}]}));
    let shown = with(&plain, json!({"view_pitch": viewed()}));
    let text = baked(&shown);
    let (view, rest): (Vec<&str>, Vec<&str>) = text.lines().partition(|l| l.starts_with("@view_pitch "));
    assert_eq!(rest, baked(&plain).lines().collect::<Vec<_>>());
    let starts: Vec<&str> = view.iter().map(|l| l.split(' ').nth(1).unwrap()).collect();
    assert_eq!(starts, ["0", "16", "32"]);
    assert_eq!(view[2].split(' ').count() - 2, 40 - 32);
    let want: Vec<f64> = sample(&parse(&shown).view_pitch.unwrap(), 40);
    let read = read_baked(&text).unwrap();
    let got = read.view_pitch.unwrap();
    assert!(got.iter().zip(&want).all(|(a, b)| (a - b).abs() < 0.005 + 1e-9));
    assert!(!text.contains("-0.00"));
    let plain = read_baked(&baked(&plain)).unwrap();
    assert_eq!((read.hash, plain.view_pitch), (plain.hash, None));

    assert!(unreadable(&text.replace("@view_pitch 16 ", "@view_pitch 17 ")).contains("expected @view_pitch 16"));
    let short = text.lines().filter(|l| !l.starts_with("@view_pitch 32 ")).collect::<Vec<_>>().join("\n") + "\n";
    assert!(unreadable(&short).contains("32 values for 40 ticks"));
    read_baked(&text.replace("@view_pitch 0 2.00", "@view_pitch 0 3.00")).unwrap();
    unreadable(&text.replace("\n5,", "\n5,1"));
}

#[test]
fn a_view_pitch_follows_the_rules_of_a_track() {
    let view = |v: Value| with(&doc(), json!({ "view_pitch": v }));
    assert!(parse(&view(json!({"keys": [[0, 95.0]]}))).warnings.join(" ").contains("view_pitch key at tick 0 is 95.0"));
    for (bad, why) in [
        (json!({"keys": []}), "view_pitch.keys"),
        (json!({"keys": [[50, 1.0]]}), "outside the timeline"),
        (json!({"keys": [[0, 1.0, "zigzag"]]}), "interp must be"),
    ] {
        assert!(refused(&view(bad)).contains(why));
    }
    // the longest line fits the plugin's buffer: char line[512] in Baked_Load
    let long = with(&view(json!({"keys": [[0, -88.99], [63, -88.99]]})), json!({"length": 64}));
    assert!(baked(&long).lines().all(|l| l.len() < 512));
}

/// Auto-strafe's yaw: `way(t)` with ±1 degree of zigzag from `from` to `to`.
fn zigzag(n: usize, from: usize, to: usize, way: impl Fn(f64) -> f64) -> Vec<f64> {
    (0..n)
        .map(|t| {
            way(t as f64)
                + if !(from..to).contains(&t) {
                    0.0
                } else if t % 2 == 1 {
                    1.0
                } else {
                    -1.0
                }
        })
        .collect()
}

#[test]
fn the_replay_camera_smooths_the_zigzag_without_lag() {
    let ys = zigzag(140, 40, 100, |_| 90.0);
    let cam = camera_yaws(&ys, &[(40, 100)]);
    assert!((50..90).all(|t| (cam[&t] - 90.0).abs() < 0.01));
    let margin = CAM_MARGIN as usize;
    let (first, last) = (*cam.keys().next().unwrap(), *cam.keys().last().unwrap());
    assert_eq!((first, last), (40 - margin + 1, 99 + margin - 1));
    near(cam[&first], ys[first], 0.01);

    let turning = |t: f64| 10.0 + 0.8 * t;
    let cam = camera_yaws(&zigzag(100, 20, 80, turning), &[(20, 80)]);
    assert!((30..70).all(|t| (cam[&t] - turning(t as f64)).abs() < 0.01));

    let across: Vec<f64> = zigzag(60, 10, 50, |_| 179.5).iter().map(|y| fmod(y + 180.0, 360.0) - 180.0).collect();
    let cam = camera_yaws(&across, &[(10, 50)]);
    assert!((15..45).all(|t| wrap_degrees(cam[&t] - 179.5).abs() < 0.05 && (-180.0..180.0).contains(&cam[&t])));

    // a teleport turns it 120 degrees at tick 40: each side averages its own ticks only
    let cam = camera_yaws(&zigzag(80, 10, 70, |t| if t < 40.0 { 0.0 } else { 120.0 }), &[(10, 70)]);
    near(cam[&39], 0.0, 0.2);
    near(cam[&40], 120.0, 0.2);
}

#[test]
fn the_replay_camera_is_baked_but_not_hashed() {
    let cam = (3..40).chain([50, 51]).map(|t| (t, 0.5 * t as f64)).collect();
    let lines = view_yaw_lines(&cam);
    let words: Vec<Vec<&str>> = lines.iter().map(|l| l.split(' ').collect()).collect();
    assert_eq!(words.iter().map(|w| w[1]).collect::<Vec<_>>(), ["3", "19", "35", "50"]);
    assert_eq!((&words[0][2..5], words[0].len()), (&["1.5000", "2.0000", "2.5000"][..], 18));
    assert_eq!(view_yaw_lines(&[(0, -0.00001)].into()), ["@view_yaw 0 0.0000"]);

    let tl = parse(&with(&ops_doc(), json!({"strafe": [{"from": 10, "to": 40}]})));
    let played = bake_inputs(&tl);
    let cam = camera_yaws(&zigzag(120, 10, 40, |_| 90.0), &[(10, 40)]);
    let plain = read_baked(&render_baked(&tl, &played)).unwrap();
    let shown = read_baked(&render_baked_with(&tl, &played, Some(&cam))).unwrap();
    assert_eq!((plain.hash, plain.view_yaw), (shown.hash, None));
    let got = shown.view_yaw.unwrap();
    assert!(got.keys().eq(cam.keys()) && got.iter().all(|(t, v)| (v - cam[t]).abs() < 5.1e-5));
}

#[test]
fn camera_smoothing_changes_the_view_only() {
    let strafing = with(&ops_doc(), json!({"strafe": [{"from": 30, "to": 40}]}));
    assert_eq!(parse(&strafing).camera_smoothing, "all");
    for mode in ["strafe", "off"] {
        let other = with(&strafing, json!({ "camera_smoothing": mode }));
        assert_eq!(parse(&other).camera_smoothing, mode);
        assert_eq!(baked(&other), baked(&strafing));
    }
    for bad in [json!("smooth"), json!(false), json!(null)] {
        refused(&with(&strafing, json!({ "camera_smoothing": bad })));
    }
}
