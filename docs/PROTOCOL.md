# CyberCross wire protocol

Version 1. This document is the source of truth for every byte CyberCross puts on the
network. The Rust crates implement it (`cc-wire`, `cc-net`, `cc-hub`, `cc-session`); the
game plugin and the scripts never see wire data.

All integers are little-endian. `str8` is one length byte followed by that many bytes of
UTF-8. `addr` is `[family:1][ip:4|16][port:2]` with family 4 or 6.

## 1. Model

- A session has one **host** and up to seven **guests** (`MAX_PLAYERS = 8`). The topology
  is a star: guests talk only to the host and the host forwards.
- Every player runs their own copy of the game in their own save. The session overlays the
  other players, their combat and the host's clock onto that world.
- A **hub** is an optional, untrusted rendezvous and relay server. It introduces guests to
  the host, helps both sides open a direct path through NAT, and relays packets when no
  direct path works. It never holds a key and cannot read or alter session traffic.
- The **invite** is the only secret. Whoever holds it can join; nobody else can.

## 2. Limits and defaults

| Name | Value |
| --- | --- |
| `WIRE_VERSION` / `MIN_WIRE_VERSION` | 1 / 1 |
| `MAX_PLAYERS` | 8 |
| `DEFAULT_HUB_PORT` | UDP 27077 |
| `DEFAULT_GAME_PORT` | UDP 27078 |
| `MAX_DATAGRAM` | 1200 bytes, outermost |
| `RELAY_OVERHEAD` | 11 bytes |
| `MAX_INNER_DATAGRAM` | 1189 bytes |
| `MAX_MESSAGE` | 1024 bytes, one application message |
| Player name | 1 to 24 bytes |
| Chat text | 1 to 200 bytes |

## 3. Invites

An invite carries a 100-bit random secret written as 20 characters of the alphabet
`ABCDEFGHJKLMNPQRSTUVWXYZ23456789` (5 bits each, most significant bits first), shown in
groups of five: `K7Q4M-X2PD9-HTRVA-3NWB8`. Parsing ignores case, dashes and whitespace and
rejects any other character.

The 100 bits are packed into 13 bytes (`secret`, the last four bits zero). Two values are
derived with BLAKE2s-256:

- `room_id = first 8 bytes of BLAKE2s("CyberCross room v1" || secret)`, read as a `u64`.
  The hub sees this value.
- `psk = BLAKE2s("CyberCross psk v1" || secret)`, 32 bytes. Only invite holders can
  compute it. It never goes on the wire.

Address suffixes say where to find the host:

| Form | Meaning |
| --- | --- |
| `CODE` | use the hub from the local configuration |
| `CODE@host[:port]` | use this hub (default port 27077) |
| `CODE#host[:port]` | connect straight to the host at this address (default port 27078) |
| `CODE@hub#host` | try the direct address and the hub together |

IPv6 literals are written in brackets. Host names are resolved by the client.

## 4. Datagram kinds

The first byte of every UDP datagram selects its kind. Peers and hubs ignore kinds they
do not know and anything shorter than its fixed header.

| Byte | Kind | Direction |
| --- | --- | --- |
| `0x01` | `HUB_REQ` | client to hub |
| `0x02` | `HUB_RSP` | hub to client |
| `0x03` | `RELAY` | client to hub to client |
| `0x10` | `HS_INIT` | guest to host |
| `0x11` | `HS_RESP` | host to guest |
| `0x12` | `DATA` | either |
| `0x13` | `PUNCH` | either |

## 5. Hub protocol

The hub protocol is cleartext. Nothing in it is secret: a `room_id` reveals nothing about
the invite, and everything the peers say to each other is sealed (section 6).

`HUB_REQ = [0x01][op:1][cookie:8][body]`, `HUB_RSP = [0x02][op:1][body]`.

**Cookies.** The hub keeps a secret that rotates every 60 seconds and accepts the current
and the previous one. `cookie = first 8 bytes of BLAKE2s-MAC(secret, client ip || port)`.
A request without a valid cookie gets only a `COOKIE` response, and requests shorter than
32 bytes are dropped, so the hub never answers an unverified address with more bytes than
it received. Clients pad every request with zeros to at least 32 bytes, and the hub ignores
bytes after the last field of a request. The cookie is checked before the body is read;
requests with an unknown `op` are dropped.

The hub treats an IPv4-mapped IPv6 address as the IPv4 address it stands for, in cookies,
in its tables and in the addresses it reports.

