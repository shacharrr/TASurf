# Making the replay bot move like a player

2026-12-29. Covers `plugin/scripting/tasurf/botmove.sp`. Labels: **[measured]** compared with runs CS:S played, **[code]** read
in source or in the game's own `server.dll`, **[assumed]** neither.

## Problem

Runs and previews play on a CS:S bot, and a bot doesn't jump like a player. The game ducks it on every jump until it
lands, which lifts its origin 8.5 u at once and changes which ramps and edges it hits. A route tuned on the bot is
wrong for a player, and a player's recording doesn't replay on it.

## What the sources say

* [`CheckJumpButton`][gm]: "if we weren't ducking, bots and hostages do a crouchjump programatically", when
  `player->IsBot()` and duck isn't held. **[code]**
* [`PlayerSolidMask`][gm]: a bot also collides with `CONTENTS_MONSTERCLIP`. **[code]**
* Adding only that crouch jump to the editor's movement makes the old bot runs match: most have no wrong tick from
  start to end. **[measured]**
* [`CCSBot::IsBot`][bot] simply returns true. It doesn't look at `FL_FAKECLIENT`, so clearing that flag, the first plan,
  can't work. **[code]**, also in the machine code of the current `server.dll`.

## Options

1. **Clear `FL_FAKECLIENT` during movement.** Doesn't work, see above.
2. **Hook `IsBot` with DHooks.** SourceMod 1.12's 64-bit package has no DHooks extension, and CS:S for Windows is 64-bit.
   **[code]** (the Linux package; **[assumed]** the same for Windows)
3. **Hold duck, or correct the position after the tick.** Holding duck starts a real duck, and a correction after the
   move can't undo what the ducked box already hit.
4. **Play runs on the person again** (`tas_bot 0`). Exact, but takes away editing while a run plays.
   Removed on 2026-12-29, once the bot was proven in game (below).
5. **Chosen: change the two branches.** Each is one byte in `server.dll`'s memory, never on disk:
   `je` to `jmp` in the jump, `mov cl, 1` to `mov cl, 0` in the mask. Everything else about the bot stays a bot.

It is found by signature with SourceMod's own functions. Each signature matches exactly once in the 64-bit `server.dll`
of 2026-12-28. **[code]** If either isn't found, neither is changed, and `tas_status` and the error log say so. The bytes
are put back when the plugin unloads.

TASurf runs offline or on a LAN with `-insecure`. Don't load it on a VAC server.

## The person can be in the bot's way

The first replay in game (surf_year3000, 2026-12-29) matched the recording bit for bit for 83 ticks, across a teleport, and
then stopped: the person was still standing where the recording had ended, in record mode, and the bot ran into them. Its
edge stopped 0.06 u from theirs. **[measured]** While a run plays on the bot, the plugin now gives the person the collision
group edit mode uses, which player movement passes through ([`CGameRules::ShouldCollide`][gr]). **[code]**

## Checked in game

2026-12-29, plugin 0.18.0 on 64-bit CS:S for Windows. `tas_status` says "the replay bot moves like a player". A recording on
surf_year3000 with a jump and two ducks (surf_year3000_rec_4, 1,072 ticks) replays on the bot `bit-identical`. The jump
lifts the bot 4.35 u in its first tick, as it did the person, without the bot's 8.5 u crouch. **[measured]**

surf_beginner_rec (4,263 ticks, 8 jumps, 19 ducks, 7 teleports) was recorded before the game's December update, so its replay
can't match it (`movement-accuracy.md`). Checked against the editor's movement instead, which only knows a player: no wrong
ticks. **[measured]**

Not checked yet: a brush only bots collide with (the second patch), and the bot passing through a person in record mode.

Previews and bot runs saved by plugins before 0.17 still hold the bot's jumps. Preview those timelines again.

[gm]: https://github.com/nillerusr/source-engine/blob/master/game/shared/cstrike/cs_gamemovement.cpp
[gr]: https://github.com/ValveSoftware/source-sdk-2013/blob/master/src/game/shared/gamerules.cpp
[bot]: https://github.com/nillerusr/source-engine/blob/master/game/shared/cstrike/bot/bot.h
