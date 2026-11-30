# CyberCross

Cross-platform co-op for Cyberpunk 2077: players on **Windows**, **Linux** and **macOS**
in the same session.

> CyberCross is an unofficial fan work and is not approved or endorsed by CD PROJEKT RED.
> It contains no game code or assets. Everyone who plays needs their own copy of the game.

## Status

Early development. **Nothing here is playable yet.** The networking foundations (wire
formats, encrypted transport, hub) are implemented and tested. The game plugin and the
first scripts are written but have not run in a game yet, and the pieces that join them
together are still being built. `docs/ROADMAP.md` tracks what works.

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

- [Architecture](docs/ARCHITECTURE.md)
- [Wire protocol](docs/PROTOCOL.md)
- [Security model](docs/SECURITY.md)
- [Roadmap](docs/ROADMAP.md)
- [Credits](docs/CREDITS.md)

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
