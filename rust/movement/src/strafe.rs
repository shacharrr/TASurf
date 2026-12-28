//! What an auto-strafe tick plays, from the velocity it starts with (the plugin's strafe.sp: same rules).

use crate::buttons::{BACK, FORWARD, JUMP, LEFT, RIGHT, SIDES, WASD};
use crate::math::{heading, speed2d, wrap, Vec3};
use crate::player::{wish, Command, Player, Settings, AIR_SPEED_CAP, DUCK_SPEED};

/// A tick of a timeline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Input {
    /// The timeline's own yaw, unwrapped, and keys.
    pub hand: Command,
    pub strafe: Option<Strafe>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Strafe {
    /// Degrees away from the angle that gains the most speed.
    pub offset: f64,
    /// Go straight this way, swinging around it.
    pub heading: Option<f64>,
    /// How far each swing goes past the heading, in degrees; None: a tick or two.
    pub swing: Option<f64>,
    /// A smooth swing: how close to the most turn, 0 (a sine) to 1.
    pub smooth: Option<f64>,
}

/// What the ticks before leave for the next one's aim.
#[derive(Clone, Copy, Debug)]
pub struct Before {
    /// The timeline's yaw the tick before.
    pub yaw: f64,
    /// The sidemove it played.
    pub side: f64,
    /// Where the player was going as it started.
    pub heading: Option<f64>,
}

impl Input {
    /// What the tick plays for this player: auto-strafe's aim, and auto bhop letting a held jump go in the air.
    pub fn play(&self, player: &Player, before: &Before, set: &Settings, autobhop: bool) -> Command {
        let mut cmd = self.hand;
        if autobhop && !player.ground {
            cmd.buttons &= !JUMP;
        }
        let Some(strafe) = self.strafe else { return cmd };
        if let Some((forward, side, yaw)) = strafe.smooth_swing(player, cmd.side, before) {
            let keys = if forward > 0.0 { FORWARD } else { 0 } | if side < 0.0 { LEFT } else { RIGHT };
            return Command { yaw, forward, side, buttons: cmd.buttons & !WASD | keys };
        }
        if let Some(heading) = strafe.heading {
            let side = straight_side(player.vel, cmd.side, heading, strafe.swing, before.side);
            if side != cmd.side {
                cmd.side = side;
                cmd.buttons = cmd.buttons & !SIDES | if side < 0.0 { LEFT } else { RIGHT };
            }
        }
        if let Some(yaw) = aim(player, &cmd, set, strafe.offset, cmd.yaw - before.yaw) {
            cmd.yaw = yaw;
        }
        cmd
    }
}

/// Straight: A (negative) when the heading is to the left of the velocity, D otherwise. With a swing, the side played
/// before is kept until the direction is that far past the heading.
fn straight_side(vel: Vec3, side: f64, towards: f64, swing: Option<f64>, before: f64) -> f64 {
    if side == 0.0 || speed2d(vel) < 1.0 {
        return side;
    }
    let off = wrap(towards - heading(vel));
    let left = match swing {
        Some(swing) if before < 0.0 => off >= -swing,
        Some(swing) if before > 0.0 => off > swing,
        _ => off > 0.0,
    };
    if left {
        -side.abs()
    } else {
        side.abs()
    }
}

impl Strafe {
    /// A smooth swing's forwardmove, sidemove and yaw, in the air with a side key and speed. The turn rate changes by
    /// at most a step a tick: it speeds up, holds, or brakes in time to stop at the edge of the sweep.
    fn smooth_swing(&self, player: &Player, side: f64, before: &Before) -> Option<(f64, f64, f64)> {
        let (Some(towards), Some(swing), Some(smooth)) = (self.heading, self.swing, self.smooth) else { return None };
        let (size, speed) = (side.abs(), speed2d(player.vel));
        if size == 0.0 || speed < 1.0 || player.ground {
            return None;
        }
        let going = heading(player.vel);
        let off = wrap(going - towards);
        let most = (AIR_SPEED_CAP / speed).atan().to_degrees();
        let sine = (most * most / swing).min(2.0 * most);
        let step = sine + smooth * (2.0 * most - sine);
        let way = if before.side < 0.0 || (before.side == 0.0 && off < 0.0) { 1.0 } else { -1.0 }; // 1: turning left (A)
        let rate = before.heading.map_or(0.0, |h| way * wrap(going - h));
        let ahead = swing - way * off;
        let stopping = |rate: f64| {
            let n = if rate > 0.0 { (rate / step).floor() } else { 0.0 };
            n * rate - step * n * (n + 1.0) / 2.0
        };
        let faster = most.min(rate + step);
        let next = if ahead >= faster + stopping(faster) {
            faster
        } else if rate >= step && ahead >= rate + stopping(rate) {
            rate
        } else {
            rate - step
        };
        let turn = way * next.clamp(-most, most);
        let cos = ((AIR_SPEED_CAP - speed * turn.abs().to_radians().tan()) / speed).clamp(0.0, 1.0);
        Some((size * cos, if turn > 0.0 { -size } else { size } * (1.0 - cos * cos).sqrt(), going))
    }
}

