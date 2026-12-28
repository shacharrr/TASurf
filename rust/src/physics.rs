//! Reference air-movement model (Source SDK 2013 gamemovement) for sanity checks
//! (tasurf/physics.py). This never drives the simulation; the game engine is the
//! ground truth. It re-predicts each recorded airborne tick from the previous one:
//!
//!   1. half gravity:      vz -= 0.5 * g * dt            (StartGravity)
//!   2. clamp each axis to sv_maxvelocity                (CheckVelocity)
//!   3. air acceleration:  wishspeed capped at 30 for the add-speed test (AirAccelerate)
//!   4. move:              pos += v * dt   (TryPlayerMove; collisions clip v)
//!   5. clamp, then the other half of gravity            (FinishGravity)
//!
//! Ticks where vz does not follow gravity exactly are "contact" ticks (a surface
//! clipped the velocity, a trigger fired, ...) and are not checked.


use crate::buttons::IN_DUCK;
use crate::py;
use crate::runcsv::RunCsv;

pub const AIR_SPEED_CAP: f64 = 30.0;

/// Python's min(a, b) and max(a, b): the first argument unless the second is strictly smaller/larger.
pub fn pmin(a: f64, b: f64) -> f64 {
    if b < a {
        b
    } else {
        a
    }
}

pub fn pmax(a: f64, b: f64) -> f64 {
    if b > a {
        b
    } else {
        a
    }
}

fn pmax_all(xs: &[f64]) -> f64 {
    xs[1..].iter().fold(xs[0], |m, &x| pmax(m, x))
}

#[derive(Clone, Copy, Debug)]
pub struct AirParams {
    pub dt: f64,
    pub gravity: f64, // sv_gravity * entity gravity scale
    pub airaccelerate: f64,
    pub maxspeed: f64, // min(sv_maxspeed, player m_flMaxspeed)
    pub maxvelocity: f64,
}

/// Wish direction (unit, horizontal) and wish speed, as CheckParameters + AirMove compute them.
pub fn wish(yaw_deg: f64, mut fmove: f64, mut smove: f64, maxspeed: f64) -> ((f64, f64), f64) {
    let spd2 = fmove * fmove + smove * smove;
    if spd2 > maxspeed * maxspeed && spd2 > 0.0 {
        let r = maxspeed / spd2.sqrt();
        fmove *= r;
        smove *= r;
    }
    let y = py::radians(yaw_deg);
    let (fx, fy) = (y.cos(), y.sin()); // forward with z zeroed and renormalised
    let (rx, ry) = (y.sin(), -y.cos()); // right vector for roll 0
    let (wx, wy) = (fx * fmove + rx * smove, fy * fmove + ry * smove);
    let wishspeed = py::hypot(wx, wy);
    if wishspeed == 0.0 {
        return ((0.0, 0.0), 0.0);
    }
    ((wx / wishspeed, wy / wishspeed), pmin(wishspeed, maxspeed))
}

pub fn air_accelerate(
    vx: f64,
    vy: f64,
    wishdir: (f64, f64),
    wishspeed: f64,
    airaccelerate: f64,
    dt: f64,
    surface_friction: f64,
) -> (f64, f64) {
    let wishspd = pmin(wishspeed, AIR_SPEED_CAP);
    let current = vx * wishdir.0 + vy * wishdir.1;
    let add = wishspd - current;
    if add <= 0.0 {
        return (vx, vy);
    }
    let accel = pmin(airaccelerate * wishspeed * dt * surface_friction, add);
    (vx + accel * wishdir.0, vy + accel * wishdir.1)
}

fn clamp(v: f64, limit: f64) -> f64 {
    pmax(-limit, pmin(limit, v))
}

pub type Vec3 = (f64, f64, f64);

/// Predict (pos, vel) after one collision-free air tick.
pub fn predict_air_tick(pos: Vec3, vel: Vec3, yaw: f64, fmove: f64, smove: f64, p: &AirParams, surface_friction: f64) -> (Vec3, Vec3) {
    let (mut vx, mut vy, mut vz) = vel;
    vz -= 0.5 * p.gravity * p.dt;
    vx = clamp(vx, p.maxvelocity);
    vy = clamp(vy, p.maxvelocity);
    vz = clamp(vz, p.maxvelocity);
    let (wishdir, wishspeed) = wish(yaw, fmove, smove, p.maxspeed);
    let (ax, ay) = air_accelerate(vx, vy, wishdir, wishspeed, p.airaccelerate, p.dt, surface_friction);
    vx = ax;
    vy = ay;
    let new_pos = (pos.0 + vx * p.dt, pos.1 + vy * p.dt, pos.2 + vz * p.dt);
    vx = clamp(vx, p.maxvelocity);
    vy = clamp(vy, p.maxvelocity);
    vz = clamp(vz, p.maxvelocity);
    vz -= 0.5 * p.gravity * p.dt;
    (new_pos, (vx, vy, vz))
}

