# Overlays on exported videos

2026-12-29. Covers `stages.js`, `overlay.js` and `exportview.js` in `tasurf/editor_static`, `rust/src/compose.rs`, and the
path in `plugin/scripting/tasurf/render.sp`. The path in a render, and how well picture and ticks line up, are **not tried
in the game yet**.

## Who draws what

SVR records, as before, and draws the speed number. The plugin draws the path in the game, so walls hide it. Keys, speed
graph, mini map, timer and stage text are drawn by the page: the Export preview and the video use the same code. The
page packs each frame (`Overlay.pack`), the back end unpacks it into FFmpeg, and FFmpeg lays it over SVR's movie. SVR
records at CRF 8 or better then, since the movie is encoded twice. If anything fails, SVR's movie is kept and the page says why.

SVR ships FFmpeg's libraries but not `ffmpeg.exe`, so FFmpeg is needed on the PC (`winget install ffmpeg`, or the button on the Export page), only for
these overlays.

Frame `i` of the video shows tick `(i / fps - delay) / tick interval`. The delay is SVR's own setting for its speed number.

## The path

The editor's path drawings are sent again and again and would flicker. In a render each beam is sent once, 10 seconds
before the player gets to it, and lives until then. It never goes past the next teleport.

## Which stage a run is in

A map doesn't say. `stages.js` reads, best first: timer zones by name (`s2_startzone`), then the names of the places teleports
lead to (`stage04`, `to_b2`). Otherwise the map counts as one long stage, and the mini map shows 8 seconds each way.

- Bonuses are told by name.
- A teleport to a place that isn't marked is inside the stage. One back to the stage's start is another try.
- Guessing stages from teleports without names was tried and dropped: it was wrong more often than right.

Names read on 69 surf maps (not played): 20 by zones, 18 by teleport names, 31 without stages, two of which do have some.
Names that aren't clear can still give a wrong number or miss a stage, so every event can be corrected under the preview.

What a place is holds for every run on the map. When something happens holds for the timeline. Both are in
`overlay_events` in `tasurf.local.json`:

```
{ "maps": { "<map>": { "d:<teleport place>" | "z:<zone>" | "p:<spot>" | "m:<your mark>": { "as": "stage" | "bonus" | "same", "name", "at" } } },
  "timelines": { "<name>": { "timer0", "timer1", "move": { "<id>#<n>": tick }, "marks": { "start" | "t:<tick>": { "as", "name", "tick" } } } } }
```
