# Security model

CyberCross runs inside your game and talks to other people's computers. This page says
what it protects, what it does not, and how to report a problem.

## Who can do what

**Someone without the invite** cannot join, cannot read the session and cannot make a host
do any real work. The invite's secret never leaves the players' machines; the hub only
sees a number derived from it. A host throws away connection attempts that were not made
with the invite before doing any key exchange and without replying, so a session cannot be
found or probed by scanning.

**The hub** is treated as untrusted. It introduces players and forwards sealed packets. It
holds no keys and has no accounts. A hub operator can see the addresses of the players who
use it, when they play and how much they send, and can refuse service. A hub operator
cannot read, change or inject session traffic, and cannot join a session it relays.

**Another player in your session** can send you their position, movement, weapon and
vehicle identifiers, chat text, markers and, if the host allows friendly fire, damage. That
is all. The protocol has no message that carries a file, a path, a link, a script or the
name of something to load. Identifiers are numbers looked up in your own copy of the game
and ignored when unknown. Text is length-limited, stripped of control and
direction-override characters, and only ever displayed. Your save is never sent to anyone
and nobody's save is loaded on your machine.

**The host** additionally decides who is in the session, sets the clock everyone follows
and relays the other players' messages. A dishonest host can lie about where players are,
drop messages or kick you. It cannot do anything to your computer or your save beyond what
any player can.

Play with people you trust to behave in a game; you do not need to trust them with your
machine.

## Privacy

On a direct connection the other side sees your public IP address, as with any
peer-to-peer game. When packets go through a hub, the players do not see each other's
addresses, but the hub sees both. A self-hosted hub (`crates/cc-hub`) keeps that
information with you. Hubs do not log full addresses at the default log level.

CyberCross has no accounts, no telemetry, no update check and no central server. The only
network traffic it creates is to the hub and the players of a session you host or join.

## Design notes

- The handshake is Noise `NNpsk0` (X25519, ChaCha20-Poly1305, BLAKE2s) keyed by the
  invite, with fresh keys for every connection, so recorded traffic cannot be decrypted
  later even if an invite leaks afterwards.
- Every packet after the handshake is authenticated and has a counter that is never
  reused; replayed and stale packets are dropped.
- Everything that reads bytes from the network is written in safe Rust with explicit
  bounds, and is exercised with malformed and random input in the test suite.
- Per-player rate limits and queue limits are enforced by the host and by the hub.
  Breaking the protocol repeatedly ends the connection.
- Anyone who holds the invite is a full participant. An invite is as sensitive as a
  password to the session: share it privately, and start a new session to get a new one.

## Not covered

- **Cheating.** Each game simulates its own player. A modified client can misreport its
  own position or damage. CyberCross is for playing with friends and does not try to be
  an anti-cheat.
- **Denial of service** against your connection by someone who knows your IP address.
  Using a hub avoids handing that address to the other players.
- **Other mods and the loaders.** CyberCross relies on RED4ext, redscript and, where
  installed, Codeware. Their security is their own.

## Reporting

Please report vulnerabilities privately through the repository's security advisories
("Report a vulnerability" under the Security tab) rather than a public issue, with the
version, the platform and the steps to reproduce.
