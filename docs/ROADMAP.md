# Roadmap

CyberCross aims for the experience of the co-op mods that exist for Windows today, on
every platform the game runs on, while changing as little of the game as possible. This
page is honest about where it stands.

Legend: **done** means implemented and covered by automated tests that need no game;
**confirmed on Linux** means it was seen working in a running game (game 2.5 under Proton,
with the headless player `cc-bot` or with two real games); **confirmed on macOS** means
the same on a Mac (game 2.5.0, with a Linux game as the other player); **untested in
game** means the code is written and compiles against the game's scripts, but nobody has
confirmed it in a running game yet; **planned** means not started. Nothing has been
confirmed on Windows so far. `docs/TESTING.md` has the details.

## 0.1: play in the same city

| Area | Status |
| --- | --- |
| Invite codes | done |
| Encrypted sessions, no accounts | done |
| Self-hostable hub: rendezvous and relay fallback | done; a hub behind a UDP tunnel relayed a session between two headless players that could not reach each other directly; not yet used by real games |
| NAT hole punching | written; needs two real networks to confirm |
| Direct connection by address (LAN, VPN, forwarded port) | done; tested on one machine only |
| Up to 8 players, host forwards | done |
| Headless test player (`cc-bot`) | done |
| Core on Windows, Linux and macOS | done (tests run on all three) |
| Plugin for Windows and macOS from one source tree | builds; loads on Linux under Proton (the Windows build) and on macOS; not yet loaded on Windows |
| Linux through Proton | confirmed on Linux: loads, hosts and joins |
| Other players visible and moving in your world | confirmed on Linux and on macOS, and between a Linux and a Mac game in both roles |
| Stand-in characters appear at once and are removed when their player leaves | confirmed on Linux with Codeware and with the game's own spawner; on macOS with Codeware |
| Menu entries to host, join, copy the invite, go to the host, leave | confirmed on Linux; on macOS the lines were seen, and hosting, joining and "go to host" were run through the same functions by a test script |
| Copy and paste of invites through the system clipboard | confirmed on Linux (through Wine) and on macOS; untested on Windows |
| Host's time of day for everyone | confirmed on Linux and macOS; the guest keeps its own date |
| A session survives loading a save, also after a death | confirmed on Linux for host and guest, on macOS for a host |
| Chat and map markers (protocol) | done in the core; no in-game chat window yet |

## 0.2: fight together

| Area | Status |
| --- | --- |
| Weapon drawn or holstered sent to other players | confirmed on Linux |
| Weapons shown in other players' hands | confirmed on Linux with two games |
| Shots from other players | relayed and played on the stand-in, confirmed in the logs of both sides on Linux; the muzzle flash was seen |
| Stand-ins stay calm under fire | confirmed on Linux |
| Friendly fire switch reaches the other player | confirmed on Linux |
| Damage between players when the host enables it | confirmed on Linux and from Linux to macOS, kills included; it is the weapon's base damage, without critical hits, perks or the victim's armour |
| Friendly fire off: weapon lowered at a stand-in, nothing relayed | confirmed on Linux |
| No police for hitting another player's stand-in | confirmed on Linux |
| Smart weapons locking on a stand-in | not seen to work; open |
| Health and death of other players shown | confirmed on Linux, and on Linux for a Mac player |
| Markers on the stand-in characters | confirmed on Linux on the HUD, the minimap and the world map, on macOS on the HUD and the minimap; a player beyond about 250 m has no character and no marker |
| Downed state and revive instead of loading a save | planned |
| Vehicles: seeing others drive, riding as a passenger | protocol and core done; a driving player is followed by the stand-in on foot (confirmed on Linux); showing the vehicle and riding along are planned |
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
- **Codeware.** Optional. With it and without it a stand-in appears within about a tenth of
  a second and is gone at once when its player leaves. Codeware 1.21.6 needs redscript
  0.5.32.
- **Linux.** Runs the Windows build of the mod under Proton; needs a launch option and a
  current Visual C++ runtime in the prefix.
- **macOS.** Depends on a community port of the plugin loader that supports one game
  build at a time. After each game patch the Mac side waits for that port. The macOS
  firewall has to allow the game before it can host.
