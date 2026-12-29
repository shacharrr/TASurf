//! The map: the brushes a player collides with, the triggers that move them, and the box trace.

use crate::math::{scale, Vec3};
use std::collections::HashMap;

pub const DIST_EPSILON: f64 = 0.03125;
/// MASK_PLAYERSOLID: solid, window, grate, moveable, playerclip, monster
const PLAYER_SOLID: u32 = 0x1 | 0x2 | 0x8 | 0x4000 | 0x10000 | 0x2000000;
const NOT_SOLID: [&str; 17] = [
    "func_illusionary",
    "func_areaportal",
    "func_areaportalwindow",
    "func_occluder",
    "func_dustmotes",
    "func_dustcloud",
    "func_smokevolume",
    "func_precipitation",
    "func_clip_vphysics",
    "func_ladder",
    "func_vehicleclip",
    "func_lod",
    "func_buyzone",
    "func_bomb_target",
    "func_hostage_rescue",
    "func_vip_safetyzone",
    "func_escapezone",
];

/// A box about the player's origin.
#[derive(Clone, Copy, Debug)]
pub struct Hull {
    pub mins: Vec3,
    pub maxs: Vec3,
}

pub struct Brush {
    planes: std::ops::Range<usize>,
    lo: Vec3,
    hi: Vec3,
    first_cell: [usize; 2],
}

pub enum Effect {
    /// To `to`, or as far from it as the player is from `landmark`. Speed is kept.
    Teleport { to: Vec3, landmark: Option<Vec3> },
    /// `vel` added once, or pushing for as long as the player touches it.
    Push { vel: Vec3, once: bool },
}

pub struct Trigger {
    brush: Brush,
    pub effect: Effect,
}

struct Plane {
    normal: Vec3,
    dist: f64,
}

pub struct Trace {
    /// How far along the move it got, 0 to 1.
    pub fraction: f64,
    pub end: Vec3,
    /// The plane it stopped against.
    pub normal: Option<Vec3>,
    pub startsolid: bool,
    pub allsolid: bool,
}

/// The brushes by square columns, so a move only looks at those near it. A map is at most 32768 units across.
const CELL: f64 = 256.0;
const CELLS: usize = 128;

pub struct World {
    planes: Vec<Plane>,
    solids: Vec<Brush>,
    pub triggers: Vec<Trigger>,
    /// `cells[y * CELLS + x]`: indexes into `solids`
    cells: Vec<Vec<u32>>,
}

fn cell(v: f64) -> usize {
    ((v / CELL).floor() + (CELLS / 2) as f64).clamp(0.0, (CELLS - 1) as f64) as usize
}

type Entity = HashMap<String, String>;

impl World {
    /// Nothing but air.
    pub fn empty() -> World {
        World { planes: Vec::new(), solids: Vec::new(), triggers: Vec::new(), cells: vec![Vec::new(); CELLS * CELLS] }
    }

