//! A player and what a tick does to them: CGameMovement::FullWalkMove with CS:S's changes.

use crate::buttons::{DUCK, JUMP};
use crate::math::{add, cross, dot, length, scale, speed2d, Vec3};
use crate::world::{Effect, Hull, World, DIST_EPSILON};

pub const AIR_SPEED_CAP: f64 = 30.0;
/// CS_PLAYER_SPEED_DUCK_MODIFIER
pub const DUCK_SPEED: f64 = 0.34;
/// Above this upward speed you're never on the ground.
pub const NON_JUMP_VELOCITY: f64 = 140.0;
/// How steep a surface still counts as floor: its normal's z. Anything steeper is surfed.
pub const FLOOR: f64 = 0.7;
const MAX_CLIP_PLANES: usize = 5;
const STANDING: Hull = Hull { mins: [-16.0, -16.0, 0.0], maxs: [16.0, 16.0, 62.0] };
const DUCKED: Hull = Hull { mins: [-16.0, -16.0, 0.0], maxs: [16.0, 16.0, 45.0] };
/// How far ducking in the air lifts the origin.
const AIR_DUCK: f64 = (62.0 - 45.0) / 2.0;
const DUCK_MS: f64 = 400.0;
pub const UNDUCK_MS: f64 = 200.0;
/// The duck's timer stops here.
pub const DUCK_TIMER: f64 = 1000.0;
// Stamina: a jump costs 25 of 100, 19 a second come back. While any is missing, jumps are lower and the ground is slower.
const STAMINA_RECOVERY: f64 = 19.0;
pub const STAMINA_JUMP_MS: f64 = 25.0 / STAMINA_RECOVERY * 1000.0;

/// The map's movement settings (convars) and the player's own top speed.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub dt: f64,
    pub gravity: f64,
    pub airaccelerate: f64,
    pub accelerate: f64,
    pub friction: f64,
    pub stopspeed: f64,
    pub maxspeed: f64,
    pub maxvelocity: f64,
    pub stepsize: f64,
    pub bounce: f64,
    /// sv_enablebunnyhopping: 0 cuts a jump's speed to 1.1 x maxspeed
    pub bunnyhop: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Player {
    pub pos: Vec3,
    pub vel: Vec3,
    /// The push of the triggers being touched, on top of the velocity.
    pub base: Vec3,
    pub ground: bool,
    pub ducked: bool,
    /// Ducking or standing up on the ground, which takes time.
    pub ducking: bool,
    /// ms since duck was pressed or let go
    pub duck_timer: f64,
    /// ms until rested
    pub stamina: f64,
    pub friction: f64,
    /// Still in a push, so `base` stays.
    pub pushed: bool,
    pub teleported: bool,
    /// The buttons of the tick before.
    pub buttons: i32,
}

/// What a tick plays: view yaw, movement and buttons.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Command {
    pub yaw: f64,
    pub forward: f64,
    pub side: f64,
    pub buttons: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    None,
    Push,
    Teleport,
}

pub struct Outcome {
    pub event: Event,
    /// Speed lost against walls, ramps, their edges and ceilings. Landing on a floor isn't counted.
    pub lost: f64,
}

pub fn hull(ducked: bool) -> &'static Hull {
    if ducked {
        &DUCKED
    } else {
        &STANDING
    }
}

/// Wish direction (horizontal, unit) and speed, from the view yaw and the keys.
pub fn wish(yaw: f64, mut forward: f64, mut side: f64, maxspeed: f64) -> ([f64; 2], f64) {
    let size = (forward * forward + side * side).sqrt();
    if size > maxspeed {
        forward *= maxspeed / size;
        side *= maxspeed / size;
    }
    let (sin, cos) = yaw.to_radians().sin_cos();
    let (x, y) = (cos * forward + sin * side, sin * forward - cos * side);
    let speed = (x * x + y * y).sqrt();
    if speed == 0.0 {
        return ([0.0; 2], 0.0);
    }
    ([x / speed, y / speed], speed.min(maxspeed))
}

