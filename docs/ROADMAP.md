# Roadmap

CyberCross aims for the experience of the co-op mods that exist for Windows today, on
every platform the game runs on, while changing as little of the game as possible. This
page is honest about where it stands.

Legend: **done** means implemented and covered by automated tests that need no game;
**untested in game** means the code is written and compiles against the game's scripts,
but nobody has confirmed it in a running game yet; **planned** means not started. Nothing
has been confirmed in a running game so far, on any platform.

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
| Plugin for Windows and macOS from one source tree | builds; not yet loaded by a game |
| Linux through Proton | untested in game |
| Other players visible and moving in your world | untested in game |
| Menu entries to host, join, copy the invite, go to the host, leave | untested in game |
| Copy and paste of invites through the system clipboard | untested (Windows and macOS only) |
| Host's time of day for everyone | untested in game |
| Chat and map markers (protocol) | done in the core; no in-game chat window yet |

## 0.2: fight together

| Area | Status |
| --- | --- |
| Weapons shown in other players' hands | untested in game; experimental |
| Shots from other players | untested in game; experimental |
| Damage between players when the host enables it | untested in game; experimental |
| Health and death of other players shown | untested in game; experimental |
| Minimap pins for players | untested in game; experimental |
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
- **Linux.** Runs the Windows build of the mod under Proton; needs a launch option and a
  current Visual C++ runtime in the prefix.
- **macOS.** Depends on a community port of the plugin loader that supports one game
  build at a time. After each game patch the Mac side waits for that port. Loading a save
  from inside a running game does not work there yet, which is one reason CyberCross has
  every player use their own save.
