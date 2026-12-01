# Installing CyberCross

> **Status: pre-release.** The networking core is implemented and tested without the game.
> The mod has been run in the game on Linux under Proton and on macOS, with the headless
> player and with real games on both (see [TESTING.md](TESTING.md)). Windows has not been
> tried. Expect things not to work, and say so in an issue when they do (see
> [TESTING.md](TESTING.md) for what to attach).

## Requirements

- Your own copy of Cyberpunk 2077 on **Steam**, patch **2.5**. CyberCross contains no game
  files.
- A plugin loader that matches your platform:
  - Windows and Linux: [RED4ext](https://github.com/wopss/RED4ext/releases) **1.31.0 or
    newer** (the first release for patch 2.5); 1.31.1 is the version tested.
  - macOS: the community port,
    [RED4ext-macos](https://github.com/codeman101/RED4ext-macos) (Apple silicon, macOS 15.5
    or newer, game 2.5.0 exactly).
- [redscript](https://github.com/jac3km4/redscript/releases) for the script compiler
  (`engine/tools/scc.exe`, or `engine/tools/scc` on macOS). **Install redscript 0.5.32.**
  redscript 1.0.2 only works without Codeware.
- [Codeware](https://github.com/psiberx/cp2077-codeware/releases) 1.21 or newer, optional.
  With it CyberCross spawns other players through Codeware; without it the mod uses the
  game's own spawn system. Both were run in the game: a stand-in appears about a tenth of a
  second after it is asked for and is gone at once when its player leaves. The macOS port
  ships a Codeware build.
- **Tested setups: RED4ext 1.31.1 with redscript 0.5.32 and Codeware 1.21.6, the same
  without Codeware, and redscript 1.0.2 without Codeware.** Codeware 1.21.6 does not compile
  under redscript 1.0.2 (the compiler stops on an error in Codeware's own scripts, known
  there as [issue 70](https://github.com/psiberx/cp2077-codeware/issues/70)), so an
  install with Codeware needs redscript 0.5.32.
- Every player needs the same CyberCross version. Players on different platforms can
  play together; the Linux build is the Windows build.

Get the archives from the [releases page](https://github.com/Dyotson/CyberCross/releases):
`CyberCross-windows-x64.zip` (Windows and Linux) or `CyberCross-macos-arm64.zip`. The
`cybercross-tools-*` archives hold the hub and the headless test player and are not needed
to play.

## Windows

1. Install RED4ext and redscript into the game folder, following their own instructions.
   Start the game once to check that it still runs.
2. Quit the game. Extract `CyberCross-windows-x64.zip` into the game folder (the one
   that contains `bin` and `red4ext`). Everything lands in `red4ext\plugins\CyberCross`.
3. Optionally check the installation:
   `powershell -ExecutionPolicy Bypass -File "red4ext\plugins\CyberCross\install.ps1"`
   uses the game folder it sits in (any store), lists missing prerequisites and the game version. It writes only inside
   `red4ext\plugins\CyberCross`.
4. Start the game.

## Linux (Steam with Proton)

CyberCross runs the Windows build inside Proton. No Linux binary of the plugin exists.

1. Start the game once from Steam so Proton creates its prefix, then quit.
2. Install RED4ext and redscript into the game folder as on Windows (copy the files into
   `.../steamapps/common/Cyberpunk 2077/`; RED4ext puts a `winmm.dll` into `bin/x64`).
3. Set the launch option (game, Properties, General): 
   `WINEDLLOVERRIDES="winmm=n,b" %command%`
   Without it Wine loads its own `winmm` and RED4ext never starts. If you also use Cyber
   Engine Tweaks, add `,version` to the list.
4. Install a current **Visual C++ 2015-2022 x64 runtime** into the game's prefix. Steam
   installs version 14.29, and RED4ext then fails with "error 998 No access to memory
   location" and an empty log. Version 14.40 or newer is needed. Download
   `https://aka.ms/vc14/vc_redist.x64.exe` and run it in the prefix, for example
   `protontricks-launch --appid 1091500 vc_redist.x64.exe`. A Proton update can bring the
   old runtime back.
5. Extract `CyberCross-windows-x64.zip` anywhere and run
   `bash red4ext/plugins/CyberCross/install.sh` from there. It finds the game in your Steam
   libraries (including extra libraries and the Flatpak Steam), copies the folder, checks
   the prerequisites and prints steps 3 and 4 again. If it finds several installations it
   stops; pass the game folder: `bash install.sh "/path/to/Cyberpunk 2077"`. Add
   `--dry-run` to see what it would do. It refuses to run as root and never uses sudo.
6. Start the game from Steam.

Known pitfalls: wrappers in the launch option such as `game-performance` or `mangohud`
can stop the game from launching silently (put `WINEDLLOVERRIDES` first and test without
them); RED4ext has to match the game patch, otherwise its log says to update the game.

## macOS

CyberCross depends on a community port of the plugin loader, which supports exactly one
game build at a time.

1. Install RED4ext-macos and redscript as described in the port's README. The port's
   installer adds `launch_red4ext.sh` to the game folder.
2. Quit the game. Extract `CyberCross-macos-arm64.zip` into the game folder (the one that
   contains `Cyberpunk2077.app`) with Finder or `ditto -x -k CyberCross-macos-arm64.zip
   "<game folder>"`. The libraries are ad-hoc signed and the loader refuses unsigned code,
   so do not use a tool that rewrites the files.
3. Optionally run `bash "<game folder>/red4ext/plugins/CyberCross/install.sh"`: it checks
   the prerequisites and the game version, and clears the quarantine flag
   (`xattr -dr com.apple.quarantine`) that downloads carry.
4. Start the game with `launch_red4ext.sh` in the game folder, with Steam running. The
   Steam **Play** button starts the game without mods.

Two things macOS itself asks for, both seen in the first runs:

- **Hosting.** The first time the game listens for players, the macOS firewall asks whether
  it may accept incoming connections. Until that is allowed, guests get "The host did not
  answer". The setting is under System Settings, Network, Firewall, Options.
- **Joining a host on your own network.** macOS decides per program whether it may reach
  devices on the local network. Started from a terminal on the Mac (Terminal, iTerm), the
  game joined a host on the same network. Started over SSH from another machine it could
  not: the log says "No route to host", and no prompt appears.

After a game update the loader refuses all mods until the port publishes a build for the
new version. Steam's "Verify integrity of game files" also restores the stock binary and
you have to repeat the port's install step.

## Hosting and joining

Everyone plays in their own save. One player hosts, up to seven join.

1. The host loads a save, opens the pause menu and chooses "Co-op: host a session". The
   invite is copied to the clipboard and a notice says so ("Co-op: copy invite" copies it
   again). An invite looks like `K7Q4M-X2PD9-HTRVA-3NWB8`, optionally followed by `@hub` or `#address` (see
   [PROTOCOL.md](PROTOCOL.md), section 3). Send it to your friends.
2. A guest copies the invite, loads a save, opens the pause menu and chooses "Co-op: join
   from clipboard". "Co-op: go to host" moves a guest next to the host.

The menus have room for only a few lines, so each line is a state and an action at once
and changes while the menu stays open:

| Where | Lines |
| --- | --- |
| Pause menu, offline | "Co-op: host a session", "Co-op: join from clipboard" |
| Pause menu, connecting | "Co-op: cancel connecting" |
| Pause menu, hosting | "Co-op: copy invite (N/8)", "Co-op: leave session", "Co-op: friendly fire off" (or on; choosing it switches it). N is the number of players. |
| Pause menu, joined | "Co-op: go to host", "Co-op: leave (N/8, P ms)". P is the ping. |
| Main menu | One line, "Co-op: off". Choosing it steps to "Co-op: host on load", then "Co-op: join on load", then back to off. |

In the main menu, arm host or join, then continue your save: the session starts a few
seconds after the save has loaded, never in the main menu's own world. Joining reads the
invite from the clipboard; when it holds none the line reads "Co-op: no invite copied".
`mod/README.md` describes every entry.

**Settings.** `red4ext/plugins/CyberCross/cybercross.cfg` is created on the first run. It
is a text file of `key = value` lines; edit it while the game is closed.

| Key | Meaning | Default |
| --- | --- | --- |
| `name` | Your player name | `V` |
| `hub` | A hub to host through, as `host` or `host:port`; empty for none | empty |
| `port` | UDP port a session you host listens on; 0 lets the system choose. If the port is taken, a free one is used and the invite shows it | 27078 |
| `body` | How others should show you: 0 unknown, 1 masculine, 2 feminine | 0 |
| `settings` | What a session you host starts with: add 1 for friendly fire, 2 for the host's time of day | 2 |
| `log_level` | `error`, `warn`, `info` or `debug` | `info` |

**Finding each other.** Most home networks do not accept unsolicited connections, so there
are three ways:

- **A hub.** An optional rendezvous and relay server. The project does not run one. Run
  your own (`cc-hub`, from the `cybercross-tools-*` archive; see
  [`crates/cc-hub/README.md`](../crates/cc-hub/README.md)) on any machine with a reachable
  UDP port (27077 by default), and put it in the invite as `CODE@your.host.name`. A hub
  cannot read or change what players say; at worst it can refuse service.
- **A direct connection** over a LAN, a VPN (WireGuard, Tailscale and similar) or a
  forwarded UDP port: the host forwards UDP **27078** to their machine, and guests join
  with `CODE#host:27078`. Without a hub the invite the host copies already ends in
  `#address:port` with the host's LAN address; replace the address when the guests
  connect from outside.
- Both at once: `CODE@hub#host`.

The host's firewall must allow the UDP port (on macOS, see the note in the macOS section).
There are no accounts and no central server.

A session survives loading a save: after a death, or a load from the menu, the player is
back in the same session a few seconds after the save has loaded, and a host who reloads
keeps the guests. Going back to the main menu, or quitting, ends it.

## Updating

Quit the game, then extract the new archive over the old one or run `install.sh` /
`install.ps1` again. Both replace the plugin, core and scripts and keep `cybercross.cfg`.
All players must update together. After a game patch, update the loader first.

## Uninstalling

Delete `red4ext/plugins/CyberCross`, or run the installer with `--uninstall` (`-Uninstall`
on Windows). It removes exactly that folder, including your settings and the log. Nothing
else is touched: the scripts live inside the folder and nothing is written to saves.

## Logs

- CyberCross: `red4ext/plugins/CyberCross/cybercross.log`
- The loader: `red4ext/logs/` in the game folder (the newest file). It names plugins that
  were refused and why.

## Troubleshooting

| Symptom | Likely cause and fix |
| --- | --- |
| No `cybercross.log` appears | The plugin was not loaded. Read the loader's log. On Linux check the launch option and the Visual C++ runtime; on macOS check that you started `launch_red4ext.sh`. |
| Loader log: "error 998" (Linux) | Old Visual C++ runtime in the Proton prefix; install 14.40 or newer. |
| Loader log asks you to update the game | RED4ext does not match the game patch. Use RED4ext 1.31 or newer for 2.5. |
| The game starts normally but there is no CyberCross | Loader missing (`bin/x64/winmm.dll`), the Linux launch option not set, or on macOS the game was started from Steam. |
| macOS: the game stops at "Failed to initialize scripts" | The scripts are in the game but the plugin that provides their natives did not load, or another mod conflicts. Remove `red4ext/plugins/CyberCross` and start again. |
| Script compile errors from the launcher or loader | A script error or an unsupported game patch. Attach the output to an issue. |
| macOS: the loader refuses the libraries | They lost their signature. Extract again without rewriting files, or run `codesign -f -s - <file>` on both libraries. |
| After a game update nothing loads | Wait for the loader to support the new patch; CyberCross follows it. |
| Guests cannot connect | Check the invite suffix, that the hub or the forwarded UDP port is reachable from outside, and that everyone runs the same CyberCross version. Try both players on one LAN first. |
| The other player's character does not appear | Check `cybercross.log` on both sides for the peer joining; the character is a stand-in NPC and appears only within range of the other player. |
| macOS: guests get "The host did not answer" | The macOS firewall blocks the game's port. Allow incoming connections for the game (System Settings, Network, Firewall, Options). |
| macOS: joining fails and the log says "No route to host" | macOS does not let this copy of the game reach the local network. Start the game from a terminal on the Mac itself, not over SSH. |
