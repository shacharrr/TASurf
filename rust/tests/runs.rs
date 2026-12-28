//! Recorded runs: comparing them, checking them against the air model, and the yaw that gains the most speed.

mod common;

use common::*;
use tasurf::physics::{air_tick, best_yaw, check_run, speed_after, AirParams, CheckReport};
use tasurf::runcsv::{compare_runs, find_runs, parse_run, Comparison};
use tasurf_movement::math::Vec3;
use tasurf_movement::player::{Command, Player};
use tasurf_movement::world::World;

// ---- comparing -----------------------------------------------------------

fn compare(a: &str, b: &str) -> Comparison {
    compare_runs(&parse_run(a, None).unwrap(), &parse_run(b, None).unwrap(), Some(a), Some(b))
}

#[test]
fn runs_compare_to_the_bit() {
    let rows = simulate(5, |_| 90.0, nothing);
    let a = run_csv(&rows, &[]);
    assert!(compare(&a, &a).identical && compare(&a, &a).byte_identical);
    let mut nudged = rows.clone();
    nudged[3].pos[2] += 4e-5; // a float32 step or two: the 6 decimals barely tell
    let cmp = compare(&a, &run_csv(&nudged, &[]));
    assert_eq!((cmp.identical, cmp.first_diff_tick, cmp.differing_ticks), (false, Some(3), 1));
    assert!(cmp.first_diff_cells.iter().any(|c| c.starts_with("z_bits:")), "{:?}", cmp.first_diff_cells);
    assert!(cmp.lines("a.csv", "b.csv").join("\n").contains("first differing tick: 3"));

    let cmp = compare(&a, &run_csv(&rows[..4], &[("cvar.sv_airaccelerate", "1000"), ("status", "stopped at tick 4")]));
    assert!(!cmp.identical && cmp.header_diffs.iter().any(|d| d.contains("cvar.sv_airaccelerate: 150 vs 1000")));
    assert_eq!(cmp.length_note.as_deref(), Some("5 vs 4 ticks"));
}

#[test]
fn a_runs_numbers_come_from_its_bits() {
    let mut rows = simulate(3, |_| 90.0, nothing);
    rows[2].pos[0] = 99.0 + 1e-5;
    let text = run_csv(&rows, &[]).replace("99.000008", "99.000000");
    let run = parse_run(&text, None).unwrap();
    assert_eq!((run.floats("x").unwrap()[2], run.get("status")), (f32(99.0 + 1e-5), Some("complete")));
}

#[test]
fn a_timelines_runs_in_order() {
    let tmp = Temp::new();
    for name in ["ex_002.csv", "ex_010.csv", "ex_001.csv", "ex_other_001.csv", "ex_003.meta.txt"] {
        tmp.write(name, "x");
    }
    let found: Vec<String> = find_runs(&tmp.0, "ex").iter().map(|p| tasurf::editor::file_name(p)).collect();
    assert_eq!(found, ["ex_001.csv", "ex_002.csv", "ex_010.csv"]);
}

// ---- the air model -------------------------------------------------------

/// Speed and vertical movement after a tick of holding `cmd` at `v` along x.
fn after(v: f64, airaccelerate: f64, cmd: Command) -> (f64, Player) {
    let player = air_tick(&World::empty(), &AirParams { airaccelerate, ..SURF }, [0.0; 3], [v, 0.0, 0.0], &cmd, 1.0);
    (player.vel[0].hypot(player.vel[1]), player)
}

