//! Finding a steer that reaches a gate: the end of a ramp, the start of the next one.

use crate::buttons::WASD;
use crate::math::{add, dot, heading, length, scale, speed2d, wrap, Vec3};
use crate::player::{Command, Event, Player, Settings};
use crate::steer;
use crate::world::World;

/// A place to pass through, going a certain way: how far beside, above or below it still counts, and how many degrees
/// off the way.
#[derive(Clone, Copy, Debug)]
pub struct Gate {
    pub pos: Vec3,
    /// The way through it: a direction, one long.
    pub way: Vec3,
    pub wide: f64,
    pub turned: f64,
}

/// A line that comes level with the gate farther out than this is somewhere else on its way, not going through it.
const PASSING: f64 = 256.0;

/// Seconds a line costs for missing the gate at all, so that one just outside never beats one just inside.
const MISSING: f64 = 0.1;

impl Gate {
    /// Where and which way this player is going.
    pub fn at(player: &Player, wide: f64, turned: f64) -> Gate {
        Gate { pos: player.pos, way: scale(player.vel, 1.0 / length(player.vel).max(1e-9)), wide, turned }
    }

    /// How far past it a place is (negative: before it).
    fn past(&self, pos: Vec3) -> f64 {
        dot(add(pos, self.pos, -1.0), self.way)
    }

    fn away(&self, pos: Vec3) -> f64 {
        length(add(pos, self.pos, -1.0))
    }
}

/// What a steer starts from.
#[derive(Clone, Copy)]
pub struct Problem<'a> {
    pub world: &'a World,
    pub set: Settings,
    pub start: Player,
    pub gate: Gate,
    /// What each tick holds besides A and D (duck); past the end, nothing.
    pub buttons: &'a [i32],
    pub move_speed: f64,
    pub most_ticks: usize,
}

/// How a line went.
#[derive(Clone, Copy, Debug)]
pub struct Arrival {
    /// Ticks to the gate, with the part of the last one; None when it never got there.
    pub ticks: Option<f64>,
    /// The speed it would have at the gate's height, which makes lines that arrive higher or lower comparable.
    pub speed: f64,
    /// How far outside the gate's limits: units and degrees.
    pub outside: f64,
    /// How near it came, when it never got there.
    pub short: f64,
}

impl Arrival {
    pub fn is_through(&self) -> bool {
        self.ticks.is_some() && self.outside == 0.0
    }

    /// Seconds: the way to the gate, and as long a way again at the speed it leaves with. Lines that miss cost more.
    pub fn cost(&self, problem: &Problem) -> f64 {
        let way = speed2d(add(problem.gate.pos, problem.start.pos, -1.0));
        match self.ticks {
            Some(ticks) => {
                let missing = if self.outside > 0.0 { MISSING + self.outside * 0.02 } else { 0.0 };
                ticks * problem.set.dt + way / self.speed.max(1.0) + missing
            }
            None => 100.0 + self.short * 0.01,
        }
    }
}