    /// From the collision data `/api/mapclip` serves (format at the top of `rust/src/bspmap.rs`).
    pub fn parse(data: &[u8]) -> Result<World, String> {
        const BAD: &str = "not the map's collision data";
        let word = |at: usize| data.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
        let need = |at: usize| word(at).ok_or(BAD);
        if data.get(..4) != Some(b"TACL") {
            return Err(BAD.into());
        }
        let (brushes, sides, text) = (need(8)? as usize, need(12)? as usize, need(16)? as usize);
        let plane_at = 20 + brushes * 16;
        let text_at = plane_at + sides * 16;
        let text: String = data.get(text_at..text_at + text).ok_or(BAD)?.iter().map(|&b| b as char).collect();
        let ents = entities(&text);
        let mut by_model: HashMap<u32, &Entity> = HashMap::new();
        let mut named: HashMap<&str, &Entity> = HashMap::new();
        for e in &ents {
            if let Some(model) = e.get("model").and_then(|m| m.strip_prefix('*')).and_then(|m| m.parse().ok()) {
                by_model.insert(model, e);
            }
            if let Some(name) = e.get("targetname").filter(|n| !n.is_empty()) {
                named.entry(name).or_insert(e);
            }
        }

        let mut world = World::empty();
        for b in 0..brushes {
            let at = 20 + b * 16;
            let (first, count, contents, model) = (need(at)? as usize, need(at + 4)? as usize, need(at + 8)?, need(at + 12)?);
            let entity = if model == 0 { None } else { by_model.get(&model).copied() };
            if model != 0 && entity.is_none() {
                continue;
            }
            let class = entity.map_or("", |e| get(e, "classname"));
            let effect = if class == "trigger_teleport" || class == "trigger_push" {
                match effect_of(entity.unwrap(), &named) {
                    Some(effect) => Some(effect),
                    None => continue,
                }
            } else if contents & PLAYER_SOLID == 0 || entity.is_some_and(|e| !is_solid(e)) {
                continue;
            } else {
                None
            };
            let origin = entity.map_or([0.0; 3], |e| vector(e, "origin")); // a brush entity's brushes are relative to it
            let from = world.planes.len();
            let (mut lo, mut hi) = ([f64::NEG_INFINITY; 3], [f64::INFINITY; 3]);
            for side in first..first + count {
                let v = |i: usize| need(plane_at + side * 16 + i * 4).map(|w| f32::from_bits(w) as f64);
                let normal = [v(0)?, v(1)?, v(2)?];
                let dist = v(3)? + normal[0] * origin[0] + normal[1] * origin[1] + normal[2] * origin[2];
                for a in 0..3 {
                    // its box, from its axial sides (the compiler gives every brush all six)
                    if normal[a] == 1.0 {
                        hi[a] = hi[a].min(dist);
                    } else if normal[a] == -1.0 {
                        lo[a] = lo[a].max(-dist);
                    }
                }
                world.planes.push(Plane { normal, dist });
            }
            let brush = Brush { planes: from..world.planes.len(), lo, hi, first_cell: [cell(lo[0]), cell(lo[1])] };
            match effect {
                Some(effect) => world.triggers.push(Trigger { brush, effect }),
                None => world.add_solid(brush),
            }
        }
        Ok(world)
    }

    fn add_solid(&mut self, brush: Brush) {
        let index = self.solids.len() as u32;
        for y in cell(brush.lo[1])..=cell(brush.hi[1]) {
            for x in cell(brush.lo[0])..=cell(brush.hi[0]) {
                self.cells[y * CELLS + x].push(index);
            }
        }
        self.solids.push(brush);
    }

    /// The box moved from `start` to `end` through the solid brushes, as the game's box trace does it.
    pub fn trace(&self, start: Vec3, end: Vec3, hull: &Hull) -> Trace {
        let mut tr = Trace { fraction: 1.0, end, normal: None, startsolid: false, allsolid: false };
        let (mut lo, mut hi) = ([0.0; 3], [0.0; 3]);
        for a in 0..3 {
            lo[a] = start[a].min(end[a]) + hull.mins[a] - 1.0;
            hi[a] = start[a].max(end[a]) + hull.maxs[a] + 1.0;
        }
        let (x0, y0) = (cell(lo[0]), cell(lo[1]));
        'cells: for y in y0..=cell(hi[1]) {
            for x in x0..=cell(hi[0]) {
                for &i in &self.cells[y * CELLS + x] {
                    let b = &self.solids[i as usize];
                    if b.first_cell[0].max(x0) != x || b.first_cell[1].max(y0) != y {
                        continue; // done in the first of the cells it shares with this move
                    }
                    if (0..3).any(|a| b.lo[a] > hi[a] || b.hi[a] < lo[a]) {
                        continue;
                    }
                    self.clip_to_brush(b, start, end, hull, &mut tr);
                    if tr.allsolid {
                        break 'cells;
                    }
                }
            }
        }
        if tr.fraction != 1.0 {
            for a in 0..3 {
                tr.end[a] = start[a] + tr.fraction * (end[a] - start[a]);
            }
        }
        tr
    }

    /// CM_ClipBoxToBrush: each side moved out by the box.
    fn clip_to_brush(&self, brush: &Brush, start: Vec3, end: Vec3, hull: &Hull, tr: &mut Trace) {
        let (mut enter, mut leave, mut hit) = (-1.0, 1.0, None);
        let (mut gets_out, mut starts_out) = (false, false);
        for plane in &self.planes[brush.planes.clone()] {
            let (d1, d2) = (distance(plane, start, hull), distance(plane, end, hull));
            gets_out |= d2 > 0.0;
            starts_out |= d1 > 0.0;
            if d1 > 0.0 && d2 > 0.0 {
                return; // in front of this side all the way: misses the brush
            }
            if d1 <= 0.0 && d2 <= 0.0 {
                continue; // behind it all the way
            }
            if d1 > d2 {
                let f = ((d1 - DIST_EPSILON) / (d1 - d2)).max(0.0);
                if f > enter {
                    enter = f;
                    hit = Some(plane.normal);
                }
            } else {
                leave = f64::min(leave, (d1 + DIST_EPSILON) / (d1 - d2));
            }
        }
        if !starts_out {
            tr.startsolid = true;
            if !gets_out {
                tr.allsolid = true;
                tr.fraction = 0.0;
            }
            return;
        }
        if enter < leave && enter > -1.0 && enter < tr.fraction {
            tr.fraction = enter;
            tr.normal = hit;
        }
    }

    pub fn touches(&self, trigger: &Trigger, pos: Vec3, hull: &Hull) -> bool {
        let b = &trigger.brush;
        (0..3).all(|a| b.lo[a] <= pos[a] + hull.maxs[a] && b.hi[a] >= pos[a] + hull.mins[a])
            && self.planes[b.planes.clone()].iter().all(|p| distance(p, pos, hull) <= 0.0)
    }
}

