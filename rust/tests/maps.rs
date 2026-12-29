//! The 3D view's data: a map's mesh, textures, brushes, triggers and props, and the game's files they need. The maps
//! here are made of a few lumps each.

mod common;

use std::collections::BTreeSet;

use common::*;
use serde_json::{json, Value};
use tasurf::bspmap::{read_clip, read_map, read_props, read_triggers};
use tasurf::gamefiles::GameFiles;

/// Little-endian bytes, as a map's structs lay them out.
#[derive(Clone, Default)]
struct Bytes(Vec<u8>);

impl Bytes {
    fn f32s(mut self, v: &[f64]) -> Bytes {
        v.iter().for_each(|x| self.0.extend((*x as f32).to_le_bytes()));
        self
    }
    fn i32s(mut self, v: &[i32]) -> Bytes {
        v.iter().for_each(|x| self.0.extend(x.to_le_bytes()));
        self
    }
    fn i16s(mut self, v: &[i16]) -> Bytes {
        v.iter().for_each(|x| self.0.extend(x.to_le_bytes()));
        self
    }
    fn raw(mut self, v: &[u8]) -> Bytes {
        self.0.extend(v);
        self
    }
}

fn b() -> Bytes {
    Bytes::default()
}

type Lumps = Vec<(usize, i32, Vec<u8>)>; // index, version, data

/// A map file: the header (version 20) and the lumps, one after another.
fn bsp(lumps: &Lumps) -> Vec<u8> {
    let mut head = b().raw(b"VBSP").i32s(&[20]).0;
    head.resize(1036, 0);
    let mut body: Vec<u8> = Vec::new();
    for (index, version, data) in lumps {
        let entry = b().i32s(&[1036 + body.len() as i32, data.len() as i32, *version]).0;
        head[8 + 16 * index..][..12].copy_from_slice(&entry);
        body.extend(data);
        body.resize(body.len().next_multiple_of(4), 0);
    }
    [head, body].concat()
}

fn set(lumps: &mut Lumps, index: usize, data: Vec<u8>) {
    lumps.retain(|(i, _, _)| *i != index);
    lumps.push((index, 0, data));
}

struct Read<'a>(&'a [u8], usize);

impl Read<'_> {
    fn take(&mut self, n: usize) -> &[u8] {
        self.1 += n;
        &self.0[self.1 - n..self.1]
    }
    fn u32s(&mut self, n: usize) -> Vec<u32> {
        self.take(4 * n).chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect()
    }
    fn f32s(&mut self, n: usize) -> Vec<f64> {
        self.take(4 * n).chunks(4).map(|c| f32::from_le_bytes(c.try_into().unwrap()) as f64).collect()
    }
}

fn plane(normal: [f64; 3], dist: f64) -> Vec<u8> {
    b().f32s(&normal).f32s(&[dist]).i32s(&[0]).0
}

fn face(plane: i16, side: u8, first_edge: i32, displacement: i16, light: i32) -> Vec<u8> {
    b().i16s(&[plane])
        .raw(&[side, 0])
        .i32s(&[first_edge])
        .i16s(&[4, 0, displacement, -1])
        .raw(&[0, 255, 255, 255])
        .i32s(&[light])
        .f32s(&[0.0])
        .i32s(&[0, 0, 2, 2, 0])
        .i16s(&[0, 0])
        .i32s(&[0])
        .0
}

fn model(lo: [f64; 3], hi: [f64; 3], head_node: i32, first_face: i32, faces: i32) -> Vec<u8> {
    b().f32s(&lo).f32s(&hi).f32s(&[0.0; 3]).i32s(&[head_node, first_face, faces]).0
}

fn leaf(first_brush: i16) -> Vec<u8> {
    b().i32s(&[0]).i16s(&[0; 8]).i16s(&[0, 0, first_brush, 1, -1, 0]).0
}

fn brush_sides(sides: &[(i16, i16)]) -> Vec<u8> {
    sides.iter().flat_map(|(plane, bevel)| b().i16s(&[*plane, 0, -1, *bevel]).0).collect()
}