| Op | Request body | Response |
| --- | --- | --- |
| `0x01 HELLO` | padding | `COOKIE = [0x02][0x01][cookie:8][observed:addr]` |
| `0x02 REGISTER` | `[room_id:8][host_token:8][wire_version:2][max_players:1][n:1][n × addr]` | `REGISTERED = [0x02][0x02][room_id:8][ttl_s:2][observed:addr]` |
| `0x03 JOIN` | `[room_id:8][wire_version:2][n:1][n × addr]` | `JOINED = [0x02][0x03][room_id:8][link:2][host_observed:addr][n:1][n × addr]` |
| `0x04 PEER` | (hub to host only) | `[0x02][0x04][room_id:8][link:2][guest_observed:addr][n:1][n × addr]` |
| `0x05 ERROR` | (response only) | `[0x02][0x05][req_op:1][code:1]` |
| `0x06 LEAVE` | `[room_id:8][link:2][host_token:8]` | none |

The address lists are the sender's own local candidates (LAN addresses and port), at most
four. `observed` is the public address the hub saw the request come from.

- **REGISTER.** The host picks a random `host_token` and repeats `REGISTER` every 10
  seconds. A room lives 30 seconds past its last refresh. A `REGISTER` for a live room is
  accepted from a new address only with the same token; otherwise the answer is
  `ERROR(ROOM_TAKEN)`.
- **JOIN.** The hub gives the guest a non-zero `link`, unique within the room, tells the
  guest where the host is, and sends the host a `PEER` notice with the guest's addresses.
  The guest repeats `JOIN` every 10 seconds while it wants the relay; a repeat from the
  same address keeps its `link`, and the hub sends `PEER` again each time so a lost notice
  repairs itself. A link lives 30 seconds past its last refresh. A room accepts
  `max_players - 1` links. A host's `REGISTER` and a guest's `JOIN` can cross, so a guest
  keeps asking for three seconds before it treats `ERROR(ROOM_NOT_FOUND)` as final.
- **Versions.** The hub refuses a `wire_version` of 0 or one newer than it knows with
  error 5. It does not compare the host's version with the guest's; the peers settle that
  between themselves (section 9).
- **LEAVE.** With `link = 0` and the right token, the host closes the room. With a
  non-zero `link`, sent from that link's address, the guest releases it.

Error codes: `1` bad request, `2` room not found, `3` room taken, `4` room full,
`5` version not supported, `6` rate limited, `7` hub full.

`room_id` and `host_token` travel in the clear, so someone who can read the traffic
between a host and the hub can close that room or register it for themselves. That denies
service and nothing more: joining still needs the invite, which the hub never sees.

**Relay.** `RELAY = [0x03][room_id:8][link:2][inner datagram]`. If the source address is
the room's host, the hub forwards the datagram unchanged to that link's guest. If the
source address is that link's guest, it forwards it unchanged to the host. Anything else
is dropped. Relayed datagrams are capped at `MAX_DATAGRAM` and metered per link.

**Punch.** `PUNCH = [0x13][room_id:8]`. After a `JOIN`, the host and the guest each send
`PUNCH` to every address they learned for the other, ten times a second for five seconds.
The content is ignored; the packets exist to open NAT mappings.

**Hub limits (defaults).** 4096 rooms, 8 links per room, 20 requests per second and 4 new
rooms per minute per source address, 512 kbit/s relayed per link.

## 6. Peer transport

### 6.1 Handshake

Noise `NNpsk0` with X25519, ChaCha20-Poly1305 and BLAKE2s
(`Noise_NNpsk0_25519_ChaChaPoly_BLAKE2s`), `psk` from the invite, and
prologue `"CyberCross" || wire_version:2 || room_id:8 || init_conn:4`.

- `HS_INIT = [0x10][wire_version:2][init_conn:4][noise message 1]`, payload `Hello`.
- `HS_RESP = [0x11][init_conn:4][noise message 2]`, payload `resp_conn:4 || Welcome`.

`init_conn` and `resp_conn` are random non-zero connection ids chosen by each side for the
packets it wants to *receive*. Both are authenticated: `init_conn` is part of the
prologue, so an `HS_INIT` whose header was altered fails the first check, and `resp_conn`
travels inside the encrypted payload. The `wire_version` in the prologue is the one in the
`HS_INIT` header, so a host can answer a guest that speaks another version. Because the first Noise message is already keyed by `psk`,
a host discards an `HS_INIT` from anyone without the invite after one hash and one AEAD
check, without doing a key exchange and without replying.

