//! The editor's edits and tick operations: what they change, and that everything else plays exactly as before.

mod common;

use std::collections::BTreeSet;

use common::*;
use serde_json::{json, Value};
use tasurf::bake::{BakedFile, TickInput};
use tasurf::buttons::*;
use tasurf::editdoc::{apply_edits, format_json, freeze_strafe, normalized, recording_to_timeline, splice_recording, Edits};
use tasurf::interp::{sample, wrap_degrees, Interp, Key};

fn why_not(edits: &Value, op: Value) -> String {
    try_op(edits, op).unwrap_err()
}

/// Inputs from `at` on, moved by `by` ticks: the same keys, and the yaw to within a rounding.
fn moved(new: &[TickInput], old: &[TickInput], at: usize, by: i64) {
    for (t, was) in old.iter().enumerate().skip(at) {
        let now = &new[(t as i64 + by) as usize];
        near(now.yaw, was.yaw, 1e-9);
        assert_eq!((now.buttons, now.forwardmove, now.sidemove), (was.buttons, was.forwardmove, was.sidemove), "{t}");
    }
}

fn exact(new: &[TickInput], old: &[TickInput]) {
    assert_eq!(new.iter().map(bits).collect::<Vec<_>>(), old.iter().map(bits).collect::<Vec<_>>());
}

// ---- the document --------------------------------------------------------

#[test]
fn edits_keep_the_rest_of_the_file() {
    let doc = with(
        &ops_doc(),
        json!({
            "length": 50,
            "yaw": {"default_interp": "linear", "keys": [[0, 90.0], [40, 120.0, "smooth"]]},
            "pitch": {"keys": [[0, 0.0]]},
            "keys": [{"_comment": "section"}, {"key": "W", "from": 0, "to": 10}, ["d", 12, 20]],
        }),
    );
    let mut norm = normalized(&parse(&doc));
    same_json(&norm["yaw"], json!([[0, 90, "linear"], [40, 120, "smooth"]]));
    same_json(&norm["keys"], json!([{"key": "forward", "from": 0, "to": 10}, {"key": "moveright", "from": 12, "to": 20}]));
    norm["keys"].as_array_mut().unwrap().push(json!({"key": "jump", "from": 10, "to": 11}));
    norm["yaw"].as_array_mut().unwrap().push(json!([20, 100.123456789, "cubic"]));
    let new = edited(&doc, &json!({"yaw": norm["yaw"], "keys": norm["keys"], "length": 60}));
    assert_eq!((&new["_comment"], &new["settings"], &new["length"]), (&doc["_comment"], &doc["settings"], &json!(60)));
    assert_eq!(new["keys"][0], json!({"_comment": "section"}));
    assert!(new["keys"].as_array().unwrap().contains(&json!({"key": "D", "from": 12, "to": 20})));
    assert_eq!(new["yaw"]["keys"][1], json!([20, 100.123456789, "cubic"])); // sorted, not rounded
    parse(&new);

    let text = format_json(&edited(&doc, &json!({})), 0);
    assert!(text.contains(r#"{ "key": "W", "from": 0, "to": 10 }"#) && text.contains(r#"[40, 120.0, "smooth"]"#), "{text}");
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), doc);
}

#[test]
fn settings_are_written_only_when_not_the_default() {
    let doc = ops_doc();
    let hop = edited(&doc, &json!({"autobhop": true}));
    assert_eq!(normalized(&parse(&hop))["autobhop"], json!(true));
    assert!(normalized(&parse(&doc)).get("autobhop").is_none());
    assert_eq!(edited(&hop, &json!({"length": 101}))["autobhop"], json!(true));
    assert!(edited(&hop, &json!({"autobhop": false})).get("autobhop").is_none());

    let off = edited(&doc, &json!({"camera_smoothing": "off"}));
    assert_eq!(normalized(&parse(&off))["camera_smoothing"], json!("off"));
    assert_eq!(edited(&off, &json!({"length": 101}))["camera_smoothing"], json!("off"));
    assert!(edited(&off, &json!({"camera_smoothing": "strafe"})).get("camera_smoothing").is_none());
    for bad in [json!("smooth"), json!(false), json!(null)] {
        assert!(apply_edits(&doc, &json!({ "camera_smoothing": bad })).is_err());
    }

    let view = json!([[0, 1.5, "linear"], [30, 9.0, "linear"]]);
    let seen = edited(&doc, &json!({ "view_pitch": view }));
    assert_eq!((&seen["view_pitch"]["keys"], &normalized(&parse(&seen))["view_pitch"]), (&view, &view));
    assert_eq!(edited(&seen, &json!({"length": 101}))["view_pitch"], seen["view_pitch"]);
    assert!(edited(&seen, &json!({"view_pitch": null})).get("view_pitch").is_none());
    assert_eq!(normalized(&parse(&doc))["view_pitch"], json!(null));
}

