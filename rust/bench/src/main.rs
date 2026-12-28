//! cargo run --release -p tasurf-bench -- air ramp_entry full_ramp ramp_to_ramp goliath
//!
//! Every way to steer starts from the same state and has to pass the same gate. What it prints is in
//! docs/research/steering-benchmark.md.

use std::path::Path as File;
use std::time::Instant;

use tasurf_movement::buttons::{DUCK, SIDES};
use tasurf_movement::math::{heading, length, wrap};
use tasurf_movement::path::{Path, Tick};
use tasurf_movement::player::{Command, Player, Settings};
use tasurf_movement::solve::{between, unwrapped, Arrival, Gate, Problem};
use tasurf_movement::steer;
use tasurf_movement::strafe::{Before, Input, Strafe};
use tasurf_movement::world::World;

const APART: usize = 10;

struct Scene {
    what: String,
    world: World,
    path: Path,
    first: usize,
}

fn load(name: &str) -> Scene {
    let dir = File::new(env!("CARGO_MANIFEST_DIR")).join("scenes");
    let read = |ext: &str| std::fs::read(dir.join(format!("{name}.{ext}"))).unwrap();
    let doc: serde_json::Value = serde_json::from_slice(&read("json")).unwrap();
    let numbers = |v: &serde_json::Value| v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect::<Vec<_>>();
    let s = numbers(&doc["settings"]);
    let set = Settings {
        dt: s[0],
        gravity: s[1],
        airaccelerate: s[2],
        accelerate: s[3],
        friction: s[4],
        stopspeed: s[5],
        maxspeed: s[6],
        maxvelocity: s[7],
        stepsize: s[8],
        bounce: s[9],
        bunnyhop: s[10],
    };
    let tick = |v: &serde_json::Value| {
        let r = numbers(v);
        Tick {
            pos: [r[0], r[1], r[2]],
            vel: [r[3], r[4], r[5]],
            base: [0.0; 3],
            cmd: Command { yaw: r[6], forward: r[7], side: r[8], buttons: r[9] as i32 },
            ground: r[10] != 0.0,
            ducked: r[11] != 0.0,
        }
    };
    Scene {
        what: doc["what"].as_str().unwrap().into(),
        world: World::parse(&read("tacl")).unwrap(),
        path: Path { set, ticks: doc["ticks"].as_array().unwrap().iter().map(tick).collect() },
        first: doc["first"].as_u64().unwrap() as usize,
    }
}

/// How a line looks: what each tick played and where it left the player.
struct Line {
    name: String,
    /// Numbers a person sets to make it.
    edits: usize,
    seconds: f64,
    arrival: Arrival,
    yaws: Vec<f64>,
}

impl Line {
    /// How much the yaw's turn rate changes, in degrees a tick per tick on average, and how often it turns back.
    fn smoothness(&self) -> (f64, usize) {
        let turns: Vec<f64> = self.yaws.windows(2).map(|w| wrap(w[1] - w[0])).collect();
        let change = turns.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / turns.len().max(2) as f64;
        let real: Vec<f64> = turns.into_iter().filter(|t| t.abs() > 0.05).collect();
        (change, real.windows(2).filter(|w| w[0] * w[1] < 0.0).count())
    }

    fn print(&self, start: &Player, problem: &Problem) {
        let (change, back) = self.smoothness();
        let Some(ticks) = self.arrival.ticks else {
            println!(
                "| {} | never gets there ({:.0} u short) | | | {change:.2} | {back} | {} | {:.2} |",
                self.name, self.arrival.short, self.edits, self.seconds
            );
            return;
        };
        // no tick can add more than 900 to speed squared, and height is speed in store
        let limit = (length(start.vel).powi(2) + 2.0 * problem.set.gravity * (start.pos[2] - problem.gate.pos[2]) + 900.0 * ticks).sqrt();
        let miss = if self.arrival.outside > 0.0 { format!(" (misses by {:.0})", self.arrival.outside) } else { String::new() };
        println!(
            "| {}{miss} | {:.3} | {:.0} | {:.0} | {change:.2} | {back} | {} | {:.2} |",
            self.name,
            ticks * problem.set.dt,
            self.arrival.speed,
            limit,
            self.edits,
            self.seconds
        );
    }
}

/// Play commands chosen from the live player to the gate, keeping their yaws.
fn play(problem: &Problem, mut choose: impl FnMut(usize, &Player) -> Command) -> (Arrival, Vec<f64>) {
    let mut yaws = Vec::new();
    let arrival = problem.play(&problem.start, 0, |t, p| {
        let cmd = choose(t, p);
        yaws.push(cmd.yaw);
        cmd
    });
    (arrival, yaws)
}