/// How far the box at `pos` is in front of the plane.
fn distance(plane: &Plane, pos: Vec3, hull: &Hull) -> f64 {
    let n = plane.normal;
    let corner = |a: usize| if n[a] < 0.0 { hull.maxs[a] } else { hull.mins[a] };
    pos[0] * n[0] + pos[1] * n[1] + pos[2] * n[2] - (plane.dist - (corner(0) * n[0] + corner(1) * n[1] + corner(2) * n[2]))
}

fn entities(text: &str) -> Vec<Entity> {
    let (mut out, mut entity, mut key): (Vec<Entity>, Option<Entity>, Option<&str>) = (Vec::new(), None, None);
    let mut rest = text;
    while let Some(at) = rest.find(['"', '{', '}']) {
        let mark = rest.as_bytes()[at];
        rest = &rest[at + 1..];
        match mark {
            b'{' => (entity, key) = (Some(Entity::new()), None),
            b'}' => {
                out.extend(entity.take());
                key = None;
            }
            _ => {
                let Some(close) = rest.find('"') else { break };
                let word = &rest[..close];
                rest = &rest[close + 1..];
                if let Some(e) = &mut entity {
                    match key.take() {
                        None => key = Some(word),
                        Some(k) => drop(e.insert(k.to_string(), word.to_string())),
                    }
                }
            }
        }
    }
    out
}

fn get<'a>(e: &'a Entity, key: &str) -> &'a str {
    e.get(key).map_or("", |v| v.as_str())
}

fn number(e: &Entity, key: &str) -> f64 {
    get(e, key).trim().parse().ok().filter(|v: &f64| v.is_finite()).unwrap_or(0.0)
}

fn vector(e: &Entity, key: &str) -> Vec3 {
    let v: Vec<f64> = get(e, key).split_whitespace().filter_map(|p| p.parse().ok()).filter(|v: &f64| v.is_finite()).collect();
    v.try_into().unwrap_or([0.0; 3])
}

/// Whether a brush entity (not a trigger that moves players) blocks players when the map starts.
fn is_solid(e: &Entity) -> bool {
    let class = get(e, "classname");
    if class.starts_with("trigger_") || NOT_SOLID.contains(&class) {
        return false;
    }
    if class == "func_brush" && (get(e, "Solidity") == "1" || (get(e, "Solidity") != "2" && get(e, "StartDisabled") == "1")) {
        return false; // never solid, or off
    }
    if class == "func_wall_toggle" && number(e, "spawnflags") as i64 & 1 != 0 {
        return false; // starts hidden
    }
    class.starts_with("func_") || class.starts_with("momentary_")
}

