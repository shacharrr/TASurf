//! CS:S player movement: what a tick's inputs do to a player on a map.
//!
//! The one copy of it outside the game. The app links it, and the editor page runs it as WebAssembly (`page.rs`). It
//! has no dependencies, reads no clock and draws nothing: the same start and inputs always give the same path.
//! `docs/research/movement-accuracy.md` says how close it is to the game, and what it leaves out.

pub mod math;
pub mod page;
pub mod path;
pub mod player;
pub mod solve;
pub mod steer;
pub mod strafe;
pub mod world;

/// The buttons a tick holds (Source's IN_ bits).
pub mod buttons {
    pub const JUMP: i32 = 1 << 1;
    pub const DUCK: i32 = 1 << 2;
    pub const FORWARD: i32 = 1 << 3;
    pub const BACK: i32 = 1 << 4;
    pub const LEFT: i32 = 1 << 9;
    pub const RIGHT: i32 = 1 << 10;
    pub const SIDES: i32 = LEFT | RIGHT;
    pub const WASD: i32 = FORWARD | BACK | SIDES;
}
