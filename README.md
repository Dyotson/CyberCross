# CyberCross

Cross-platform co-op for Cyberpunk 2077: players on **Windows**, **Linux** and **macOS**
in the same session.

> CyberCross is an unofficial fan work and is not approved or endorsed by CD PROJEKT RED.
> It contains no game code or assets. Everyone who plays needs their own copy of the game.

## Status

Early development. The mod has run in the game on **Linux under Proton** (the Windows
build) and on **macOS** (Apple silicon), on game patch 2.5: with the headless player
`cc-bot`, with two real games on one Linux machine, and with a Linux game and a Mac game in
one session over a local network. It has not run on Windows itself.

Confirmed in those runs:

- The plugin loads, the core starts and the scripts compile without warnings, on Linux and
  on macOS (there with the loader port's own Codeware).
- Hosting and joining work with `cc-bot` and between real games, in both directions
  between Linux and macOS. Invites travel through the system clipboard on both.
- The other player appears as a stand-in character that follows that player's movement,
  with a marker on the HUD, the minimap and the world map. "Go to host" works.
- The menu entries on both platforms, the friendly fire switch, and the host's time of day
  applied in a guest's game (the guest keeps its own date).
- A weapon drawn in one game appears in the stand-in's hand in the other game. Shots are
  relayed and played on the stand-in. A stand-in stays calm under fire.
- Friendly fire, when the host switches it on: hits are relayed with their damage and
  applied, a stand-in shows its player's health, a player can be killed that way, and the
  death shows as a body in the other game. With friendly fire off the weapon is lowered at
  a stand-in and nothing is relayed. Hitting a stand-in does not bring the police.
- A session survives loading a save, also after a death: the player comes back into the
  same session, and a host who reloads keeps the guests.
- A player who drives is followed by the stand-in, on foot: vehicles are not shown yet.
- Stand-ins appear within about a tenth of a second and are gone at once when their player
  leaves, with Codeware and without it.
- A save made during a session carries no marker and no character.

Not tested yet: Windows, NAT hole punching and the hub across real networks, the PowerShell
installer, smart weapons against a stand-in, and shooting from the Mac side (the Mac was
driven from another machine, without a mouse). The damage one player deals another is the
weapon's base damage: critical hits, perks and the victim's armour are not part of it yet.

The networking core is covered by automated tests on Linux, Windows and macOS: invites,
encrypted sessions, the hub, direct connections and the playback of other players. The game
plugin builds for Windows and macOS from one source tree, and its bridge is tested against
the real core.

`docs/ROADMAP.md` tracks each feature, and `docs/TESTING.md` says what was tested and how to
help.

## The idea

The co-op mods that exist today are Windows-only. The game itself also runs natively on
Apple silicon Macs and, through Proton, on Linux. CyberCross is built so that one mod
serves all three:

- A **core** written in Rust does everything network related: invites, encryption, the
  session, a self-hostable hub for players behind routers, and smooth playback of the other
  players. It is identical on every platform and is tested without the game.
- A small **plugin** for the RED4ext loader (and its macOS port) connects the core to the
  game's scripting.
- **Scripts** do everything that touches the game, and are the same on every platform.

It aims to stay close to the game as it ships: you host from your own save, friends join
with an invite, and there are no accounts, no central server and no extra game systems.

## Documentation

- [Installing and playing](docs/INSTALL.md)
- [Testing](docs/TESTING.md)
- [Building](docs/BUILDING.md)
- [Architecture](docs/ARCHITECTURE.md)
- [Wire protocol](docs/PROTOCOL.md)
- [Security model](docs/SECURITY.md)
- [Roadmap](docs/ROADMAP.md)
- [Credits](docs/CREDITS.md)
- [Contributing](CONTRIBUTING.md)

## Acknowledgements

CyberCross stands on the work of the Cyberpunk 2077 modding community:
[RED4ext](https://github.com/wopss/RED4ext) and its SDK,
[redscript](https://github.com/jac3km4/redscript),
[Codeware](https://github.com/psiberx/cp2077-codeware), and the people porting those tools
to macOS. Its design draws on the multiplayer projects that came before it, in particular
[Cyberverse](https://github.com/TDUniverse/Cyberverse), and on what players have come to
expect from NightCoop, ChoomLink and CyberMP.

## License

[MIT](LICENSE)
