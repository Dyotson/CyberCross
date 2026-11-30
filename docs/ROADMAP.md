# Roadmap

CyberCross aims for the experience of the co-op mods that exist for Windows today, on
every platform the game runs on, while changing as little of the game as possible. This
page is honest about where it stands.

Legend: **done** means implemented and covered by automated tests; **in game** means it
also has to be confirmed in a running game on each platform; **in progress** means being
built now; **planned** means not started.

## 0.1: play in the same city

| Area | Status |
| --- | --- |
| Invite codes, copy and paste to join | in progress |
| Encrypted sessions, no accounts | in progress |
| Self-hostable hub: rendezvous, NAT hole punching, relay fallback | in progress |
| Direct connection by address (LAN, VPN, forwarded port) | in progress |
| Up to 8 players, host forwards | in progress |
| Headless test player (`cc-bot`) | in progress |
| Windows, Linux (Proton) and macOS from one source tree | in progress |
| Other players visible and moving in your world | in progress |
| Menu entries to host, join, copy the invite, go to the host, leave | in progress |
| Host's time of day for everyone | in progress |
| Chat and map markers (protocol) | in progress |

## 0.2: fight together

| Area | Status |
| --- | --- |
| Weapons shown in other players' hands | planned |
| Shots and impacts from other players | planned |
| Damage between players when the host enables it | planned |
| Downed state and revive instead of loading a save | planned |
| Vehicles: seeing others drive, riding as a passenger | planned |
| Name tags and minimap pins for players | planned |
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
