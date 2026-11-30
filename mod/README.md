# CyberCross scripts

The gameplay half of CyberCross, written in redscript for Cyberpunk 2077 patch 2.5. The
scripts read the local player, hand the state to the core, and turn what the core reports
about the other players into characters standing in the player's own world. They never
touch the network: everything they know about it comes through the `CC_*` native functions
declared in `scripts/Native.reds`, which the plugin forwards to the core library.

Nothing here is saved. No field is `persistent`, no fact or quest state is written, no
keybind is added, and every spawned character is removed when the session ends or the
player leaves the world.

## Files

All files are in `scripts/`, in the module `CyberCross` (the puppet code is in
`CyberCross.Remote`, the native declarations in `CyberCross.Native`).

| File | Role |
| --- | --- |
| `Native.reds` | The native functions of the plugin. A contract file; not edited here. |
| `Constants.reds` | Field ids, flags, events and states of `cybercross_core.h`, under the same names. Redscript has no module constants, so each is a function: `CC_PF_AIMING()`. |
| `Settings.reds` | `CyberCrossSettings`, the one struct that holds every tuning number (radii, speeds, intervals). `Defaults()` is the only place the values live. |
| `Util.reds` | Logging through the core, the on-screen message helper (`CCShowMessage`), angle and quaternion helpers. |
| `Events.reds` | `CCEvent` (one decoded core event) and `CyberCrossModule`, the base class of every part that wants frames and events. |
| `LocalPlayerSampler.reds` | Reads position, velocity, yaw, pitch, health, stance flags, movement state, seat and vehicle state of the local player and pushes changed values to the core. |
| `CyberCrossSystem.reds` | The `ScriptableSystem`. Owns the session lifecycle and the frame loop, drains events, shows messages, and exposes `Host`, `JoinFromClipboard`, `Join`, `Leave`, `CopyInvite`, `TeleportToHost`, `IsActive`, `GetStatusText`. |
| `HostClock.reds` | The host broadcasts its game time every few seconds; a guest corrects its clock when it drifts. Only when the session flag `CC_SET_HOST_CLOCK` is set. |
| `RemotePlayerManager.reds` | One `RemotePlayer` per player the core lists. Decides who gets a puppet (distance with hysteresis, freshness) and drives them every frame. |
| `RemotePlayer.reds` | One remote player and their puppet: spawn follow-up, one-time setup, movement. Also the `cybercrossRemoteId` marker field on `ScriptedPuppet`. |
| `PuppetSpawner.reds` | The spawn abstraction with its two back ends, plus the hook that routes the vanilla back end's results. |
| `PuppetRoster.reds` | The built-in list of character records remote players are shown as. |

## How a frame goes

`CyberCrossSystem` starts a loop when the player attaches to the world
(`OnPlayerAttach`) and stops it, with a full cleanup, when the player detaches. Offline it
wakes twice a second and returns after two native calls. During a session it re-arms itself
every frame with `DelaySystem.DelayCallbackNextFrame`. It re-arms before it does any work,
so a script fault inside a frame cannot end the loop.

Each frame while hosting or joined:

1. `LocalPlayerSampler.Sample`, then `CC_LocalCommit`.
2. `CC_Frame(dt)`; `dt` is real engine time, clamped to a quarter second.
3. All pending core events are decoded and dispatched: the system acts on state, peer and
   settings events, then every registered module sees the event.
4. Every module's `OnFrame`: the remote player manager moves the puppets, the host clock
   sends or applies the time.

While the state is "connecting" only steps 2 and 3 run, so the result of a join arrives.

### Seams for later rounds

* A new feature subclasses `CyberCrossModule` and registers itself with
  `system.RegisterModule(...)`. It receives `OnSessionStart`, `OnSessionEnd`, `OnFrame` and
  every `CCEvent`. Combat, chat and markers belong here.
* Menus call the public methods of `CyberCrossSystem` and read `GetStatusText()`.
  `GetSessionFlags()` / `SetSessionFlags()` carry the host's options.
* `RemotePlayerManager.FindPuppet(id)` gives combat the puppet of a player, and
  `CCIsRemotePuppet(entity)` tells any code whether a character is one of ours.
* The sampler leaves `CC_F_WEAPON` alone (it is written by `CC_OUT_EQUIP`) and sends no
  equip, fire, hit or health messages; those are combat's job.

## Puppets

`PuppetSpawner` has two back ends, chosen once at startup:

* **Codeware** (`DynamicEntityPuppetSpawner`), compiled only when the Codeware scripts are
  part of the build (`@if(ModuleExists("Codeware"))`). Uses `DynamicEntitySystem` with
  `persistState` and `persistSpawn` off, `alwaysSpawned` on, and the tag `CyberCross.Puppet`,
  which also serves as a sweep on shutdown.
* **Vanilla** (`VanillaPuppetSpawner`). `PreventionSpawnSystem.RequestUnitSpawn` creates any
  character record at a transform and reports the entity through
  `PreventionSpawnSystem.SpawnRequestFinished`. A `@wrapMethod` on that function claims the
  results of requests made here and keeps them away from the prevention system, which
  would otherwise register the character as a police unit. Removal is `RequestDespawn`.
  `forceVanillaSpawner` in the settings selects it even when Codeware is installed.