const SQUARE: [f64; 12] = [0.0, 0.0, 0.0, 64.0, 0.0, 0.0, 64.0, 64.0, 0.0, 0.0, 64.0, 0.0];

/// One 64 x 64 face on z = 0 facing up, textured with dev/test (64 x 32). Its corners run clockwise seen from above, as a
/// compiler writes a face: (0, 0), (0, 64), (64, 64), (64, 0).
fn square() -> Lumps {
    let texinfo = b().f32s(&[1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0 / 32.0, 0.0, 0.0, 0.0, 0.0, 1.0 / 32.0, 0.0, 0.0]).i32s(&[0, 0]).0;
    [
        (0, b"{\"classname\" \"worldspawn\"}\0".to_vec()),
        (1, b().raw(&plane([0.0, 0.0, 1.0], 0.0)[..16]).i32s(&[2]).0),
        (2, b().f32s(&[0.5, 0.25, 0.125]).i32s(&[0, 64, 32, 64, 32]).0),
        (3, b().f32s(&SQUARE).0),
        (6, texinfo),
        (7, face(0, 0, 0, -1, 0)),
        (12, b().i16s(&[0, 0, 0, 1, 1, 2, 2, 3, 3, 0]).0),
        (13, b().i32s(&[-4, -3, -2, -1]).0),
        (14, model([0.0; 3], [64.0, 64.0, 0.0], 0, 0, 1)),
        (43, b"dev/test\0".to_vec()),
        (44, b().i32s(&[0]).0),
    ]
    .map(|(i, data)| (i, 0, data))
    .to_vec()
}

fn write(lumps: &Lumps) -> (Temp, std::path::PathBuf) {
    let tmp = Temp::new();
    let path = tmp.write("m.bsp", bsp(lumps));
    (tmp, path)
}

// ---- the mesh and its textures -------------------------------------------

struct Mesh {
    pos: Vec<f64>,
    triangles: Vec<Vec<u32>>,
}

impl Mesh {
    fn of(lumps: &Lumps) -> Mesh {
        let (_tmp, path) = write(lumps);
        let data = read_map(&path, false).unwrap().0;
        let counts = Read(&data, 8).u32s(2);
        let mut r = Read(&data, 40);
        let pos = r.f32s(3 * counts[0] as usize);
        let triangles = r.u32s(counts[1] as usize).chunks(3).map(|t| t.to_vec()).collect();
        Mesh { pos, triangles }
    }

    /// Whether a triangle's corners run counter-clockwise seen from above.
    fn up(&self, t: &[u32]) -> bool {
        let at = |i: usize, axis: usize| self.pos[3 * t[i] as usize + axis];
        (at(1, 0) - at(0, 0)) * (at(2, 1) - at(0, 1)) - (at(1, 1) - at(0, 1)) * (at(2, 0) - at(0, 0)) > 0.0
    }
}

struct Textured {
    counts: Vec<u32>, // vertices, triangles, materials, atlas width, atlas height, kind of light
    uv: Vec<f64>,
    light: Vec<f64>,
    size: Vec<u32>,
    name: Vec<u8>,
    atlas: Vec<u8>,
}

impl Textured {
    fn of(lumps: &Lumps) -> Textured {
        let (_tmp, path) = write(lumps);
        let (mesh, tex) = read_map(&path, true).unwrap();
        assert_eq!(mesh, read_map(&path, false).unwrap().0, "the mesh is the same either way");
        let tex = tex.unwrap();
        assert_eq!(&tex[..4], b"TAST");
        let counts = Read(&tex, 8).u32s(6);
        let n = counts[0] as usize;
        let mut r = Read(&tex, 32);
        let (uv, light) = (r.f32s(2 * n), r.f32s(2 * n));
        r.take(4 * n + (2 * counts[1] as usize).next_multiple_of(4) + 12); // blends, materials, the material's color
        let (size, length) = (r.u32s(2), r.u32s(1)[0]);
        let name = r.take(length as usize).to_vec();
        let atlas = tex[r.1.next_multiple_of(4)..].to_vec();
        Textured { counts, uv, light, size, name, atlas }
    }