/// Speed added along `dir` until the velocity along it reaches `target`, at most `most`.
pub fn accelerate(vel: &mut Vec3, dir: [f64; 2], target: f64, most: f64) {
    let missing = target - (vel[0] * dir[0] + vel[1] * dir[1]);
    if missing > 0.0 {
        let gain = most.min(missing);
        vel[0] += gain * dir[0];
        vel[1] += gain * dir[1];
    }
}

/// Along the surface, and DIST_EPSILON u/s away from it.
fn clip_velocity(v: Vec3, normal: Vec3, overbounce: f64) -> Vec3 {
    add(v, normal, (-dot(v, normal) * overbounce).max(0.0) + DIST_EPSILON)
}

fn stamina_ratio(ms: f64) -> f64 {
    (100.0 - ms / 1000.0 * STAMINA_RECOVERY) / 100.0
}

impl Player {
    /// Standing, rested, with nothing under way.
    pub fn at(pos: Vec3, vel: Vec3, ground: bool) -> Player {
        Player {
            pos,
            vel,
            ground,
            base: [0.0; 3],
            ducked: false,
            ducking: false,
            duck_timer: DUCK_TIMER,
            stamina: 0.0,
            friction: 1.0,
            pushed: false,
            teleported: false,
            buttons: 0,
        }
    }