The guest repeats `HS_INIT` (the same bytes) on every candidate path every 250 ms, backing
off to one second, for ten seconds. The host answers a repeated `HS_INIT` with the same
`HS_RESP` it sent before, for 60 seconds. After that it ignores the handshake: it keeps
the ephemeral keys of the most recent 4096 handshakes it passed on to the session, so a
recorded `HS_INIT` cannot be replayed later to occupy a place.

A host that refuses a guest still answers, with `resp_conn = 0` and a `Welcome` whose
status says why; no connection exists afterwards. The host treats an accepted guest as
present only once the guest's first `DATA` packet has arrived. The addresses an `HS_INIT`
came from are answered but are not yet paths of the connection: the host sends nothing
else to them until an authenticated `DATA` packet arrives from one.

### 6.2 Data packets

`DATA = [0x12][dst_conn:4][counter:8][ciphertext]`. The cipher is ChaCha20-Poly1305 with
the Noise transport key for that direction (the first key of the Noise split protects
guest-to-host packets, the second host-to-guest). The 13 header bytes are the associated
data. The 12-byte nonce is four zero bytes followed by `counter`, which starts at zero and
increases by one per packet. A receiver drops packets
whose counter it has already seen or that fall 2048 or more behind the highest one.
`dst_conn` identifies the connection whatever address the packet arrives from, which is
what lets a connection move between the relay and a direct path.

Plaintext: `[flags:1][ack_base:4][ack_bits:4]` then zero or more frames.

- `flags` bit 0 says the ack fields are valid.
- `ack_base` is the low 32 bits of the highest counter received; bit `i` of `ack_bits`
  acknowledges counter `ack_base - 1 - i`.

| Frame | Layout | Meaning |
| --- | --- | --- |
| `0x01 UNRELIABLE` | `[len:2][bytes]` | one message, may be lost or reordered |
| `0x02 RELIABLE` | `[channel:1][seq:2][len:2][bytes]` | one message, delivered once and in order per channel |
| `0x03 PING` | `[id:4]` | answer with `PONG` on the same path |
| `0x04 PONG` | `[id:4]` | |
| `0x05 CLOSE` | `[reason:1]` | the sender has closed the connection |

Reliable channels are 0 to 3 with independent 16-bit sequence numbers. A message may be
sent only while its sequence number is less than 512 ahead of the oldest unacknowledged
one on its channel. A packet is declared lost when a packet sent at least three
later has been acknowledged, or after the retransmission timeout
(`srtt + 4 × rttvar`, clamped to 100 ms to 2 s); its reliable frames are sent again in a
new packet. A connection that has more than 4096 reliable messages or 1 MiB queued is
closed. Packets carrying reliable frames or a `PING` are acknowledged within 20 ms.

An idle connection sends a `PING` every second. A connection that receives nothing valid
for 15 seconds is closed.

An authenticated packet that contains a truncated frame, an unknown frame type, a channel
above 3, a message longer than `MAX_MESSAGE` or a reliable sequence number 512 or more
ahead of the next expected one closes the connection with reason 2. Frames cannot be
skipped, so a new frame type needs a new `WIRE_VERSION`.

Close reasons: `0` normal, `1` timeout, `2` protocol error, `3` kicked, `4` session
ended, `5` overflow.

### 6.3 Paths

A path is either a direct address or the relay link. A path is *valid* while an
authenticated packet has arrived on it in the last five seconds. While a peer has an
active path, receiving alone does not make it switch to another one: it first needs an
answer on that path to something it sent there (a `PONG`, or an acknowledgement of a
packet that went out on it), so a copied packet cannot steer a running session to another
address. A peer that has no active path, at the start of a connection or after every path
has gone quiet, adopts the path of the next authenticated packet. A peer sends on the best
valid path, preferring direct over relay and lower round-trip time among direct paths. It
probes each other known path with a `PING` once a second (direct candidates for 30 seconds
after learning them, the relay every five seconds for as long as the session lasts). If
the active path goes quiet for three seconds the peer falls back to another valid path, or
sends on all known paths until one answers.

## 7. Session messages

A message is `[type:1][body]`. Types `0x01` to `0x1F` travel in `RELIABLE` frames on
channel 0; types `0x20` and up travel in `UNRELIABLE` frames.