// ---- inserting and deleting ticks ----------------------------------------

/// Every kind of curve, with slopes and joint widths.
fn curves() -> Vec<Value> {
    vec![
        ops_doc()["yaw"]["keys"].clone(),
        json!([
            [5, 90.0, "cubic"],
            [20, 120.0, "linear"],
            [45, 100.0, "cubic"],
            [70, 160.0, "smooth"],
            [100, 150.0, "cubic"],
            [110, 140.0, "cubic"]
        ]),
        json!([[0, 90.0], [30, 120.0, "cubic", 0.75], [60, 100.0, "cubic", -0.5], [100, 150.0]]),
    ]
}

#[test]
fn inserting_repeats_a_tick_and_shifts_the_rest() {
    for yaw in curves() {
        let doc = with(&ops_doc(), json!({"yaw": {"keys": yaw}}));
        let (edits, old) = (edits_of(&doc), inputs(&doc));
        for at in (0..120).step_by(5).chain([119]) {
            let new = play(&doc, &op(&edits, json!({"op": "insert", "at": at, "count": 7})));
            assert_eq!(new.len(), 127);
            exact(&new[..at], &old[..at]);
            assert!(new[at..at + 7].iter().all(|t| bits(t) == bits(&old[at])), "{at}");
            moved(&new, &old, at, 7);
        }
        for (a, b) in [(0, 5), (0, 7), (10, 35), (28, 32), (44, 46), (46, 71), (55, 101), (60, 105), (100, 120)] {
            let new = play(&doc, &op(&edits, json!({"op": "delete", "from": a, "to": b})));
            assert_eq!(new.len(), 120 - (b - a));
            exact(&new[..a], &old[..a]);
            moved(&new, &old, b, a as i64 - b as i64);
        }
    }
    let edits = edits_of(&ops_doc());
    why_not(&edits, json!({"op": "delete", "from": 0, "to": 120}));
    assert!(why_not(&with(&edits, json!({"yaw": [[0, 1.0]]})), json!({"op": "insert", "at": 0, "count": 1}))
        .contains("a key is [tick, value, interp]"));
}

#[test]
fn from_the_next_key_on_an_insert_changes_no_bit() {
    let (edits, old) = (edits_of(&ops_doc()), inputs(&ops_doc()));
    for (at, next) in [(0, 30), (15, 30), (30, 60), (45, 60), (90, 100), (110, 120)] {
        let new = play(&ops_doc(), &op(&edits, json!({"op": "insert", "at": at, "count": 7})));
        exact(&new[next + 7..], &old[next..]);
    }
}

#[test]
fn a_new_length_repeats_the_last_tick_or_cuts() {
    let (edits, old) = (edits_of(&ops_doc()), inputs(&ops_doc()));
    let longer = play(&ops_doc(), &op(&edits, json!({"op": "length", "length": 130})));
    exact(&longer[..120], &old);
    assert!(longer.len() == 130 && longer[120..].iter().all(|t| bits(t) == bits(&old[119])));
    exact(&play(&ops_doc(), &op(&edits, json!({"op": "length", "length": 50}))), &old[..50]);
}

