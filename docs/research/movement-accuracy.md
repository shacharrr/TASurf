# Does the editor's movement match CS:S?

2026-12-29. Covers the movement now in `rust/movement` (then `tasurf/editor_static/predict.js`), and the ducked speed in `strafe.sp`, `physics.py` and `physics.rs`.
Labels: **[measured]** compared with runs CS:S played, **[code]** read in source or in the game's own `server.dll`,
**[assumed]** neither.

## Problem

The instant prediction drifted from the game, so a solver built on it would optimise the wrong thing. Replaying the
inputs of `surf_beginner_rec_001` (4,263 ticks) from its first tick ended 5,394 u from where the game ended. **[measured]**

## What the sources say

Five rules in our copy were not CS:S's:

| Rule | We had | CS:S | Source |
|---|---|---|---|
| Sliding along a plane | HL2's older `ClipVelocity` | the velocity is also pushed 1/32 off the plane | [SDK 2013][sdk] **[code]**, **[measured]** |
| Ducked wish speed | 1/3, on the ground | 0.34, on the ground and in the air | [`CS_PLAYER_SPEED_DUCK_MODIFIER`][shared] **[code]**, **[measured]** |
| Player's box | 72 high, 54 ducked | 62 high, 45 ducked | [`g_CSViewVectors`][rules] **[code]** |
| Friction in the air | always 1 | 0.25 while airborne and rising at up to 140 u/s, which also cuts air acceleration | [`CategorizePosition`][gm] **[code]**, **[measured]** |
| Standing on an edge | the box's centre trace only | four quarter boxes too (`TryTouchGroundInQuadrants`) | [`gamemovement.cpp`][gm] **[code]**, **[measured]** |

The duck's timing, leaving a `trigger_push` (its speed is added to the player's once) and a box that starts exactly on a
brush's side were also wrong, and now follow the same sources.

`TryPlayerMove` is the exception: the current SDK's version made the match worse, and the older one fits. **[measured]**

## Options

1. Leave the prediction rough and let the game's preview correct it. Every solver would need the game running.
2. Ask the game for every step. Exact, but far slower than a search over thousands of candidates needs.
3. **Chosen:** correct the copy against recorded runs until it matches, and keep those runs as tests.

## Result

A tick is wrong when it ends more than 1/32 u, or 0.1 u/s, from the game's when started from the game's state the tick
before.

* Ten runs that played on a human player, 13,798 ticks: 4 wrong ticks. **[measured]**
* Played from their first tick, nine of the ten end within 0.25 u of the game. The tenth goes wrong at a teleport (see
  below) and ends 47 u away. **[measured]**
* `tests/predict.test.js` holds four of the runs. All four fail on the code before this change.

The accuracy this supports is 1/32 u for a tick and 1 u after 300 ticks, on maps without the things below.

## Still wrong or unknown

* On surf_year3000, one to three ticks right after some teleports: the game applies ground friction and we don't.
  Cause not found. **[measured]**
* One tick in `beginner_full_run` (3514), named in the test. Rounding is the likely cause: the game counts in float32
  and we don't. **[assumed]**
* Displacements, props, moving brushes and map logic aren't modelled. surf_garden_h can't be predicted for that reason.
* Runs recorded before TASurf 1.0.1 with a knife out say `maxspeed 260` but ran at 250.
  `make_run_fixture.py --maxspeed` corrects it for a fixture; the runs themselves are left alone. **[measured]**

[sdk]: https://github.com/ValveSoftware/source-sdk-2013/blob/master/src/game/shared/gamemovement.cpp
[gm]: https://github.com/ValveSoftware/source-sdk-2013/blob/master/src/game/shared/gamemovement.cpp
[shared]: https://github.com/nillerusr/source-engine/blob/master/game/shared/cstrike/cs_shareddefs.cpp
[rules]: https://github.com/nillerusr/source-engine/blob/master/game/shared/cstrike/cs_gamerules.cpp