### 7.1 Handshake payloads

```
Hello   = "CCX1" | wire_version:u16 | min_wire:u16 | mod_version:3×u8 | platform:u8
        | game_patch:u16 | game_build:str8(≤32) | caps:u64 | install_id:16 bytes
        | name:str8 | body:u8 | record:u64
Welcome = status:u8 | wire_version:u16 | game_patch:u16 | your_id:u8 | max_players:u8
        | settings:u32 | host_name:str8
```

- `platform`: 1 Windows, 2 Linux (Proton), 3 macOS, 4 headless.
- `game_patch` is the content patch times 1000 (`2500` for 2.5), which is the same on
  every platform; `game_build` is the platform's own build string and is informational.
- `install_id` is a random value stored in the local configuration.
- `body`/`record` describe how the player wants to be shown (section 7.4).
- `status`: `0` accepted, `1` wire version not supported, `2` different game patch,
  `3` session full, `4` kicked from this session, `5` name rejected. For a non-zero
  status the remaining fields carry the host's versions and zeros.

A kick is remembered by the `install_id` the guest reported, for the rest of the session.
That holds back an unmodified client only; ending the session and starting a new one, with
a new invite, removes someone for good.

The host rejects a guest whose `game_patch` differs from its own, unless either side
reports `0` (headless tools). It checks, in this order: wire version, name, game patch,
kicked, full. A `Hello` that does not decode is answered with status 5 when only its name
breaks the text rules, and with status 1 otherwise.

### 7.2 Reliable messages

| Type | Name | Body | Sent by |
| --- | --- | --- | --- |
| `0x01` | `PeerJoined` | `id:u8, platform:u8, name:str8, body:u8, record:u64` | host |
| `0x02` | `PeerLeft` | `id:u8, reason:u8` | host |
| `0x03` | `Chat` | `from:u8, text:str8` | any |
| `0x04` | `Equip` | `id:u8, slot:u8, item:u64` | any |
| `0x06` | `Hit` | `from:u8, target:u8, damage:f32, flags:u8` | any |
| `0x07` | `Health` | `id:u8, percent:u8, state:u8` | any |
| `0x08` | `VehicleEnter` | `id:u8, record:u64, seat:u8` | any |
| `0x09` | `VehicleExit` | `id:u8` | any |
| `0x0A` | `Kick` | `target:u8` | host |
| `0x0B` | `Settings` | `flags:u32` | host |
| `0x0C` | `Marker` | `from:u8, kind:u8, pos:3×f32` | any |
| `0x0D` | `Appearance` | `id:u8, body:u8, record:u64` | any |

Player ids are 1 for the host and 2 to 8 for guests; every id field must hold one of
those, so a guest fills in its own id even though the host overwrites it. `Health.percent`
is 0 to 100. `item` and `record` are TweakDB ids
as 64-bit numbers; receivers look them up in their own game data and ignore ids they do
not have. `Equip.slot` 0 is the weapon in hand, and `item` 0 there means holstered; other
slots are reserved, are forwarded like any `Equip`, and are neither held for the join
picture nor reported as the weapon in hand. `Hit.flags`: bit 0 headshot, bit 1 melee,
bit 2 explosive. Receivers clamp `Hit.damage` to their own limit. `Health.state`:
0 alive, 1 downed, 2 dead. `Settings.flags`: bit 0 friendly fire, bit 1 host clock.
`PeerLeft.reason` uses the close reasons of section 6.2.

### 7.3 Unreliable messages

```
0x20 PlayerState  = id:u8 | t_ms:u32 | flags:u16 | pos:3×f32 | vel:3×i16 | yaw:i16
                  | pitch:i16 | health:u8 | move:u8 | seat:u8 | reserved:u8
0x21 VehicleState = owner:u8 | t_ms:u32 | record:u64 | pos:3×f32 | rot:4×i16 | vel:3×i16
                  | ang_vel:3×i16 | flags:u8 | health:u8
0x22 WorldTime    = t_ms:u32 | game_seconds:u32 | weather:u64
0x23 Fire         = id:u8 | weapon:u64 | origin:3×f32 | target:3×f32 | flags:u8
```

- `t_ms` is the sender's own millisecond clock, starting anywhere and wrapping.
- `vel` is in centimetres per second, `ang_vel` in hundredths of a radian per second.
- `yaw` and `pitch` are degrees scaled by 32768/180. `rot` is a unit quaternion (i, j, k,
  r) scaled by 32767.
