# CyberCross

Cross-platform co-op for Cyberpunk 2077: players on **Windows**, **Linux** and **macOS**
in the same session.

> CyberCross is an unofficial fan work and is not approved or endorsed by CD PROJEKT RED.
> It contains no game code or assets. Everyone who plays needs their own copy of the game.

## Status

Early development. First tests in a running game were made on **Linux under Proton**, on
game patch 2.5, with the headless player `cc-bot` and also with two real games on one
machine.

Confirmed there:

- The plugin loads, the core starts and the scripts compile without warnings.
- Hosting and joining work in both directions with `cc-bot`, and between two real games
  joined through the clipboard. The other player appears as a stand-in character that
  follows that player's movement.
- The menu entries, "go to host", the friendly fire switch, the marker on each stand-in
  character, and the host's time of day (seen arriving at the headless player).
- A weapon drawn in one game appears in the stand-in's hand in the other game. Shots are
  relayed and the other game plays them on the stand-in (seen in the logs of both sides).
  A stand-in stays calm under fire.
- Leaving removes the stand-in characters when Codeware is installed. Without Codeware the
  game's own spawner is used: it works, but a stand-in can appear late and can stay behind
  after its player leaves. Codeware is strongly recommended.
- A save made during a session carries no marker and no character.
- Friendly fire between two real games: a melee hit and a rifle hit on a stand-in were each
  relayed with their damage and applied in the other game, whose health dropped by that
  amount. The victim stays on its feet. Switching between three weapons was mirrored on the
  stand-in each time, and the muzzle flash of a shot was seen on the shooter's stand-in.
  Smart weapons were not seen to lock on a stand-in; that is open.

Not tested yet: Windows, macOS, NAT hole punching and the hub across real networks, the
PowerShell installer, the clipboard on Windows and macOS, vehicles, the time of day applied
in a guest game, a hit that kills, the downed and dead states on both sides, health shown on
a stand-in, and friendly fire switched off.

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