impl Problem<'_> {
    /// The command that steers by `steer` at tick `t`.
    pub fn command(&self, player: &Player, t: usize, steer: f64) -> Command {
        steer::command(player, steer, self.move_speed, self.buttons.get(t).copied().unwrap_or(0))
    }

    /// Play the commands `choose` gives for each tick and player, from `at` as tick `from` starts, to the gate.
    pub fn play(&self, at: &Player, from: usize, mut choose: impl FnMut(usize, &Player) -> Command) -> Arrival {
        let mut player = *at;
        let mut near = self.gate.away(player.pos);
        for t in from..self.most_ticks {
            let before = player;
            let cmd = choose(t, &player);
            let done = player.tick(self.world, &self.set, &cmd);
            if done.event == Event::Teleport {
                break;
            }
            let (was, now) = (self.gate.past(before.pos), self.gate.past(player.pos));
            if was < 0.0 && now >= 0.0 {
                let part = was / (was - now);
                let pos = add(before.pos, add(player.pos, before.pos, -1.0), part);
                if self.gate.away(pos) < self.gate.wide + PASSING {
                    return self.arrived(pos, player.vel, t as f64 + part);
                }
            }
            near = near.min(self.gate.away(player.pos));
        }
        Arrival { ticks: None, speed: length(player.vel), outside: 0.0, short: near }
    }

    fn arrived(&self, pos: Vec3, vel: Vec3, ticks: f64) -> Arrival {
        let speed2 = length(vel).powi(2) + 2.0 * self.set.gravity * (pos[2] - self.gate.pos[2]);
        let turned = (dot(vel, self.gate.way) / length(vel).max(1e-9)).clamp(-1.0, 1.0).acos().to_degrees();
        let outside = (self.gate.away(pos) - self.gate.wide).max(0.0) + (turned - self.gate.turned).max(0.0);
        Arrival { ticks: Some(ticks), speed: speed2.max(0.0).sqrt(), outside, short: 0.0 }
    }

    /// Tick by tick: each tick tries holding every steer all the way to the gate, and plays the best one's first tick.
    pub fn tick_by_tick(&self, tries: usize) -> Vec<f64> {
        let mut player = self.start;
        let mut out = Vec::new();
        for t in 0..self.most_ticks {
            let options = (0..tries).map(|i| 6.0 * i as f64 / (tries - 1) as f64 - 3.0);
            let cost = |s: f64| self.play(&player, t, |t, p| self.command(p, t, s)).cost(self);
            let best = options.map(|s| (cost(s), s)).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |b| b.1);
            out.push(best);
            let was = self.gate.past(player.pos);
            let cmd = self.command(&player, t, best);
            let done = player.tick(self.world, &self.set, &cmd);
            if done.event == Event::Teleport || (was < 0.0 && self.gate.past(player.pos) >= 0.0) {
                break;
            }
        }
        out
    }

    /// The whole way at once, as a curve of steers: improve a line that steers `first` (one a tick), and return the steer
    /// at every `apart` ticks, straight in between. It plays about `tries` lines, at first moving only a few points far
    /// apart, then more. The same `seed` always gives the same answer.
    pub fn best_steer(&self, first: &[f64], apart: usize, tries: usize, seed: u64) -> Vec<f64> {
        let wobble = |k: &[f64]| 0.0005 * k.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum::<f64>();
        self.best_curve(first, apart, tries, seed, 0.4, wobble, |t, p, steer| self.command(p, t, steer))
    }

    /// The same as a curve of yaws, starting from the commands `line` plays and keeping its keys.
    pub fn best_yaw(&self, line: &[Command], apart: usize, tries: usize, seed: u64) -> Vec<f64> {
        let wobble = |k: &[f64]| 0.00002 * k.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).powi(2)).sum::<f64>();
        let hand = |t: usize| line[t.min(line.len() - 1)];
        self.best_curve(&unwrapped(line), apart, tries, seed, 2.0, wobble, |t, _, yaw| Command { yaw, ..hand(t) })
    }

    /// `wobble`: seconds a curve may cost for not being smooth, which breaks ties between lines about as fast.
    #[allow(clippy::too_many_arguments)]
    fn best_curve(
        &self,
        first: &[f64],
        apart: usize,
        tries: usize,
        seed: u64,
        width: f64,
        wobble: impl Fn(&[f64]) -> f64,
        play: impl Fn(usize, &Player, f64) -> Command,
    ) -> Vec<f64> {
        refine(first, apart, tries, seed, width, |knots, apart| {
            self.play(&self.start, 0, |t, p| play(t, p, between(knots, apart, t))).cost(self) + wobble(knots)
        })
    }
}

/// How far a player is from being where and how fast another one is, in units: the speed between them counts for as far
/// as it takes them apart in `AHEAD` seconds.
pub fn apart(a: &Player, b: &Player) -> f64 {
    length(add(a.pos, b.pos, -1.0)) + AHEAD * length(add(a.vel, b.vel, -1.0))
}

const AHEAD: f64 = 0.5;

/// The yaw, every `every` ticks, that brings the commands `line` from `start` closest to `end` on their last tick, going
/// the same way as fast, so what was played after `end` still works.
#[allow(clippy::too_many_arguments)]
pub fn yaw_back(
    world: &World,
    set: &Settings,
    start: &Player,
    line: &[Command],
    end: &Player,
    every: usize,
    tries: usize,
    seed: u64,
) -> Vec<f64> {
    refine(&unwrapped(line), every, tries, seed, 2.0, |knots, every| apart(&play_yaw(world, set, start, line, knots, every), end))
}

/// Where the commands `line` take the player with another yaw, given every `every` ticks.
pub fn play_yaw(world: &World, set: &Settings, start: &Player, line: &[Command], knots: &[f64], every: usize) -> Player {
    let mut player = *start;
    for (t, cmd) in line.iter().enumerate() {
        player.tick(world, set, &Command { yaw: between(knots, every, t), ..*cmd });
    }
    player
}