#[test]
fn a_cubic_cut_by_an_insert_stays_cubic() {
    let doc = with(&ops_doc(), json!({"yaw": {"keys": [[0, 0.0, "cubic"], [60, 90.0, "cubic"], [119, 0.0, "cubic"]]}}));
    for at in [30, 60, 90] {
        let out = op(&edits_of(&doc), json!({"op": "insert", "at": at, "count": 10}));
        let keys = out["yaw"].as_array().unwrap();
        assert!(keys.len() <= 5, "not written out tick by tick");
        assert!(keys[..keys.len() - 1].iter().all(|k| k[0] == at || k[2] == "cubic"), "{keys:?}");
    }
    let slopes = op(&edits_of(&with(&ops_doc(), json!({"yaw": {"keys": curves()[2]}}))), json!({"op": "insert", "at": 5, "count": 4}));
    assert!(slopes["yaw"].as_array().unwrap().iter().any(|k| loose(k) == loose(&json!([34, 120, "cubic", 0.75]))));
}

#[test]
fn the_view_pitch_moves_with_the_ticks() {
    let doc = with(&ops_doc(), json!({"view_pitch": {"keys": [[0, 2.0], [10, 18.25, "smooth"], [25, -12.5], [39, -0.004]]}}));
    let view = |doc: &Value| sample(&parse(doc).view_pitch.unwrap(), parse(doc).length);
    let (edits, old) = (edits_of(&doc), view(&doc));
    let new = view(&edited(&doc, &op(&edits, json!({"op": "insert", "at": 12, "count": 5}))));
    assert_eq!((&new[..12], &new[12..17]), (&old[..12], &[old[12]; 5][..]));
    (12..120).for_each(|t| near(new[t + 5], old[t], 1e-9));
    let new = view(&edited(&doc, &op(&edits, json!({"op": "delete", "from": 5, "to": 15}))));
    assert_eq!(new[..5], old[..5]);
    (15..120).for_each(|t| near(new[t - 10], old[t], 1e-9));
    assert_eq!(op(&edits, json!({"op": "turn", "from": 2, "to": 8, "rate": 1.0}))["view_pitch"], edits["view_pitch"]);
    assert_eq!(op(&edits_of(&ops_doc()), json!({"op": "insert", "at": 3, "count": 2}))["view_pitch"], json!(null));
}

// ---- joints --------------------------------------------------------------

const N: usize = 200;

fn joints() -> Value {
    json!({"length": N, "pitch": null, "keys": [], "strafe": [], "yaw": [
        [0, 0.0, "joint"], [13, -30.0, "joint"], [30, -80.0, "joint"], [41, -20.0, "joint", null, 6.0], [70, 40.0, "joint"],
        [77, 41.0, "cubic"], [95, 10.0, "joint"], [120, 90.0, "joint"], [131, 60.0, "linear"], [150, 70.0, "joint"],
        [171, 20.0, "joint", null, 0.0], [190, -5.0, "joint"], [199, 0.0, "linear"]]})
}

fn curve(edits: &Value) -> Vec<f64> {
    let keys: Vec<Key> = edits["yaw"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| Key {
            slope: k.get(3).and_then(Value::as_f64),
            joint: k.get(4).and_then(Value::as_f64),
            ..Key::new(k[0].as_i64().unwrap(), k[1].as_f64().unwrap(), Interp::parse(k[2].as_str().unwrap()).unwrap())
        })
        .collect();
    sample(&keys, edits["length"].as_i64().unwrap()).into_iter().map(f32).collect()
}

/// A joint segment's line depends on the keys a few segments away, so a cut writes the kept side's lines in.
#[test]
fn edits_beside_joints_keep_the_rest_to_the_bit() {
    let (edits, old) = (joints(), curve(&joints()));
    for at in (0..N).step_by(7) {
        let got = curve(&op(&edits, json!({"op": "insert", "at": at, "count": 5})));
        assert_eq!(got, [&old[..at], &[old[at]; 5], &old[at..]].concat(), "insert at {at}");
    }
    for a in (0..N - 20).step_by(7) {
        let got = curve(&op(&edits, json!({"op": "delete", "from": a, "to": a + 13})));
        assert_eq!(got, [&old[..a], &old[a + 13..]].concat(), "delete from {a}");
    }
    for a in (5..180).step_by(12) {
        for after in ["keep", "shift"] {
            let got = curve(&op(&edits, json!({"op": "turn", "from": a, "to": a + 12, "rate": 1.5, "after": after})));
            assert_eq!(got[..a], old[..a], "turn at {a}, {after}");
        }
    }
    // held as a joint segment with corners at both ends, whose width can still be set
    for at in [20, 41, 100, 150] {
        let out = op(&edits, json!({"op": "insert", "at": at, "count": 6}));
        for t in [at, at + 6] {
            let key = out["yaw"].as_array().unwrap().iter().find(|k| k[0] == t).unwrap();
            assert_eq!((&key[2], key[4].as_f64()), (&json!("joint"), Some(0.0)), "{at}");
        }
    }
}

