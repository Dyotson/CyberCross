# CyberCross scripts

The gameplay half of CyberCross, written in redscript for Cyberpunk 2077 patch 2.5. The
scripts read the local player, hand the state to the core, and turn what the core reports
about the other players into characters standing in the player's own world. They never
touch the network: everything they know about it comes through the `CC_*` native functions
declared in `scripts/Native.reds`, which the plugin forwards to the core library.

Nothing here is saved by the mod itself. No field is `persistent`, no fact or quest state is
written, no keybind is added, and every spawned character is removed when the session ends
or the player leaves the world. One exception comes from the game: with the host clock on,
a guest's time of day is moved to the host's, and the game keeps the time in the save, so a
save made during or after a session carries that time of day (on the guest's own date).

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
| `Events.reds` | `CCEvent`: one decoded core event. |
| `LocalPlayerSampler.reds` | Reads position, velocity, yaw, pitch, health, stance flags, movement state, seat and vehicle state of the local player and pushes changed values to the core. |
| `CyberCrossSystem.reds` | The `ScriptableSystem`. Owns the session lifecycle and the frame loop, drains events, shows messages, carries out the intent armed in the main menu, and exposes `Host`, `JoinFromClipboard`, `Join`, `Leave`, `CopyInvite`, `TeleportToHost`, `IsActive`, `GetStatusText` and `PumpFromMenu`, which the pause menu calls to keep the session going. |
| `Menu.reds` | The menu lines: wraps the pause menu and the main menu controllers of the game, keeps the armed intent between screens (`CCUiState`), and runs a timer of its own (an ink animation on a hidden widget) that keeps the session going and rewrites the open menu's lines. |
| `Combat.reds` | `CyberCrossCombat`: weapon in hand, shots, damage between players and health, in both directions; the hooks into the game's shoot state and damage pipeline. |
| `Markers.reds` | `MapMarkers`: a marker that rides on each stand-in character. |
| `HostClock.reds` | The host broadcasts its game time every few seconds; a guest brings its time of day to the host's. Only when the session flag `CC_SET_HOST_CLOCK` is set. |
| `RemotePlayerManager.reds` | One `RemotePlayer` per player the core lists. Decides who gets a puppet (distance with hysteresis, freshness) and drives them every frame. Lets the other parts find a player and replace a puppet. |
| `RemotePlayer.reds` | One remote player and their puppet: spawn follow-up, one-time setup, movement. Also the `cybercrossRemoteId` marker field on `ScriptedPuppet`. |
| `PuppetSpawner.reds` | The spawn abstraction with its two back ends, plus the hook that routes the vanilla back end's results. |
| `PuppetRoster.reds` | The built-in list of character records remote players are shown as. |

## How a frame goes

`CyberCrossSystem` starts a loop when the player attaches to the world
(`OnPlayerAttach`) and stops it when the player detaches, taking every character and marker
out of the world (see "A session through a load" for what happens to the session). Offline it
wakes twice a second and returns after two native calls. During a session it wakes every
frame. Each round is a `DelaySystem.DelayCallback` with a delay of 0.001 s in real time,
asked for again at the start of the round. `DelayCallbackNextFrame` is not used: one asked
for from inside another next-frame callback never fires in game 2.5, which stopped the loop
after its first round. The next round is asked for before the work is done, so a script
fault inside a frame cannot end the loop.

Each frame while hosting or joined:

1. `LocalPlayerSampler.Sample`, then `CC_LocalCommit`.
2. `CC_Frame(dt)`; `dt` is real engine time, clamped to a quarter second.
3. All pending core events are decoded and dispatched: the system acts on state, peer and
   settings events, and the remote players, the combat part and the host clock each see
   the events they care about.
4. The parts are called one by one, in this order, by the system: the remote player manager
   moves the stand-in characters, the host clock sends or applies the time, the combat part
   sends the weapon, health and collected hits and brings the stand-ins' weapons and health
   in line, the markers part places and removes the markers.

While the state is "connecting" only steps 2 and 3 run, so the result of a join arrives.

The delay system does not run while the pause menu is open, so the loop stands still then.
The menu keeps time with its own timer and calls `CyberCrossSystem.PumpFromMenu()`, which
takes in what the core reports and acts on state changes; nothing is sampled and no
stand-in moves until the game runs again.

### A session through a load

Loading a save takes the player out of the world and creates a new session system. A death
does the same once the player picks "load last checkpoint". The first runs lost the session
there: the dead player had to join again, and a host who died ended it for everybody.

The core runs the session on a thread of its own and does not need the game for it (a
player sat in the death menu for fifty seconds and stayed connected). So when the player
leaves the world while hosting or joined, the scripts remove what they put into the world
but do not leave the session: `CCUiState` notes that a session is kept, with the host's
options, which the core cannot be asked for. The system of the loaded game finds the core
still in a session and takes it up (`Resume`): it waits for the world like an armed intent
does, throws away what the core queued meanwhile (shots and hits of the life before must
not be played now; only an announcement of the host's options is kept), starts its parts
as for a new session and says "Back in the session". The other players see that player
stand still, go, and come back; a dead player's body is replaced by a living character.

A kept session ends when the main menu opens (the menu's code leaves it), when the game
quits (the plugin shuts the core down), or when the player chooses "leave". If it ended by
itself during the load, the player is told once. Confirmed on Linux for a host and for a
guest, each after a death by friendly fire, and on macOS for a host.

### Seams

* The parts driven by the session system (remote players, host clock, combat, markers) are
  plain classes with no common base class. The system holds one of each and calls them
  by name (`OnFrame` and, where they need it, session start, session end and events). A new
  part is added to the system's list of calls by hand. There is no base class and no
  registration, because of the doubled-class problem in "Lessons from the first runs".
* Menus call the public methods of `CyberCrossSystem` and read `GetStatusText()`.
  `GetSessionFlags()` / `SetSessionFlags()` carry the host's options; a hosted session starts
  with the flags of the core's `settings` configuration key (default: host clock only).
* `RemotePlayerManager.FindPuppet(id)`, `FindPlayer(id)`, `PlayerAt(i)` and `Respawn(id)` give
  the other parts the characters, and `CCIsRemotePuppet(entity)` tells any code whether a
  character is one of ours.
* The sampler leaves `CC_F_WEAPON` alone (it is written by `CC_OUT_EQUIP`, which the combat
  part sends) and only reads the weapon and health values the combat part needs.

## Puppets

`PuppetSpawner` has two back ends, chosen once at startup:

* **Codeware** (`DynamicEntityPuppetSpawner`), compiled only when the Codeware scripts are
  part of the build (`@if(ModuleExists("Codeware"))`). Uses `DynamicEntitySystem` with
  `persistState` and `persistSpawn` off, `alwaysSpawned` on, and the tag `CyberCross.Puppet`,
  which also serves as a sweep on shutdown. Confirmed on Linux with redscript 0.5.32 and
  Codeware 1.21.6, and on macOS with the Codeware of the loader port. Codeware 1.21.6 does
  not compile under redscript 1.0.2.
* **Vanilla** (`VanillaPuppetSpawner`). `PreventionSpawnSystem.RequestUnitSpawn` creates any
  character record at a transform and reports the entity through
  `PreventionSpawnSystem.SpawnRequestFinished`. A `@wrapMethod` on that function claims the
  results of requests made here. `forceVanillaSpawner` in the settings selects it even when
  Codeware is installed. The system is made for the police, and two of its habits are
  worked around, both found in the game:
  * It does not place a character where the player is looking. Six requests in a row stayed
    unanswered while the player faced the spot, and the next was answered within a second
    of the camera turning away. So a place in front of the camera is swapped for one just
    behind it (`HiddenPlace`), and `RemotePlayer` puts every new character on its pose once.
  * It does not remove a character that stands near the player: `RequestDespawn` left one
    standing for minutes, also out of sight and with the spawner switched on. The entity is
    destroyed directly (`EntityGameInterface.Destroy`), after which the spawner's own count
    of units was right again.

  With both, the vanilla back end did in the game what the Codeware one does (Linux, two
  games): a stand-in appears about a tenth of a second after it is asked for and is gone at
  once when its player leaves. Codeware is optional.

The character is taken from `PuppetRoster`: a short list of ordinary NPC records per body
type, every name checked against the installed game's TweakDB. **This is a placeholder for real
appearance sync.** Every remote player looks like a stock citizen of the right body type.
A peer's requested record is honoured only when it is in the list. A spawn request that
does not finish is given up after 5 seconds (`spawnTimeout`) and asked again.

After spawn each puppet gets: the `neutral` attitude group; the `Immortal` god mode
(source `CyberCross`); its reactions switched off; its collider disabled; and the
`cybercrossRemoteId` field.

**God mode.** The game has two modes that keep a character from dying. `Invulnerable` also
refuses every write to the health, including the mod's own, which shows the player's health
on the character: the value stayed at 100 (seen in the game). `Immortal` lets the health be
set and only keeps it from running out. Damage does not reach the character either way,
because the damage hook takes it out of every hit on a stand-in.

**Collider.** The game works out a character's collision again whenever its posture changes,
and after a fall it switches the collision on whatever was asked before. The mod asks
through the game's own switch (`NPCPuppet.DisableCollision`) and wraps
`NPCPuppet.UpdateCollisionState` to keep a stand-in without collision. A stand-in that is
thrown down (a car, an explosion) is not steered until it is up again. Neither was provoked
in a test.

**Reactions.** The stand-ins are ordinary citizens, and a citizen ducks, cowers or runs when
shots fall: at the first shots one ducked to the ground at the shooter's feet. Three things
now keep it calm (`SetupPuppet`): its record is pointed at `ReactionPresets.NoReaction`, the
reaction component is told to take that preset as its own (it does not read it from the
record again), and the component is disabled. After that a stand-in stayed calm under fire
(confirmed on Linux).

**Weapon safety.** The game counts a stand-in as a friend, and the player will not point a
weapon at a friend. With friendly fire on, the combat part makes the stand-in neutral to the
local player and puts the game's status effect for exempt targets
(`BaseStatusEffect.IgnoreWeaponSafe`) on it; a trace showed the game's "aiming at a friend"
flag stays off while aiming at it. With friendly fire off the stand-in is made a friend of
the player, and the game then lowers the weapon whenever it points at the stand-in and does
not fire (confirmed on Linux; the game does this only while the player is not in combat).
Shots fired past a stand-in and swept across it sent nothing and hurt nobody.

Misses seen in the first tests had ordinary causes, not the mod: the bullets of a smart
weapon without a lock fly off in arcs, the game blocks shots at arm's length from a
character, and one shot through a scope simply missed. Smart weapons were not seen to lock
on a stand-in; that is open.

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

The lines are built on the game's own menu controllers and need no keybind, no extra UI
mod and no Codeware.

**Room.** The main menu has room for one extra line (above the expansion banner), the pause
menu for three, and a line longer than 26 characters wraps. So each line is a state and an
action at once, and none is longer than 26 characters. Leaving is always the second line, so
that after leaving, the line under the pointer is not the game's own "quit".

**Adding lines.** `PopulateMenuItemList` of `PauseMenuGameController` and of
`SingleplayerMenuGameController` is wrapped: the original runs first, then the mod appends its
lines with `ListController.PushData`. Putting them higher would mean rebuilding the game's
list.

**Dispatching them.** The game decides what a line does from the `action` of its
`PauseMenuListItemData`, an enum the mod cannot extend. The mod pushes its own subclass,
`CCMenuItemData`, which carries a command, and gives it an `action` that the controller it is
in does not handle: `QuickLoad` in the pause menu (its switch has no such case) and `Save` in
the main menu (neither the base nor the single-player controller handles it there). The game's
handler therefore does nothing for these lines, and the wrapped `OnMenuItemActivated`
(pause menu) and `HandleMenuItemActivate` (main menu) call it unchanged and then look for a
`CCMenuItemData` to carry out. Every wrapped method calls its original on every path. That the
subclass is accepted and its label drawn is confirmed on Linux; that the two inert actions
are ignored by the game's handlers rests on reading the scripts.

**Pause menu** (a save is loaded; the lines follow the core's state):

| State | Lines |
| --- | --- |
| Offline | "Co-op: host a session", "Co-op: join from clipboard" (after a failed choice the second line shows the problem, for example "Co-op: no invite copied") |
| Connecting | "Co-op: cancel connecting" |
| Hosting | "Co-op: copy invite (N/8)", "Co-op: leave session", "Co-op: friendly fire off" (or "on"; choosing it switches it) |
| Joined | "Co-op: go to host", "Co-op: leave (N/8, P ms)" |
| Core not loaded | "Co-op: not loaded"; it does nothing |

N is the number of players and P the ping in milliseconds (left out above 999).

**Main menu** (no save is loaded, the session system does not exist; the main menu has its
own world with a player, in which nothing may start). One line, "Co-op: off". Choosing it
steps to "Co-op: host on load", then to "Co-op: join on load" (only if the clipboard holds an
invite, which is read at that moment; otherwise the line reads "Co-op: no invite copied" and
the state is off), then back to off. The armed state is an *intent*, kept in `CCUiState`,
an object hung from the game's global blackboard definitions (`DebugDataDef`), the same
place the Cyberverse mod keeps its auto-continue flag, because those outlive the menu and
the loaded save. The session system checks for an intent while it idles, waits until no menu
is open, and carries it out `intentDelay` (3 s) after the player has attached. An intent is
used once. If the core is not loaded, the main menu shows one line saying so.

**Refreshing.** The menu has its own timer: a short ink animation (0.2 s) on a hidden widget
of its own, whose end is the tick. Each tick, in the pause menu, calls
`CyberCrossSystem.PumpFromMenu()` and then rewrites the lines in place, so hosting
completing, the player count rising and the friendly fire label flipping show while the menu
stays open. The rewrite is not done inside the activation callback of one of its own lines.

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
core, so it is armed when it spawns after the equip message. Confirmed on Linux with two
games: a weapon drawn in one game appears in the stand-in's hand in the other.

**Shots.** The wrapped `ShootEvents.OnEnter`, which runs for every shot of the local player
and for nobody else, sends `CC_OUT_FIRE` with the weapon, the weapon's position as the
origin and the point the player looks at (or the crosshair direction at `maxShotRange`) as
the target; at most one per `fireMinInterval`. On `CC_EV_FIRE` the puppet's weapon fires a
real projectile from the muzzle to the target with `WeaponObject.AI_ShootAt`, plus the
muzzle effect and the shoot animation event. This is the tail of the game's `AIWeapon.Fire`
without its target logic, which would need a threat in the character's target tracker, and
that would invite the character's own combat logic to fight. The puppet is not turned toward the target;
its weapon arm follows whatever its stock animation does. Confirmed on Linux with two
games: the shots are relayed and the other game plays them on the stand-in, seen in the
logs of both sides (not judged by eye).

**No damage from remote fire, ever.** `DamageSystem.PreProcess` is wrapped. A hit whose
instigator is one of the mod's characters is dropped by returning `false` before the original
runs (so the game's preparation of the hit, dodge and mitigation included, never touches the
player for it), so the game neither deals damage nor reacts, whoever it lands on. A hit on one of the
mod's characters gets `DealNoDamage` and `DisableNPCHitReaction` in every mode, so it
neither hurts the character nor makes it flinch or fall. An attack that kills outright (a
finisher, a perk) is stopped in `ProcessInstantKill`, which is wrapped for that.

**No police.** The game counts hurting a citizen as a crime, and the stand-ins are
citizens' records: in the first friendly fire tests a few hits gave the shooter a wanted
level and the police killed him. `PreventionSystem.ShouldPreventionSystemReactToAttack` is
wrapped and answers no for a stand-in, and so are the two places that make bystanders
witnesses (`ScriptedPuppet.HandleStimsOnHit` for a blow, `ReactionManagerComponent.OnVehicleHit`
for a car). After that, hits and kills left the wanted level at zero (confirmed on Linux).

**Damage between players, only with friendly fire.** The host's option decides
(`CC_SET_FRIENDLY_FIRE`, off by default, switchable by the host in the pause menu). When the
local player's attack lands on a character of the mod and the flag is on, the damage the attack would have
done (`attackComputed` after the game's own preparation, headshot, melee and explosive bits
included) is sent with `CC_OUT_HIT` instead of harming the character; several hits in one
frame are added into one message. On `CC_EV_HIT` the receiving player gets a `gameHitEvent`
queued on the damage system, built after the game's own hits that damage the player through
his own instigator (flags `FriendlyFire` and `CanDamageSelf`). The attack record is
`Attacks.Bullet_GameEffect`, a plain bullet. The first version used the record of the car
hitting the player (`Attacks.CarHitPlayer`); with it the one hit that was tested threw the
victim to the ground. The wrapped
`PreProcess` recognises that event by its `AttackData` and puts the received number into
`attackComputed` before the pipeline continues, so armour, resistances, invulnerability, the
death menu and the Second Heart work as for any other damage. A received hit is ignored unless
the local copy of the flag is on, and is capped by `maxHitDamage`.

Only an attack with a weapon, a fist or an explosive is relayed, and only when it lands on
the character that stands for a living player right now. A car that bumps a stand-in and
the fall of a body are hits too, with numbers the game works out later in its pipeline;
they are left out. So is a hit on a body: the body of a dead player, or a character the
game has not taken away yet, still carries the player's number.

Confirmed on Linux between two games and from a Linux game onto a Mac player: melee and
bullet hits are relayed and applied, the victim's health drops by the sent number and the
victim stays on its feet (the knockdown of the first version came from the car record). A
player was killed this way in both directions and got the game's own death screen.

Known limits. The number is read before the game's own damage stage, which never runs for
a hit that does no damage, so it is the weapon's base damage with the game's random spread
(0.9 to 1.1): critical hits, perk and cyberware bonuses are not in it. On the receiving
side the hit carries no weapon, and the game applies the victim's armour only to hits that
do. A weapon that makes its target bleed or burn does so to the stand-in, and every tick is
relayed as a small hit.

**Health.** The sampler's health percentage and the vitals state go out as `CC_OUT_HEALTH`
whenever the state changes, or the value changes by `healthStep` points at most every
`healthMinInterval`; a death is sent with zero. On the other side the puppet's health pool
is set to the percentage (never below 1), so it shows on a scan or health bar (confirmed on
Linux, also for a Mac player; see "God mode" under Puppets for what it took). What the
player said last stands: a new character takes the core's copy only for a player who has
not announced anything yet, because that copy can be a moment behind (a character made
right after its player came back to life showed the health of the death until the next
change).

A dead player is shown by removing the puppet's god mode and killing it (retried for up to
120 frames), the body stays where it fell, and when the player is alive again the puppet is
replaced by a new one. Confirmed on Linux and for a Mac player. Nothing else kills a puppet
on purpose; a puppet found dead while its player is alive is replaced at once. The body is
stripped of the weapon the other player chose first; whatever the citizen's record carries
can still be looted. The game has no downed state: with the Second Heart implant it reports
"dead" for about three seconds and then "resurrecting", which is sent as "downed"; what the
others see of that was not tested.

## Host clock

The host announces its game time every `worldTimeInterval` seconds. The game's clock counts
seconds since the start of the save, days included, and two saves are days apart, so a
guest compares and moves only the part within the day and keeps its own date. Forward is
the direction the game itself moves a clock in. A guest that is up to `clockBackTolerance`
(fifteen game minutes) ahead is left alone: the host's clock stops in its pause menu, so
every visit there puts the guests ahead by that much. Beyond that the guest goes back,
except across its own midnight, where it goes on to the same time of day instead. Nothing
is moved while a menu is open, in combat or in a scene. Confirmed on Linux and on a Mac
guest; when the host loads an older save, the guests follow its time back.

## Markers

Every other player who has a stand-in character gets a marker that rides on that character
(`MappinSystem.RegisterMappinWithObject`, stock definition `Mappins.DefaultStaticMappin`,
stock `CustomPositionVariant`). It is removed with the character, when the player leaves or
goes stale, or when the session ends; a new character gets a new marker. Because the marker
belongs to the character, a player too far away to have one (beyond about 250 m) has no
marker.

**Why not position pins.** The first version placed pins at a position
(`RegisterMappin`, `SetMappinPosition`), which also marked far players. The game writes such
pins into its saves: one made during a session came back from an autosave as a pin nobody
owns. Markers on the stand-in characters were not saved: a save made during a session was
loaded again in a fresh start with no marker and no character in it.

**Confirmed on Linux:** the marker shows on the HUD, on the minimap and on the world map;
on macOS on the HUD and the minimap. The marker has no player name, and a custom icon needs
a game archive, which this mod does not ship.

The game's own leftover remote-player pieces exist in the scripts
(`gamedataMappinVariant.CPO_RemotePlayerVariant`, `Mappins.CPO_RemotePlayerMappinDefinition`,
`MappinSystem.RegisterRemotePlayerMappin`), but the minimap profile of that variant names
`multi\gameplay\gui\widgets\minimap\minimap_remote_player_mappin.inkwidget`, which is not in
any of the installed game's archives (checked by path hash against the archive indexes; the
in-world widget `multi\...\world_mappins\remote_player_mappin.inkwidget` is there). Using
the variant would need a wrap of the minimap's profile function and a new icon. The mod uses
the stock definition instead.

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
| `showMarkers` | true | Markers on the other players' stand-in characters |
| `fireMinInterval` | 0.04 s | Shortest pause between two sent shots |
| `healthMinInterval`, `healthStep` | 0.25 s, 1 | Rate limit and smallest change of sent health |
| `maxHitDamage` | 5000 | Largest damage taken from one received hit |
| `maxShotRange` | 200 m | Longest aim distance of a shot |
| `clockThreshold`, `clockBackTolerance` | 30, 900 game s | How far the host's time of day must be ahead before a guest moves forward, and how far a guest may be ahead before it moves back |
| `intentDelay` | 3 s | Wait after loading before a main menu intent runs, or a kept session is taken up |
| `messageSeconds` | 4 s | How long a screen message stays |

The first-round numbers (radii, speeds, intervals) are described next to their fields.

## When something is wrong

* No script error is allowed to repeat every frame: the frame loop re-arms itself before it
  works, per-frame code checks every handle it uses, and each part that applies something
  to a puppet marks it as applied first, so a failing apply is not retried each frame (the
  one retry, killing a puppet to show a dead player, is capped at 120 frames).
* Every wrapped method calls its original on every path, except where the point of the wrap
  is that the game must not do something to or about one of the mod's characters: the
  dropped hit from one (`PreProcess`), the instant kill of one, the report of a crime
  against one to the police and to bystanders, and the finished spawn request of one.
* When the core is not loaded (`CC_IsReady()` false) the session system returns after one
  native call, the hooks find no active session and pass everything through, the menus show a
  single line saying so, and the game plays as it does without the mod.
* The mod writes nothing to the save: no persistent field, no fact, no saved stat modifier.

## Checklist for a running game

This list is ordered for one machine, the game plus the headless bot
(`cc-bot join <invite> --pattern follow`, and `cc-bot` hosting for step 3), and takes about
fifteen minutes. Keep `red4ext/plugins/CyberCross/cybercross.log` open in a terminal
(`tail -f`); the lines quoted below start with `combat:` and `markers:`. A step that needs
the bot to send something (an equip, a shot, a hit, a health value) can only be done if the
bot can send it; otherwise leave it open for a two-player test, and say so in the report.
Note platform, game patch and loader versions with every result.

The last column says where a step stands. **Confirmed on Linux** means seen in a running game
(game 2.5 under Proton, RED4ext 1.31.1; redscript 1.0.2 without Codeware, or redscript 0.5.32 with
and without Codeware 1.21.6; the headless player, and for steps 6 to 17 also two real games);
**open** means not tried or not seen yet. Every step is open on Windows; for macOS see the
note under the table.

Start with the game at the main menu, a save available and the invite of a hosted bot (or
a stopped bot) at hand.

| # | Do | Expect | Settles | State |
| --- | --- | --- | --- | --- |
| **Main menu, 3 min** | | | | |
| 1 | Look at the main menu. | One line, "Co-op: off", above the expansion banner. All the game's own lines are there and unchanged. | That a `PauseMenuListItemData` subclass can be pushed into the list and its label is drawn | Confirmed on Linux |
| 2 | Choose the line twice, then a third time. | "Co-op: host on load", then "Co-op: join on load" if the clipboard holds an invite (otherwise "Co-op: no invite copied"), then "Co-op: off". | The line rewrites itself in place | Confirmed on Linux |
| 3 | With the invite of a hosting bot on the clipboard, choose the line until it reads "Co-op: join on load" and press Continue. | After the save has loaded and a few seconds, "Connecting", then "Connected to the session"; the bot sees the player. Nothing starts in the main menu's own world. | That the intent outlives the loading screen and waits until no menu is open; clipboard read in the menu | Host on load confirmed on Linux; join on load open |
| **Pause menu, 3 min** | | | | |
| 4 | Open the pause menu while joined. | "Co-op: go to host" and "Co-op: leave (2/8, P ms)". "Go to host" moves the player next to the bot. Leave. | Lines per state; `TeleportToHost` | Confirmed on Linux |
| 5 | Offline: pause, choose "Co-op: host a session". Keep the menu open. | The lines change to "Co-op: copy invite (1/8)", "Co-op: leave session", "Co-op: friendly fire off" without closing the menu. The invite is on the clipboard and a notice shows. | That the menu's own timer keeps the session going and the lines are rewritten while open | Confirmed on Linux |
| 6 | Join the bot (`cc-bot join <invite> --pattern follow`). Reopen the pause menu. | "Co-op: copy invite (2/8)" (the count also rises while the menu is open); a stand-in character appears and follows the bot; the log has `markers: pin placed for player 2`. | First-round stand-in character, plus the marker (step 15) | Confirmed on Linux |
| 7 | Choose the friendly fire line twice. | The label flips between off and on each time; the bot receives a settings change. | Host-side `SetSessionFlags` | Confirmed on Linux |
| **Weapons, 3 min** | | | | |
| 8 | Draw a rifle, holster it, draw a pistol, holster it. Watch the log. | `combat: weapon in hand sent: <id>` on each draw and `... sent: 0` on each holster; the bot sees the same. | That the equipment blackboard value (0, 1, 2) tracks drawing and holstering; the weapon in the slot persists while holstered | Confirmed on Linux (sent) |
| 9 | Fire a few shots at a wall. | `combat: shot sent` (debug level); the bot sees a Fire with the origin at the weapon and the target at the impact. | `ShootEvents.OnEnter` for the local player; the look-at point | Confirmed on Linux with two games (logs of both sides) |
| 10 | The bot equips a weapon. | The stand-in holds it: `combat: gave player 2 the weapon <id>` and it is visible in the hand. The bot equipping nothing empties the hand. | Weapon through the transaction system on a stock NPC | Confirmed on Linux with two games |
| 11 | The bot fires toward and past the player while the player stands in the line. | The stand-in's weapon flashes and a projectile flies toward the aimed point. The player's health and nearby NPCs' health do not change, no NPC reacts. | `AI_ShootAt` called directly, without the game's target logic; the dropped hits | Shots played on the stand-in confirmed in the logs; the stand-in stays calm under fire (confirmed); the hits dropped and what nearby characters do not looked at |
| **Damage and health, 3 min** | | | | |
| 12 | Friendly fire off: shoot the stand-in. | No `hit on player` line, the stand-in is not hurt. Turn friendly fire on and shoot again: `combat: hit on player 2 sent, damage N` with N close to the weapon's damage; the stand-in is still not hurt. | Hits on the stand-in reach `PreProcess`; the damage read there is not zero | Confirmed on Linux with two games, both ways. Friendly fire off: the weapon is lowered at the stand-in and does not fire, and shots swept across it sent nothing. Friendly fire on: hits relayed with their damage |
| 13 | The bot sends a hit at the player, with friendly fire on, then off. | On: `hit from player 2 queued`, health drops, more with less armour; off: nothing. Let hits take the player to zero: the normal death flow runs, or the Second Heart. | The synthetic hit (`Attacks.Bullet_GameEffect`) is accepted by the damage pipeline and takes the sent number | Confirmed on Linux with two games and from a Linux game onto a Mac player: health drops by the sent number, the victim stays on its feet, and hits to zero bring the normal death screen. Armour does not reduce a relayed hit (see "Known limits"). The Second Heart: not tested |
| 14 | The player takes damage from anything. The bot sends health 50, then dead, then alive. | `combat: health state sent` at the state changes. The stand-in's health bar or scan shows about half; then it falls dead; then a fresh stand-in appears. | The health pool write, the kill with the god mode removed, the replacement | Confirmed on Linux with two games, and on Linux for a Mac player: the stand-in shows the health, falls dead, and is replaced when its player is alive again |
| **Markers and the rest, 2 min** | | | | |
| 15 | Walk away from the bot. Open the world map. Make the bot leave. | The marker shows on the HUD while the stand-in character exists and is gone when the bot leaves or the character is removed. Beyond about 250 m there is no character and no marker. Note whether the minimap and the world map show it. | The marker on the character, its removal | Confirmed on Linux: HUD, minimap and world map; on macOS: HUD and minimap |
| 16 | Leave the session, save, quit and start the game fresh, load that save. | No marker and no stand-in character in it. | That nothing the mod makes is saved | Confirmed on Linux |
| 17 | Walk for two minutes in combat and in a vehicle with the session on. Exit to the main menu while joined, load again. | No error repeating in the loader's log; the frame rate is as without the mod; after loading, the menu lines and the session are in the expected state (offline, no leftover markers or stand-ins). | No repeating script error; clean teardown | Partly: a session through a death and a load is confirmed (Linux host and guest, macOS host), and a short drive; two minutes of combat, the frame rate and an exit to the main menu while joined are open |
| 18 | Quit; rename the core library in `lib/`; start the game. | The game behaves as vanilla; the menus carry one line, "Co-op: not loaded", which does nothing. Restore the library. | The plugin-without-core case | Open |

Also confirmed on Linux: leaving removes the stand-in characters at once, with Codeware and
with the game's own spawner, and the other side sees the session end; the host's time of
day is applied in a guest game. On macOS steps 1, 4 to 7, 10 and 13 to 15 were run with a
Linux game as the other player (see `docs/TESTING.md`); the Mac had no mouse, so nothing
was fired from it.

## What is not tested

The scripts compile against the game's script bundle (`tools/check-scripts.sh`) with
redscript 1.0.2 and with 0.5.32, which the macOS loader uses and which is stricter, each
with and without Codeware, except that Codeware 1.21.6 does not compile under 1.0.2. In the
game there are runs on Linux under Proton (game 2.5, RED4ext 1.31.1; redscript 0.5.32 with
Codeware 1.21.6 and without Codeware, and redscript 1.0.2 without Codeware; one game with
the headless player, and two real games on one machine) and on macOS (game 2.5.0,
RED4ext-macos 0.3.0 with its Codeware, redscript 0.5.32; one Mac game with a Linux game on
the same network). `docs/TESTING.md` lists what each confirmed.

Not tested: Windows itself, NAT hole punching and the hub across real networks, the
PowerShell installer, the clipboard on Windows, firing and driving on the Mac, smart weapons
against a stand-in, the Second Heart as the others see it, explosions and cars against a
stand-in, and more than two games in one session.

What follows is reasoned from the decompiled scripts and not yet seen in the game, unless
it says otherwise.

Frame loop and lifecycle

* That the loop keeps firing during slow motion. While a pause menu is open it does not (the
  menu keeps the session going itself, but the local player is not sampled, so other
  players see them frozen).
* That no detach happens during ordinary play (fast travel, braindance, Johnny sequences).
  A detach no longer ends a session: the session is kept and taken up at the next attach
  (see "A session through a load"), which was only tried with a load.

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
* "Go to host" while the guest is seated is refused with a message (not tried). With the
  host seated it puts the guest next to the host's seat (seen on Linux).
* What time-gated quest logic does when the guest's clock is moved with
  `SetGameTimeBySeconds`, forward or back. The call itself works (see "Host clock").
* Whether `PreventionSpawnSystem.RequestUnitSpawn` refuses positions off the navmesh. It
  leaves requests for a place in the player's view unanswered (seen), which `HiddenPlace`
  avoids; the place behind the camera it picks instead could be inside a wall.
* That the wrap of `SpawnRequestFinished` is called by the engine by script name, so the
  results do reach the claim. If not, vanilla puppets never become ready and time out.
* What `EntityGameInterface.Destroy` leaves behind over a long session. It removes a
  stand-in at once and the spawner's count of units was right afterwards (seen); no game
  script calls it.
* That the engine's prevention spawner does not despawn the puppets on its own (for
  example when it tears down its units).
* That the chosen records are not shoved into a crowd system, and look acceptable. They
  spawn, are visible and walk and teleport along the other player's path (confirmed).
* That `neutral` is an attitude group the engine knows, and that it makes the puppet
  non-hostile and shootable without the weapon safety lock. Whether bystanders still flee
  from a neutral puppet that stands in gunfire.
* How the stock locomotion looks when driven this way: start and stop animations are off,
  strafing is not represented, jumping, crouching and aiming have no animation at all.
* Whether the collider flag lets the real player walk through a puppet, and whether
  puppets block doors, elevators or cutscenes.
* The cost of 20 or so script calls per remote player per frame. It has not been measured.
* Puppets of players in vehicles are teleported to the vehicle's position and shown
  walking in place. Seating them is a later round.

Menus

* That the `PauseMenuAction` values chosen as inert (`QuickLoad` in the pause menu, `Save` in
  the main menu) are ignored by the game's handlers in every situation. A mistake would load
  the last save or open the save screen instead of doing nothing.
* That the 3 s `intentDelay` after the player has attached is long enough on a slower machine.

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
* Explosions between players. Bullet and melee hits arrive at the sent number, kills
  included; the number is the weapon's base damage (see "Known limits").
* Whether the game's status effect `BaseStatusEffect.IgnoreWeaponSafe` and the attitude
  change are enough for smart weapons: they were not seen to lock on a stand-in, and the
  game's own searches for enemies ask for a hostile attitude. Open.
* That a dead puppet removed through the spawner's release leaves nothing behind. The
  health write, the kill and the replacement are confirmed.
* What the others see of a player with the Second Heart. The game's scripts say it reports
  "dead" for about three seconds and then "resurrecting" until the effect ends, so the
  others would see the stand-in die and a new one appear while the player is still down.

Markers

* The marker has no name and is the game's custom location look. HUD, minimap and world
  map show it.

Clock

* What quests that wait on the time do when a guest's clock moves. `GameTime.GetSeconds`
  is the absolute game time in seconds, days included, which is why only the time of day
  is moved. The threshold is 30 game seconds forward and 900 back.
* Weather is not synchronised.

Messages

* That the warning slot of the `UI_Notifications` blackboard shows the text as expected,
  also in vehicles and menus.

## Lessons from the first runs

What the first runs in the game (Linux, Proton, game 2.5, redscript 1.0.2) taught. Anyone
changing the scripts should know these.

* **Doubled classes.** redscript 1.0.2 sometimes writes a class into the compiled scripts
  twice, the first copy without method bodies, and the game runs the empty copy, so a part
  of the mod silently does nothing. Which class is hit changes between compilations. It
  happens to a subclass whose base class refers to it, directly or through another class,
  as the mod's parts did: their base class took the session system, which holds them. It
  happens every time when the subclass is compiled before its base, and in some
  compilations when the two are in different modules. Eight lines reproduce it; it is
  reported as [redscript issue 230](https://github.com/jac3km4/redscript/issues/230).
  The rule here is stricter than the cause and easier to keep: no script class of the mod
  may extend another script class of the mod that is defined in a different file. The four parts driven by the session system (remote players,
  host clock, combat, markers) are plain classes that the system calls one by one.
  `tools/check-scripts.sh` compiles several times (`CHECK_ROUNDS`, default 8) and fails if
  any class of the mod is defined twice. The problem was only seen with redscript 1.0.2,
  whose release notes introduce parallel compilation; 0.5.32 did not show it.
* **No next-frame callback from a next-frame callback.** `DelaySystem.DelayCallbackNextFrame`
  asked for from inside another next-frame callback never fires in game 2.5. The frame loop
  uses `DelayCallback` with a 0.001 s delay in real time.
* **The delay system stands still in the pause menu.** The menu runs a short ink animation
  on a hidden widget as its own timer, calls `CyberCrossSystem.PumpFromMenu()` and updates
  its lines.
* **The main menu has a world of its own, with a player.** Nothing may start there. An armed
  intent waits until no menu is open.
* **Room in the menus.** One extra line in the main menu (above the expansion banner), three
  in the pause menu, and a line longer than 26 characters wraps. Leaving is always the second
  line, so that the entry under the pointer after leaving is not the game's "quit".
* **Both compilers.** Every change must compile with redscript 1.0.2 and with 0.5.32, and
  with Codeware under 0.5.32 (`tools/check-scripts.sh <Codeware Scripts folder>`), because
  Codeware 1.21.6 does not compile under 1.0.2 (the compiler stops on an error in Codeware's
  own scripts, `OVERRIDE_RETURN_TYPE_MISMATCH`; known there as
  [issue 70](https://github.com/psiberx/cp2077-codeware/issues/70), with a fix waiting in
  [pull request 68](https://github.com/psiberx/cp2077-codeware/pull/68)). redscript 0.5.32 has no `!=` for `Bool`
  (write `!Equals(a, b)`) and no `continue`.
* **The main menu's player.** A check of the player's record against
  `Character.Player_Puppet_Menu` does not catch the main menu's player in game 2.5, so the
  system also waits for the menus to close before it starts anything.
* **Stand-ins are citizens.** Left alone, one ducks to the ground at the first shots; their
  reactions are switched off in `SetupPuppet`. The game also counts a stand-in as a friend,
  which makes the player's shots miss (see "Weapon safety").
* **The game's own spawner is the police's.** It does not place a character where the
  player is looking, and it does not take back one that stands near the player. Ask for
  the character behind the camera and move it; destroy the entity to remove it. With both
  it does what Codeware's does.
* **Invulnerable also means untouchable.** The `Invulnerable` god mode refuses the mod's own
  writes to a stand-in's health. `Immortal` keeps it alive and lets the health be set.
* **A stand-in is a citizen to the police.** Hits on one raised a wanted level until the
  game's crime reports were told to leave the mod's characters out.
* **A flag that stops the damage does not stop the rest.** A hit with `DealNoDamage` still
  runs the game's reactions, its crime report and its status effects, and the damage stage,
  which holds critical hits and armour, never runs. Read numbers with that in mind.
* **A load is not a leave.** Loading a save, also after a death, replaces the session
  system; the core keeps the session, and the new system takes it up.
* **What the player said last stands.** The core's copy of a player's health can be a moment
  behind the player's own message; a new character must not prefer it.
* **macOS.** The firewall has to allow the game before it can host. A game started over SSH
  cannot reach a host on the local network; started from a terminal on the Mac it can. The
  loader port adds a "Mods" entry to both menus, so the mod's lines sit one row lower.
* **Nothing the game saves.** Position pins made with `MappinSystem.RegisterMappin` are
  stored in the game's saves; pins made with `RegisterMappinWithObject` on a stand-in
  character were not. The stand-in characters are not saved either.

## Checking the scripts

```
REDSCRIPT_CLI=/path/to/redscript-cli \
CP2077_BUNDLE="/path/to/Cyberpunk 2077/r6/cache/final.redscripts" \
tools/check-scripts.sh [extra script dir ...]
```

The check also compiles `CHECK_ROUNDS` times and fails on a doubled class (see the lessons
above).

redscript 0.5.32's command line exits with status 0 even when the compilation failed, so
`tools/check-scripts.sh` cannot be trusted by its exit status with that version: read its
output for lines starting with `ERROR`.

Pass the directory of Codeware's scripts as the extra argument to compile the Codeware back
end. Codeware 1.21.6 does not compile under redscript 1.0.2: the compiler stops on an error in
Codeware's own scripts (`OVERRIDE_RETURN_TYPE_MISMATCH`), so check the Codeware back end with
redscript 0.5.32.