/// Improve a curve given a number a tick: the number at every `apart` ticks that costs the least, straight in between.
fn refine(first: &[f64], apart: usize, tries: usize, seed: u64, width: f64, cost: impl Fn(&[f64], usize) -> f64) -> Vec<f64> {
    let mut knots = Vec::new();
    for coarse in [4, 2, 1] {
        let now = apart * coarse;
        // the line it came from may be better than what its rougher copy was made to be
        let own = averages(first, now);
        let finer: Vec<f64> =
            if knots.is_empty() { own.clone() } else { (0..own.len()).map(|i| between(&knots, now * 2, i * now)).collect() };
        let from = if cost(&own, now) < cost(&finer, now) { own } else { finer };
        knots = minimise(&from, width, tries / 3, seed, |k| cost(k, now));
    }
    knots
}

/// How many steers to look at for the ones that turn far enough: a wall can leave only a narrow stretch of them clear.
const STEERS: usize = 30;

/// The one steer that, held for `ticks`, turns the velocity by `turn` degrees (left positive). Turning evenly costs the
/// least speed: what a tick loses grows with the square of how far its steer is from 1. None when even a hard turn
/// (`HARDEST`) isn't enough.
pub fn steer_for_turn(
    world: &World,
    set: &Settings,
    start: &Player,
    buttons: &[i32],
    move_speed: f64,
    ticks: usize,
    turn: f64,
) -> Option<f64> {
    let held = |steer: f64| hold(world, set, start, buttons, move_speed, ticks, steer * turn.signum());
    let enough = |steer: f64| held(steer).0 * turn.signum() >= turn.abs();
    // hitting a wall turns you too, so more than one steer can turn this far: the one that ends the fastest
    let step = HARDEST / STEERS as f64;
    let reached: Vec<bool> = (0..=STEERS).map(|i| i > 0 && enough(step * i as f64)).collect();
    let crossing = |i: usize| {
        let (mut low, mut high) = (step * (i - 1) as f64, step * i as f64);
        for _ in 0..40 {
            let middle = (low + high) / 2.0;
            if enough(middle) {
                high = middle
            } else {
                low = middle
            }
        }
        high
    };
    let found = (1..=STEERS).filter(|&i| reached[i] && !reached[i - 1]).map(crossing);
    let fastest = found.map(|steer| (speed2d(held(steer).1.vel), steer)).max_by(|a, b| a.0.total_cmp(&b.0))?;
    Some(fastest.1 * turn.signum())
}

/// How many degrees (left positive) holding one steer for `ticks` turns the velocity.
pub fn turn_of(world: &World, set: &Settings, start: &Player, buttons: &[i32], move_speed: f64, ticks: usize, steer: f64) -> f64 {
    hold(world, set, start, buttons, move_speed, ticks, steer).0
}

/// Holding one steer for `ticks`: how far it turns the velocity, and the player then.
fn hold(world: &World, set: &Settings, start: &Player, buttons: &[i32], move_speed: f64, ticks: usize, steer: f64) -> (f64, Player) {
    let mut player = *start;
    let mut total = 0.0;
    for t in 0..ticks {
        let was = heading(player.vel);
        let cmd = steer::command(&player, steer, move_speed, buttons.get(t).copied().unwrap_or(0));
        player.tick(world, set, &cmd);
        total += wrap(heading(player.vel) - was);
    }
    (total, player)
}

/// A turn as a timeline plays it: a yaw every few ticks and one side key held.
pub struct Turn {
    pub knots: Vec<f64>,
    /// Positive holds A and turns left, negative D and right. 1 gains the most speed.
    pub steer: f64,
    pub end: Player,
}

/// Turn the velocity by `turn` degrees (left positive) over the ticks of `line`, with a yaw every `every` ticks and A or D
/// held to match. The other buttons of `line` stay, W and S are let go. None when the turn is too hard for these ticks, or
/// something in the way keeps it from ending where it was asked to.
pub fn turn_by(world: &World, set: &Settings, start: &Player, line: &[Command], move_speed: f64, every: usize, turn: f64) -> Option<Turn> {
    let buttons: Vec<i32> = line.iter().map(|c| c.buttons & !WASD).collect();
    let mut ask = turn;
    for _ in 0..4 {
        let steer = steer_for_turn(world, set, start, &buttons, move_speed, line.len(), ask)?;
        let held = steered(world, set, start, &buttons, move_speed, line.len().div_ceil(every) * every + 1, steer);
        let knots: Vec<f64> = unwrapped(&held).into_iter().step_by(every).collect();
        let end = play_yaw(world, set, start, &held[..line.len()], &knots, every);
        // straight lines between the yaws turn a little less or more than the steer did: ask for that much more
        let off = wrap(heading(end.vel) - heading(start.vel) - turn);
        if off.abs() < 0.05 {
            return Some(Turn { knots, steer, end });
        }
        ask -= off;
    }
    None
}