fn ramp(name: &str) {
    let scene = load(name);
    let Scene { path, world, first, .. } = &scene;
    let first = *first;
    let human = &path.ticks[first..];
    let end = human.last().unwrap();
    let buttons: Vec<i32> = human.iter().map(|t| t.cmd.buttons & DUCK).collect();
    let start = path.player(world, first);
    let gate = Gate { pos: end.pos, heading: heading(end.vel), wide: 32.0, below: 16.0, turned: 10.0 };
    // the last tick lands on the gate: let it be crossed
    let problem = Problem { world, set: path.set, start, gate, buttons: &buttons, move_speed: 400.0, most_ticks: human.len() + 60 };
    println!("\n### {}\n", scene.what);
    println!("| Way | Time s | Speed at gate | Limit | Yaw jerk | Turns back | Numbers set | Solve s |");
    println!("|---|---|---|---|---|---|---|---|");
    let show = |name: &str, edits: usize, seconds: f64, (arrival, yaws): (Arrival, Vec<f64>)| {
        Line { name: name.into(), edits, seconds, arrival, yaws }.print(&start, &problem);
        arrival
    };
    let last = human.len() - 1;
    let hand = |t: usize| human[t.min(last)].cmd;
    let switches = 1 + human.windows(2).filter(|w| w[0].cmd.buttons & SIDES != w[1].cmd.buttons & SIDES).count();
    show("The recorded run", human.len(), 0.0, play(&problem, |t, _| hand(t)));

    let line: Vec<Command> = human.iter().map(|t| t.cmd).collect();
    let yaw = unwrapped(&line);
    for apart in [5, APART, 20] {
        let knots: Vec<f64> = (0..=last / apart + 1).map(|i| yaw[(i * apart).min(last)]).collect();
        show(
            &format!("Its yaw as keys every {apart} ticks"),
            knots.len() + switches,
            0.0,
            play(&problem, |t, _| Command { yaw: between(&knots, apart, t), ..hand(t) }),
        );
    }
    let best = Strafe { offset: 0.0, heading: None, swing: None, smooth: None };
    let mut side = human[0].cmd.side;
    show(
        "Its A and D with today's auto-strafe",
        switches,
        0.0,
        play(&problem, |t, p| {
            let mut cmd = hand(t);
            if cmd.side == 0.0 {
                cmd.side = side;
            } else {
                side = cmd.side;
            }
            Input { hand: cmd, strafe: Some(best) }.play(p, &Before { yaw: cmd.yaw, side: 0.0, heading: None }, &path.set, false)
        }),
    );

    let clock = Instant::now();
    let steers = problem.tick_by_tick(41);
    let took = clock.elapsed().as_secs_f64();
    show("New: tick by tick, looking ahead", 0, took, play(&problem, |t, p| problem.command(p, t, steers.get(t).copied().unwrap_or(0.0))));

    let mut steered = Vec::new(); // what the recorded line steered
    let _ = play(&problem, |t, p| {
        let cmd = hand(t);
        steered.push(steer::of_command(p, &cmd).clamp(-3.0, 3.0));
        cmd
    });
    let flat = vec![0.0; human.len()];
    let mut found = Vec::new();
    for (name, from) in
        [("New: steer over the whole ramp, from the recorded line", &steered), ("New: steer over the whole ramp, from nothing", &flat)]
    {
        for (apart, tries) in [(10, 1000), (10, 6000), (20, 1000)] {
            let clock = Instant::now();
            let knots = problem.best_steer(from, apart, tries, 1);
            let took = clock.elapsed().as_secs_f64();
            show(
                &format!("{name}, every {apart} ticks, {tries} tries"),
                knots.len(),
                took,
                play(&problem, |t, p| problem.command(p, t, between(&knots, apart, t))),
            );
            if found.is_empty() {
                found = knots;
            }
        }
    }

    let mut turned = Vec::new();
    for (apart, tries) in [(10, 1000), (10, 6000), (20, 1000), (20, 6000), (30, 1000)] {
        let clock = Instant::now();
        let knots = problem.best_yaw(&line, apart, tries, 1);
        let took = clock.elapsed().as_secs_f64();
        show(
            &format!("New: yaw over the whole ramp, every {apart} ticks, {tries} tries"),
            knots.len() + switches,
            took,
            play(&problem, |t, _| Command { yaw: between(&knots, apart, t), ..hand(t) }),
        );
        if turned.is_empty() {
            turned = knots;
        }
    }

    // the same line after something before it changed: how much of it is left?
    println!("\n| After an edit before it | Still through, of 8 | Speed at gate |\n|---|---|---|");
    let loose = Gate { wide: 100.0, below: 60.0, turned: 25.0, ..gate };
    let keys: Vec<f64> = (0..=last / APART + 1).map(|i| yaw[(i * APART).min(last)]).collect();
    let after = |name: &str, how: &dyn Fn(&Problem) -> Arrival| {
        let (mut through, mut speed) = (0, 0.0);
        for (faster, turn) in [(1.03, 0.0), (0.97, 0.0), (1.0, 2.0), (1.0, -2.0), (1.06, 0.0), (0.94, 0.0), (1.0, 4.0), (1.0, -4.0f64)] {
            let (sin, cos) = turn.to_radians().sin_cos();
            let v = start.vel;
            let moved = Player { vel: [faster * (v[0] * cos - v[1] * sin), faster * (v[0] * sin + v[1] * cos), v[2]], ..start };
            let arrival = how(&Problem { start: moved, gate: loose, ..problem });
            if arrival.is_through() {
                through += 1;
                speed += arrival.speed;
            }
        }
        println!("| {name} | {through} | {:.0} |", speed / through.max(1) as f64);
    };
    after("Yaw keys every 10 ticks", &|p| play(p, |t, _| Command { yaw: between(&keys, APART, t), ..hand(t) }).0);
    after("Best yaw every 10 ticks", &|p| play(p, |t, _| Command { yaw: between(&turned, APART, t), ..hand(t) }).0);
    after("Best yaw, solved again from the old line (300 tries)", &|p| {
        let old: Vec<Command> = (0..human.len()).map(|t| Command { yaw: between(&turned, APART, t), ..hand(t) }).collect();
        let knots = p.best_yaw(&old, APART, 300, 1);
        play(p, |t, _| Command { yaw: between(&knots, APART, t), ..hand(t) }).0
    });
    after("Steer every 10 ticks", &|p| play(p, |t, l| p.command(l, t, between(&found, APART, t))).0);
    after("Steer, solved again from the old line (300 tries)", &|p| {
        let old: Vec<f64> = (0..human.len()).map(|t| between(&found, APART, t)).collect();
        let knots = p.best_steer(&old, APART, 300, 1);
        play(p, |t, l| p.command(l, t, between(&knots, APART, t))).0
    });
}

