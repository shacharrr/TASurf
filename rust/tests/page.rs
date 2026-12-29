//! The editor page's own code (tests/*.test.js, which need Node): the instant prediction against runs the game played,
//! and the exported videos' overlays.

mod common;

use std::process::Command;

use common::repo;

fn node(test: &str) {
    let test = repo().join("tests").join(test);
    match Command::new("node").arg("--test").arg(test).output() {
        Ok(out) => assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)),
        Err(_) => eprintln!("skipped: Node isn't installed"),
    }
}

#[test]
fn prediction_matches_the_game() {
    node("predict.test.js");
}

#[test]
fn overlays_know_the_stages() {
    node("overlay.test.js");
}