/// The yaw that gains the most speed with these keys, `offset` degrees off. None without keys or speed, or with W or S
/// alone and no turn to tell the side.
fn aim(player: &Player, cmd: &Command, set: &Settings, offset: f64, turn: f64) -> Option<f64> {
    if cmd.forward == 0.0 && cmd.side == 0.0 {
        return None;
    }
    let mut speed = speed2d(player.vel);
    if speed < 1.0 {
        return None;
    }
    let mut wishspeed = wish(0.0, cmd.forward, cmd.side, set.maxspeed).1;
    // the speed along the wish direction at which the tick's acceleration just reaches its limit
    let along = if player.ground && !player.jumps(cmd.buttons) {
        if player.ducked {
            wishspeed *= DUCK_SPEED;
        }
        speed -= speed.max(set.stopspeed) * set.friction * set.dt;
        if speed < 1.0 {
            return None;
        }
        wishspeed - set.accelerate * wishspeed * set.dt
    } else {
        AIR_SPEED_CAP - set.airaccelerate * wishspeed * set.dt
    };
    let angle = (along.max(0.0) / speed).min(1.0).acos().to_degrees() + offset;
    let keys = (-cmd.side).atan2(cmd.forward).to_degrees(); // the wish direction from the view, left positive
    let side = if keys > 0.5 && keys < 179.5 {
        1.0
    } else if keys < -0.5 && keys > -179.5 {
        -1.0
    } else if turn != 0.0 {
        turn.signum()
    } else if angle == 0.0 {
        1.0
    } else {
        return None;
    };
    Some(heading(player.vel) + side * angle - keys)
}

/// Whether two ticks hold different buttons, not counting those auto-strafe picks itself.
pub fn other_buttons_differ(strafe: Option<Strafe>, swinging: bool, played: i32, wanted: i32) -> bool {
    let straight = strafe.is_some_and(|s| s.heading.is_some());
    if swinging {
        played & !WASD != wanted & !WASD
    } else if straight {
        played & !SIDES != wanted & !SIDES || (played & SIDES != 0) != (wanted & SIDES != 0)
    } else {
        played != wanted
    }
}

const _: () = assert!(WASD == FORWARD | BACK | SIDES);

#[cfg(test)]
mod tests {
    use super::*;