/// In the air, with nothing to hit: the way to steer, the speed after `ticks`, and how far off the way it should go.
fn air() {
    let empty = World::parse(&[b"TACL".as_slice(), &[1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]].concat()).unwrap();
    let set = Settings {
        dt: 0.015,
        gravity: 800.0,
        airaccelerate: 150.0,
        accelerate: 5.0,
        friction: 4.0,
        stopspeed: 75.0,
        maxspeed: 260.0,
        maxvelocity: 3500.0,
        stepsize: 18.0,
        bounce: 0.0,
        bunnyhop: 1.0,
    };
    let fly = |speed: f64, ticks: usize, choose: &mut dyn FnMut(usize, &Player) -> Command| {
        let mut p = Player::at([0.0; 3], [speed, 0.0, 0.0], false);
        let mut yaws = Vec::new();
        for t in 0..ticks {
            let cmd = choose(t, &p);
            yaws.push(cmd.yaw);
            p.tick(&empty, &set, &cmd);
        }
        (p, yaws)
    };
    let show = |name: &str, (p, yaws): &(Player, Vec<f64>), towards: f64| {
        let arrival = Arrival { ticks: None, speed: 0.0, outside: 0.0, short: 0.0 };
        let (change, back) = Line { name: String::new(), edits: 0, seconds: 0.0, arrival, yaws: yaws.clone() }.smoothness();
        println!(
            "| {name} | {:.0} | {:.1} | {change:.2} | {back} |",
            tasurf_movement::math::speed2d(p.vel),
            wrap(heading(p.vel) - towards)
        );
    };
    let key = |side: f64, yaw: f64| Command { yaw, forward: 0.0, side, buttons: 0 };
    for speed in [1000.0, 2500.0] {
        let ticks = 128;
        println!("\n### Straight on for {ticks} ticks from {speed:.0} u/s: at most {:.0}\n", (speed * speed + 900.0 * ticks as f64).sqrt());
        println!("| Way | Speed | Degrees off | Yaw jerk | Turns back |\n|---|---|---|---|---|");
        let auto = |name: &str, swing: Option<f64>, smooth: Option<f64>| {
            let mut before = Before { yaw: 0.0, side: 0.0, heading: None };
            let strafe = Strafe { offset: 0.0, heading: Some(0.0), swing, smooth };
            let line = fly(speed, ticks, &mut |_, p| {
                let cmd = Input { hand: key(400.0, 0.0), strafe: Some(strafe) }.play(p, &before, &set, false);
                before = Before { yaw: 0.0, side: cmd.side, heading: Some(heading(p.vel)) };
                cmd
            });
            show(name, &line, 0.0);
        };
        auto("Today's auto-strafe, straight", None, None);
        auto("Today's auto-strafe, swinging 8 degrees", Some(8.0), None);
        auto("Today's auto-strafe, smooth swing, gain 85%", Some(8.0), Some(1.0 - 2.0 * (0.15f64).sqrt()));
        for apart in [16.0, 32.0] {
            // yaw keys at each A/D switch, turning at the best rate in between, as a person sets them
            let swing = (30.0f64 / speed).atan().to_degrees() * apart / 2.0;
            let wave = |t: f64| {
                let at = ((t + apart / 2.0) / apart).rem_euclid(2.0);
                swing * if at < 1.0 { 2.0 * at - 1.0 } else { 3.0 - 2.0 * at }
            };
            let side = |t: f64| if ((t + apart / 2.0) / apart).rem_euclid(2.0) < 1.0 { -400.0 } else { 400.0 };
            show(
                &format!("Yaw keys at each switch, every {apart} ticks"),
                &fly(speed, ticks, &mut |t, _| key(side(t as f64), wave(t as f64 + 0.5))),
                0.0,
            );
            let late = |t: usize| side((t as f64 - 2.0).max(0.0));
            show("The same with A and D 2 ticks late", &fly(speed, ticks, &mut |t, _| key(late(t), wave(t as f64 + 0.5))), 0.0);
            show(
                "New: steer 1 and -1, switching at the same ticks",
                &fly(speed, ticks, &mut |t, p| steer::command(p, -side(t as f64).signum(), 400.0, 0)),
                0.0,
            );
        }
    }
    for (speed, turn, ticks) in [(1000.0, 90.0, 50), (1000.0, 90.0, 35), (2000.0, 60.0, 64)] {
        println!("\n### Turning {turn} degrees in {ticks} ticks at {speed:.0} u/s\n");
        println!("| Way | Speed | Degrees off | Yaw jerk | Turns back |\n|---|---|---|---|---|");
        let n = ticks as f64;
        show("Two yaw keys, straight in between", &fly(speed, ticks, &mut |t, _| key(-400.0, turn * (t as f64 + 1.0) / n)), turn);
        show(
            "Two yaw keys, eased in and out",
            &fly(speed, ticks, &mut |t, _| {
                let u = (t as f64 + 1.0) / n;
                key(-400.0, turn * u * u * (3.0 - 2.0 * u))
            }),
            turn,
        );
        let best = Strafe { offset: 0.0, heading: None, swing: None, smooth: None };
        let nothing = Before { yaw: 0.0, side: 0.0, heading: None };
        show(
            "Today's auto-strafe, holding A",
            &fly(speed, ticks, &mut |_, p| Input { hand: key(-400.0, 0.0), strafe: Some(best) }.play(p, &nothing, &set, false)),
            turn,
        );
        let start = Player::at([0.0; 3], [speed, 0.0, 0.0], false);
        let Some(s) = tasurf_movement::solve::steer_for_turn(&empty, &set, &start, &[], 400.0, ticks, turn) else {
            println!("| New: can't | | | | |");
            continue;
        };
        let line = fly(speed, ticks, &mut |_, p| steer::command(p, s, 400.0, 0));
        show(&format!("New: one steer, {s:.2}"), &line, turn);
        let mut yaws = line.1.clone();
        for i in 1..yaws.len() {
            yaws[i] = yaws[i - 1] + wrap(yaws[i] - yaws[i - 1]);
        }
        for apart in [5, 10] {
            let knots: Vec<f64> = (0..=ticks / apart + 1)
                .map(|i| {
                    let t = i * apart;
                    if t < ticks {
                        yaws[t]
                    } else {
                        yaws[ticks - 1] + (t - ticks + 1) as f64 * (yaws[ticks - 1] - yaws[ticks - 2])
                    }
                })
                .collect();
            show(
                &format!("The same, written as yaw keys every {apart} ticks"),
                &fly(speed, ticks, &mut |t, _| key(-400.0, between(&knots, apart, t))),
                turn,
            );
        }
    }
}

