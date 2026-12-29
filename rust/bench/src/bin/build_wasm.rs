//! Build the editor page's copy of the movement: cargo run -p tasurf-bench --bin build_wasm
//!
//! Writes tasurf/editor_static/movement.wasm, which is committed so that running TASurf doesn't need the WebAssembly
//! target (rustup target add wasm32-unknown-unknown). Beside it goes a hash of the sources it was built from: the test
//! below fails when they've changed since.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use sha2::{Digest, Sha256};

fn rust() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn page(file: &str) -> PathBuf {
    rust().parent().unwrap().join("tasurf/editor_static").join(file)
}

/// Over each source file's name and text, whatever its line endings.
fn source_hash() -> String {
    let mut files: Vec<PathBuf> = fs::read_dir(rust().join("movement/src")).unwrap().map(|f| f.unwrap().path()).collect();
    files.sort();
    let mut hash = Sha256::new();
    for file in files {
        let text = fs::read_to_string(&file).unwrap().replace("\r\n", "\n");
        hash.update(format!("{}\0{text}\0", file.file_name().unwrap().to_str().unwrap()));
    }
    format!("{:x}", hash.finalize())
}

fn main() {
    let built = Command::new("cargo")
        .args(["build", "--release", "--lib", "-p", "tasurf-movement", "--target", "wasm32-unknown-unknown"])
        .envs(
            [("LTO", "true"), ("PANIC", "abort"), ("STRIP", "true"), ("CODEGEN_UNITS", "1")]
                .map(|(k, v)| (format!("CARGO_PROFILE_RELEASE_{k}"), v)),
        )
        .current_dir(rust())
        .status()
        .expect("cargo didn't start");
    assert!(built.success(), "the build failed");
    let size = fs::copy(rust().join("target/wasm32-unknown-unknown/release/tasurf_movement.wasm"), page("movement.wasm")).unwrap();
    fs::write(page("movement.sources"), source_hash() + "\n").unwrap();
    println!("{}: {size} bytes", page("movement.wasm").display());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_has_the_current_movement() {
        let built = fs::read_to_string(page("movement.sources")).unwrap();
        assert_eq!(built.trim(), source_hash(), "rust/movement changed: run cargo run -p tasurf-bench --bin build_wasm");
    }
}