    const SET: Settings = Settings {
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
    const NOTHING: Before = Before { yaw: 0.0, side: 0.0, heading: None };

    fn flying(speed: f64) -> Player {
        Player::at([0.0; 3], [speed, 0.0, 0.0], false)
    }
    fn input(side: f64, strafe: Strafe) -> Input {
        Input { hand: Command { yaw: 0.0, forward: 0.0, side, buttons: if side < 0.0 { LEFT } else { RIGHT } }, strafe: Some(strafe) }
    }
    const BEST: Strafe = Strafe { offset: 0.0, heading: None, swing: None, smooth: None };

    #[test]
    fn auto_strafe_gains_all_a_tick_can() {
        let world = crate::world::World::parse(&crate::world::tests::tacl(&[], "")).unwrap();
        for speed in [300.0, 1000.0, 2500.0] {
            let mut p = flying(speed);
            let cmd = input(-400.0, BEST).play(&p, &NOTHING, &SET, false);
            p.tick(&world, &SET, &cmd);
            assert!((speed2d(p.vel) - (speed * speed + 900.0f64).sqrt()).abs() < 1e-6, "{speed}");
            assert!(p.vel[1] > 0.0, "A turns left");
        }
    }

    #[test]
    fn straight_steers_towards_its_heading() {
        let to = |h| Strafe { heading: Some(h), ..BEST };
        let cmd = input(400.0, to(20.0)).play(&flying(1000.0), &NOTHING, &SET, false);
        assert_eq!((cmd.side, cmd.buttons), (-400.0, LEFT));
        let cmd = input(400.0, to(-20.0)).play(&flying(1000.0), &NOTHING, &SET, false);
        assert_eq!((cmd.side, cmd.buttons), (400.0, RIGHT));
    }

    /// Fly auto-strafe at 0 degrees from this speed: per tick the side and the velocity after it.
    fn fly(strafe: Strafe, speed: f64, ticks: usize) -> Vec<(f64, Vec3)> {
        let world = crate::world::World::parse(&crate::world::tests::tacl(&[], "")).unwrap();
        let (mut p, mut before) = (flying(speed), NOTHING);
        (0..ticks)
            .map(|_| {
                let cmd = input(400.0, strafe).play(&p, &before, &SET, false);
                before = Before { yaw: 0.0, side: cmd.side, heading: Some(heading(p.vel)) };
                p.tick(&world, &SET, &cmd);
                (cmd.side, p.vel)
            })
            .collect()
    }
    fn switches(line: &[(f64, Vec3)]) -> usize {
        line.windows(2).filter(|w| w[0].0 * w[1].0 < 0.0).count()
    }
    fn farthest(line: &[(f64, Vec3)]) -> f64 {
        line.iter().map(|(_, vel)| heading(*vel).abs()).fold(0.0, f64::max)
    }

    #[test]
    fn the_view_leaves_the_velocity_by_what_the_keys_push() {
        let yaw = |forward: f64, side: f64, offset: f64, before: f64| {
            let hand = Command { yaw: 0.0, forward, side, buttons: 0 };
            let strafe = Some(Strafe { offset, ..BEST });
            Input { hand, strafe }.play(&flying(600.0), &Before { yaw: before, ..NOTHING }, &SET, false).yaw
        };
        for (forward, side, offset, before, wanted) in [
            (0.0, -400.0, 0.0, 0.0, 0.0),    // A: along the velocity
            (0.0, 400.0, 0.0, 0.0, 0.0),     // D: the same
            (400.0, -400.0, 0.0, 0.0, 45.0), // W and A: 45 to the left of it
            (0.0, -400.0, 5.0, 0.0, 5.0),    // turning harder
            (400.0, 0.0, 0.0, 1.0, -90.0),   // W alone: the side the timeline turns to
            (400.0, 0.0, 0.0, 0.0, 0.0),     // W alone and no turn: the timeline's own yaw
        ] {
            assert!((yaw(forward, side, offset, before) - wanted).abs() < 1e-6, "{forward} {side} {offset} {before}");
        }
    }

    #[test]
    fn on_the_ground_no_other_yaw_is_faster() {
        let world = crate::world::World::parse(&crate::world::tests::tacl(&[], "")).unwrap();
        for ducked in [false, true] {
            for speed in [30.0, 220.0, 260.0, 400.0] {
                let start = Player { ducked, ..Player::at([0.0; 3], [speed, 0.0, 0.0], true) };
                let buttons = if ducked { crate::buttons::DUCK } else { 0 };
                let after = |cmd: Command| {
                    let mut p = start;
                    p.tick(&world, &SET, &Command { buttons, ..cmd });
                    speed2d(p.vel)
                };
                for (forward, side) in [(400.0, 400.0), (400.0, -400.0), (0.0, 400.0)] {
                    let hand = Command { yaw: 0.0, forward, side, buttons };
                    let aimed = after(Input { hand, strafe: Some(BEST) }.play(&start, &NOTHING, &SET, false));
                    let best = (0..7200).map(|i| after(Command { yaw: i as f64 / 20.0, ..hand })).fold(0.0, f64::max);
                    assert!(aimed >= best - 1e-4, "{ducked} {speed} {forward} {side}: {aimed} {best}");
                }
            }
        }
    }

    #[test]
    fn a_swing_switches_less_and_loses_nothing() {
        let to = Strafe { heading: Some(0.0), ..BEST };
        let (straight, swinging) = (fly(to, 1000.0, 400), fly(Strafe { swing: Some(4.0), ..to }, 1000.0, 400));
        let most = (1000.0f64 * 1000.0 + 900.0 * 400.0).sqrt();
        assert!((speed2d(straight[399].1) - most).abs() < 1e-3 && (speed2d(swinging[399].1) - most).abs() < 1e-3);
        assert!(switches(&swinging) * 2 < switches(&straight));
        assert!((4.0..4.0 + 1.72).contains(&farthest(&swinging)), "a tick's turn past the swing at most");
    }

    #[test]
    fn a_smooth_swing_turns_evenly() {
        for (smooth, least) in [(0.0, 0.7), (0.5, 0.9), (1.0, 0.999)] {
            let line = fly(Strafe { heading: Some(0.0), swing: Some(6.0), smooth: Some(smooth), ..BEST }, 1500.0, 600);
            // once it swings evenly: how much of the most speed it gains
            let gained = (speed2d(line[599].1).powi(2) - speed2d(line[99].1).powi(2)) / (900.0 * 500.0);
            assert!(gained > least, "{smooth}: {gained}");
            assert!(farthest(&line[100..]) < 6.05, "{smooth}");
        }
    }

    #[test]
    fn auto_bhop_lets_go_of_jump_in_the_air() {
        let hold = Input { hand: Command { buttons: JUMP, ..Default::default() }, strafe: None };
        assert_eq!(hold.play(&flying(100.0), &NOTHING, &SET, true).buttons, 0);
        assert_eq!(hold.play(&flying(100.0), &NOTHING, &SET, false).buttons, JUMP);
        assert_eq!(hold.play(&Player::at([0.0; 3], [0.0; 3], true), &NOTHING, &SET, true).buttons, JUMP);
    }
}