// --------------------------------------------------------------------------
// checking a recorded run

#[derive(Clone, Debug)]
pub struct CheckReport {
    pub params: AirParams,
    pub air_ticks: i64,
    pub free_flight: i64,
    pub matched: i64,
    pub matched_friction_1: i64,
    pub matched_friction_quarter_only: i64,
    pub mismatches: Vec<String>, // genuine model disagreements
    pub teleports: Vec<String>,
    pub events: Vec<String>, // velocity changes no input could cause
    pub perpendicular: i64,
    pub perpendicular_max_err: f64,
    pub notes: Vec<String>,
    // per row: start, ground, skip (duck/base velocity), contact, free, teleport, event, mismatch
    pub kinds: Vec<&'static str>,
}

fn listed(items: &[String], limit: usize) -> Vec<String> {
    let mut out: Vec<String> = items.iter().take(limit).map(|m| format!("      {}", m)).collect();
    if items.len() > limit {
        out.push(format!("      ... {} more", items.len() - limit));
    }
    out
}

impl CheckReport {
    pub fn lines(&self) -> Vec<String> {
        let p = &self.params;
        let mut out = vec![format!(
            "model: dt={} gravity={} sv_airaccelerate={} maxspeed={} sv_maxvelocity={}",
            py::fixed(p.dt, 6),
            py::g(p.gravity),
            py::g(p.airaccelerate),
            py::g(p.maxspeed),
            py::g(p.maxvelocity)
        )];
        out.extend(self.notes.iter().map(|n| format!("note: {}", n)));
        out.push(format!("airborne ticks checked: {}", self.air_ticks));
        out.push(format!("  free flight (vz followed gravity exactly): {}", self.free_flight));
        out.push(format!(
            "    match reference model: {}{}",
            self.matched,
            if self.matched_friction_quarter_only != 0 {
                format!(" ({} only with surface friction 0.25)", self.matched_friction_quarter_only)
            } else {
                String::new()
            }
        ));
        out.push(format!("    do not match: {}", self.mismatches.len()));
        out.extend(listed(&self.mismatches, 10));
        out.push(format!("    teleported (velocity kept, position jumped): {}", self.teleports.len()));
        out.extend(listed(&self.teleports, 10));
        out.push(format!(
            "    map events (velocity changed by more than air acceleration allows; wall hit or trigger): {}",
            self.events.len()
        ));
        out.extend(listed(&self.events, 10));
        out.push(format!("  contact/other (surface clip, trigger, teleport): {}", self.air_ticks - self.free_flight));
        if self.perpendicular != 0 {
            out.push(format!(
                "perpendicular-strafe ticks: {}, max |new_speed - sqrt(speed^2 + 900)| = {}",
                self.perpendicular,
                py::fixed(self.perpendicular_max_err, 6)
            ));
        } else {
            out.push(
                "perpendicular-strafe ticks: none in this run (wish direction never perpendicular to velocity within 0.1%)"
                    .into(),
            );
        }
        out
    }
}

/// A missing header is a KeyError in Python; this is its str().
pub fn header_float(run: &RunCsv, key: &str) -> Result<f64, String> {
    let v = run.get(key).ok_or_else(|| {
        py::repr_str(&format!("run CSV header has no {}; was it written by the TASurf plugin?", py::repr_str(key)))
    })?;
    let first = v.split_whitespace().next().ok_or_else(|| "list index out of range".to_string())?;
    py::parse_float(first)
}

