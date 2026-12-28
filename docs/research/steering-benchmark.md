# Steering benchmark: what makes a line faster

2026-12-29. Covers `rust/bench`, and `steer.rs` and `solve.rs` in `rust/movement`. Labels as in `movement-accuracy.md`. All
numbers are **[measured]** in TASurf's own movement, not in the game. Run it with
`cargo run --release -p tasurf-bench -- air ramp_entry full_ramp ramp_to_ramp goliath` (in `rust/`).

## Problem

Shaping a fast line by hand is slow, and it wasn't known which part of it costs speed. Every way to steer below starts
from the same state and has to pass the same gate: within 32 u to the side, 16 u down and 10 degrees of where the
recorded run left. Speed is compared at the gate's height, so arriving higher counts.

**The limit.** A tick in the air adds at most 900 to speed squared: `v² + 900 − c²`, `c` being the speed along the wish
direction before it ([hlstrafe's derivation][strafe]). Sliding along a ramp can't add to that beyond the 1/32 u/s push, and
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
| The recorded run | 1340, 0.840 s | 1619, 2.460 s | 1761, 2.790 s |
| Its yaw as keys every 10 ticks | 1357, 0.831 s | 1622, 2.458 s | 1760, 2.787 s |
| Its A and D with today's auto-strafe | falls off | 1649, misses the gate | 1769, misses the gate |
| Tick by tick: hold each steer to the gate, play the best one's first tick | 1050, misses | 1652, 2.429 s | 1738, 2.802 s |
| Whole ramp, a curve of steers, 1000 tries | 1405, misses by under 1 | 1654, 2.432 s | 1750, 2.777 s |
| **Whole ramp, a curve of yaws, 1000 tries** | **1404, 0.782 s** | **1643, 2.439 s** | **1765, 2.765 s** |
| The same, 6000 tries | 1406, 0.781 s | 1644, 2.435 s | 1774, 2.760 s |
| Yaw jerk: recorded / steers / yaws (1000 tries) | 0.29 / 0.69 / 0.06 | 0.09 / 0.40 / 0.02 | 0.12 / 0.36 / 0.05 |

On surf_goliath's first ramp there is no recorded run. Holding D into the ramp with the view along it arrives at 1522 u/s
(5 u outside the gate). A curve of steers searched from nothing gives 1776, and refined as yaw keys 1762. The limit is 1843.

**After an edit before the ramp** (start 3 and 6% faster or slower, or turned 2 and 4 degrees), through a wider gate:

| Still through, of 8 | Ramp entry | Full ramp | Three ramps |
|---|---|---|---|
| The recorded yaw keys | 8 | 7 | 8 |
| The best yaws | 4 | 8 | 8 |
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
2. **Ramps:** `Problem::best_yaw` improves the yaw curve the range already has, 1000 tries, 0.1 to 0.5 s.
3. **After an earlier edit:** solve again from the old line, which takes a third of the time.

The search is separable CMA-ES ([Ros and Hansen 2008][cma]), written here in about 60 lines, from few points to many. It is
seeded, so the same line always gives the same answer. Starting from a person's line matters: from nothing, the ramp
entry ends in a line 300 u/s slower.

## Limits

* Four stretches on three maps, one person's runs. Not tried in the game yet.
* It keeps the line's own A, D and duck ticks. Moving those too might gain more. Not tried.
* "Fastest" here is the time to the gate plus as long a way again at the speed it leaves with. **[assumed]** a fair
  weight between arriving early and leaving fast.

[strafe]: https://www.jwchong.com/hl/strafing.html
[cma]: https://inria.hal.science/inria-00287367