// ---- yaw points and turns ------------------------------------------------

#[test]
fn yaw_points_leave_the_ticks_outside_alone() {
    let doc = ops_doc();
    let edits = edits_of(&doc);
    for kind in ["linear", "smooth", "cubic", "joint", "hold"] {
        let yaw: Vec<Value> = edits["yaw"].as_array().unwrap().iter().map(|k| json!([k[0], k[1], kind])).collect();
        let edits = with(&edits, json!({ "yaw": yaw }));
        let old = play(&doc, &edits);
        for (a, b) in [(0, 25), (7, 58), (30, 60), (45, 119)] {
            let points: Vec<(usize, f64)> = (a..b).step_by(10).map(|t| (t, 100.0 + t as f64)).collect();
            let new = play(&doc, &op(&edits, json!({"op": "yaw", "from": a, "to": b, "points": points})));
            (a..=points.last().unwrap().0).for_each(|t| near(wrap_degrees(new[t].yaw - 100.0 - t as f64), 0.0, 5e-5));
            (0..a).chain(b..120).for_each(|t| near(new[t].yaw, old[t].yaw, 5e-5));
        }
    }
    let old = play(&doc, &edits);
    let new = play(&doc, &op(&edits, json!({"op": "yaw", "from": 7, "to": 58, "points": [[7, 0.0], [57, 50.0]], "cut": 3})));
    near(new[54].yaw, 47.0, 1e-9);
    exact(&new[55..], &old[58..]);
    for points in [json!([]), json!([[5, 0.0]]), json!([[7, 0.0], [7, 1.0]]), json!([[7, 0.0], [58, 1.0]]), json!([[7, null]])] {
        why_not(&edits, json!({"op": "yaw", "from": 7, "to": 58, "points": points}));
    }
    let aimed = with(&edits, json!({"strafe": [{"from": 50, "to": 55}]})); // the game aims there
    why_not(&aimed, json!({"op": "yaw", "from": 7, "to": 58, "points": [[7, 0.0]]}));
}

#[test]
fn a_turn_meets_the_curve_without_a_corner() {
    let doc = ops_doc();
    let (edits, old) = (edits_of(&doc), inputs(&doc));
    let turn = json!({"op": "turn", "from": 40, "to": 70, "rate": 1.5, "keys": {"A": "hold", "moveright": "release"}});
    let rate = |line: &[TickInput], t: usize| wrap_degrees(line[t].yaw - line[t - 1].yaw);
    let even = |line: &[TickInput]| (41..72).for_each(|t| assert!((rate(line, t) - rate(line, t - 1)).abs() < 0.35, "{t}"));

    let (new, message) = try_op(&edits, turn.clone()).unwrap();
    assert!(message.contains("left") && message.contains("joining the curve smoothly"), "{message}");
    let new = play(&doc, &new);
    (48..64).for_each(|t| near(rate(&new, t), 1.5, 5e-5));
    near(rate(&new, 40), rate(&old, 40), 5e-5);
    even(&new);
    (0..41).for_each(|t| near(new[t].yaw, old[t].yaw, 5e-5));
    assert!(new[40..71].iter().all(|t| t.buttons & (IN_MOVELEFT | IN_MOVERIGHT) == IN_MOVELEFT && t.sidemove == -400.0));
    assert!(new[39].buttons & IN_MOVERIGHT != 0);
    exact(&new[100..], &old[100..]); // "keep": later keys stay

    let shifted = play(&doc, &op(&edits, with(&turn, json!({"after": "shift"}))));
    near(wrap_degrees(shifted[110].yaw - old[110].yaw), wrap_degrees(shifted[70].yaw - old[70].yaw), 5e-5);
    near(rate(&shifted, 71), rate(&old, 71), 5e-5);

    let (smooth, message) = try_op(&edits, with(&turn, json!({"shape": "smooth"}))).unwrap();
    assert!(message.contains("+45° in total"), "{message}");
    let smooth = play(&doc, &smooth);
    near(smooth[70].yaw, wrap_degrees(old[40].yaw + 45.0), 5e-5);
    near(rate(&smooth, 40), rate(&old, 40), 5e-5);
    even(&smooth);
}

