# CyberCross scripts

The gameplay half of CyberCross, written in redscript for Cyberpunk 2077 patch 2.5. The
scripts read the local player, hand the state to the core, and turn what the core reports
about the other players into characters standing in the player's own world. They never
touch the network: everything they know about it comes through the `CC_*` native functions
declared in `scripts/Native.reds`, which the plugin forwards to the core library.

Nothing here is saved by the mod itself. No field is `persistent`, no fact or quest state is
written, no keybind is added, and every spawned character is removed when the session ends
or the player leaves the world. One exception comes from the game: with the host clock on,
a guest's game time is moved to the host's time, and the game keeps the time of day in the
save, so a save made during or after a session carries the host's time.

## Files

All files are in `scripts/`, in the module `CyberCross` (the puppet code is in
`CyberCross.Remote`). The native declarations are at global scope, because the game binds
a native to the plugin's function by name and the plugin registers the bare names.

| File | Role |
| --- | --- |
| `Native.reds` | The native functions of the plugin. A contract file; not edited here. |
| `Constants.reds` | Field ids, flags, events and states of `cybercross_core.h`, under the same names. Redscript has no module constants, so each is a function: `CC_PF_AIMING()`. |
| `Settings.reds` | `CyberCrossSettings`, the one struct that holds every tuning number and every switch (radii, speeds, intervals, what is synchronised). `Defaults()` is the only place the values live. |
| `Text.reds` | `CCText`: every sentence shown to the player, in English, in one place so a language table can replace it later. |
| `Util.reds` | Logging through the core, the on-screen message helper (`CCShowMessage`), angle and quaternion helpers. |
| `Events.reds` | `CCEvent` (one decoded core event) and `CyberCrossModule`, the base class of every part that wants frames and events. |
| `LocalPlayerSampler.reds` | Reads position, velocity, yaw, pitch, health, stance flags, movement state, seat and vehicle state of the local player and pushes changed values to the core. |
| `CyberCrossSystem.reds` | The `ScriptableSystem`. Owns the session lifecycle and the frame loop, drains events, shows messages, carries out the intent armed in the main menu, and exposes `Host`, `JoinFromClipboard`, `Join`, `Leave`, `CopyInvite`, `TeleportToHost`, `IsActive`, `GetStatusText`. |
| `Menu.reds` | The menu entries: wraps the pause menu and the main menu controllers of the game, keeps the armed intent between screens (`CCUiState`), redraws the open menu when the state changes. |
| `Combat.reds` | `CyberCrossCombat`: weapon in hand, shots, damage between players and health, in both directions; the hooks into the game's shoot state and damage pipeline. |
| `Markers.reds` | `MapMarkers`: a minimap pin for every other player. |
| `HostClock.reds` | The host broadcasts its game time every few seconds; a guest corrects its clock when it drifts. Only when the session flag `CC_SET_HOST_CLOCK` is set. |
| `RemotePlayerManager.reds` | One `RemotePlayer` per player the core lists. Decides who gets a puppet (distance with hysteresis, freshness) and drives them every frame. Lets the other modules find a player and replace a puppet. |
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
4. Every module's `OnFrame`, in registration order: the remote player manager moves the
   puppets, the host clock sends or applies the time, the combat module sends the weapon,
   health and collected hits and brings the puppets' weapons and health in line, the markers
   module moves the pins.

While the state is "connecting" only steps 2 and 3 run, so the result of a join arrives.

### Seams

* A feature subclasses `CyberCrossModule` and registers itself with
  `system.RegisterModule(...)`. It receives `OnSessionStart`, `OnSessionEnd`, `OnFrame` and
  every `CCEvent`. Combat, markers and the host clock are modules.
* Menus call the public methods of `CyberCrossSystem` and read `GetStatusText()`.
  `GetSessionFlags()` / `SetSessionFlags()` carry the host's options; a hosted session starts
  with the flags of the core's `settings` configuration key (default: host clock only).
* `RemotePlayerManager.FindPuppet(id)`, `FindPlayer(id)`, `PlayerAt(i)` and `Respawn(id)` give
  the other modules the characters, and `CCIsRemotePuppet(entity)` tells any code whether a
  character is one of ours.
* The sampler leaves `CC_F_WEAPON` alone (it is written by `CC_OUT_EQUIP`, which the combat
  module sends) and only reads the weapon and health values the combat module needs.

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

