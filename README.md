# CyberCross

Co-op for Cyberpunk 2077 that works across **Windows**, **Linux** and **macOS**. Host from
your own save, send a friend an invite, and meet in Night City.

> **Pre-release.** There is no release yet, and it has been played on Linux and macOS but
> not on Windows. Expect rough edges.

[What you get](#what-you-get) · [What you need](#what-you-need) · [Install](#install) ·
[Play](#play) · [Problems](#problems) · [Status](#status) · [More](#more-documentation)

## What you get

- Up to eight players, each in their own save. No accounts and no central server.
- The other players walk around your world, with a marker on the HUD, the minimap and the
  world map. "Go to host" brings you to the host.
- You see the weapon they hold and the shots they fire.
- Friendly fire, if the host switches it on. Off by default: then your weapon is lowered
  when it points at a friend.
- The host's time of day for everyone.
- Dying or loading a save does not drop you from the session.

Not there yet: your own character's look (for now an ordinary citizen stands in for each
player), vehicles (a player who drives is shown on foot), shared enemies, quests and
police, and a chat window. The [roadmap](docs/ROADMAP.md) has the full list.

## What you need

- Your own copy of Cyberpunk 2077 on Steam, patch **2.5**. So does everyone you play with.
- The mod loader for your platform: [RED4ext](https://github.com/wopss/RED4ext/releases)
  1.31 or newer on Windows and Linux,
  [RED4ext-macos](https://github.com/codeman101/RED4ext-macos) on a Mac with Apple silicon.
- [redscript](https://github.com/jac3km4/redscript/releases) **0.5.32**.
- The same CyberCross version for every player. Different platforms play together.

[Codeware](https://github.com/psiberx/cp2077-codeware/releases) is optional; CyberCross uses
it when it is installed.

## Install

Until there is a release, the builds are the artifacts of the
[Package workflow](https://github.com/Dyotson/CyberCross/actions/workflows/package.yml):
`CyberCross-windows-x64.zip` for Windows and Linux, `CyberCross-macos-arm64.zip` for macOS.

**Windows**

1. Install RED4ext and redscript into the game folder and start the game once.
2. Quit the game and extract `CyberCross-windows-x64.zip` into the game folder.
3. Start the game.

**Linux (Steam with Proton)**

1. Install RED4ext and redscript into the game folder, as on Windows.
2. Set the game's launch option to `WINEDLLOVERRIDES="winmm=n,b" %command%`.
3. Install a current Visual C++ runtime (14.40 or newer) into the game's Proton prefix.
4. Extract `CyberCross-windows-x64.zip` anywhere and run
   `bash red4ext/plugins/CyberCross/install.sh`. It finds the game and checks the rest.
5. Start the game from Steam.

**macOS**

1. Install RED4ext-macos and redscript as the port's README says.
2. Extract `CyberCross-macos-arm64.zip` into the game folder.
3. Start the game with `launch_red4ext.sh` from a terminal, with Steam running.
4. Allow the game to accept connections when the macOS firewall asks, or you cannot host.

The [install guide](docs/INSTALL.md) has every step in full, the pitfalls of each platform
and how to uninstall.

## Play

Everyone loads their own save. One player hosts, the others join.

1. **Host:** open the pause menu and choose "Co-op: host a session". The invite is now on
   your clipboard. Send it to your friends.
2. **Guest:** copy the invite, open the pause menu and choose "Co-op: join from clipboard".
3. "Co-op: go to host" moves a guest next to the host. "Co-op: leave" ends it for you.

The host's pause menu also has the friendly fire switch. From the main menu you can arm
"host on load" or "join on load" and then continue your save.

Players on the same network, a VPN or a forwarded port connect directly. For everyone else
there is a small hub you can run yourself. Both are described under
[Hosting and joining](docs/INSTALL.md#hosting-and-joining).

## Problems

- The mod's log is `red4ext/plugins/CyberCross/cybercross.log` in the game folder; the
  loader's logs are in `red4ext/logs`.
- The install guide has a [troubleshooting table](docs/INSTALL.md#troubleshooting).
- Found a bug? [Open an issue](https://github.com/Dyotson/CyberCross/issues) and attach
  what [the testing notes](docs/TESTING.md#what-to-attach-to-a-bug-report) ask for.

## Status

Early development. In the game it has run on Linux (through Proton) and on macOS, and with
a Linux and a Mac player in one session; never on Windows itself, never across the
internet, and never with more than two games and a test player at once. What was tested,
on which setup, and what is known not to work yet is in the
[testing notes](docs/TESTING.md); what is planned is in the [roadmap](docs/ROADMAP.md).

## More documentation

For players: [installing and playing](docs/INSTALL.md) · [roadmap](docs/ROADMAP.md)

For testers and developers: [testing](docs/TESTING.md) · [building](docs/BUILDING.md) ·
[architecture](docs/ARCHITECTURE.md) · [wire protocol](docs/PROTOCOL.md) ·
[security model](docs/SECURITY.md) · [the scripts](mod/README.md) ·
[contributing](CONTRIBUTING.md)

## How it is built

The co-op mods that exist today are Windows-only, while the game also runs on Apple silicon
Macs and, through Proton, on Linux. CyberCross is one mod for all three: a core in Rust
does the networking and is the same everywhere, a small plugin connects it to the game
through the RED4ext loader, and scripts do everything that touches the game.

## Thanks

CyberCross stands on the work of the Cyberpunk 2077 modding community:
[RED4ext](https://github.com/wopss/RED4ext), [redscript](https://github.com/jac3km4/redscript),
[Codeware](https://github.com/psiberx/cp2077-codeware) and the people porting those tools to
macOS. Its design draws on the multiplayer projects that came before it, in particular
[Cyberverse](https://github.com/TDUniverse/Cyberverse). More in the [credits](docs/CREDITS.md).

CyberCross is an unofficial fan work and is not approved or endorsed by CD PROJEKT RED. It
contains no game code or assets.

## License

[MIT](LICENSE)