/// surf_goliath, stage 1: off the platform, down the first ramp's side and along it. Nobody's run to start from.
fn goliath() {
    let data = std::fs::read(File::new(env!("CARGO_MANIFEST_DIR")).join("scenes/goliath.tacl")).unwrap();
    let world = World::parse(&data).unwrap();
    let set = Settings {
        dt: 0.015,
        gravity: 800.0,
        airaccelerate: 150.0,
        accelerate: 5.0,
        friction: 4.0,
        stopspeed: 75.0,
        maxspeed: 260.0,
        maxvelocity: 3500.0,
        stepsize: 18.0,
        bounce: 0.0,
        bunnyhop: 1.0,
    };
    let start = Player::at([4060.0, -5434.0, 960.0], [-290.0, 0.0, 0.0], false);
    let gate = Gate { pos: [2000.0, -5400.0, -1000.0], heading: 180.0, wide: 200.0, below: 200.0, turned: 20.0 };
    let problem = Problem { world: &world, set, start, gate, buttons: &[], move_speed: 400.0, most_ticks: 260 };
    println!("\n### surf_goliath stage 1, the first ramp, from the platform\n");
    println!("| Way | Time s | Speed at gate | Limit | Yaw jerk | Turns back | Numbers set | Solve s |\n|---|---|---|---|---|---|---|---|");
    let show = |name: &str, edits, seconds, (arrival, yaws): (Arrival, Vec<f64>)| {
        Line { name: name.into(), edits, seconds, arrival, yaws }.print(&start, &problem)
    };
    let to_ramp = 100; // ticks it falls before the ramp
    for (name, side) in [("Hold A into the ramp, view along it", -400.0), ("Hold D into the ramp, view along it", 400.0)] {
        show(
            name,
            2,
            0.0,
            play(&problem, |t, _| Command { yaw: 180.0, forward: 0.0, side: if t < to_ramp { 0.0 } else { side }, buttons: 0 }),
        );
    }
    let strafe = Strafe { offset: 0.0, heading: Some(180.0), swing: None, smooth: None };
    show(
        "Today's auto-strafe, straight along the ramp",
        1,
        0.0,
        play(&problem, |_, p| {
            Input { hand: Command { yaw: 180.0, forward: 0.0, side: 400.0, buttons: 0 }, strafe: Some(strafe) }.play(
                p,
                &Before { yaw: 180.0, side: 0.0, heading: None },
                &set,
                false,
            )
        }),
    );
    for tries in [1000, 6000] {
        let clock = Instant::now();
        let knots = problem.best_steer(&[0.0; 180], APART, tries, 1);
        let took = clock.elapsed().as_secs_f64();
        show(
            &format!("New: steer, from nothing, {tries} tries"),
            knots.len(),
            took,
            play(&problem, |t, p| problem.command(p, t, between(&knots, APART, t))),
        );
        let mut line = Vec::new();
        play(&problem, |t, p| {
            let cmd = problem.command(p, t, between(&knots, APART, t));
            line.push(cmd);
            cmd
        });
        let clock = Instant::now();
        let yaws = problem.best_yaw(&line, APART, tries, 1);
        let switches = 1 + line.windows(2).filter(|w| w[0].side != w[1].side).count();
        show(
            &format!("New: then as yaw keys, {tries} tries"),
            yaws.len() + switches,
            took + clock.elapsed().as_secs_f64(),
            play(&problem, |t, _| Command { yaw: between(&yaws, APART, t), ..line[t.min(line.len() - 1)] }),
        );
    }
}