    pub fn hull(&self) -> &'static Hull {
        hull(self.ducked)
    }

    /// Whether a tick with these buttons jumps.
    pub fn jumps(&self, buttons: i32) -> bool {
        self.ground && buttons & JUMP != 0 && self.buttons & JUMP == 0
    }

    /// One tick, then the triggers it ends in.
    pub fn tick(&mut self, world: &World, set: &Settings, cmd: &Command) -> Outcome {
        let half_gravity = set.gravity * 0.5 * set.dt;
        if !self.pushed {
            self.vel = add(self.vel, self.base, 1.0 + 0.5 * set.dt); // a push left behind becomes speed
            self.base = [0.0; 3];
        }
        self.stamina = (self.stamina - 1000.0 * set.dt).max(0.0);
        if self.teleported {
            self.find_ground(world); // the game looks again before a tick only after a teleport
        } else if self.vel[2] > 250.0 {
            self.ground = false;
        }
        self.teleported = false;
        self.duck_timer = (self.duck_timer + 1000.0 * set.dt).min(DUCK_TIMER);
        let slowed = self.duck(world, cmd.buttons);

        self.vel[2] += self.base[2] * set.dt - half_gravity;
        self.base[2] = 0.0;
        self.clamp(set);
        if self.jumps(cmd.buttons) {
            self.jump(set, half_gravity);
        }
        let (dir, mut speed) = wish(cmd.yaw, cmd.forward, cmd.side, set.maxspeed);
        if slowed {
            speed *= DUCK_SPEED;
        }
        let lost = if self.ground {
            self.vel[2] = 0.0;
            self.apply_friction(set);
            self.clamp(set);
            self.walk(world, set, dir, speed)
        } else {
            self.fly(world, set, dir, speed)
        };
        self.find_ground(world);
        self.clamp(set);
        self.vel[2] -= half_gravity;
        self.clamp(set);
        if self.ground {
            self.vel[2] = 0.0;
        }
        self.buttons = cmd.buttons;
        Outcome { event: self.touch_triggers(world), lost }
    }

    fn clamp(&mut self, set: &Settings) {
        self.vel = self.vel.map(|v| v.clamp(-set.maxvelocity, set.maxvelocity));
    }

    /// CategorizePosition: on the ground, or in the air. One quarter of the box on a floor is enough to stand.
    fn find_ground(&mut self, world: &World) {
        self.friction = 1.0;
        if self.vel[2] > NON_JUMP_VELOCITY {
            self.ground = false;
            return;
        }
        let whole = *self.hull();
        let below = add(self.pos, [0.0, 0.0, -2.0], 1.0);
        let stands = |hull: &Hull| world.trace(self.pos, below, hull).normal.is_some_and(|n| n[2] >= FLOOR);
        self.ground = stands(&whole)
            || [[-16.0, -16.0], [0.0, 0.0], [-16.0, 0.0], [0.0, -16.0]]
                .iter()
                .any(|&[x, y]| stands(&Hull { mins: [x, y, whole.mins[2]], maxs: [x + 16.0, y + 16.0, whole.maxs[2]] }));
        if self.ground {
            self.vel[2] = 0.0;
        } else if self.vel[2] > 0.0 {
            self.friction = 0.25;
        }
    }

    /// CCSGameMovement::Duck. In the air you duck and stand at once, the feet coming up and going back down. On the
    /// ground it takes time. Returns whether the keys move you at DUCK_SPEED.
    fn duck(&mut self, world: &World, buttons: i32) -> bool {
        let (want, had) = (buttons & DUCK != 0, self.buttons & DUCK != 0);
        let slowed = want || self.ducking || self.ducked;
        if want {
            if !had && !self.ducked {
                self.ducking = true;
                self.duck_timer = 0.0;
            }
            if self.ducking && (self.duck_timer > DUCK_MS || !self.ground || self.ducked) {
                if !self.ducked && !self.ground {
                    self.pos[2] += AIR_DUCK;
                }
                self.ducked = true;
                self.ducking = false;
                self.find_ground(world);
            }
        } else if self.ducking || self.ducked {
            if had && self.ducked {
                self.ducking = true;
                self.duck_timer = 0.0;
            }
            let feet = add(self.pos, [0.0, 0.0, if self.ground { 0.0 } else { -AIR_DUCK }], 1.0);
            let room = world.trace(self.pos, feet, &STANDING);
            if room.startsolid || room.fraction != 1.0 {
                self.duck_timer = 0.0;
            } else if self.duck_timer > UNDUCK_MS || !self.ground {
                self.pos = feet;
                self.ducked = false;
                self.ducking = false;
                self.duck_timer = DUCK_TIMER;
                self.find_ground(world);
            }
        }
        slowed
    }

    fn jump(&mut self, set: &Settings, half_gravity: f64) {
        if set.bunnyhop == 0.0 {
            // as runs show it: the horizontal velocity is scaled so the 3D speed is the limit; the vertical isn't scaled
            let (limit, speed) = (1.1f32 as f64 * set.maxspeed, length(self.vel));
            if limit > 0.0 && speed > limit {
                self.vel[0] *= limit / speed;
                self.vel[1] *= limit / speed;
            }
        }
        let up = (2.0f64 * 800.0 * 57.0).sqrt(); // a jump reaches 57 units at 800 gravity
        self.ground = false;
        self.vel[2] = if self.ducked || self.ducking { up } else { self.vel[2] + up };
        if self.stamina > 0.0 {
            self.vel[2] *= stamina_ratio(self.stamina);
        }
        self.stamina = STAMINA_JUMP_MS;
        self.vel[2] -= half_gravity;
        self.clamp(set);
    }

    fn apply_friction(&mut self, set: &Settings) {
        let speed = length(self.vel);
        if speed >= 0.1 {
            let drop = speed.max(set.stopspeed) * set.friction * self.friction * set.dt;
            self.vel = scale(self.vel, (speed - drop).max(0.0) / speed);
        }
    }

    fn fly(&mut self, world: &World, set: &Settings, dir: [f64; 2], speed: f64) -> f64 {
        accelerate(&mut self.vel, dir, speed.min(AIR_SPEED_CAP), set.airaccelerate * speed * set.dt * self.friction);
        self.vel = add(self.vel, self.base, 1.0);
        let lost = self.slide(world, set);
        self.vel = add(self.vel, self.base, -1.0);
        lost
    }

    fn walk(&mut self, world: &World, set: &Settings, dir: [f64; 2], speed: f64) -> f64 {
        if self.stamina > 0.0 {
            let k = stamina_ratio(self.stamina).powf(set.dt * 70.0); // tired, the ground slows you, as Goldsrc did at 70 fps
            self.vel[0] *= k;
            self.vel[1] *= k;
        }
        accelerate(&mut self.vel, dir, speed, set.accelerate * set.dt * speed * self.friction);
        self.vel = add(self.vel, self.base, 1.0);
        if length(self.vel) < 1.0 {
            self.vel = scale(self.base, -1.0);
            return 0.0;
        }
        let mut lost = 0.0;
        let ahead =
            world.trace(self.pos, [self.pos[0] + self.vel[0] * set.dt, self.pos[1] + self.vel[1] * set.dt, self.pos[2]], self.hull());
        if ahead.fraction == 1.0 {
            self.pos = ahead.end;
        } else {
            lost = self.step(world, set);
        }
        self.vel = add(self.vel, self.base, -1.0);
        self.stay_on_ground(world, set);
        lost
    }

    /// StepMove: the plain slide, or up a step, slide and back down, whichever goes further.
    fn step(&mut self, world: &World, set: &Settings) -> f64 {
        let before = *self;
        let lost_plain = self.slide(world, set);
        let plain = *self;
        *self = before;
        let rise = [0.0, 0.0, set.stepsize + DIST_EPSILON];
        let up = world.trace(self.pos, add(self.pos, rise, 1.0), self.hull());
        if !up.startsolid && !up.allsolid {
            self.pos = up.end;
        }
        let lost_stepped = self.slide(world, set);
        let down = world.trace(self.pos, add(self.pos, rise, -1.0), self.hull());
        if !down.normal.is_some_and(|n| n[2] >= FLOOR) {
            *self = plain;
            return lost_plain;
        }
        if !down.startsolid && !down.allsolid {
            self.pos = down.end;
        }
        let gone = |p: &Player| speed2d(add(p.pos, before.pos, -1.0));
        if gone(&plain) > gone(self) {
            *self = plain;
            return lost_plain;
        }
        self.vel[2] = plain.vel[2];
        lost_stepped
    }

    /// Down a step or a slope with the ground.
    fn stay_on_ground(&mut self, world: &World, set: &Settings) {
        let up = world.trace(self.pos, add(self.pos, [0.0, 0.0, 2.0], 1.0), self.hull());
        let down = world.trace(up.end, add(self.pos, [0.0, 0.0, -set.stepsize], 1.0), self.hull());
        if down.fraction > 0.0
            && !down.startsolid
            && down.normal.is_some_and(|n| n[2] >= FLOOR)
            && (self.pos[2] - down.end[2]).abs() > 0.5 * DIST_EPSILON
        {
            self.pos = down.end;
        }
    }

    /// TryPlayerMove, as in CS:S since its December 2026 update: the tick's move, sliding along whatever the box hits, up
    /// to four times. Returns the speed lost.
    fn slide(&mut self, world: &World, set: &Settings) -> f64 {
        let primal = self.vel;
        let mut original = self.vel; // the velocity when it last moved freely
        let mut planes: Vec<Vec3> = Vec::new();
        let (mut time, mut moved, mut hit_wall) = (set.dt, 0.0, false);
        let full_speed = length(primal).max(1.0);
        for _ in 0..4 {
            if self.vel == [0.0; 3] {
                break;
            }
            let mut end = add(self.pos, self.vel, time);
            if let [plane] = planes[..] {
                end = add(end, plane, DIST_EPSILON); // off the surface it slides along
            }
            let mut tr = world.trace(self.pos, end, self.hull());
            let reach = length(self.vel) * time;
            if moved == 0.0 && tr.fraction < 1.0 && reach >= DIST_EPSILON && tr.fraction * reach < DIST_EPSILON {
                tr.fraction = 0.0; // touching already: collect the surface, don't move
            }
            moved += tr.fraction;
            // stuck, or it would end stuck in something
            if tr.allsolid
                || (tr.fraction == 1.0 && {
                    let there = world.trace(tr.end, tr.end, self.hull());
                    there.startsolid || there.fraction != 1.0
                })
            {
                self.vel = [0.0; 3];
                hit_wall = true;
                break;
            }
            if tr.fraction * full_speed > DIST_EPSILON {
                self.pos = tr.end;
                original = self.vel;
                planes.clear();
            }
            let Some(normal) = tr.normal else { break };
            time -= time * tr.fraction;
            if planes.len() >= MAX_CLIP_PLANES {
                self.vel = [0.0; 3];
                hit_wall = true;
                break;
            }
            hit_wall |= normal[2] < FLOOR;
            if !self.ground && self.vel[2] < 0.0 && normal[2] >= FLOOR && speed2d(self.vel) < 1.0 {
                self.vel = [0.0; 3]; // lands standing
                break;
            }
            planes.push(normal);
            if planes.len() == 1 && !self.ground {
                let overbounce = if normal[2] > FLOOR { 1.0 } else { 1.0 + set.bounce * (1.0 - self.friction) };
                self.vel = clip_velocity(original, normal, overbounce);
                original = self.vel;
                continue;
            }
            // along the first plane that doesn't lead into another; in a crease of two, along the crease
            let along = (0..planes.len()).map(|i| (i, clip_velocity(original, planes[i], 1.0)));
            let free = along.clone().find(|&(i, v)| planes.iter().enumerate().all(|(j, &p)| j == i || dot(v, p) >= 0.0));
            if let Some((_, v)) = free {
                self.vel = v;
            } else if planes.len() == 2 {
                let crease = cross(planes[0], planes[1]);
                let size = length(crease);
                let crease = if size > 0.0 { scale(crease, 1.0 / size) } else { crease };
                let last = clip_velocity(original, planes[1], 1.0);
                self.vel = scale(crease, dot(crease, last));
            } else {
                self.vel = [0.0; 3];
                break;
            }
            if dot(self.vel, primal) <= 0.0 {
                self.vel = [0.0; 3];
                break;
            }
        }
        if moved == 0.0 && !planes.is_empty() {
            self.vel = [0.0; 3];
            hit_wall = true;
        }
        if hit_wall {
            (length(primal) - length(self.vel)).max(0.0)
        } else {
            0.0
        }
    }

    pub fn in_push(&self, world: &World) -> bool {
        world.triggers.iter().any(|t| matches!(t.effect, Effect::Push { once: false, .. }) && world.touches(t, self.pos, self.hull()))
    }

    fn touch_triggers(&mut self, world: &World) -> Event {
        let hull = self.hull();
        let mut push: Option<Vec3> = None;
        for t in &world.triggers {
            if !world.touches(t, self.pos, hull) {
                continue;
            }
            match t.effect {
                Effect::Teleport { to, landmark } => {
                    self.pos = landmark.map_or(to, |mark| add(add(self.pos, mark, -1.0), to, 1.0));
                    self.ground = false;
                    self.base = [0.0; 3];
                    self.pushed = false;
                    self.teleported = true;
                    return Event::Teleport;
                }
                Effect::Push { vel, once: true } => self.vel = add(self.vel, vel, 1.0),
                Effect::Push { vel, once: false } => {
                    push = Some(add(push.unwrap_or([0.0; 3]), vel, 1.0));
                    if vel[2] > 0.0 && self.ground {
                        self.ground = false;
                        self.pos[2] += 1.0;
                    }
                }
            }
        }
        self.pushed = push.is_some();
        match push {
            Some(base) => {
                self.base = base;
                Event::Push
            }
            None => Event::None,
        }
    }
}
