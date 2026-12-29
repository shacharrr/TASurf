# Steering benchmark: what makes a line faster

2026-12-29. Covers `rust/bench`, and `steer.rs` and `solve.rs` in `rust/movement`. Labels as in `movement-accuracy.md`. All
numbers are **[measured]** in TASurf's own movement as it was before the game's December 2026 update, not in the game. Run it with
`cargo run --release -p tasurf-bench -- air ramp_entry full_ramp ramp_to_ramp goliath` (in `rust/`).

## Problem

Shaping a fast line by hand is slow, and it wasn't known which part of it costs speed. Every way to steer below starts
from the same state and has to pass the same gate: within 16 u of where the recorded run ended, in any direction, and 3
degrees of the way it was going. Speed is compared at the gate's height, so arriving higher counts.

**The limit.** A tick in the air adds at most 900 to speed squared: `v² + 900 − c²`, `c` being the speed along the wish
direction before it ([the same derivation for Half-Life][strafe]). Sliding along a ramp can't add to that beyond the 1/32 u/s push, and
height is speed in store. So `sqrt(v² + 2·g·drop + 900·ticks)` can't be beaten. **[code]**

**Yaw jerk** is how much the yaw's turn rate changes from tick to tick, in degrees: lower looks smoother.

## In the air

| 128 ticks straight on from 1000 u/s (limit 1056) | Speed | Yaw jerk |
|---|---|---|
| Today's auto-strafe, straight | 1056 | 2.21 |
| Today's auto-strafe, swinging 8 degrees | 1056 | 0.34 |
| Yaw keys at each switch, every 32 ticks | 1054 | 0.11 |
| The same, A and D 2 ticks late | 1037 | 0.11 |
| Yaw keys at each switch, every 16 ticks | 1052 | 0.22 |
| The same, A and D 2 ticks late | 1017 | 0.22 |

| Turning 90 degrees in 35 ticks at 1000 u/s | Speed | Degrees off |
|---|---|---|
| Two yaw keys, straight in between | 1011 | 1.7 |
| Two yaw keys, eased | 1005 | 1.7 |
| Today's auto-strafe, holding A | 1016 | −30.3 |
| One steer (1.50) | 1012 | 0.0 |
| The same as yaw keys every 10 ticks | 1012 | 0.0 |

* Today's auto-strafe already gains all there is. No new algorithm can be faster in open air.
* **A and D not switching with the yaw is the costly mistake**, not the shape of the yaw: 2 ticks late loses 17 to 35 of
  the 56 u/s there are to gain.
* Easing a turn costs speed. An even turn is best.
* The *steer* (turn as a multiple of the best-gain turn: 1 gains most, 2 turns hardest without losing speed) hits a
  wanted direction exactly, which today's auto-strafe can't. Written as yaw keys every 10 ticks it loses nothing.

## On ramps

| | Ramp entry | Full ramp | Three ramps |
|---|---|---|---|
| Limit | 1480 | 1721 | 1817 |
| The recorded run | 1340, 0.840 s | 1616, 2.460 s | 1761, 2.790 s |
| Its yaw as keys every 10 ticks | 1357, 0.832 s, misses by 1 | 1622, 2.458 s | 1760, 2.787 s |
| Its A and D with today's auto-strafe | falls off | 1649, misses by 114 | 1770, misses by 76 |
| Tick by tick: hold each steer to the gate, play the best one's first tick | 796, misses by 54 | 1649, misses by 1 | 1737, misses by 1 |
| Whole ramp, a curve of steers, 6000 tries | 1361, 0.810 s | 1649, 2.430 s | 1734, 2.775 s |
| Whole ramp, a curve of yaws, 1000 tries | 1348, 0.810 s | 1620, 2.458 s | 1729, 2.783 s |
| **Whole ramp, a curve of yaws, 6000 tries** | **1357, 0.810 s** | **1640, 2.436 s** | **1771, 2.754 s** |
| Yaw jerk: recorded / steers / yaws (6000 tries) | 0.29 / 0.60 / 0.06 | 0.09 / 0.42 / 0.02 | 0.12 / 0.41 / 0.04 |

