"""Build the editor page's copy of the movement: python rust/movement/build_wasm.py

Writes tasurf/editor_static/movement.wasm, which is committed so that running TASurf doesn't need the WebAssembly
target (rustup target add wasm32-unknown-unknown). Beside it goes a hash of the sources it was built from:
tests/test_predict.py fails when they've changed since.
"""

import hashlib
import os
import shutil
import subprocess
from pathlib import Path

CRATE = Path(__file__).resolve().parent
RUST = CRATE.parent
OUT = RUST.parent / "tasurf" / "editor_static" / "movement.wasm"
HASH = OUT.with_suffix(".sources")


def source_hash() -> str:
    h = hashlib.sha256()
    for f in sorted((CRATE / "src").glob("*.rs")):
        h.update(f.name.encode() + b"\0" + f.read_bytes().replace(b"\r\n", b"\n") + b"\0")
    return h.hexdigest()


def main() -> None:
    small = {"CARGO_PROFILE_RELEASE_LTO": "true", "CARGO_PROFILE_RELEASE_PANIC": "abort", "CARGO_PROFILE_RELEASE_STRIP": "true",
             "CARGO_PROFILE_RELEASE_CODEGEN_UNITS": "1"}
    subprocess.run(["cargo", "build", "--release", "--lib", "-p", "tasurf-movement", "--target", "wasm32-unknown-unknown"],
                   cwd=RUST, env={**os.environ, **small}, check=True)
    shutil.copyfile(RUST / "target" / "wasm32-unknown-unknown" / "release" / "tasurf_movement.wasm", OUT)
    HASH.write_text(source_hash() + "\n", encoding="ascii", newline="\n")
    print(f"{OUT}: {OUT.stat().st_size} bytes")


if __name__ == "__main__":
    main()