/// What a teleport or push trigger does to players; None: nothing, or nothing we can tell.
fn effect_of(e: &Entity, named: &HashMap<&str, &Entity>) -> Option<Effect> {
    let flags = number(e, "spawnflags") as i64;
    if get(e, "StartDisabled") == "1" || flags & 1 == 0 {
        return None; // off, or not for players
    }
    if get(e, "classname") == "trigger_teleport" {
        let to = vector(named.get(get(e, "target"))?, "origin");
        return Some(Effect::Teleport { to, landmark: named.get(get(e, "landmark")).map(|m| vector(m, "origin")) });
    }
    let [pitch, yaw, _] = vector(e, "pushdir").map(f64::to_radians); // pushdir is angles
    let dir = [pitch.cos() * yaw.cos(), pitch.cos() * yaw.sin(), -pitch.sin()];
    Some(Effect::Push { vel: scale(dir, number(e, "speed")), once: flags & 128 != 0 })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Collision data with these brushes: each its sides, and the entity it belongs to (None: the world).
    pub fn tacl(brushes: &[(&[[f32; 4]], Option<&str>)], point_entities: &str) -> Vec<u8> {
        let (mut table, mut planes, mut text) = (Vec::new(), Vec::new(), point_entities.to_string());
        for (i, (sides, entity)) in brushes.iter().enumerate() {
            let model = if entity.is_some() { i as u32 + 1 } else { 0 };
            for w in [planes.len() as u32, sides.len() as u32, 1, model] {
                table.extend(w.to_le_bytes());
            }
            planes.extend_from_slice(sides);
            if let Some(e) = entity {
                text += &format!("{{ \"model\" \"*{model}\" {e} }}");
            }
        }
        let mut out = b"TACL".to_vec();
        for w in [1, brushes.len() as u32, planes.len() as u32, text.len() as u32] {
            out.extend(w.to_le_bytes());
        }
        out.extend(table);
        out.extend(planes.iter().flatten().flat_map(|v| v.to_le_bytes()));
        out.extend(text.bytes());
        out
    }

    pub fn cuboid(lo: [f32; 3], hi: [f32; 3]) -> Vec<[f32; 4]> {
        vec![
            [1.0, 0.0, 0.0, hi[0]],
            [-1.0, 0.0, 0.0, -lo[0]],
            [0.0, 1.0, 0.0, hi[1]],
            [0.0, -1.0, 0.0, -lo[1]],
            [0.0, 0.0, 1.0, hi[2]],
            [0.0, 0.0, -1.0, -lo[2]],
        ]
    }

    const BOX: Hull = Hull { mins: [-16.0, -16.0, 0.0], maxs: [16.0, 16.0, 62.0] };

    #[test]
    fn a_box_stops_a_32nd_short_of_a_floor() {
        let w = World::parse(&tacl(&[(&cuboid([-500.0, -500.0, -10.0], [500.0, 500.0, 0.0]), None)], "")).unwrap();
        let tr = w.trace([0.0, 0.0, 100.0], [0.0, 0.0, -100.0], &BOX);
        assert_eq!(tr.normal, Some([0.0, 0.0, 1.0]));
        assert!((tr.end[2] - DIST_EPSILON).abs() < 1e-9, "{:?}", tr.end);
        assert!(w.trace([0.0, 0.0, -5.0], [0.0, 0.0, -6.0], &BOX).startsolid);
        assert_eq!(w.trace([600.0, 0.0, 100.0], [600.0, 0.0, -100.0], &BOX).fraction, 1.0);
    }

    #[test]
    fn entities_decide_what_a_brush_does() {
        let c = cuboid([-10.0, -10.0, -10.0], [10.0, 10.0, 10.0]);
        let parse = |e: &str| World::parse(&tacl(&[(&c, Some(e))], "{ \"targetname\" \"there\" \"origin\" \"1 2 3\" }")).unwrap();
        assert_eq!(parse("\"classname\" \"func_wall\" \"origin\" \"100 0 0\"").solids[0].lo, [90.0, -10.0, -10.0]);
        assert_eq!(parse("\"classname\" \"func_brush\" \"Solidity\" \"1\"").solids.len(), 0);
        assert_eq!(parse("\"classname\" \"trigger_multiple\"").solids.len(), 0);
        let w = parse("\"classname\" \"trigger_teleport\" \"spawnflags\" \"1\" \"target\" \"there\"");
        assert!(matches!(w.triggers[0].effect, Effect::Teleport { to: [1.0, 2.0, 3.0], landmark: None }));
        let w = parse("\"classname\" \"trigger_push\" \"spawnflags\" \"1\" \"pushdir\" \"-90 0 0\" \"speed\" \"800\"");
        assert!(matches!(w.triggers[0].effect, Effect::Push { vel, once: false } if (vel[2] - 800.0).abs() < 1e-9));
        assert_eq!(parse("\"classname\" \"trigger_push\" \"speed\" \"800\"").triggers.len(), 0, "not for players");
    }

    #[test]
    fn damaged_data_is_an_error() {
        let good = tacl(&[(&cuboid([0.0; 3], [1.0; 3]), None)], "");
        assert!(World::parse(&good).is_ok());
        assert!(World::parse(&good[..good.len() - 8]).is_err());
        assert!(World::parse(b"nope").is_err());
    }
}
