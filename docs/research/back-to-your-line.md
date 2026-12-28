# After an edit, back to your line

2026-12-29. Covers `yaw_back` in `rust/movement/src/solve.rs` and the editor's **Back to my line**. Labels as in
`movement-accuracy.md`. The numbers are **[measured]** in TASurf's own movement, not in the game.

## Problem

Yaw keys are absolute angles. After an edit you arrive at the next strafe or ramp somewhere else and going another way, but
the keys there still aim for the old line. The audit found this to be the main reason yaw feels unpredictable: a small
change early on spoils what comes later, and repairing it by hand means moving every later key.

## Options

1. **Steer from the velocity instead of keys.** Follows any edit, but it was slower on ramps (`steering-benchmark.md`).
2. **Turn every later key by the same angle.** Right in open air, where there is nothing to hit. On a surf map the next
   ramp doesn't turn with you.
3. **Search the yaw of a stretch after the edit so that it passes the old line's gate**, as Faster yaw does (16 u, 3
   degrees, the fastest way through). It gets near the line, but at another speed and another tick.
4. **Chosen: search that stretch so that its last tick ends where the old line was on that tick, going the same way as
   fast.** What comes after then needs no change, and no ticks move.

What 4 minimises is the distance to the old line's position plus the difference in velocity times half a second. A
quarter or a whole second gave about the same. The search is the one Faster yaw uses, with 2000 tries.

## Measured

A yaw key dragged 3 or −6 degrees (reaching 20 ticks each way) at every 170th tick of a recorded run, then the 100 ticks
after it searched. Edits that hardly changed anything are left out. How many ticks the rest of the run then stays within
64 u of the old line:

| surf_beginner, 32 edits | Worst quarter | Median | Best quarter |
|---|---|---|---|
| Left as it is | 0 | 53 | 167 |
| Through the old line's gate, as fast as it can | 25 | 76 | 233 |
| **Back to where the line was on that tick** | **34** | **197** | **1783** |

* On surf_devs_ksf (8 edits) the median goes from 226 to 326 ticks.
* On surf_leet_xl_beta7z only 2 edits did damage: one went from 0 to 203 ticks, the other could not be saved.
* It takes about 0.2 s for 100 ticks.
* With 40 to 200 ticks to work with, the median is 189 to 225. More room saves worse edits, up to the next landing.
* In 6 of the 32 it doesn't get within 16 u: the edit had already lost the ramp, or the 100 ticks end too soon. The editor then
  changes nothing and says so. The fix is to select more ticks or to undo.

## Limits

* It keeps the stretch's keys, so an edit that needs A or D at other ticks isn't repaired.
* A small error left at the end still grows at the next hard landing, so half of the edits need it again later on.
* The old line is the path the game played before your first edit since you opened the timeline, ran it or took a Faster
  yaw; without one, your last run. Inserting or deleting ticks lets go of it, as its tick numbers no longer fit. **[code]**
