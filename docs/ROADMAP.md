# Roadmap

CyberCross aims for the experience of the co-op mods that exist for Windows today, on
every platform the game runs on, while changing as little of the game as possible. This
page is honest about where it stands.

Legend: **done** means implemented and covered by automated tests that need no game;
**confirmed on Linux** means it was seen working in a running game (game 2.5 under Proton,
one game and the headless player `cc-bot` on one machine); **untested in game** means the
code is written and compiles against the game's scripts, but nobody has confirmed it in a
running game yet; **planned** means not started. Nothing has been confirmed on Windows or
macOS so far.

## 0.1: play in the same city

| Area | Status |
| --- | --- |
| Invite codes | done |
| Encrypted sessions, no accounts | done |
| Self-hostable hub: rendezvous and relay fallback | done; tested on one machine only |
| NAT hole punching | written; needs two real networks to confirm |
| Direct connection by address (LAN, VPN, forwarded port) | done; tested on one machine only |
| Up to 8 players, host forwards | done |
| Headless test player (`cc-bot`) | done |
| Core on Windows, Linux and macOS | done (tests run on all three) |
| Plugin for Windows and macOS from one source tree | builds; loads on Linux under Proton (the Windows build); not yet loaded on Windows or macOS |
| Linux through Proton | confirmed on Linux: loads, hosts and joins |
| Other players visible and moving in your world | confirmed on Linux against the headless player in both directions, and between two real games |
| Stand-in characters removed when their player leaves | confirmed on Linux with Codeware (gone at once); with the game's own spawner a stand-in can appear late and stay behind |
| Menu entries to host, join, copy the invite, go to the host, leave | confirmed on Linux |
| Copy and paste of invites through the system clipboard | confirmed on Linux (through Wine); untested on Windows and macOS |
| Host's time of day for everyone | sending confirmed on Linux (seen on the headless player); applying it in a guest game untested |
| Chat and map markers (protocol) | done in the core; no in-game chat window yet |

## 0.2: fight together

| Area | Status |
| --- | --- |
| Weapon drawn or holstered sent to other players | confirmed on Linux |
| Weapons shown in other players' hands | confirmed on Linux with two games |
| Shots from other players | relayed and played on the stand-in, confirmed in the logs of both sides on Linux; not judged by eye |
| Stand-ins stay calm under fire | confirmed on Linux |
| Friendly fire switch reaches the other player | confirmed on Linux |
| Damage between players when the host enables it | confirmed on Linux between two games (a melee and a rifle hit relayed and applied, the victim stays on its feet); a hit that kills and friendly fire off not tested |
| Smart weapons locking on a stand-in | not seen to work; open |
| Health state sent to other players | confirmed on Linux |
| Health and death of other players shown | untested in game; experimental |
| Markers on the stand-in characters | confirmed on Linux on the HUD; minimap and world map not checked; a player beyond about 250 m has no character and no marker |
| Downed state and revive instead of loading a save | planned |
| Vehicles: seeing others drive, riding as a passenger | protocol and core done; scripts planned |
| Name tags | planned |
| The player's own look instead of a stand-in character | planned |

## Later: share the story

These are the hard parts, and the ones where a mod has to decide how much of the
single-player game to bend. They are listed in the order we expect to attempt them.

| Area | Notes |
| --- | --- |
| Shared enemies | One machine simulates each NPC, the others mirror it |
| Shared police and wanted level | Led by the host |
| Quest progress led by the host | Guests follow the host's decisions |
| Scenes, dialogue and cutscenes together | Waiting for everyone, shared choices |
| Loot and item transfers | Validated by the host |
| Fast travel and regrouping | "Move to host" exists in 0.1; shared fast travel later |

## What will stay out

No accounts, no master server, no server browser, no economy or role-play systems, no
scripting host, no content downloads between players, and no anti-cheat. Those belong to
a different kind of project.

## Platform notes

- **Windows.** The reference platform for the loaders CyberCross builds on.
- **Codeware.** Strongly recommended, not required. With it a stand-in appears within about a
  tenth of a second and is gone at once when its player leaves. Without it the game's own
  spawner is used, which can answer late and leaves stand-ins standing after their player
  has left. Codeware 1.21.6 needs redscript 0.5.32.
- **Linux.** Runs the Windows build of the mod under Proton; needs a launch option and a
  current Visual C++ runtime in the prefix.
- **macOS.** Depends on a community port of the plugin loader that supports one game
  build at a time. After each game patch the Mac side waits for that port. Loading a save
  from inside a running game does not work there yet, which is one reason CyberCross has
  every player use their own save.