## Menus

The entries are built on the game's own menu controllers and need no keybind, no extra UI
mod and no Codeware.

**Adding entries.** `PopulateMenuItemList` of `PauseMenuGameController` and of
`SingleplayerMenuGameController` is wrapped: the original runs first, then the mod appends its
lines with `ListController.PushData`. The lines are appended, so in the pause menu they sit
between "Exit to menu" and "Exit game", and in the main menu below "Credits". Putting them
higher would mean rebuilding the game's list.

**Dispatching them.** The game decides what a line does from the `action` of its
`PauseMenuListItemData`, an enum the mod cannot extend. The mod pushes its own subclass,
`CCMenuItemData`, which carries a command, and gives it an `action` that the controller it is
in does not handle: `QuickLoad` in the pause menu (its switch has no such case) and `Save` in
the main menu (neither the base nor the single-player controller handles it there). The game's
handler therefore does nothing for these lines, and the wrapped `OnMenuItemActivated`
(pause menu) and `HandleMenuItemActivate` (main menu) call it unchanged and then look for a
`CCMenuItemData` to carry out. Every wrapped method calls its original on every path. This
rests on two reading-of-the-script assumptions: that `PushData` accepts the subclass and that
the list item controller shows its `label`; both are checked in the list below.

**Pause menu** (a save is loaded; the entries follow the core's state):

| State | Entries |
| --- | --- |
| Offline | status, "Co-op: host a session", "Co-op: join from clipboard" |
| Connecting | status, "Co-op: leave session" |
| Hosting | status, "Co-op: copy invite", friendly fire (select to switch), "Co-op: leave session" |
| Joined | status, "Co-op: go to host", "Co-op: leave session" |
| Core not loaded | one line saying so; it does nothing |

The status line shows `GetStatusText()`, or the last problem while offline (for example "The
clipboard is empty").

**Main menu** (no save is loaded, the session system does not exist). "Co-op: host a session
once a save is loaded" and "Co-op: join from clipboard once a save is loaded" arm an *intent*
and show it ("Armed: will host once a save is loaded", with a line to cancel it). The invite
is read from the clipboard when the join is armed. The intent lives in `CCUiState`, an object
hung from the game's global blackboard definitions (`DebugDataDef`), the same place the
Cyberverse mod keeps its auto-continue flag, because those outlive the menu and the loaded
save. The session system checks for an intent while it idles, and
carries it out `intentDelay` (3 s) after the player has attached, so the player can choose the
entry, press Continue and be connected shortly after spawning. An intent is used once. If
the core is not loaded, the main menu shows one line saying so.

**Refreshing.** Whenever the session state changes (and after a line was chosen) the open menu
is rebuilt with the game's own `ShowActionsList`, a moment later and through the delay system
so that the list is never rebuilt inside the callback of one of its own items. The cursor
returns to the line it was on. Players joining or the ping changing do not trigger a redraw;
the status text is as fresh as the last state change.

## Weapons and combat

Each of the five switches in `Settings.reds` can turn a part off for this machine
(`syncWeapon`, `syncShots`, `syncDamage`, `syncHealth`, `showMarkers`); with one off nothing
of that kind is sent and what arrives is ignored.

**Weapon in hand.** The sampler reads the weapon in the right-hand slot every tenth of a
second. The slot keeps a holstered weapon, so the equipment state machine's blackboard value
decides whether it is drawn (0 equipped, 1 unequipping, 2 unequipped; fists count as empty).
When the drawn weapon changes, `CC_OUT_EQUIP` goes out with slot 0 and the TweakDB id, or 0
for none. On the other side the puppet gets the weapon through the transaction system
(`GiveItem`, `AddItemToSlot` into the right-hand slot, `RemoveItemFromSlot` to empty the
hand), as the game's own `EquipSavedLoadoutTask` does for characters. Only ids that are
weapon records in the local game are accepted. A new puppet starts from `CC_F_WEAPON` of the
core, so it is armed when it spawns after the equip message.

**Shots.** The wrapped `ShootEvents.OnEnter`, which runs for every shot of the local player
and for nobody else, sends `CC_OUT_FIRE` with the weapon, the weapon's position as the
origin and the point the player looks at (or the crosshair direction at `maxShotRange`) as
the target; at most one per `fireMinInterval`. On `CC_EV_FIRE` the puppet's weapon fires a
real projectile from the muzzle to the target with `WeaponObject.AI_ShootAt`, plus the
muzzle effect and the shoot animation event. This is the tail of the game's `AIWeapon.Fire`
without its target logic, which would need a threat in the character's target tracker, and
that would invite the character's own combat logic to fight. The puppet is not turned toward the target;
its weapon arm follows whatever its stock animation does.

**No damage from remote fire, ever.** `DamageSystem.PreProcess` is wrapped. A hit whose
instigator is one of the mod's characters is dropped by returning `false` before the original
runs (so the game's preparation of the hit, dodge and mitigation included, never touches the
player for it), so the game neither deals damage nor reacts, whoever it lands on. A hit on one of the
mod's characters gets `DealNoDamage`, in every mode and in addition to the invulnerable god
mode the characters spawn with.

**Damage between players, only with friendly fire.** The host's option decides
(`CC_SET_FRIENDLY_FIRE`, off by default, switchable by the host in the pause menu). When the
local player's attack lands on a character of the mod and the flag is on, the damage the attack would have
done (`attackComputed` after the game's own preparation, headshot, melee and explosive bits
included) is sent with `CC_OUT_HIT` instead of harming the character; several hits in one
frame are added into one message. On `CC_EV_HIT` the receiving player gets a `gameHitEvent`
queued on the damage system: the same construction the game uses for the car hitting the
player (`Attacks.CarHitPlayer`, flags `FriendlyFire` and `CanDamageSelf`). The wrapped
`PreProcess` recognises that event by its `AttackData` and puts the received number into
`attackComputed` before the pipeline continues, so armour, resistances, invulnerability, the
death menu and the Second Heart work as for any other damage. A received hit is ignored unless
the local copy of the flag is on, and is capped by `maxHitDamage`.

**Health.** The sampler's health percentage and the vitals state go out as `CC_OUT_HEALTH`
whenever the state changes, or the value changes by `healthStep` points at most every
`healthMinInterval`. The game has no downed state; the short wait of the Second Heart revive
is sent as "downed". On the other side the puppet's health pool is set to the percentage
(never below 1), so it shows on a scan or health bar. A dead player is shown by removing the
puppet's god mode and killing it (retried for up to 120 frames, because the god mode comes
off a little later), the body stays where it fell, and when the player is alive again the
puppet is replaced by a new one. Nothing else kills a puppet on purpose; a puppet found dead
while its player is alive (killed by something outside the mod) is replaced at once. The
body of a dead player is stripped of the weapon the other player chose first, so it cannot
be looted. Ragdolling without death is not looked at.

## Markers

Every other player gets a position pin through the game's `MappinSystem`
(`RegisterMappin`, `SetMappinPosition`, `UnregisterMappin`) with the stock definition
`Mappins.DefaultStaticMappin` and the stock `CustomPositionVariant`, so the minimap draws it
with its ordinary point-of-interest widget. The pin follows the position the core reports, so it
exists for players too far away to have a puppet, and is removed when the player leaves,
goes stale or the session ends.

The game's own leftover remote-player pieces exist in the scripts
(`gamedataMappinVariant.CPO_RemotePlayerVariant`, `Mappins.CPO_RemotePlayerMappinDefinition`,
`MappinSystem.RegisterRemotePlayerMappin`), but the minimap profile of that variant names
`multi\gameplay\gui\widgets\minimap\minimap_remote_player_mappin.inkwidget`, which is not in
any of the installed game's archives (checked by path hash against the archive indexes; the
in-world widget `multi\...\world_mappins\remote_player_mappin.inkwidget` is there). Using
the variant would need a wrap of the minimap's profile function and a new icon. The mod uses
the plain pin instead. Whether the world map screen lists such a pin depends on the game's
mappin group for the variant and has not been looked at beyond the scripts; the pin has no
player name, and a custom icon needs a game archive, which this mod does not ship.

