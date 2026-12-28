//! A path the game played, as recorded: the player's state inside it, and where a timeline leaves it.

use crate::buttons::{DUCK, JUMP};
use crate::math::{add, heading, length, wrap, Vec3};
use crate::player::{Command, Player, Settings, DUCK_TIMER, NON_JUMP_VELOCITY, STAMINA_JUMP_MS, UNDUCK_MS};
use crate::strafe::{other_buttons_differ, Before, Input};
use crate::world::World;

/// A tick: what it played, and the state it ended in.
#[derive(Clone, Copy, Debug)]
pub struct Tick {
    pub pos: Vec3,
    pub vel: Vec3,
    pub base: Vec3,
    pub cmd: Command,
    pub ground: bool,
    pub ducked: bool,
}

pub struct Path {
    pub set: Settings,
    pub ticks: Vec<Tick>,
}

impl Path {
    /// The player as tick `k` (1 or later) starts. What the recording doesn't hold (stamina, a duck under way, friction)
    /// is worked out from the ticks before.
    pub fn player(&self, world: &World, k: usize) -> Player {
        self.player_with_stamina(world, k, (0..k).fold(0.0, |ms, t| self.stamina_after(t, ms)))
    }

    fn player_with_stamina(&self, world: &World, k: usize, stamina: f64) -> Player {
        let j = k - 1;
        let last = &self.ticks[j];
        let (ducking, duck_timer) = self.duck_under_way(j);
        let rising = last.vel[2] + self.set.gravity * 0.5 * self.set.dt; // before the tick's second half of gravity
        let went = if j > 0 { length(add(last.pos, self.ticks[j - 1].pos, -1.0)) } else { 0.0 };
        let mut player = Player {
            pos: last.pos,
            vel: last.vel,
            base: last.base,
            ground: last.ground,
            ducked: last.ducked,
            ducking,
            duck_timer,
            stamina,
            friction: if !last.ground && rising > 0.0 && rising <= NON_JUMP_VELOCITY { 0.25 } else { 1.0 },
            pushed: false,
            teleported: went > length(last.vel) * self.set.dt + 64.0,
            buttons: last.cmd.buttons,
        };
        player.pushed = player.in_push(world);
        player
    }

    /// Stamina after tick `t`, given what was missing before it: each jump costs some.
    fn stamina_after(&self, t: usize, ms: f64) -> f64 {
        let now = &self.ticks[t];
        let (stood, held) = if t == 0 { (true, false) } else { (self.ticks[t - 1].ground, self.ticks[t - 1].cmd.buttons & JUMP != 0) };
        if stood && now.cmd.buttons & JUMP != 0 && !held && !now.ground {
            STAMINA_JUMP_MS
        } else {
            (ms - 1000.0 * self.set.dt).max(0.0)
        }
    }

    /// Whether a duck or a standing up is under way after tick `j`, and the ms since duck was pressed or let go.
    fn duck_under_way(&self, j: usize) -> (bool, f64) {
        let held = |t: usize| self.ticks[t].cmd.buttons & DUCK != 0;
        // the first of the ticks up to `t` that hold duck as `t` does
        let since = |t: usize| (0..t).rev().take_while(|&i| held(i) == held(t)).last().unwrap_or(t);
        let ms = |from: usize| (j - from) as f64 * 1000.0 * self.set.dt;
        let (now, start) = (&self.ticks[j], since(j));
        if start == 0 && !held(j) {
            return (false, DUCK_TIMER);
        }
        let (mut elapsed, mut moving) = (ms(start), now.ground && held(j) != now.ducked);
        if now.ground && !held(j) && !now.ducked {
            // let go before it was down: the timer runs on from the press
            elapsed = ms(since(start - 1));
            moving = elapsed <= UNDUCK_MS && !self.ticks[start - 1].ducked;
        }
        (moving, elapsed.min(DUCK_TIMER))
    }

    /// What tick `k` (1 or later) needs to know of the ticks before; `yaw`: the timeline's yaw the tick before.
    pub fn before(&self, k: usize, yaw: f64) -> Before {
        Before { yaw, side: self.ticks[k - 1].cmd.side, heading: (k > 1).then(|| heading(self.ticks[k - 2].vel)) }
    }

    /// The first tick where these inputs don't play what the path played.
    pub fn first_change(&self, inputs: &[Input], autobhop: bool, starts_in_air: bool) -> usize {
        let n = self.ticks.len().min(inputs.len());
        (0..n).find(|&t| self.changes(inputs, t, autobhop, starts_in_air)).unwrap_or(n)
    }

    fn changes(&self, inputs: &[Input], t: usize, autobhop: bool, starts_in_air: bool) -> bool {
        let (played, input) = (&self.ticks[t].cmd, &inputs[t]);
        let turned = |yaw: f64, by: f64| wrap(yaw - played.yaw).abs() > by;
        let in_air = if t > 0 { !self.ticks[t - 1].ground } else { starts_in_air };
        let mut wanted = input.hand.buttons;
        if autobhop && in_air {
            wanted &= !JUMP;
        }
        let swings = input.strafe.is_some_and(|s| s.smooth.is_some()) && t > 0 && in_air && input.hand.side != 0.0;
        if other_buttons_differ(input.strafe, swings, played.buttons, wanted) {
            return true;
        }
        if !swings {
            let straight = input.strafe.is_some_and(|s| s.heading.is_some());
            let (side, hand) = if straight { (played.side.abs(), input.hand.side.abs()) } else { (played.side, input.hand.side) };
            if (played.forward - input.hand.forward).abs() > 1e-3 || (side - hand).abs() > 1e-3 {
                return true;
            }
        }
        if input.strafe.is_none() {
            return turned(input.hand.yaw, 2e-3);
        }
        if t == 0 {
            return false;
        }
        // same keys and keyframes: does auto-strafe still pick what it picked there?
        let last = &self.ticks[t - 1];
        let player = Player { ducked: last.ducked, buttons: last.cmd.buttons, ..Player::at(last.pos, last.vel, last.ground) };
        let picks = input.play(&player, &self.before(t, inputs[t - 1].hand.yaw), &self.set, autobhop);
        (picks.forward - played.forward).abs() > 0.5 || (picks.side - played.side).abs() > 0.5 || turned(picks.yaw, 0.01)
    }

    /// The speed each tick of `from..to` lost hitting things, played again from the game's own state. A tick that doesn't
    /// end where the game's did counts as nothing. `stamina`: what was missing as `from` starts; returns it as `to` does.
    pub fn losses(&self, world: &World, from: usize, to: usize, mut stamina: f64, mut out: impl FnMut(usize, f64)) -> f64 {
        for t in from..to {
            if t > 0 {
                let mut player = self.player_with_stamina(world, t, stamina);
                let lost = player.tick(world, &self.set, &self.ticks[t].cmd).lost;
                let off = length(add(player.pos, self.ticks[t].pos, -1.0));
                let faster = length(add(player.vel, self.ticks[t].vel, -1.0));
                out(t, if off < 1.0 && faster < 2.0 { lost } else { 0.0 });
            }
            stamina = self.stamina_after(t, stamina);
        }
        stamina
    }
}
