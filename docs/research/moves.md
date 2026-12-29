# Moves: editing a stretch instead of its ticks

2026-12-29. Covers `tasurf/editor_static/moves.js`, `turn_by` in `rust/movement/src/solve.rs` and the editor's **Moves** panel.
Labels as in `movement-accuracy.md`. The numbers are **[measured]** in TASurf's own movement, not in the game.

## Problem

Surfers think in ramps, air strafes and turns. The timeline only knows ticks, yaw keys and held keys, so "turn 30 degrees
left here" took a dialog with a rate, a curve shape and two key settings, and the speed it gave was a surprise. There were
four such tools (Turn, auto-strafe, Best yaw, Faster yaw), each with its own idea of a stretch.

## What a move is

1. **Store moves in the timeline**, each with its settings, and make the ticks from them. bxt-rs does this with its frame
   bulks. A hand edit of one tick then either breaks the move or is lost, and old timelines and recordings have none.
2. **Chosen: read them off the path.** Every timeline has them at once, the file format doesn't change, and any tick can
   still be edited by hand. The cost is that a move has no memory of how it was made.

A tick is on the ground when the game says so. It is on a ramp when at least 4 of the 13 ticks round it change the climb by
more than 0.5 u/s besides gravity's pull. The rest is air. Anything shorter than 14 ticks belongs to the move before it. On
the 4263 ticks of `beginner_full_run` that gives 55 moves, alternating as the map does. The edges are up to 3 ticks early
or late, from the window. **[measured]**

## Turning to a direction

Asked to turn by an angle over a move, there are two ways.

* **One key held, turning evenly.** What a tick gains is `900 · s · (2 − s)` of squared speed, where `s` is its turn over the
  turn that gains the most, `atan(30 / speed)` a tick (`steering-benchmark.md`). Turning evenly gives the most for one key,
  as that curve bends down. The yaw it needs is written as keys 10 ticks apart and solved again until those keys, not the
  ideal curve, end where asked: within 0.1 degrees in 12 cases on a recorded run. **[measured]**
* **Swings between A and D**, each tick at the full gain, round the new direction (auto-strafe towards a heading).

Speed after 50 ticks in open air **[measured]**:

| Speed before | Turn | Turn that gains the most | One key | Swings |
|---|---|---|---|---|
| 1555 | 5° | 55° | 1557.7 | 1569.6 |
| 1555 | 30° | 55° | 1566.7 | 1569.6 |
| 1064 | 5° | 80° | 1066.9 | 1085.3 |
| 1064 | 40° | 80° | 1080.1 | 1085.3 |
| 254 | 10° | 350° | 259.4 | 331.1 |

Choice: from half the best turn on, one key, which keeps at least 75 % of the gain and gives a smooth view. Below that,
swings. The person can always take the other one.

The first version looked for the steer between nothing and the hardest one. Near walls it answered "can't": the hardest
steer hit a wall, which turned it the other way. The second took the easiest steer that turns enough. On
surf_beginner ticks 487 to 526 that went nearly straight into a wall, which turned it as far as asked and took the speed
from 909 to 322 u/s. It now looks at 30 steers, and of those that turn far enough it takes the one that ends the fastest: 70° there
keeps 913 u/s. A gentler even turn hits that wall; then the card says so, or that it can't. **[measured]**

## Limits

* On a ramp the ramp turns you too, and an even turn often leaves the good line. In the recording it was slower than what was played on
  most ramps. There **Most speed** and **Back to my line** are the better tools, and the panel shows the speed before and
  after so that this can't be missed.
* Swings end within a tick's turn or two of the direction, not exactly on it.
* Swings are aimed by the game while it plays. **Write as keys** turns them into ordinary keys, once a run or preview has
  played them.