/// The commands that hold one steer for `ticks`.
fn steered(world: &World, set: &Settings, start: &Player, buttons: &[i32], move_speed: f64, ticks: usize, steer: f64) -> Vec<Command> {
    let mut player = *start;
    let command = |t: usize| {
        let cmd = steer::command(&player, steer, move_speed, buttons.get(t).copied().unwrap_or(0));
        player.tick(world, set, &cmd);
        cmd
    };
    (0..ticks).map(command).collect()
}

/// The hardest steer worth trying: it loses about 60 u/s a second at 1500 u/s.
pub const HARDEST: f64 = 3.0;

/// The commands' yaws without jumps at 180.
pub fn unwrapped(line: &[Command]) -> Vec<f64> {
    let mut yaw = line[0].yaw;
    line.iter()
        .map(|c| {
            yaw += wrap(c.yaw - yaw);
            yaw
        })
        .collect()
}

/// A number every `apart` ticks: the average of the ticks round it.
pub fn averages(ticks: &[f64], apart: usize) -> Vec<f64> {
    let n = ticks.len();
    (0..=n.div_ceil(apart))
        .map(|i| {
            let (from, to) = ((i * apart).saturating_sub(apart / 2).min(n - 1), (i * apart + apart / 2).min(n));
            let near = &ticks[from..to.max(from + 1)];
            near.iter().sum::<f64>() / near.len() as f64
        })
        .collect()
}

/// The number at tick `t` with one given every `apart` ticks.
pub fn between(knots: &[f64], apart: usize, t: usize) -> f64 {
    let (i, part) = (t / apart, (t % apart) as f64 / apart as f64);
    let at = |i: usize| knots[i.min(knots.len() - 1)];
    at(i) + (at(i + 1) - at(i)) * part
}

/// A small deterministic random number generator (SplitMix64).
struct Random(u64);

impl Random {
    fn unit(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }

    fn normal(&mut self) -> f64 {
        (-2.0 * (1.0 - self.unit()).ln()).sqrt() * (std::f64::consts::TAU * self.unit()).cos()
    }
}

