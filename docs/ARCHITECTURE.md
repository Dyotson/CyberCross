# Architecture

CyberCross adds drop-in co-op to Cyberpunk 2077 for players on Windows, Linux (the Windows
build under Proton) and native macOS, in the same session.

## Three layers

```
 game scripts (redscript)      mod/scripts/         everything that touches the game
        │  native functions (CC_*)
 plugin (C++, RED4ext)         plugin/              a thin bridge, no game logic
        │  C functions (cc_*)
 core (Rust)                   crates/              everything that touches the network
```

**Core.** A dynamic library with a small C interface
(`crates/cc-ffi/include/cybercross_core.h`). It owns sockets, encryption, the session, the
hub client and the playback of remote players. It has no knowledge of the game and builds
and tests on any platform without it. Nothing in it parses untrusted bytes in unsafe code.

**Plugin.** A RED4ext plugin whose only job is to load the core and register one native
function per core function, so scripts can call them. It uses nothing from the game beyond
function registration and simple value types. That keeps one source tree buildable against
both the Windows SDK and the macOS port of it, and keeps it working across game patches.

**Scripts.** Read the local player, spawn and move the other players, apply combat and
the host's clock, and add the menu entries. Scripts are the same bytes on every platform.

The scripts pull: every frame they hand the core the local player's state, ask it for
each remote player's state at this instant, and drain a queue of events. The core never
calls into the game.

## Crates

| Crate | Role |
| --- | --- |
| `cc-wire` | Session messages, invites, bounded binary codecs |
| `cc-net` | Encrypted, reliable datagram transport as a state machine without I/O |
| `cc-hub` | Hub server binary, plus the hub protocol and client state machines |
| `cc-session` | Host and guest logic, validation, forwarding, playback buffers |
| `cc-runtime` | UDP sockets and the network thread; the frame-facing API |
| `cc-ffi` | The C interface (`cybercross_core`) |
| `cc-bot` | A headless player for testing without the game |

`cc-wire`, `cc-net` and `cc-session` take time and bytes as inputs and produce bytes and
events as outputs, so the whole protocol is tested deterministically with a simulated
network.

## Installed layout

```
<game>/red4ext/plugins/CyberCross/
    CyberCross.dll | CyberCross.dylib         the plugin
    lib/cybercross_core.dll | libcybercross_core.dylib   the core
    Scripts/*.reds                            compiled only when the plugin is loaded
    cybercross.cfg, cybercross.log            created on first run
```

The core sits one directory deeper than the plugin because the loaders treat every
library next to a plugin as a plugin. The scripts ship inside the plugin folder so that
they are only compiled when the plugin that implements their native functions is actually
loaded: on Windows the plugin hands the folder to the loader, and on macOS the loader's
launcher picks up a plugin's `Scripts` folder itself (the capital S matters there).

## Session model

One player hosts; up to seven join with an invite. Each player stays in their own save.
What is shared in version 0.1 is presence (position and movement) and the host's time of
day. Weapons, combat between players (when the host allows it) and map markers are
experimental in 0.2; vehicles and a chat window are planned (the protocol already carries
chat, markers and vehicle state). Quests, NPCs and traffic stay local to each player. `docs/ROADMAP.md` tracks what
comes next.

The wire protocol is specified in `docs/PROTOCOL.md` and the trust model in
`docs/SECURITY.md`.
