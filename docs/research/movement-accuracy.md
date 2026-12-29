# Does the editor's movement match CS:S?

2026-12-29. Covers the movement now in `rust/movement` (then `tasurf/editor_static/predict.js`), and the ducked speed in `strafe.sp`, `physics.rs`.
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

`TryPlayerMove` was the exception until the game's December 2026 update: see below.

## Options

1. Leave the prediction rough and let the game's preview correct it. Every solver would need the game running.
2. Ask the game for every step. Exact, but far slower than a search over thousands of candidates needs.
3. **Chosen:** correct the copy against recorded runs until it matches, and keep those runs as tests.

## CS:S's update of 19 December 2026

That's the date of the game's `server.dll`. The last runs before it are from 1 November. **[assumed]** the change came with it.

The first runs played after it didn't fit: every tick that slid along something ended 1/32 u further off that surface than
we said, at the same speed. A person's own recording showed it as much as the replay bot did. **[measured]** Runs from
October fit the older `TryPlayerMove`. Today's fit the one in the [SDK][sdk], which moves the player 1/32 u off the surface
while sliding along it, moves less than that not at all, and stops a player who lands with under 1 u/s sideways. The game
got it with `sv_wallbug` (0 by default; 1 is the old way), which is in the new `server.dll`. **[code]**

`rust/movement` now follows the new version, and only that one: it's what the game runs. So:

* Runs and previews from before the update don't replay exactly any more. 1/32 u is enough to catch a ramp's end or miss it:
  `surf_beginner_rec`'s own inputs now hit a ramp's end a tick later (527), are 20 u off its October line at tick 600 and
  1,251 u off at 2,550. A teleport brings it back each time. Preview old timelines again.
* The game's sine and cosine changed in the last digit too, so even a run without a slide isn't bit-identical to an old one.

## Result

A tick is wrong when it ends more than 1/32 u, or 0.1 u/s, from the game's when started from the game's state the tick
before.

* surf_beginner, 4,263 ticks: no wrong ticks. Played from its first tick it stays within 0.03 u to the end. surf_year3000,
  1,072 ticks at up to 2338 u/s: no wrong ticks. Both are played by the updated game, and both are in
  `tests/predict.test.js`. **[measured]**
* Before the update, ten runs that played on a person, 13,798 ticks: 4 wrong ticks with the older rule. **[measured]**

The accuracy this supports is 1/32 u for a tick and 1 u after 300 ticks, on maps without the things below.

## Still wrong or unknown

* On surf_year3000, one to three ticks right after some teleports: the game applies ground friction and we don't.
  Cause not found. **[measured]**
* Displacements, props, moving brushes and map logic aren't modelled. surf_garden_h can't be predicted for that reason.
* Runs recorded before TASurf 1.0.1 with a knife out say `maxspeed 260` but ran at 250.
  `cut_runs fixture` with a MAXSPEED corrects it for a fixture; the runs themselves are left alone. **[measured]**

[sdk]: https://github.com/ValveSoftware/source-sdk-2013/blob/master/src/game/shared/gamemovement.cpp
[gm]: https://github.com/ValveSoftware/source-sdk-2013/blob/master/src/game/shared/gamemovement.cpp
[shared]: https://github.com/nillerusr/source-engine/blob/master/game/shared/cstrike/cs_shareddefs.cpp
[rules]: https://github.com/nillerusr/source-engine/blob/master/game/shared/cstrike/cs_gamerules.cpp