/// Separable CMA-ES (Ros and Hansen 2008): draws lines around the best guess, moves the guess to the best of them, and
/// widens or narrows the draw for each number by what worked. Never returns worse than `first`.
fn minimise(first: &[f64], width: f64, tries: usize, seed: u64, cost: impl Fn(&[f64]) -> f64) -> Vec<f64> {
    let n = first.len() as f64;
    let many = 8 + (4.0 * n.ln()).floor() as usize;
    let raw: Vec<f64> = (0..many / 2).map(|i| (many as f64 / 2.0 + 0.5).ln() - (i as f64 + 1.0).ln()).collect();
    let total: f64 = raw.iter().sum();
    let weights: Vec<f64> = raw.iter().map(|w| w / total).collect();
    let mu = 1.0 / weights.iter().map(|w| w * w).sum::<f64>();
    let cs = (mu + 2.0) / (n + mu + 5.0);
    let ds = 1.0 + cs + 2.0 * (((mu - 1.0) / (n + 1.0)).sqrt() - 1.0).max(0.0);
    let cc = (4.0 + mu / n) / (n + 4.0 + 2.0 * mu / n);
    let faster = (n + 2.0) / 3.0;
    let c1 = faster * 2.0 / ((n + 1.3).powi(2) + mu);
    let cmu = (faster * 2.0 * (mu - 2.0 + 1.0 / mu) / ((n + 2.0).powi(2) + mu)).min(1.0 - c1);
    let expected = n.sqrt() * (1.0 - 1.0 / (4.0 * n) + 1.0 / (21.0 * n * n));

    let mut random = Random(seed);
    let (mut mean, mut sigma) = (first.to_vec(), width);
    let (mut var, mut ps, mut pc) = (vec![1.0f64; first.len()], vec![0.0f64; first.len()], vec![0.0f64; first.len()]);
    let mut best = (cost(first), first.to_vec());
    for round in 1..=tries / many {
        let mut drawn: Vec<(f64, Vec<f64>)> = (0..many)
            .map(|_| {
                let step: Vec<f64> = var.iter().map(|v| v.sqrt() * random.normal()).collect();
                let x: Vec<f64> = mean.iter().zip(&step).map(|(m, s)| m + sigma * s).collect();
                (cost(&x), step)
            })
            .collect();
        drawn.sort_by(|a, b| a.0.total_cmp(&b.0));
        if drawn[0].0 < best.0 {
            best = (drawn[0].0, mean.iter().zip(&drawn[0].1).map(|(m, s)| m + sigma * s).collect());
        }
        let mut size = 0.0;
        let step: Vec<f64> = (0..first.len()).map(|i| weights.iter().zip(&drawn).map(|(w, d)| w * d.1[i]).sum()).collect();
        for i in 0..first.len() {
            mean[i] += sigma * step[i];
            ps[i] = (1.0 - cs) * ps[i] + (cs * (2.0 - cs) * mu).sqrt() * step[i] / var[i].sqrt();
            size += ps[i] * ps[i];
        }
        let size = size.sqrt();
        let steady = size / (1.0 - (1.0 - cs).powi(2 * round as i32)).sqrt() < (1.4 + 2.0 / (n + 1.0)) * expected;
        for i in 0..first.len() {
            pc[i] = (1.0 - cc) * pc[i] + if steady { (cc * (2.0 - cc) * mu).sqrt() * step[i] } else { 0.0 };
            let spread: f64 = weights.iter().zip(&drawn).map(|(w, d)| w * d.1[i] * d.1[i]).sum();
            var[i] = (1.0 - c1 - cmu) * var[i] + c1 * pc[i] * pc[i] + cmu * spread;
        }
        sigma *= ((cs / ds) * (size / expected - 1.0)).exp();
        if sigma * var.iter().cloned().fold(0.0, f64::max).sqrt() < 1e-4 {
            break;
        }
    }
    best.1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::steer::tests::SET;

    #[test]
    fn a_steer_turns_as_far_as_asked() {
        let (air, start) = (World::empty(), Player::at([0.0; 3], [1000.0, 0.0, 0.0], false));
        for (turn, ticks) in [(90.0, 35), (-20.0, 60), (3.0, 10)] {
            let steer = steer_for_turn(&air, &SET, &start, &[], 400.0, ticks, turn).unwrap();
            let mut player = start;
            for _ in 0..ticks {
                let cmd = steer::command(&player, steer, 400.0, 0);
                player.tick(&air, &SET, &cmd);
            }
            assert!((heading(player.vel) - turn).abs() < 1e-6, "{turn}: {}", heading(player.vel));
        }
        assert_eq!(steer_for_turn(&air, &SET, &start, &[], 400.0, 10, 90.0), None);
    }

    #[test]
    fn a_turn_written_as_keys_ends_where_asked() {
        let (air, start) = (World::empty(), Player::at([0.0; 3], [1200.0, 0.0, 0.0], false));
        let duck = crate::buttons::DUCK;
        for (turn, ticks) in [(60.0, 45), (-20.0, 63), (25.0, 7), (170.0, 110)] {
            let line = vec![Command { yaw: 77.0, forward: 400.0, side: 400.0, buttons: duck }; ticks];
            let t = turn_by(&air, &SET, &start, &line, 400.0, 10, turn).unwrap();
            assert!(wrap(heading(t.end.vel) - turn).abs() < 0.05, "{turn}: {}", heading(t.end.vel));
            assert_eq!(t.steer > 0.0, turn > 0.0);
            assert!(t.knots.len() * 10 >= ticks);
        }
        let line = vec![Command { yaw: 0.0, forward: 0.0, side: 0.0, buttons: 0 }; 10];
        assert!(turn_by(&air, &SET, &start, &line, 400.0, 10, 90.0).is_none());
    }

    #[test]
    fn the_search_finds_a_minimum_and_repeats_itself() {
        let bowl = |x: &[f64]| x.iter().enumerate().map(|(i, v)| (i + 1) as f64 * (v - 0.3 * i as f64).powi(2)).sum::<f64>();
        let a = minimise(&[2.0; 8], 0.5, 6000, 1, bowl);
        assert!(bowl(&a) < 1e-4, "{a:?}");
        assert_eq!(a, minimise(&[2.0; 8], 0.5, 6000, 1, bowl));
    }
}