- `health` is 0 to 255 for 0 to 100 percent. `seat` is `0xFF` on foot.
- `PlayerState.flags`: bit 0 in vehicle, 1 crouching, 2 sprinting, 3 aiming, 4 weapon
  drawn, 5 in air, 6 swimming, 7 downed, 8 dead, 9 driving, 10 in combat, 11 in a menu,
  12 in a scene, 13 teleported (the receiver must snap rather than interpolate).
- `move`: 0 idle, 1 walk, 2 jog, 3 sprint, 4 crouch walk, 5 slide, 6 climb, 7 fall.
- `Fire.flags` and `VehicleState.flags` have no bits defined yet. Senders write 0 and
  receivers ignore the field.

Players send `PlayerState` 20 times a second while moving and 5 times a second while
still, and `VehicleState` 20 times a second while driving. The host sends `WorldTime`
every five seconds and to each new guest.

### 7.4 Appearance

`body` is 0 unknown, 1 masculine, 2 feminine. `record` is the TweakDB character record the
player would like to be shown as, or 0 for the receiver's default for that body. Receivers
accept a `record` only if it is on their local allow-list.

### 7.5 What the host does

- Stamps the sender's real id into every `id`, `from` and `owner` field of a guest's
  message before using or forwarding it.
- Forwards `PlayerState`, `VehicleState`, `Fire`, `Chat`, `Equip`, `Health`,
  `VehicleEnter`, `VehicleExit`, `Marker` and `Appearance` to every other guest.
- Delivers `Hit` only to its target, and only when friendly fire is on. A `Hit` aimed at
  the sender itself or at an id that is not in the session right now is dropped without a
  strike, because it can cross a `PeerLeft`.
- Sends a new guest a `PeerJoined` for every player including itself. Then, for each
  player in id order, the last `Equip` for slot 0, `Health`, `VehicleEnter` and
  `Appearance` it holds. Then `Settings` and the last `WorldTime` it sent.

### 7.6 Validation

Every decoder checks lengths before reading and rejects trailing bytes. In addition:

- Floats must be finite. Positions must be within 100 000 units of the origin.
- Names and chat must be valid UTF-8 without control characters (below `0x20`, `0x7F`) or
  bidirectional overrides (`U+202A` to `U+202E`, `U+2066` to `U+2069`), and must not be
  empty after trimming.
- Ids must name a player in the session. Enum fields must hold a defined value, and flag
  fields with defined bits (`Hit.flags`, `Settings.flags`, `PlayerState.flags`) must not
  have others set; a new flag therefore needs a new `WIRE_VERSION`. `Hit.damage` must not
  be negative. The squared length of `VehicleState.rot` must be between 0.75 and 1.25.
- `WorldTime` is a host-only message like `PeerJoined`, `PeerLeft`, `Kick` and `Settings`.
- A guest that sends a host-only message, or a known message that fails to decode, earns a
  strike. Eight strikes close its connection with reason 2. A guest applies the same rule
  to its host and leaves.
- Unknown message types are ignored, so newer builds can add messages. Reliable channels
  1 to 3 carry nothing in this version; a message that arrives on one is ignored without
  a strike.
- The host caps each guest at 30 `PlayerState`, 30 `VehicleState`, 30 `Fire`, 60 reliable
  messages and 4 `Chat` per second; the excess is dropped without a strike.

No message carries a file, a path, a URL, a script or a class name. A peer can only
supply numbers and short display strings.

## 8. Playing back remote state

Receivers keep the last 32 `PlayerState` samples per player. Each sample is placed on the
local clock at `t_ms + offset`, where `offset` is the smallest `arrival − t_ms` seen in the
last ten seconds for that sender. The player is drawn at `now − delay`, with `delay`
starting at 120 ms, by interpolating between the two samples around that time. Past the
newest sample the position is extrapolated along `vel` for at most 250 ms and then held.
A sample with the teleported flag, or farther from the previous one than the larger of
eight metres and 90 m/s times the time between the two, is applied at once.

## 9. Compatibility

A build never changes the meaning of an existing field. New messages get new type bytes
and old builds ignore them. A change that old builds cannot ignore raises `WIRE_VERSION`;
`Hello` carries the lowest version the sender still speaks so both sides can settle on a
common one, and a host that cannot answers `Welcome` with status 1 and its own version.