fn main() {
    let names: Vec<String> = std::env::args().skip(1).collect();
    for name in names {
        match name.as_str() {
            "air" => air(),
            "goliath" => goliath(),
            _ => ramp(&name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the solver is for: a faster way over a ramp than the person's own, through the same gate, and smoother.
    #[test]
    fn the_best_yaw_beats_the_recorded_run() {
        let Scene { path, world, first, .. } = load("ramp_entry");
        let line: Vec<Command> = path.ticks[first..].iter().map(|t| t.cmd).collect();
        let end = path.ticks.last().unwrap();
        let gate = Gate { pos: end.pos, heading: heading(end.vel), wide: 32.0, below: 16.0, turned: 10.0 };
        let start = path.player(&world, first);
        let problem = Problem { world: &world, set: path.set, start, gate, buttons: &[], move_speed: 400.0, most_ticks: line.len() + 60 };
        let hand = |t: usize| line[t.min(line.len() - 1)];
        let (own, _) = play(&problem, |t, _| hand(t));
        let knots = problem.best_yaw(&line, APART, 1000, 1);
        let (best, _) = play(&problem, |t, _| Command { yaw: between(&knots, APART, t), ..hand(t) });
        assert!(own.is_through() && best.is_through());
        assert!(best.speed > own.speed + 40.0 && best.ticks < own.ticks, "{own:?} {best:?}");
    }
}