The character is taken from `PuppetRoster`: a short list of ordinary NPC records per body
type, every name checked against the installed game's TweakDB. **This is a placeholder for real
appearance sync.** Every remote player looks like a stock citizen of the right body type.
A peer's requested record is honoured only when it is in the list.

After spawn each puppet gets: the `neutral` attitude group; the `Invulnerable` god mode
(source `CyberCross`); the reaction preset `ReactionPresets.NoReaction`; its collider
disabled; and the `cybercrossRemoteId` field.

Movement follows the pose the core interpolated for this frame:

* Close to the pose, the puppet is sent an `AIMoveToCommand` with the gait (walk, run,
  sprint) that matches the remote player's speed, aimed slightly ahead of the pose. A new
  command is sent only when the target moved, the gait changed or the old command ended.
* It is teleported with `AITeleportCommand` plus `ForceTickNextFrame` when the pose is far
  away, when `CC_F_SNAP` or the teleported flag is set, when the height differs a lot,
  when the remote player is in the air, in water, climbing or in a vehicle, when the puppet
  stays behind for a second, or when its move commands fail twice in a row.
* A puppet standing still is turned toward the remote player's yaw in steps.

## What is not tested

The scripts compile against the game's script bundle (`tools/check-scripts.sh`, redscript
1.0.2), with and without Codeware. They have never run in a game. Everything below is
reasoned from the decompiled scripts and is a guess until someone plays it.

Frame loop and lifecycle

* That `DelayCallbackNextFrame` keeps firing every frame during slow motion and when menus
  open. If the delay system pauses with the game, the local player is not sampled while a
  pause menu is open and other players see them frozen.
* That `PlayerAttachRequest` and `PlayerDetachRequest` reach the system exactly when
  expected, and that no detach happens during ordinary play (fast travel, braindance,
  Johnny sequences). A stray detach ends the session.
* That the system is created for a loaded save and found by the name
  `CyberCross.CyberCrossSystem`.

Local sampling

* The sign and unit of the camera pitch (`FPPCameraComponent.GetLocalOrientation`) and the
  yaw convention of `Quaternion.ToEulerAngles`. The scripts assume up is positive and that
  the game's yaw is counter-clockwise from +Y; both only have to agree with
  `AITeleportCommand.rotation`.
* That `gamePuppet.GetVelocity` reports the player's real velocity on foot. When it
  reports zero the scripts fall back to the change of position.
* The mapping of state machine values to flags and movement states: scene tiers 3 to 5 as
  "in a scene", any non-zero swimming state as swimming, the detailed locomotion states for
  air, climbing and sliding. Walk, jog and sprint are separated by speed thresholds
  (2.3 and 5 m/s) that were not measured.
* Seat indexes (the position of the seat in the vehicle record's seat list) and the vehicle
  angular velocity derived from successive orientations.
* That the teleported flag, held for a tenth of a second, reaches the other players.

Puppets

* That `PreventionSpawnSystem.RequestUnitSpawn` works for a non-police record, when no wanted
  level is active, and at an arbitrary position. It may refuse positions off the navmesh or
  in view of the player.
* That the wrap of `SpawnRequestFinished` is called by the engine by script name, so the
  results do reach the claim. If not, vanilla puppets never become ready and time out.
* That `RequestDespawn` removes characters the prevention system never registered. If it
  does not, puppets stay in the world until the engine removes them.
* That the engine's prevention spawner does not despawn the puppets on its own (for
  example when it tears down its units).
* That the chosen records spawn as plain NPCs: that they walk, are visible, are not shoved
  into a crowd system, and look acceptable.
* That `neutral` is an attitude group the engine knows, and that it makes the puppet
  non-hostile and shootable without the weapon safety lock. Whether bystanders still flee
  from a neutral puppet that stands in gunfire.
* That the reaction preset change takes effect. It is only read when the reaction
  component re-evaluates, so an early reaction may be missed.
* That `AITeleportCommand` and `AIMoveToCommand` are executed for these puppets at all, and
  that `rotation` is in degrees. The notes of the reference projects say the teleport route
  works with `ForceTickNextFrame`; the move command is not covered by them.
* How the stock locomotion looks when driven this way: start and stop animations are off,
  strafing is not represented, jumping, crouching and aiming have no animation at all.
* Whether the collider flag lets the real player walk through a puppet, and whether
  puppets block doors, elevators or cutscenes.
* The cost of 20 or so script calls per remote player per frame. It has not been measured.
* Puppets of players in vehicles are teleported to the vehicle's position and shown
  walking in place. Seating them is a later round.

Clock

* That `GameTime.GetSeconds` is the absolute game time in seconds, as `SetGameTimeBySeconds`
  expects, and that setting the clock does not disturb quests that are waiting on the time.
  The threshold is 30 game seconds.
* Weather is not synchronised.

Messages

* That the warning slot of the `UI_Notifications` blackboard shows the text as expected,
  also in vehicles and menus.

## Checking the scripts

```
REDSCRIPT_CLI=/path/to/redscript-cli \
CP2077_BUNDLE="/path/to/Cyberpunk 2077/r6/cache/final.redscripts" \
tools/check-scripts.sh [extra script dir ...]
```

Pass the directory of Codeware's scripts as the extra argument to compile the Codeware back
end. Codeware's own `UI`, `Localization` and `Reflection` scripts do not compile under
redscript 1.0.2 (they were written for 0.5), so a build that includes them reports their
errors; a copy without those directories compiles cleanly together with the mod.
