# Testing

Only some of the mod has been confirmed in a running game so far (see below), so every
in-game result is worth reporting, including "it did nothing". State the platform, the game patch and the
loader version with it.

## What has been tested in the game

All on Linux, the Windows build of the mod under Proton (Proton Experimental 11.0), game
patch 2.5 (Steam), RED4ext 1.31.1. Two setups:

1. redscript 1.0.2 without Codeware (the game's own spawner).
2. redscript 0.5.32 with Codeware 1.21.6. Codeware 1.21.6 does not compile under redscript
   1.0.2: the compiler stops on an error in Codeware's own scripts
   (`OVERRIDE_RETURN_TYPE_MISMATCH`), so an install with Codeware needs redscript 0.5.32.
   The doubled-class problem described in `mod/README.md` was only seen with redscript 1.0.2.

The first runs used one real game and the headless player `cc-bot` on one machine,
connected by address. Later, two real games ran in one session on one machine, each with
its own game folder, save and settings, joined through the clipboard.

Confirmed:

- The loader loads the plugin, the core starts, the scripts compile without warnings and
  the game runs.
- Main menu: one line from the mod, "Co-op: off", that steps to "Co-op: host on load" and
  "Co-op: join on load" (or "Co-op: no invite copied"). An armed host is carried out a few
  seconds after a save has loaded.
- Pause menu: the lines for offline, connecting, hosting and joined, changing while the
  menu stays open.
- Hosting puts the invite on the clipboard (through Wine) and shows a notice; joining reads
  it from the clipboard.
- Both directions with the headless player, and between two real games: each game sees the
  other's stand-in character (an ordinary citizen), which follows the other player's
  movement. "Go to host" works and the marker shows.
- The friendly fire switch reaches the other player. The health state is sent. The host's
  time of day is sent (seen on the headless player).
- A weapon drawn in one game appears in the stand-in's hand in the other game. Shots are
  relayed and the other game plays them on the stand-in; this was confirmed in the logs of
  both sides and not judged by eye.
- Stand-ins first reacted like citizens: at the first shots one ducked to the ground at the
  shooter's feet. After their reactions were switched off, a stand-in stayed calm under
  fire.
- Leaving cleans up with Codeware: a stand-in appears about a tenth of a second after it is
  asked for and is gone at once when its player leaves. With the game's own spawner it
  works, but a request sometimes stayed unanswered for up to about 25 seconds, and a
  stand-in given back to the game stayed standing where it was, still there minutes later;
  nothing was found that removes it. The mod tells the player once per game start when it
  runs without Codeware.
- A marker rides on each stand-in character and shows on the HUD. A player too far away to
  have a character (beyond about 250 m) has no marker.
- A save made during a session, loaded again in a fresh start, held no marker and no
  character.
- Friendly fire between two real games: a melee hit and a rifle hit on a stand-in were each
  relayed with their damage number (59.9 and 135.8) and applied in the other game, whose
  health dropped by that amount. With the bullet attack type the victim stays on its feet
  (an earlier knockdown came from the "run over by a car" attack type the hit used then).
  The muzzle flash of a shot was seen on the shooter's stand-in in the other game.
  Switching between three weapons was mirrored on the stand-in each time.
- Weapon safety: the game counts a stand-in as a friend. With friendly fire on, the mod
  makes the stand-in neutral to the local player and puts the game's status effect for
  exempt targets on it; a trace showed the game's "aiming at a friend" flag stays off while
  aiming at it. With friendly fire off the stand-in is made a friend of the player; that the
  gun is then lowered was not checked, and neither was that no damage is relayed with
  friendly fire off.

Earlier misses had ordinary causes, not the mod: the bullets of a smart weapon without a
lock fly off in arcs, the game blocks shots at arm's length from a character, and one shot
through a scope simply missed. Smart weapons were not seen to lock on a stand-in; that is
open.

Not tested yet, and where testers are needed:

- Windows itself, and macOS, including the clipboard there and the PowerShell installer.
- NAT hole punching and the hub across real networks, and two games on separate machines.
- Vehicles.
- The host's time of day applied in a guest game.
- A hit that kills, and the downed and dead states on both sides.
- Health shown on the stand-in.
- Friendly fire switched off (the gun lowered at a stand-in, no damage relayed).
- Smart weapons locking on a stand-in.
- Whether the minimap and the world map show the markers.

## Alone: one game, one bot

`cc-bot` is a headless player that speaks the real protocol, so one copy of the game is
enough to test hosting, joining, movement and playback. Build the tools
(`cargo build --release -p cc-hub -p cc-bot`, see [BUILDING.md](BUILDING.md)) or take the
`cybercross-tools-*` archive. [`crates/cc-bot/README.md`](../crates/cc-bot/README.md)
describes its options. Quote the invite in a shell, because `#` starts a comment there.

**With a hub** (the normal path, and the one that exercises the hub client):

1. Start a hub on the same machine: `cc-hub --listen 127.0.0.1:27077 --log-level debug`.
2. In the game, load a save and host. Copy the invite.
3. Join with the bot, naming the hub in the invite: `cc-bot join '<CODE>@127.0.0.1'`.
   The bot circles a few metres around the position the host reports.

**Without a hub** (direct, nothing else running): host in the game, then join the bot to
the host's address with the `#` form: `cc-bot join '<CODE>#127.0.0.1:27078'`. Without a
hub the game's invite already ends in `#address:port`, so it can be pasted as it is when
the bot runs on the same network. The port is 27078 unless the `port` key in
`cybercross.cfg` says otherwise or the port was taken; allow it through the host's
firewall if the bot runs on another machine.

What you should see:

- The hub prints one line at startup and, with `debug`, the room and link events.
- The game shows a connection message when the bot joins, and `cybercross.log` lists the
  peer joining.
- A stand-in NPC appears near you at the bot's position and follows or moves as the bot
  does. It is a generic citizen of the right body type, not a copy of a player.
- When the bot leaves, the NPC disappears and the log says so.
- The reverse works too: `cc-bot host` prints an invite, and the game joins it from the
  clipboard.

[`mod/README.md`](../mod/README.md) has a step-by-step checklist for one machine (the game
plus the bot, about fifteen minutes) that walks through the menus, movement, weapons,
damage and markers, and names the assumption each step checks.

Report as failures: no join message, a puppet that never appears or never moves, a
puppet that stays after the bot left, a stall of the game while a session is active.

## Without the game

`cargo test --workspace` covers the protocol, the transport over a simulated network and
the hub. `ctest` in `plugin` covers the plugin's loading logic against a stub core.
`tools/check-scripts.sh` checks that the scripts compile. None of these prove the
behaviour inside the game.

## Two machines

Each pairing needs two people, or two machines, each with their own copy of the game and
the same CyberCross version. Run each row twice with the roles swapped, once through a hub
and once directly.

| Host | Guest | Notes |
| --- | --- | --- |
| Windows | Windows | Baseline |
| Windows | Linux (Proton) | |
| Linux | Windows | |
| Linux | Linux | |
| Windows | macOS | Game builds differ between Windows and macOS; note both versions |
| macOS | Windows | |
| Linux | macOS | |
| macOS | Linux | |
| macOS | macOS | |

For each row check: join succeeds, both see the other's character moving, leaving and
rejoining works, the host's time of day reaches the guest, "go to host" moves the guest,
and nothing stalls for more than a moment over five minutes of play. Note the
network setup (same LAN, hub, forwarded port, VPN) in the result.

## What to attach to a bug report

- `red4ext/plugins/CyberCross/cybercross.log` from every involved machine.
- The loader's newest log from `red4ext/logs/`.
- Platform and OS version (for Linux: distribution, Steam flavour, Proton version), the
  game patch, RED4ext and redscript versions, whether Codeware is installed.
- The CyberCross version: the `VERSION` file in the archive's plugin folder, or the
  commit you built.
- What you did, what you expected, what happened, and how the players were connected.

Do not attach game files or decompiled scripts. Remove invites from logs you post
publicly; an invite lets anyone join your session.