## Settings

All of them are fields of `CyberCrossSettings` and are changed by editing `Defaults()` in
`Settings.reds`; nothing is saved and there is no menu for them. The options the host picks
(friendly fire, host clock) are not here: they are the core's `settings` configuration key
(a decimal number, `1` friendly fire, `2` host clock, default `2`), and the host can switch
friendly fire during a session from the pause menu.

| Field | Default | Effect |
| --- | --- | --- |
| `syncWeapon` | true | Send the weapon in hand; show the others' weapons |
| `syncShots` | true | Send shots; the others' puppets fire for show |
| `syncDamage` | true | Send and apply damage between players (needs the host's friendly fire) |
| `syncHealth` | true | Send health and death; show the others' |
| `showMarkers` | true | Minimap pins for the other players |
| `fireMinInterval` | 0.04 s | Shortest pause between two sent shots |
| `healthMinInterval`, `healthStep` | 0.25 s, 1 | Rate limit and smallest change of sent health |
| `maxHitDamage` | 5000 | Largest damage taken from one received hit |
| `maxShotRange` | 200 m | Longest aim distance of a shot |
| `intentDelay` | 3 s | Wait after loading before a main menu intent runs |
| `messageSeconds` | 4 s | How long a screen message stays |

The first-round numbers (radii, speeds, intervals) are described next to their fields.

## When something is wrong

* No script error is allowed to repeat every frame: the frame loop re-arms itself before it
  works, per-frame code checks every handle it uses, and each part that applies something
  to a puppet marks it as applied first, so a failing apply is not retried each frame (the
  one retry, killing a puppet to show a dead player, is capped at 120 frames).
* Every wrapped method calls its original on every path. The only call that is not passed
  on is the dropped hit from one of the mod's characters, which no longer runs the original
  `PreProcess` first.
* When the core is not loaded (`CC_IsReady()` false) the session system returns after one
  native call, the hooks find no active session and pass everything through, the menus show a
  single line saying so, and the game plays as it does without the mod.
* The mod writes nothing to the save: no persistent field, no fact, no saved stat modifier.

## Checklist for a running game

Everything in this file is unconfirmed in a running game. This list is ordered for one
machine, the game plus the headless bot (`cc-bot join <invite> --pattern follow`, and
`cc-bot` hosting for step 3), and takes about fifteen minutes. Keep
`red4ext/plugins/CyberCross/cybercross.log` open in a terminal (`tail -f`); the lines quoted
below start with `combat:` and `markers:`. A step that needs the bot to send something
(an equip, a shot, a hit, a health value) can only be done if the bot can send it; otherwise
leave it open for a two-player test, and say so in the report. Note platform, game patch and
loader versions with every result.

Start with the game at the main menu, a save available and the invite of a hosted bot (or
a stopped bot) at hand.

| # | Do | Expect | Settles |
| --- | --- | --- | --- |
| **Main menu, 3 min** | | | |
| 1 | Look at the main menu. Select Continue only after step 3. | Two or three lines starting with "Co-op:" below Credits, with the hint that co-op starts once a save is loaded. All the game's own lines are there and unchanged. | That a `PauseMenuListItemData` subclass can be pushed into the list and its label is drawn |
| 2 | Select "host a session once a save is loaded", then the cancel line. | The lines change at once to "Armed ..." with the cancel line, and back to the two choices. | That the list can be rebuilt from a delayed callback in the menu |
| 3 | With the invite of a hosting bot on the clipboard, choose "join from clipboard once a save is loaded" and press Continue. | After the save has loaded and about 3 s, "Connecting", then "Connected to the session"; the bot sees the player. | That a blackboard-definition field outlives the loading screen; the intent is carried out; clipboard read in the menu |
| **Pause menu, 3 min** | | | |
| 4 | Open the pause menu while joined. | Status line "Co-op: Joined, 2 players, N ms", "go to host", "leave session". "Go to host" moves the player next to the bot. Leave. | Entries per state; `TeleportToHost` |
| 5 | Offline: pause, select "host a session". Keep the menu open. | The status line changes from "Connecting" to "Hosting, 1 players" and the entries to "copy invite", friendly fire, "leave" without closing the menu. The invite is on the clipboard. | That the delay system runs while the pause menu is open; the redraw while open |
| 6 | Join the bot (`cc-bot join <invite> --pattern follow`). Reopen the pause menu. | "Hosting, 2 players"; a stand-in character appears and follows the bot; the log has `markers: pin placed for player 2`. | First-round puppet, plus the pin (step 14) |
| 7 | Select the friendly fire line twice. | The label flips between off and on each time; the bot receives a settings change. | Host-side `SetSessionFlags` |
| **Weapons, 3 min** | | | |
| 8 | Draw a rifle, holster it, draw a pistol, holster it. Watch the log. | `combat: weapon in hand sent: <id>` on each draw and `... sent: 0` on each holster; the bot sees the same. | That the equipment blackboard value (0, 1, 2) tracks drawing and holstering; the weapon in the slot persists while holstered |
| 9 | Fire a few shots at a wall. | `combat: shot sent` (debug level); the bot sees a Fire with the origin at the weapon and the target at the impact. | `ShootEvents.OnEnter` for the local player; the look-at point |
| 10 | The bot equips a weapon. | The stand-in holds it: `combat: gave player 2 the weapon <id>` and it is visible in the hand. The bot equipping nothing empties the hand. | Weapon through the transaction system on a stock NPC |
| 11 | The bot fires toward and past the player while the player stands in the line. | The stand-in's weapon flashes and a projectile flies toward the aimed point. The player's health and nearby NPCs' health do not change, no NPC reacts. | `AI_ShootAt` called directly, without the game's target logic; the dropped hits |
| **Damage and health, 3 min** | | | |
| 12 | Friendly fire off: shoot the stand-in. | No `hit on player` line, the stand-in is not hurt. Turn friendly fire on and shoot again: `combat: hit on player 2 sent, damage N` with N close to the weapon's damage; the stand-in is still not hurt. | Hits on the stand-in reach `PreProcess`; the damage read there is not zero |
| 13 | The bot sends a hit at the player, with friendly fire on, then off. | On: `hit from player 2 queued`, health drops, more with less armour; off: nothing. Let hits take the player to zero: the normal death flow runs, or the Second Heart. | The synthetic hit (`Attacks.CarHitPlayer`) is accepted by the damage pipeline and takes the sent number |
| 14 | The player takes damage from anything. The bot sends health 50, then dead, then alive. | `combat: health state sent` at the state changes. The stand-in's health bar or scan shows about half; then it falls dead; then a fresh stand-in appears. | The health pool write, the kill with the god mode removed, the replacement |
| **Pins and the rest, 2 min** | | | |
| 15 | Walk away from the bot. Open the world map. Make the bot leave. | The minimap shows a pin that follows the bot; it also shows beyond the 250 m of the stand-in; the pin is gone when the bot leaves. Note whether the world map shows it. | The mappin, the minimap widget, removal |
| 16 | Walk for two minutes in combat and in a vehicle with the session on. Exit to the main menu while joined, load again. | No error repeating in the loader's log; the frame rate is as without the mod; after loading, the menu entries and the session are in the expected state (offline, no leftover pins or stand-ins). | No repeating script error; clean teardown |
| 17 | Quit; rename the core library in `lib/`; start the game. | The game behaves as vanilla; the menus carry one line, "Co-op: CyberCross is not loaded", which does nothing. Restore the library. | The plugin-without-core case |

## What is not tested

The scripts compile against the game's script bundle (`tools/check-scripts.sh`) with
redscript 1.0.2 and with 0.5.32, which the macOS loader uses and which is stricter, each with
and without Codeware. They have never run in a game. Everything below is reasoned from the
decompiled scripts and is a guess until someone plays it.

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
* That the teleported flag reaches the other players. The sampler sets it for the one frame
  in which the position jump was seen; the core latches the bit until a state carrying it
  has gone out.

Natives

* That the engine binds the natives of `Native.reds` to the plugin's registrations. Both
  use the bare names (`CC_IsReady`), the way the loader's own examples do, but it has not
  been seen working. This is the first thing to confirm in a running game: if it fails,
  the mod does nothing or the game refuses to start.

Puppets

* What `PreventionSpawnSystem.RequestUnitSpawn` returns when it refuses a request. The game's
  own callers ignore the value, so no failure value is known; the spawner keeps the
  returned id as the ticket's id whatever it is. If a refusal returns an id the engine also
  uses for a real request, the wrapper of `SpawnRequestFinished` could swallow that result.
* That `TransactionSystem.RemoveItem` before the kill is enough to keep the weapon out of
  the body's loot.
* That `DamageSystem.PreProcess` already finds `attackComputed` set on the synthetic hit.
  When it is not, the relayed number is not put in and the hit runs with the attack
  record's own damage.
* That the per-frame cost of the loop (a new frame callback every frame, `GetMountedSlotName`
  while mounted, repeated blackboard lookups) is acceptable. Not measured.
* That "go to host" is safe while seated: it is refused with a message while the player is
  mounted in a vehicle.
* That `SetGameTimeBySeconds` is safe to call (it is skipped while paused, in combat and in
  a scene), and what time-gated quest logic does when the time jumps, including backwards.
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

Menus

* That the item list accepts a `PauseMenuListItemData` subclass and the item controller draws
  its `label` (the game only ever pushes the base class), and that the `PauseMenuAction`
  values chosen as inert (`QuickLoad` in the pause menu, `Save` in the main menu) really are
  ignored by the game's handlers there. A mistake in the second would load the last save or
  open the save screen instead of doing nothing.
* That `DelayCallback` with `isAffectedByTimeDilation` off fires while the pause menu holds
  the game, and that `ShowActionsList` from outside the activation callback is safe. If the
  delay system stops, the lines are only redrawn the next time the menu opens.
* That the object hung on `DebugDataDef` keeps its value from the main menu to the loaded
  game, and that `OnPlayerAttach` of the system comes late enough for an armed intent: the
  3 s delay is a guess.
* That `GetPlayerControlledObject().GetGame()` is valid in the main menu.
* The lines sit at the end of the list, between "Exit to menu" and "Exit game" in the pause
  menu; they are not placed anywhere else.

Weapons and combat

* That the equipment blackboard value (0 equipped, 1 unequipping, 2 unequipped) is what the
  scripts say it is, and that it is 2 for a holstered weapon of a freshly loaded save.
* That `TransactionSystem.AddItemToSlot` into the right-hand slot of a stock NPC draws the
  weapon (the notes of the reference projects say the engine owns draw and holster from
  there), that the puppet's own default weapon does not get in the way, and that cyberware
  arms and weapons with attachments or magazines come out acceptably (the item is given as a
  plain item id, without mods).
* That `WeaponObject.AI_ShootAt` with no target object and a static position fires a
  visible projectile and muzzle effect for a character that nothing else is steering, and
  that the weapon is attached when the shot arrives. Ammo, recoil and the animation of the
  arm are not handled.
* That the projectile of a puppet's shot ends up in `DamageSystem.PreProcess` with the puppet
  as instigator, and that dropping it there (and with it the hit reaction) is enough: status
  effects, bleeding and the like are not looked at.
* That hits of the local player on the stand-in reach `PreProcess` at all (it depends on
  the hit shapes staying when `DisableCollider` is called), and that
  `attackComputed.GetTotalAttackValue(Health)` after the game's preparation is the damage
  of the weapon without the target's armour. Melee and explosions are sent too, but only
  ranged attacks were read for this.
* That the synthetic hit built from `Attacks.CarHitPlayer` is accepted for a hit that has
  no real source, that the vehicle-impact record does not add its own effects (camera
  shake, knockdown), that the damage the player's own damage-dealing perks and the
  incoming-damage scaling apply to it matches what a stranger's shot would do, and that
  replacing the computed values in `PreProcess` takes.
* That `StatPoolsSystem.RequestSettingStatPoolValue` on the puppet's health pool is accepted
  while the god mode is on, that `NPCPuppet.Kill` works once the god mode is gone, and that a
  dead puppet removed through the spawner's release leaves nothing behind.
* That "Resurrecting" is the right stand-in for a downed player. The game has no such state.

Markers

* That `RegisterMappin` with `Mappins.DefaultStaticMappin` and `CustomPositionVariant`
  produces a pin the minimap draws, that moving it with `SetMappinPosition` each frame is
  cheap, and whether the world map shows it. The pin has no name and is the game's custom
  location look.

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

redscript 0.5.32's command line exits with status 0 even when the compilation failed, so
`tools/check-scripts.sh` cannot be trusted by its exit status with that version: read its
output for lines starting with `ERROR`.

Pass the directory of Codeware's scripts as the extra argument to compile the Codeware back
end. Codeware's own `UI`, `Localization` and `Reflection` scripts do not compile under
redscript 1.0.2 (they were written for 0.5), so a build that includes them reports their
errors; a copy without those directories compiles cleanly together with the mod.