pub fn params_from_run(run: &RunCsv) -> Result<(AirParams, Vec<String>), String> {
    let mut notes = Vec::new();
    let interval = match run.get("tick_interval_bits") {
        Some(b) => py::bits_to_float(b)?,
        None => header_float(run, "tick_interval")?,
    };
    let lagged = if run.has("start.lagged_movement") { header_float(run, "start.lagged_movement")? } else { 1.0 };
    if lagged != 1.0 {
        notes.push(format!("lagged movement is {}; the model assumes it scales the frame time", py::g(lagged)));
    }
    let mut ent_g = if run.has("start.gravity") { header_float(run, "start.gravity")? } else { 1.0 };
    if ent_g == 0.0 {
        ent_g = 1.0;
    }
    let sv_maxspeed = header_float(run, "cvar.sv_maxspeed")?;
    let player_maxspeed = if run.has("player.maxspeed") { header_float(run, "player.maxspeed")? } else { sv_maxspeed };
    let maxspeed = if player_maxspeed != 0.0 { pmin(sv_maxspeed, player_maxspeed) } else { sv_maxspeed };
    Ok((
        AirParams {
            dt: interval * lagged,
            gravity: header_float(run, "cvar.sv_gravity")? * ent_g,
            airaccelerate: header_float(run, "cvar.sv_airaccelerate")?,
            maxspeed,
            maxvelocity: header_float(run, "cvar.sv_maxvelocity")?,
        },
        notes,
    ))
}

pub fn check_run(run: &RunCsv) -> Result<CheckReport, String> {
    let (params, notes) = params_from_run(run)?;
    let n = run.rows.len();
    let mut rep = CheckReport {
        params,
        air_ticks: 0,
        free_flight: 0,
        matched: 0,
        matched_friction_1: 0,
        matched_friction_quarter_only: 0,
        mismatches: Vec::new(),
        teleports: Vec::new(),
        events: Vec::new(),
        perpendicular: 0,
        perpendicular_max_err: 0.0,
        notes,
        kinds: if n > 0 { std::iter::once("start").chain(std::iter::repeat("ground").take(n - 1)).collect() } else { Vec::new() },
    };
    let (x, y, z) = (run.floats("x")?, run.floats("y")?, run.floats("z")?);
    let (vx, vy, vz) = (run.floats("vx")?, run.floats("vy")?, run.floats("vz")?);
    let (bvx, bvy, bvz) = (run.floats("base_vx")?, run.floats("base_vy")?, run.floats("base_vz")?);
    let (yaw, fwd, side) = (run.floats("yaw")?, run.floats("forwardmove")?, run.floats("sidemove")?);
    let (btn, ground, ducked) = (run.ints("buttons")?, run.ints("on_ground")?, run.ints("ducked")?);
    let ticks = run.ints("tick")?;
    let p = params;

    for i in 1..n {
        let j = i - 1;
        if ground[j] != 0 || ground[i] != 0 {
            continue;
        }
        let based = |k: usize| !(bvx[k] == 0.0 && bvy[k] == 0.0 && bvz[k] == 0.0);
        if ducked[j] != 0 || ducked[i] != 0 || btn[i] & IN_DUCK != 0 || based(i) || based(j) {
            rep.kinds[i] = "skip";
            continue;
        }
        rep.air_ticks += 1;
        rep.kinds[i] = "contact";
        let expected_vz = clamp(clamp(vz[j] - 0.5 * p.gravity * p.dt, p.maxvelocity) - 0.5 * p.gravity * p.dt, p.maxvelocity);
        if (vz[i] - expected_vz).abs() > 1e-3 + 1e-6 * vz[i].abs() {
            continue;
        }
        rep.free_flight += 1;

        let (pos, vel) = ((x[j], y[j], z[j]), (vx[j], vy[j], vz[j]));
        let mut results: [(bool, f64, f64); 2] = [(false, 0.0, 0.0); 2];
        for (slot, friction) in [1.0, 0.25].into_iter().enumerate() {
            let (ppos, pvel) = predict_air_tick(pos, vel, yaw[i], fwd[i], side[i], &p, friction);
            let verr = pmax_all(&[(pvel.0 - vx[i]).abs(), (pvel.1 - vy[i]).abs(), (pvel.2 - vz[i]).abs()]);
            let perr = pmax_all(&[(ppos.0 - x[i]).abs(), (ppos.1 - y[i]).abs(), (ppos.2 - z[i]).abs()]);
            let vtol = 1e-2 + 1e-5 * py::hypot(vx[i], vy[i]);
            let ptol = 1e-2 + 1e-5 * pmax_all(&[x[i].abs(), y[i].abs(), z[i].abs()]);
            results[slot] = (verr <= vtol && perr <= ptol, verr, perr);
        }
        rep.kinds[i] = "free";
        if results[0].0 {
            rep.matched += 1;
            rep.matched_friction_1 += 1;
        } else if results[1].0 {
            rep.matched += 1;
            rep.matched_friction_quarter_only += 1;
        } else {
            let (_, verr, perr) = results[0];
            let note = format!(
                "tick {}: velocity off by {}, position off by {} (speed {} -> {})",
                ticks[i],
                py::fixed(verr, 4),
                py::fixed(perr, 4),
                py::fixed(py::hypot(vx[j], vy[j]), 1),
                py::fixed(py::hypot(vx[i], vy[i]), 1)
            );
            if verr <= 1e-2 + 1e-5 * py::hypot(vx[i], vy[i]) && perr > p.maxvelocity * p.dt {
                rep.teleports.push(note); // moved further than any velocity allows, velocity untouched
                rep.kinds[i] = "teleport";
            } else if verr > AIR_SPEED_CAP {
                rep.events.push(note); // more than a full tick of air acceleration: not from the inputs
                rep.kinds[i] = "event";
            } else {
                rep.mismatches.push(note);
                rep.kinds[i] = "mismatch";
            }
            continue;
        }

        let (wishdir, wishspeed) = wish(yaw[i], fwd[i], side[i], p.maxspeed);
        let speed = py::hypot(vx[j], vy[j]);
        let full_add = p.airaccelerate * wishspeed * p.dt >= AIR_SPEED_CAP;
        if !(wishdir.0 == 0.0 && wishdir.1 == 0.0) && speed > 0.0 && full_add {
            let c = vx[j] * wishdir.0 + vy[j] * wishdir.1;
            if c.abs() <= 1e-3 * speed {
                rep.perpendicular += 1;
                let e = (py::hypot(vx[i], vy[i]) - (speed * speed + AIR_SPEED_CAP * AIR_SPEED_CAP).sqrt()).abs();
                rep.perpendicular_max_err = pmax(rep.perpendicular_max_err, e);
            }
        }
    }
    Ok(rep)
}