#[test]
fn a_turn_is_a_named_block_the_operations_carry_along() {
    let block = |from: i64, to: i64| json!({"from": from, "to": to, "rate": -1.25, "shape": "smooth"});
    let new = op(&edits_of(&ops_doc()), json!({"op": "turn", "from": 40, "to": 69, "rate": -1.25, "shape": "smooth"}));
    same_json(&new["turns"], json!([block(40, 70)]));
    for (change, turns) in [
        (json!({"op": "insert", "at": 10, "count": 5}), json!([block(45, 75)])),
        (json!({"op": "insert", "at": 40, "count": 5}), json!([block(45, 75)])),
        (json!({"op": "insert", "at": 50, "count": 5}), json!([block(40, 50), block(55, 75)])),
        (json!({"op": "insert", "at": 70, "count": 5}), json!([block(40, 70)])),
        (json!({"op": "delete", "from": 60, "to": 80}), json!([block(40, 60)])),
        (
            json!({"op": "turn", "from": 60, "to": 79, "rate": 2, "shape": "linear"}),
            json!([block(40, 60), {"from": 60, "to": 80, "rate": 2, "shape": "linear"}]),
        ),
        (json!({"op": "turn", "from": 30, "to": 49, "rate": 0, "shape": "auto"}), json!([block(50, 70)])),
    ] {
        same_json(&op(&new, change)["turns"], turns);
    }
    let doc = edited(&ops_doc(), &new);
    same_json(&doc["turns"], json!([block(40, 70)]));
    same_json(&normalized(&parse(&doc))["turns"], json!([block(40, 70)]));
    assert_eq!(baked(&doc), baked(&without(&doc, "turns")), "only a name");
}

// ---- A and D by hand, auto-strafe ----------------------------------------

#[test]
fn keys_set_by_hand_are_kept_with_the_timeline() {
    let edits = with(&edits_of(&ops_doc()), json!({"ad_by_hand": [{"from": 20, "to": 30}, {"from": 50, "to": 55}]}));
    let messy =
        json!([{"from": 50, "to": 55}, {"from": 20, "to": 30}, {"from": 28, "to": 33}, {"from": 118, "to": 140}, {"from": 9, "to": 9}]);
    let doc = edited(&ops_doc(), &with(&edits, json!({ "ad_by_hand": messy })));
    let tidy = json!([{"from": 20, "to": 33}, {"from": 50, "to": 55}, {"from": 118, "to": 120}]);
    assert_eq!((&doc["ad_by_hand"], &normalized(&parse(&doc))["ad_by_hand"]), (&tidy, &tidy));
    assert_eq!(baked(&doc), baked(&without(&doc, "ad_by_hand")));
    assert!(edited(&doc, &json!({"ad_by_hand": []})).get("ad_by_hand").is_none());
    let after = |change: Value| op(&edits, change)["ad_by_hand"].clone();
    assert_eq!(after(json!({"op": "insert", "at": 25, "count": 4})), json!([{"from": 20, "to": 34}, {"from": 54, "to": 59}]));
    assert_eq!(after(json!({"op": "delete", "from": 25, "to": 52})), json!([{"from": 20, "to": 25}, {"from": 25, "to": 28}]));
    assert!(refused(&with(&ops_doc(), json!({"ad_by_hand": [{"from": 40, "to": 200}]}))).contains("ad_by_hand[0]"));
}