    fn luxel(&self, x: u32, y: u32) -> &[u8] {
        &self.atlas[4 * (y * self.counts[3] + x) as usize..][..4]
    }
}

/// 3 x 3 luxels.
fn light() -> Vec<u8> {
    (0..9).flat_map(|k| [10 + k, 20 + k, 30 + k, 0]).collect()
}

const WHITE: [u8; 4] = [255, 255, 255, 0];

#[test]
fn textures_and_lightmaps_lie_where_the_map_says() {
    let mut lumps = square();
    set(&mut lumps, 8, light());
    let t = Textured::of(&lumps);
    assert_eq!(t.counts, [4, 2, 1, 256, 5, 1]);
    assert_eq!(
        (t.uv.as_slice(), t.size.as_slice(), t.name.as_slice()),
        (&[0.0, 0.0, 0.0, 64.0, 64.0, 64.0, 64.0, 0.0][..], &[64, 32][..], &b"dev/test"[..])
    );
    assert_eq!(t.atlas.len(), 256 * 5 * 4);
    // the 3 x 3 luxels with a border of one, from (0, 0): luxel s lies at texel 1 + s
    for (v, (s, u)) in [(0.0, 0.0), (0.0, 2.0), (2.0, 2.0), (2.0, 0.0)].into_iter().enumerate() {
        near(t.light[2 * v], (1.5 + s) / 256.0, 1e-6);
        near(t.light[2 * v + 1], (1.5 + u) / 5.0, 1e-6);
    }
    let light = light();
    let l = |k: usize| &light[4 * k..4 * k + 4];
    assert_eq!([t.luxel(1, 1), t.luxel(3, 3), t.luxel(4, 4)], [l(0), l(8), l(8)]);
    assert_eq!((0..5).map(|x| t.luxel(x, 0)).collect::<Vec<_>>(), [l(0), l(0), l(1), l(2), l(2)]);
    assert_eq!(t.luxel(5, 0), WHITE); // for faces without a lightmap
}

#[test]
fn maps_lit_for_hdr_only_or_not_at_all() {
    let mut hdr = square();
    set(&mut hdr, 53, [vec![0; 8], light()].concat());
    set(&mut hdr, 58, face(0, 0, 0, -1, 8)); // the HDR copy of the face says where its light is
    let t = Textured::of(&hdr);
    assert_eq!((t.counts[5], t.luxel(1, 1)), (2, &light()[..4]));

    let t = Textured::of(&square());
    assert_eq!(t.counts[5], 0);
    let first = t.atlas.chunks(4).position(|l| l == WHITE).unwrap() as u32;
    let (x, y) = (first % t.counts[3], first / t.counts[3]);
    for v in t.light.chunks(2) {
        near(v[0], (x + 1) as f64 / t.counts[3] as f64, 1e-6);
        near(v[1], (y + 1) as f64 / t.counts[4] as f64, 1e-6);
    }
}

/// A floor, and a ceiling over it on the plane's flipped twin (side 1), as compilers write them.
#[test]
fn a_face_is_seen_from_where_its_corners_run_clockwise() {
    let mut lumps = square();
    set(&mut lumps, 1, [plane([0.0, 0.0, 1.0], 0.0), plane([0.0, 0.0, -1.0], 0.0)].concat());
    let ceiling = [0.0, 0.0, 64.0, 64.0, 0.0, 64.0, 64.0, 64.0, 64.0, 0.0, 64.0, 64.0];
    set(&mut lumps, 3, b().f32s(&SQUARE).f32s(&ceiling).0);
    set(&mut lumps, 7, [face(0, 0, 0, -1, -1), face(1, 1, 4, -1, -1)].concat());
    set(&mut lumps, 12, b().i16s(&[0, 0, 0, 1, 1, 2, 2, 3, 3, 0, 4, 5, 5, 6, 6, 7, 7, 4]).0);
    set(&mut lumps, 13, b().i32s(&[-4, -3, -2, -1, 5, 6, 7, 8]).0);
    set(&mut lumps, 14, model([0.0; 3], [64.0; 3], 0, 0, 2));
    let mesh = Mesh::of(&lumps);
    assert_eq!(mesh.triangles.iter().map(|t| mesh.up(t)).collect::<Vec<_>>(), [true, true, false, false]);
}