So a line that ends where the recorded one did gains 0.02 to 0.04 s and 10 to 24 u/s a stretch.

On surf_goliath's first ramp there is no recorded run, and its gate is wide (200 u, 20 degrees). Holding D into the ramp with
the view along it arrives at 1522 u/s (just outside the gate). A curve of steers searched from nothing gives 1771, and
refined as yaw keys 1749. The limit is 1843.

**How exact the end must be decides the gain.** The first gate here had no limit above it, didn't look at climbing or
falling, and allowed 32 u and 10 degrees. The ramp entry then came out at 1404 u/s, but the rest of the run left its line
sooner, and one stretch "ended in the same place" 300 u too high. Going faster than the table takes ending somewhere else and
steering on from there: pick a longer stretch.

**What comes after.** A faster stretch arrives early, so the same keys after it come late. Cutting the ticks it saved
(rounded) kept the rest of surf_beginner's run within 64 u of its line for longer or about as long:

| Stretch | Ticks saved | Not cut | Cut |
|---|---|---|---|
| 1345 to 1400 | 2.0 | to the run's end | to the run's end |
| 1700 to 1799 | 2.0 | 104 ticks | 665 ticks |
| 2440 to 2539 (the recorded run hits a wall) | 3.7 | 25 | 51 |
| 3437 to 3539 | 0.6 | 304 | 301 |
| 3437 to 3599 | 1.6 | 79 | 76 |

In 6 of the 11 stretches tried, the solver found nothing faster: flights and landings, mostly.

**After an edit before the ramp** (start 3 and 6% faster or slower, or turned 2 and 4 degrees), through a wider gate:

| Still through, of 8 | Ramp entry | Full ramp | Three ramps |
|---|---|---|---|
| The recorded yaw keys | 8 | 7 | 8 |
| The best yaws | 6 | 8 | 8 |
| The best yaws, solved again from the old ones (300 tries) | 8 | 8 | 8 |

## What this contradicts

* *Yaw keys are what makes lines slow.* No: keys every 5 to 10 ticks reproduce every recorded run to 1% or better. Every 20
  ticks the long ramp falls off.
* *Replace yaw keys with segments that steer from the velocity* (the Phase 1 plan). Worse on ramps: the ramp nudges the
  velocity every other tick and the view shakes with it.
* *Solve ramps tick by tick.* Worse than looking at the whole ramp on two of three, and it can't see a landing coming.

## Choice

The tool **writes ordinary yaw keys**. Everything stays visible and editable, old plugins play it, and projects don't
change format.

1. **Air:** pick a range and the direction it should end in. One steer is solved for it, with A or D set to match.
2. **Ramps:** `Problem::best_yaw` improves the yaw curve the range already has, 6000 tries, 0.5 to 2 s. It is the editor's
   **Most speed** (first called Faster yaw), which also cuts the ticks it saved.
3. **After an earlier edit:** solve again from the old line, which 300 tries are enough for.

The search is separable CMA-ES ([Ros and Hansen 2008][cma]), written here in about 60 lines, from few points to many. It is
seeded, so the same line always gives the same answer. Starting from a person's line matters: from nothing, the ramp
entry ends in a line 300 u/s slower.

## Limits

* Four stretches on three maps, one person's runs. Not tried in the game yet.
* It keeps the line's own A, D and duck ticks. Moving those too might gain more. Not tried.
* "Fastest" here is the time to the gate plus as long a way again at the speed it leaves with. **[assumed]** a fair
  weight between arriving early and leaving fast.

[strafe]: https://github.com/Matherunner/hldoc
[cma]: https://inria.hal.science/inria-00287367