#[test]
fn auto_strafe_ranges_follow_the_operations() {
    let edits = edits_of(&ops_doc());
    let turn = |fields: Value| with(&json!({"op": "turn", "from": 40, "to": 69, "rate": 0, "shape": "auto"}), fields);
    let (auto, message) = try_op(&edits, turn(json!({"offset": 2, "keys": {"A": "hold", "D": "release"}}))).unwrap();
    assert!(message.contains("auto-strafe"));
    assert_eq!(auto["yaw"], edits["yaw"], "the curve stays as the fallback");
    let range = |from: i64, to: i64| json!({"from": from, "to": to, "offset": 2});
    same_json(&auto["strafe"], json!([range(40, 70)]));
    for (change, strafe) in [
        (json!({"op": "insert", "at": 10, "count": 5}), json!([range(45, 75)])),
        (json!({"op": "insert", "at": 45, "count": 4}), json!([range(40, 45), range(49, 74)])),
        (json!({"op": "delete", "from": 50, "to": 60}), json!([range(40, 60)])),
        (json!({"op": "turn", "from": 50, "to": 59, "rate": 1.0}), json!([range(40, 50), range(60, 70)])),
    ] {
        same_json(&op(&auto, change)["strafe"], strafe);
    }
    let to_the_end = with(&auto, json!({"strafe": [range(30, 120)]}));
    same_json(&op(&to_the_end, json!({"op": "length", "length": 125}))["strafe"], json!([range(30, 120)]));
    let doc = edited(&ops_doc(), &auto);
    same_json(&doc["strafe"], json!([range(40, 70)]));
    assert!(edited(&doc, &json!({"strafe": []})).get("strafe").is_none());

    let (straight, message) = try_op(&edits, turn(json!({"heading": 10.0, "swing": 4}))).unwrap();
    assert!(message.contains("straight") && message.contains("swinging ±4°"), "{message}");
    same_json(&straight["strafe"], json!([{"from": 40, "to": 70, "offset": 0, "heading": 10, "swing": 4}]));
    let two = op(&straight, turn(json!({"from": 70, "to": 79, "heading": 20.0, "swing": 4})));
    assert_eq!(two["strafe"].as_array().unwrap().len(), 2, "another heading stays apart");
    why_not(&edits, turn(json!({"swing": 4})));
}

#[test]
fn freezing_a_straight_range_writes_the_keys_it_played() {
    let doc = with(&ops_doc(), json!({"strafe": [{"from": 30, "to": 40, "heading": 0.0}]}));
    let sides = [400.0, -400.0, -400.0, 400.0, 400.0, 400.0, -400.0, 400.0, -400.0, 400.0];
    let edits = Edits::from_json(&edits_of(&doc)).unwrap();
    let new = freeze_strafe(&edits, 30, 40, &[5.0; 10], Some(&sides)).unwrap().to_json();
    assert_eq!(new["strafe"], json!([]));
    let played: Vec<f64> = play(&ops_doc(), &new).iter().map(|t| t.sidemove).collect();
    assert_eq!((&played[30..40], &played[40..70]), (&sides[..], &[400.0; 30][..]));
}

// ---- recordings ----------------------------------------------------------

/// The timeline as the game played it up to tick 60 (it aimed ticks 40 to 49 itself), then 70 ticks of you.
fn taken_over(old: &[TickInput]) -> Vec<TickInput> {
    let mut rec: Vec<TickInput> = old[..60].to_vec();
    for t in &mut rec {
        t.yaw = f32(if (40..50).contains(&t.tick) { wrap_degrees(t.yaw + 3.7) } else { t.yaw });
        t.pitch = f32(t.pitch);
    }
    rec.extend((0..70).map(|i| {
        let (left, x) = ((i / 10) % 2 == 0, i as f64);
        let forward = (40..45).contains(&i);
        let speed = if i < 50 { 400.0 } else { 250.0 };
        let buttons = [
            (true, if left { IN_MOVELEFT } else { IN_MOVERIGHT }),
            (i > 30, IN_DUCK),
            (i == 5, IN_JUMP),
            ((20..24).contains(&i), 1 << 16),
            (forward, IN_FORWARD),
        ];
        TickInput {
            tick: 60 + i,
            yaw: f32(wrap_degrees(150.0 + 1.3 * x + 0.01 * x * x)),
            pitch: f32(5.0 - 0.1 * x),
            forwardmove: if forward { 400.0 } else { 0.0 },
            sidemove: if left { -speed } else { speed },
            buttons: buttons.iter().filter(|(held, _)| *held).map(|(_, bit)| bit).sum(),
        }
    }));
    rec
}