/// A displacement faces one way as a whole, as the game draws it: a last row pushed back past the start faces down, and
/// keeps the order of the rest.
#[test]
fn a_folded_displacement_faces_where_the_rest_does() {
    let size = 5; // power 2
    let mut lumps = square();
    set(&mut lumps, 7, face(0, 0, 0, 0, -1));
    set(&mut lumps, 26, b().f32s(&[0.0; 3]).i32s(&[0, 0, 2]).raw(&[0; 152]).0);
    let row = |i: usize| if i == size - 1 { [0.0, -100.0 / 101.98, 20.0 / 101.98, 101.98, 0.0] } else { [0.0, 0.0, 1.0, 0.0, 0.0] };
    set(&mut lumps, 33, (0..size * size).flat_map(|k| b().f32s(&row(k / size)).0).collect());
    let mesh = Mesh::of(&lumps);
    let want: Vec<Vec<u32>> = (0..(size - 1) * size)
        .filter(|k| k % size < size - 1)
        .flat_map(|a| {
            let (b, c, d) = (a + 1, a + size, a + size + 1);
            if (a / size + a % size) % 2 == 0 {
                [[a, b, c], [b, d, c]]
            } else {
                [[a, d, c], [a, b, d]]
            }
        })
        .map(|t| t.map(|i| i as u32).to_vec())
        .collect();
    assert_eq!(mesh.triangles, want);
    let last_row = want.len() - 2 * (size - 1);
    assert!(want[last_row..].iter().any(|t| !mesh.up(t)), "the fold faces down");
    assert!(want[..2 * (size - 1)].iter().all(|t| mesh.up(t)));
}

// ---- brushes and triggers ------------------------------------------------

/// The planes of a 64 x 32 x 16 box after the world's (plane 0).
fn box_planes() -> Vec<u8> {
    [
        ([1.0, 0.0, 0.0], 64.0),
        ([-1.0, 0.0, 0.0], 0.0),
        ([0.0, 1.0, 0.0], 32.0),
        ([0.0, -1.0, 0.0], 0.0),
        ([0.0, 0.0, 1.0], 16.0),
        ([0.0, 0.0, -1.0], 0.0),
    ]
    .iter()
    .flat_map(|(n, d)| plane(*n, *d))
    .collect()
}

const BOX_SIDES: [(i16, i16); 7] = [(1, 0), (2, 0), (3, 0), (4, 0), (5, 0), (6, 0), (1, 1)]; // the last one a bevel

#[test]
fn a_trigger_is_its_brushes_sides_at_its_origin() {
    let mut lumps = square();
    let entities = b"{\"classname\" \"worldspawn\"}\n{\"classname\" \"trigger_teleport\" \"targetname\" \"tp1\" \"model\" \"*1\" \"origin\" \"100 0 0\"}\0";
    set(&mut lumps, 0, entities.to_vec());
    set(&mut lumps, 1, [plane([0.0, 0.0, 1.0], 0.0), box_planes()].concat());
    set(&mut lumps, 7, face(0, 0, 0, -1, 0).repeat(2)); // its model kept a face, as old compilers' did
    set(&mut lumps, 14, [model([0.0; 3], [64.0, 64.0, 0.0], 0, 0, 1), model([0.0; 3], [64.0, 32.0, 16.0], -1, 1, 1)].concat());
    lumps.push((10, 1, leaf(0)));
    set(&mut lumps, 17, b().i16s(&[0]).0);
    set(&mut lumps, 18, b().i32s(&[0, 7, 0]).0);
    set(&mut lumps, 19, brush_sides(&BOX_SIDES));
    assert_eq!(Mesh::of(&lumps).triangles.len(), 2, "the trigger's own face isn't in the map");

    let (_tmp, path) = write(&lumps);
    let data = read_triggers(&path).unwrap();
    assert_eq!(&data[..4], b"TATR");
    assert_eq!(Read(&data, 8).u32s(3), [1, 6, 24]);
    let mut r = Read(&data, 20);
    assert_eq!(r.u32s(4), [0, 6, 16, 3]);
    assert_eq!(r.take(19), b"trigger_teleporttp1");
    let mut r = Read(&data, 56);
    assert_eq!(r.u32s(6), [4; 6]);
    let corners: Vec<Vec<i32>> = r.f32s(72).chunks(3).map(|c| c.iter().map(|x| *x as i32).collect()).collect();
    let want: BTreeSet<Vec<i32>> =
        [100, 164].iter().flat_map(|x| [0, 32].iter().flat_map(move |y| [0, 16].map(|z| vec![*x, *y, z]))).collect();
    assert_eq!(corners.iter().cloned().collect::<BTreeSet<_>>(), want);
    for side in corners.chunks(4) {
        assert!((0..3).any(|axis| side.iter().all(|c| c[axis] == side[0][axis])), "flat");
    }
}

