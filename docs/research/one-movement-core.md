# One movement core

2026-12-29. Covers `rust/movement`, `tasurf/editor_static/predict.js` and `movement.wasm`. Labels as in
`movement-accuracy.md`.

## Problem

TASurf had three partial copies of CS:S's movement: `predict.js` (complete, page only), `physics.py` and `physics.rs` (air
ticks only). A solver has to try thousands of variations in the app and show the winner in the page. With separate
copies it would show something other than what it found.

## Options

1. **Keep it in JavaScript** and run the solver in the page. One copy, but about 28 µs a tick, and the app and tests
   couldn't use it without a browser.
2. **Rust in the app, asked over HTTP.** One copy, but every mouse move of a drag would wait on a request.
3. **Chosen: one Rust crate, linked by the app and compiled to WebAssembly for the page.** All current browsers and
   WebView2 run WebAssembly ([support table][support]).

## Result

* Same path as the JavaScript to 1e-11 on four recorded runs, and on 360 random edits with auto-strafe, swings and auto
  bhop. The only difference was whether W shows as held when a swing's forward move is zero to rounding. **[measured]**
* 1.7 to 3.2 µs a tick against 24 to 50 µs, in Node on the same machine. **[measured]**
* The crate has no dependencies, reads no clock and draws nothing.

`movement.wasm` (139 KB) is committed, so running TASurf doesn't need the WebAssembly toolchain. A test fails when the
crate's sources change without a rebuild (`cargo run -p tasurf-bench --bin build_wasm`).

The run checks and Best yaw (`rust/src/physics.rs`) use it too, so the air physics and its constants are written once in
Rust. Checking all recorded runs gives the same report as before, and Best yaw the same yaws on all nine timelines.
**[measured]** The plugin's auto-strafe (`strafe.sp`) has its own few lines, as SourcePawn can't call Rust; a test
compares its constants. **[code]**

Sine and cosine come from the system in the app and from Rust's own library in the page, so the two can differ in the
last digit. **[assumed]** too small to matter over a timeline; the game's preview has the last word either way.

[support]: https://developer.mozilla.org/en-US/docs/WebAssembly
