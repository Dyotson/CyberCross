# Testing

The mod has been confirmed in a running game on Linux and on macOS (see below), not on
Windows, so every in-game result is worth reporting, including "it did nothing". State the
platform, the game patch and the loader version with it.

## What has been tested in the game

### Linux

The Windows build of the mod under Proton (Proton Experimental 11.0), game patch 2.5
(Steam), RED4ext 1.31.1, in three setups: redscript 0.5.32 with Codeware 1.21.6, redscript
0.5.32 without Codeware, and redscript 1.0.2 without Codeware. Codeware 1.21.6 does not
compile under redscript 1.0.2: the compiler stops on an error in Codeware's own scripts
(`OVERRIDE_RETURN_TYPE_MISMATCH`). The doubled-class problem described in `mod/README.md`
was only seen with redscript 1.0.2.

The runs used one real game and the headless player `cc-bot`, and two real games in one
session on one machine, each with its own game folder, save and settings, joined through
the clipboard.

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
- Each game sees the other's stand-in character (an ordinary citizen), which follows the
  other player's movement. "Go to host" works.
- A marker rides on each stand-in character and shows on the HUD, on the minimap and on the
  world map. A player too far away to have a character (beyond about 250 m) has no marker.
- A save made during a session, loaded again in a fresh start, held no marker and no
  character.
- Stand-ins, with Codeware and with the game's own spawner: a stand-in appears about a
  tenth of a second after it is asked for and is gone at once when its player leaves. The
  game's own spawner needed two things for that, both found in these runs: it does not
  place a character where the player is looking (six requests stayed unanswered until the
  camera turned away), so the mod asks for the character behind the camera and then moves
  it to its place; and it does not remove a character near the player when asked, so the
  mod destroys the entity itself.
- The host's time of day is applied in a guest's game. Only the time of day is moved: the
  guest keeps its own date. A guest that is up to fifteen game minutes ahead is left alone
  (the host's clock stops in its pause menu); loading an older save on the host moved the
  guest back by the difference.
- A weapon drawn in one game appears in the stand-in's hand in the other game, and
  switching between three weapons was mirrored each time. Shots are relayed and played on
  the stand-in (logs of both sides), and the muzzle flash was seen. A stand-in stays calm
  under fire.
- Friendly fire off (the default): the game lowers the weapon when it points at a stand-in
  and does not fire; shots fired past it and swept across it sent nothing and hurt nobody.
- Friendly fire on: melee and bullet hits on a stand-in are relayed with their damage and
  applied in the other game, whose health drops by that amount; the victim stays on its
  feet. The stand-in shows its player's health. A player was killed that way in both
  directions: the victim gets the game's own death screen, and the other game shows the
  stand-in dead on the ground. Hits on the body are not relayed.
- Hitting a stand-in does not bring the police. Before a fix it did: the stand-ins are
  citizens' records, a few hits gave the shooter a wanted level, and the police killed him.
- A session survives loading a save. A guest who died and loaded the last checkpoint was
  back in the session about nine seconds later, and so was a host, who kept the guest and
  the friendly fire setting. The others see that player's character go and come back.
- Vehicles: a host who drives is followed by the stand-in in the guest's game, at the
  car's position, without lag at about 15 m/s. The car itself is not shown, so the stand-in
  slides along on foot. "Go to host" puts the guest next to the seated host.

### macOS

Apple silicon (M3 Pro), macOS 27.2, game 2.5.0 (Steam), RED4ext-macos 0.3.0 with the
Codeware, ArchiveXL and TweakXL it ships, redscript 0.5.32. The Mac was driven from another
machine: key presses and a test script, no mouse. The other player was a real game on
Linux on the same network, in one run each as guest and as host.

Confirmed:

- The loader's plugin check accepts the plugin, the loader loads it, the core starts and
  the scripts compile without warnings together with the port's Codeware.
- The main menu shows "Co-op: off" and the pause menu the three lines of a hosted session.
  The Mac build of the game has one more menu entry of its own ("Mods"), and the lines
  still fit.
- Hosting on the Mac: the invite is on the Mac's clipboard, the Linux game joins, each side
  shows the other's stand-in, with its marker on the HUD and the minimap.
- Joining from the Mac: the session of a Linux host, with the host's time of day applied
  and "go to host" working.
- A weapon drawn in the Linux game appears on its stand-in on the Mac.
- Friendly fire switched on by the Mac host reaches the guest. Hits from the Linux game
  take the Mac player's health, the stand-in on the Linux side shows it, and the Mac player
  was killed that way: death screen on the Mac, a body on the Linux side.
- The Mac host loaded its checkpoint after that death and was back in the session nine
  seconds later, with the guest still there.
- `cc-bot` built for macOS joins a session hosted by a Linux game.

Two things macOS asks of the player are described in [INSTALL.md](INSTALL.md): the firewall
must allow the game to accept connections before it can host, and a game started over SSH
cannot reach a host on the local network.

### Not tested yet, and where testers are needed

- Windows itself, including the clipboard there and the PowerShell installer.
- NAT hole punching, and real games through a hub. A hub behind a UDP tunnel was tried
  with two headless players that could not reach each other directly: they joined through
  it and stayed relayed for three minutes (see `crates/cc-hub/README.md`).
- Shooting and driving on the Mac (it had no mouse in these runs), and a session between
  two Macs.
- Smart weapons against a stand-in. The save used for the tests carries none.
- More than two real games in one session.
- What the others see of a player with the Second Heart implant, who dies and comes back
  without loading.
- Explosions, a car driven into a stand-in, and a stand-in thrown down by one.

Known limits, seen in these runs:

- The damage one player deals another is the weapon's base damage with the game's usual
  random spread. Critical hits, perks and the victim's armour are not part of it.
- A weapon that makes its target bleed or burn does so to the stand-in, and each tick is
  relayed as a small hit.
- A stand-in can be talked to like the citizen it is (the game shows its prompt).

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
a session survives one player loading a save,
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