#[test]
fn recording_from_a_tick_keeps_what_was_before_and_is_exact_after() {
    let doc = with(&ops_doc(), json!({"strafe": [{"from": 40, "to": 50}], "view_pitch": {"keys": [[0, 2.0], [59, 8.0]]}}));
    let (edits, old) = (Edits::from_json(&edits_of(&doc)).unwrap(), inputs(&doc));
    let rec = taken_over(&old);
    let aimed: BTreeSet<i64> = (40..50).collect();
    let new = splice_recording(&edits, 60, &rec, 400.0, &old, &aimed, 0.0).unwrap().to_json();
    assert_eq!(new["length"], json!(130));
    same_json(&new["strafe"], json!([{"from": 40, "to": 50, "offset": 0}]));
    let played = play(&doc, &new);
    exact(&played[..60], &old[..60]);
    exact(&played[60..], &rec[60..]);
    let view = sample(&parse(&edited(&doc, &new)).view_pitch.unwrap(), 130); // then where you looked
    assert_eq!(view[..60], sample(&parse(&doc).view_pitch.unwrap(), 60));
    assert!((60..130).all(|t| f32(view[t]) == rec[t].pitch));

    let mut changed = rec.clone();
    changed[20].buttons ^= IN_JUMP;
    assert!(splice_recording(&edits, 60, &changed, 400.0, &old, &aimed, 0.0).unwrap_err().0.contains("tick 20 differs"));
    assert!(splice_recording(&edits, 60, &rec, 400.0, &old, &BTreeSet::new(), 0.0).is_err(), "only there does the game aim");
}

#[test]
fn a_recording_imports_exactly() {
    let mut yaw = 170.0; // through 180 and back, turn keys, W and S together, walking, a raw bit
    let played: Vec<TickInput> = (0..300)
        .map(|t| {
            yaw += if t < 150 { 0.73 } else { -0.91 };
            let (w, s, d) = ((10..120).contains(&t), (100..110).contains(&t), (130..200).contains(&t));
            let buttons = [(w, IN_FORWARD), (s, IN_BACK), (d, IN_MOVERIGHT | IN_SPEED), (t % 7 == 0, IN_LEFT), (t == 50, 1 << 16)];
            TickInput {
                tick: t,
                yaw: f32(wrap_degrees(yaw)),
                pitch: f32(3.5 + 0.01 * t as f64),
                forwardmove: if w && !s { 400.0 } else { 0.0 },
                sidemove: if d { 208.0 } else { 0.0 },
                buttons: buttons.iter().filter(|(held, _)| *held).map(|(_, bit)| bit).sum(),
            }
        })
        .collect();
    let start = [
        ("origin", "1.000000 2.000000 3.000000"),
        ("origin_bits", "3F800000 40000000 40400000"),
        ("angles", "0 0 0"),
        ("angles_bits", "00000000 00000000 00000000"),
        ("velocity", "0 0 0"),
        ("velocity_bits", "00000000 00000000 00000000"),
        ("on_ground", "yes"),
        ("ground_entity", "0"),
        ("stamina", "0.000000"),
        ("maxspeed", "260.000000"),
    ];
    let recording = BakedFile {
        name: "rec".into(),
        hash: "fnv1a32:00000000".into(),
        map: "surf_test".into(),
        settings: vec![("tickrate".into(), "66.6667".into())],
        start: start.map(|(k, v)| (k.to_string(), v.split(' ').map(String::from).collect())).to_vec(),
        inputs: played.clone(),
        strafe: vec![],
        view_pitch: None,
        autobhop: false,
        view_yaw: None,
    };
    let (doc, report) = recording_to_timeline(&recording, "rec_edit", 0.0).unwrap();
    assert_eq!((&report["exact"], &doc["_baseline"]), (&json!(true), &json!("rec")));
    assert!(report["yaw_keys"].as_i64().unwrap() < 300, "straight stretches collapse");
    let keys: Vec<&str> = doc["keys"].as_array().unwrap().iter().map(|r| r["key"].as_str().unwrap()).collect();
    assert!(["W", "S", "D", "walk", "turnleft", "bit16"].iter().all(|k| keys.contains(k)), "{keys:?}");
    for (a, b) in played.iter().zip(inputs(&doc)) {
        assert_eq!((a.yaw, a.buttons), (f32(b.yaw), b.buttons));
    }
}
