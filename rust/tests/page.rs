//! The editor page's instant prediction against runs the game played (tests/predict.test.js, which needs Node).

mod common;

use std::process::Command;

use common::repo;

#[test]
fn prediction_matches_the_game() {
    let test = repo().join("tests/predict.test.js");
    match Command::new("node").arg("--test").arg(test).output() {
        Ok(out) => assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)),
        Err(_) => eprintln!("skipped: Node isn't installed"),
    }
}