#[test]
fn the_predictions_brushes_keep_every_plane_and_the_entities() {
    let entities = b"{\"classname\" \"worldspawn\"}\n{\"classname\" \"trigger_teleport\" \"target\" \"dest\" \"model\" \"*1\" \"origin\" \"100 0 0\"}\0";
    let world_sides = [(0, 0), (8, 0), (1, 0), (2, 0), (7, 0), (4, 0)];
    let lumps = vec![
        (0, 0, entities.to_vec()),
        (1, 0, [plane([0.0, 0.0, 1.0], 0.0), box_planes(), plane([0.0, 1.0, 0.0], 64.0), plane([0.0, 0.0, -1.0], 16.0)].concat()),
        (5, 0, b().i32s(&[0, -2, -2]).i16s(&[0; 10]).0), // node 0: leaf 1 on both sides
        (10, 1, [leaf(0), leaf(1)].concat()),            // the trigger's brush, the world's
        (14, 0, [model([0.0, 0.0, -16.0], [64.0, 64.0, 0.0], 0, 0, 0), model([0.0; 3], [64.0, 32.0, 16.0], -1, 0, 0)].concat()),
        (17, 0, b().i16s(&[0, 1]).0),
        (18, 0, b().i32s(&[0, 7, 0, 7, 6, 1]).0),
        (19, 0, brush_sides(&[&BOX_SIDES[..], &world_sides[..]].concat())),
    ];
    let (tmp, path) = write(&lumps);
    let data = read_clip(&path).unwrap();
    assert_eq!((&data[..4], data.len() % 4), (&b"TACL"[..], 0));
    let mut r = Read(&data, 4);
    let head = r.u32s(4);
    assert_eq!(head[..3], [1, 2, 13]);
    assert_eq!(r.u32s(8), [0, 6, 1, 0, 6, 7, 0, 1]); // the world's first, then the trigger's
    let planes = r.f32s(4 * 13);
    assert_eq!(planes[..8], [0.0, 0.0, 1.0, 0.0, 0.0, 0.0, -1.0, 16.0]);
    assert_eq!(planes[48..], [1.0, 0.0, 0.0, 64.0], "the bevel too");
    assert!(r.take(head[3] as usize).starts_with(b"{\"classname\" \"worldspawn\"}"));

    let path = tmp.write("no_nodes.bsp", bsp(&square()));
    assert!(read_clip(&path).unwrap_err().contains("brushes are inconsistent"));
    let path = tmp.write("newer.bsp", b().raw(b"VBSP").i32s(&[21]).raw(&[0; 1028]).0);
    assert!(read_clip(&path).unwrap_err().contains("version 21"));
}

// ---- props ---------------------------------------------------------------

/// As the map compiler compresses a lump: "LZMA", its size, the stream's size, 5 property bytes, the stream.
fn valve_lzma(data: &[u8]) -> Vec<u8> {
    let mut packed = Vec::new();
    lzma_rs::lzma_compress(&mut &data[..], &mut packed).unwrap(); // properties (5), size (8), stream
    b().raw(b"LZMA").i32s(&[data.len() as i32, packed.len() as i32 - 13]).raw(&packed[..5]).raw(&packed[13..]).0
}