#[test]
fn air_acceleration_is_the_games() {
    let right = Command { side: 400.0, ..Command::default() }; // yaw 0 holding D: straight across the velocity
    for v in [0.0, 30.0, 500.0, 3000.0f64] {
        near(after(v, 150.0, right).0, (v * v + 900.0).sqrt(), 1e-9); // the 30 u/s cap, at a right angle
    }
    near(after(500.0, 5.0, right).0, (500.0f64.powi(2) + (5.0f64 * 250.0 * 0.015).powi(2)).sqrt(), 1e-9);
    assert_eq!(after(500.0, 150.0, Command { forward: 400.0, ..Command::default() }).0, 500.0, "already faster that way");
    let falling = after(0.0, 150.0, Command::default()).1;
    near(falling.vel[2], -800.0 * 0.015, 1e-9);
    near(falling.pos[2], -0.5 * 800.0 * 0.015 * 0.015, 1e-9); // gravity in two halves
}

#[test]
fn the_best_yaw_beats_every_other() {
    let (yaw, best, now) = best_yaw(500.0, 0.0, 0.0, 400.0, &SURF, 5.0).unwrap();
    near(yaw, 0.0, 1e-6); // along the velocity, strafing right
    near(best, (500.0f64 * 500.0 + 900.0).sqrt(), 1e-9);
    assert!(now < best);
    near(best_yaw(500.0, 0.0, 0.0, 400.0, &SURF, 725.0).unwrap().0, 720.0, 1e-6);
    assert!(best_yaw(500.0, 0.0, 0.0, 0.0, &SURF, 0.0).is_none());
    for p in [SURF, AirParams { airaccelerate: 5.0, ..SURF }] {
        for (vx, vy, f, s) in [
            (500.0, 0.0, 0.0, 400.0),
            (-300.0, 800.0, 0.0, -400.0),
            (900.0, -120.0, 400.0, 400.0),
            (40.0, 10.0, 400.0, 0.0),
            (1200.0, 1200.0, -400.0, 400.0),
        ] {
            let best = best_yaw(vx, vy, f, s, &p, 0.0).unwrap().1;
            let tried = (-18000..18000).map(|a| speed_after(vx, vy, a as f64 / 100.0, f, s, &p)).fold(0.0, f64::max);
            assert!(best >= tried - 1e-7, "{vx} {vy} {f} {s}: {best} {tried}");
        }
    }
}

// ---- checking a run ------------------------------------------------------

fn check(rows: &[Row]) -> CheckReport {
    check_run(&parse_run(&run_csv(rows, &[]), None).unwrap()).unwrap()
}

fn at_ten(change: impl Fn(Vec3, Vec3) -> (Vec3, Vec3)) -> CheckReport {
    check(&simulate(20, |t| -t, |t, pos, vel| if t == 10 { change(pos, vel) } else { (pos, vel) }))
}

#[test]
fn a_run_of_the_models_own_matches() {
    let rep = check(&simulate(40, |t| -1.5 * (t - 1.0), nothing));
    assert_eq!((rep.air_ticks, rep.free_flight, rep.matched), (39, 39, 39), "{:?}", rep.mismatches);
    assert!(rep.perpendicular >= 1 && rep.perpendicular_max_err < 1e-3);
    let mut rows = simulate(20, |t| -t, nothing);
    rows[10].vel[0] += 5.0;
    assert!(check(&rows).mismatches[0].starts_with("tick 10:"));
}

#[test]
fn what_the_map_does_is_not_a_mismatch() {
    let teleported = at_ten(|pos, vel| ([pos[0] + 3000.0, pos[1], pos[2]], vel));
    assert_eq!((teleported.teleports.len(), teleported.mismatches.len(), teleported.events.len()), (1, 0, 0));
    assert!(teleported.teleports[0].starts_with("tick 10:"));
    let stopped = at_ten(|pos, vel| (pos, [0.0, 0.0, vel[2]]));
    assert_eq!((stopped.teleports.len(), stopped.mismatches.len(), stopped.events.len()), (0, 0, 1));
    assert!(stopped.events[0].starts_with("tick 10:"));
    let mut rows = simulate(5, |_| 0.0, nothing);
    rows[3].vel[2] = 0.0;
    rows[3].ground = true;
    assert_eq!(check(&rows).air_ticks, 2); // 3 and 4 touch the ground row
}
