# Testing

Nothing has been confirmed in a running game yet, so every in-game result is worth
reporting, including "it did nothing". State the platform, the game patch and the loader
version with it.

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