/// Three static props (the last one's model isn't in the dictionary) in entries of `entry` bytes, and prop entities.
fn props(compress: bool, entry: usize) -> Vec<u8> {
    let mut statics = b().i32s(&[2]);
    for name in [&b"Models\\Props\\Crate.mdl"[..], b"models/tree.mdl"] {
        statics = statics.raw(name).raw(&vec![0; 128 - name.len()]);
    }
    statics = statics.i32s(&[3]).i16s(&[0, 1, 2]).i32s(&[3]); // the leaves they're in, then the props
    for (place, kind, skin) in [([1.0, 2.0, 3.125, 0.0, 90.0, 0.0], 1, 0), ([-5.0, 6.004, 7.0, 10.0, 20.0, 30.0], 1, 2), ([0.0; 6], 9, 0)] {
        let mut one = b().f32s(&place).i16s(&[kind, 0, 0]).raw(&[6, 0]).i32s(&[skin]).0;
        one.resize(entry, 0);
        statics = statics.raw(&one);
    }
    let stored = if compress { valve_lzma(&statics.0) } else { statics.0 };
    let entities = br#"{"classname" "worldspawn" "skyname" "sky_day01_01"}
{"classname" "sky_camera" "origin" "0 0 -12000" "scale" "16"}
{"classname" "prop_dynamic" "model" "models/Props/crate.mdl" "origin" "8 9 10" "angles" "0 45 0" "skin" "1"}
{"classname" "prop_physics" "model" "models/barrel.mdl" "origin" "1 1 1"}
{"classname" "prop_dynamic" "model" "models/hidden.mdl" "origin" "1 1 1" "rendermode" "10"}
{"classname" "prop_dynamic" "model" "models/later.mdl" "origin" "1 1 1" "StartDisabled" "1"}
{"classname" "func_brush" "model" "*1" "origin" "1 1 1"}"#;
    let entities = [&entities[..], b"\0"].concat();
    let game_lump = |at: i32| b().i32s(&[1, i32::from_be_bytes(*b"sprp")]).i16s(&[0, 6]).i32s(&[at, stored.len() as i32]).raw(&stored).0;
    let at = (1036 + entities.len()).next_multiple_of(4) as i32 + 20; // after the lump's directory
    bsp(&vec![(0, 0, entities), (35, 0, game_lump(at))])
}

#[test]
fn the_sky_and_the_props_people_see() {
    let tmp = Temp::new();
    let read = |data: &[u8]| -> Result<Value, String> { read_props(&tmp.write("m.bsp", data)) };
    for (compress, entry) in [(false, 64), (false, 76), (true, 64), (true, 76)] {
        same_json(
            &read(&props(compress, entry)).unwrap(),
            json!({
            "error": null, "sky": "sky_day01_01", "sky_camera": [0, 0, -12000, 16],
            "models": ["models/tree.mdl", "models/props/crate.mdl", "models/barrel.mdl"],
            "props": [[0, 1, 2, 3.12, 0, 90, 0, 0], [0, -5, 6, 7, 10, 20, 30, 2], [1, 8, 9, 10, 0, 45, 0, 1], [2, 1, 1, 1, 0, 0, 0, 0]]}),
        );
    }
    assert_eq!(read(&bsp(&square())).unwrap(), json!({"error": null, "sky": "", "sky_camera": null, "models": [], "props": []}));
    let mut broken = props(false, 64);
    let lump = Read(&broken, 8 + 16 * 35).u32s(1)[0] as usize;
    broken[lump + 20..][..4].copy_from_slice(&1_000_000i32.to_le_bytes()); // a dictionary longer than the lump
    assert!(read(&broken).unwrap_err().contains("props are inconsistent"));
}

// ---- the game's files ----------------------------------------------------

