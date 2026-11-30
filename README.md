# CyberCross

Cross-platform co-op for Cyberpunk 2077: players on **Windows**, **Linux** and **macOS**
in the same session.

> CyberCross is an unofficial fan work and is not approved or endorsed by CD PROJEKT RED.
> It contains no game code or assets. Everyone who plays needs their own copy of the game.

## Status

Early development. **Nothing has been confirmed in a running game yet.**

- The networking core is complete for a first version and covered by automated tests on
  Linux, Windows and macOS: invites, encrypted sessions, the hub, direct connections and
  the playback of other players. A headless player (`cc-bot`) joins and hosts real
  sessions without the game.
- The game plugin builds for Windows and macOS from one source tree, and its bridge is
  tested against the real core.
- The scripts (session, menus, other players, weapons, damage, markers) compile against
  the game's 2.5 scripts. What they do inside the game is untested.

`docs/ROADMAP.md` tracks each feature, and `docs/TESTING.md` says how to help test.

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
