//! Steering: one number a tick that says how hard to turn, worked out into yaw and A or D from the real velocity.
//!
//! In the air a tick adds speed along the wish direction until the speed along it is 30. With the wish direction across
//! the velocity that adds the most speed (`speed² + 900`) and turns it by about atan(30 / speed). Pointing it further
//! back turns harder and gains less, down to nothing at twice the turn. So the steer is the turn in units of that
//! best-gain turn: 0 coasts, 1 gains the most, 2 turns as hard as it can without losing speed, more turns harder and
//! slows. Positive turns left (A), negative right (D). The view stays within asin(30 / speed) of the velocity up to 2,
//! so a steer that changes smoothly gives a yaw that does.

use crate::buttons::{LEFT, RIGHT, WASD};
use crate::math::{heading, speed2d};
use crate::player::{Command, Player, AIR_SPEED_CAP};

/// The command that steers by `steer`, with one side key of `move_speed`. `buttons`: what else the tick holds.
pub fn command(player: &Player, steer: f64, move_speed: f64, buttons: i32) -> Command {
    let going = heading(player.vel);
    if steer == 0.0 {
        return Command { yaw: going, forward: 0.0, side: 0.0, buttons: buttons & !WASD };
    }
    let along = AIR_SPEED_CAP * (1.0 - steer.abs()); // the speed along the wish direction this tick starts with
    let speed = speed2d(player.vel);
    let from_velocity = if speed > 0.0 { (along / speed).clamp(-1.0, 1.0).acos().to_degrees() } else { 90.0 };
    let (sign, key) = if steer > 0.0 { (1.0, LEFT) } else { (-1.0, RIGHT) };
    // A's wish direction is 90 degrees left of the view, D's 90 right
    Command { yaw: going + sign * (from_velocity - 90.0), forward: 0.0, side: -sign * move_speed, buttons: buttons & !WASD | key }
}

/// The steer a played command amounts to: which side it accelerates to, and how hard it turns.
pub fn of_command(player: &Player, cmd: &Command) -> f64 {
    let (dir, speed) = crate::player::wish(cmd.yaw, cmd.forward, cmd.side, f64::INFINITY);
    if speed == 0.0 {
        return 0.0;
    }
    let along = player.vel[0] * dir[0] + player.vel[1] * dir[1];
    let left = player.vel[0] * dir[1] - player.vel[1] * dir[0];
    (1.0 - along / AIR_SPEED_CAP).max(0.0) * if left < 0.0 { -1.0 } else { 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::Settings;
    use crate::world::{tests::tacl, World};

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

    fn after(speed: f64, steer: f64) -> (f64, f64) {
        let world = World::parse(&tacl(&[], "")).unwrap();
        let mut p = Player::at([0.0; 3], [speed, 0.0, 0.0], false);
        let cmd = command(&p, steer, 400.0, 0);
        p.tick(&world, &SET, &cmd);
        (speed2d(p.vel), heading(p.vel))
    }

    #[test]
    fn the_scale_means_what_it_says() {
        for speed in [400.0f64, 1000.0, 2500.0] {
            let best = (30.0 / speed).atan().to_degrees();
            let (v, turn) = after(speed, 1.0);
            assert!((v * v - speed * speed - 900.0).abs() < 1e-6 && (turn - best).abs() < 1e-9);
            let (v, turn) = after(speed, 2.0);
            assert!((v - speed).abs() < 1e-9 && (turn - 2.0 * best).abs() < 0.01 * best, "{turn} {best}");
            let (v, turn) = after(speed, -1.0);
            assert!(v > speed && (turn + best).abs() < 1e-9);
            assert!(after(speed, 3.0).0 < speed && after(speed, 3.0).1 > 2.0 * best);
            assert_eq!(after(speed, 0.0), (speed, 0.0));
        }
    }

    #[test]
    fn a_command_reads_back_as_its_steer() {
        let p = Player::at([0.0; 3], [700.0, -300.0, 0.0], false);
        for steer in [-4.0, -2.0, -0.6, 0.3, 1.0, 1.7] {
            assert!((of_command(&p, &command(&p, steer, 400.0, 0)) - steer).abs() < 1e-9);
        }
    }
}