/// A version 2 VPK directory of materials/NAME.vmt files (name, preloaded bytes, archive, offset, length), then the data
/// it holds itself (archive 0x7FFF).
fn vpk(files: &[(&str, &[u8], i16, i32, i32)], inline: &[u8]) -> Vec<u8> {
    let mut tree = b().raw(b"vmt\0materials\0");
    for (name, preload, archive, offset, length) in files {
        tree = tree
            .raw(name.as_bytes())
            .raw(b"\0")
            .i32s(&[0])
            .i16s(&[preload.len() as i16, *archive])
            .i32s(&[*offset, *length])
            .i16s(&[-1])
            .raw(preload);
    }
    let tree = tree.raw(b"\0\0\0").0;
    b().i32s(&[0x55AA1234, 2, tree.len() as i32]).raw(&[0; 16]).raw(&tree).raw(inline).0
}

/// A zip of stored (0) or LZMA (14) files: name, method, the packed bytes, the size unpacked.
fn zip(files: &[(&str, i16, Vec<u8>, usize)]) -> Vec<u8> {
    let (mut body, mut directory) = (b(), b());
    for (name, method, packed, size) in files {
        let at = body.0.len() as i32;
        let about = b().i16s(&[*method, 0, 0]).i32s(&[0, packed.len() as i32, *size as i32]).i16s(&[name.len() as i16, 0]).0;
        body = body.raw(b"PK\x03\x04").i16s(&[20, 0]).raw(&about).raw(name.as_bytes()).raw(packed);
        directory = directory.raw(b"PK\x01\x02").i16s(&[20, 20, 0]).raw(&about).i16s(&[0, 0, 0]).i32s(&[0, at]).raw(name.as_bytes());
    }
    let (at, length, n) = (body.0.len() as i32, directory.0.len() as i32, files.len() as i16);
    body.raw(&directory.0).raw(b"PK\x05\x06").i16s(&[0, 0, n, n]).i32s(&[length, at]).i16s(&[0]).0
}

#[test]
fn files_are_found_in_the_games_order() {
    let tmp = Temp::new();
    let long = b"lzma ".repeat(100);
    let mut packed = Vec::new();
    lzma_rs::lzma_compress(&mut &long[..], &mut packed).unwrap();
    let packed = b().raw(&[9, 4, 5, 0]).raw(&packed[..5]).raw(&packed[13..]).0;
    let own = zip(&[("materials/a.vmt", 0, b"from the pakfile".to_vec(), 16), ("Materials/Packed.VTF", 14, packed, long.len())]);
    let map = tmp.write("cstrike/download/maps/m.bsp", bsp(&vec![(40, 0, own)]));
    tmp.write("cstrike/custom/mine/materials/b.vmt", "from custom");
    let listed: [(&str, &[u8], i16, i32, i32); 3] = [("b", b"", 0x7FFF, 0, 8), ("c", b"pre", 0, 3, 4), ("a", b"", 0x7FFF, 8, 3)];
    tmp.write("cstrike/cstrike_pak_dir.vpk", vpk(&listed, b"from vpkvpk"));
    tmp.write("cstrike/cstrike_pak_000.vpk", "...load");
    tmp.write("cstrike/materials/d.vmt", "loose");
    tmp.write("cstrike/download/materials/d.vmt", "downloaded d");
    tmp.write("cstrike/download/materials/e.vmt", "downloaded e");
    let files = GameFiles::new(&tmp.0.join("cstrike"));
    for (rel, want) in [
        ("materials/a.vmt", &b"from the pakfile"[..]), // the map's own come first
        ("materials/packed.vtf", &long),
        ("materials/b.vmt", b"from custom"), // custom/ before the VPKs
        ("materials/c.vmt", b"preload"),     // what the directory holds, then its archive's part
        ("MATERIALS\\D.VMT", b"loose"),      // loose files before download/
        ("materials/e.vmt", b"downloaded e"),
    ] {
        assert_eq!(files.read(&map, rel).unwrap(), want, "{rel}");
    }
    assert!(files.read(&map, "materials/nope.vmt").unwrap_err().contains("materials/nope.vmt isn't in the map or the game's files"));
}