// --------------------------------------------------------------------------
// the best yaw, for the editor

pub fn speed_after_air_accel(vx: f64, vy: f64, yaw: f64, fmove: f64, smove: f64, p: &AirParams) -> f64 {
    let (wishdir, wishspeed) = wish(yaw, fmove, smove, p.maxspeed);
    let (nx, ny) = air_accelerate(vx, vy, wishdir, wishspeed, p.airaccelerate, p.dt, 1.0);
    py::hypot(nx, ny)
}

/// Python's tuple comparison a < b for (float, float, float).
fn tuple_lt(a: (f64, f64, f64), b: (f64, f64, f64)) -> bool {
    if a.0 != b.0 {
        return a.0 < b.0;
    }
    if a.1 != b.1 {
        return a.1 < b.1;
    }
    a.2 < b.2
}

/// Yaw that maximises horizontal speed after one tick of air acceleration, for the
/// given (pre-tick) velocity and held movement keys: c* = max(30 - A, 0) with
/// A = airaccelerate * wishspeed * dt. Of the two such yaws, the one nearest
/// current_yaw, unwrapped near it. Returns (yaw, speed with it, speed with
/// current_yaw), or None when no movement key is held.
pub fn best_yaw(vx: f64, vy: f64, fmove: f64, smove: f64, p: &AirParams, current_yaw: f64) -> Option<(f64, f64, f64)> {
    if fmove == 0.0 && smove == 0.0 {
        return None;
    }
    let speed = py::hypot(vx, vy);
    let (_, wishspeed) = wish(0.0, fmove, smove, p.maxspeed);
    let accel = p.airaccelerate * wishspeed * p.dt;
    let c_star = pmax(AIR_SPEED_CAP - accel, 0.0);
    let phi = if speed > 0.0 { py::degrees(pmin(1.0, c_star / speed).acos()) } else { 0.0 };
    let theta = py::degrees(vy.atan2(vx));
    let delta = py::degrees((-smove).atan2(fmove)); // wish direction relative to the view yaw
    let near = |a: f64| a + 360.0 * py::round_int((current_yaw - a) / 360.0);
    let candidates = [near(theta + phi - delta), near(theta - phi - delta)];
    let mut best: Option<(f64, f64, f64)> = None;
    for a in candidates {
        let item = (py::round(speed_after_air_accel(vx, vy, a, fmove, smove, p), 9), -(a - current_yaw).abs(), a);
        best = match best {
            Some(b) if !tuple_lt(b, item) => Some(b),
            _ => Some(item),
        };
    }
    let b = best?.2;
    Some((b, speed_after_air_accel(vx, vy, b, fmove, smove, p), speed_after_air_accel(vx, vy, current_yaw, fmove, smove, p)))
}
