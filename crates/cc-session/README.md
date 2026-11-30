# cc-session

Sections 7 and 8 of `docs/PROTOCOL.md` on top of `cc-wire` and `cc-net`: the host and guest
logic of a session, and the playback of remote players. Like the crates below it, it does no
I/O, starts no threads and reads no clock. It takes time, datagrams and local input, and
yields datagrams, events and views, so the protocol is tested deterministically. The next
layer (`cc-runtime`) adds sockets and a thread, and `cc-ffi` the C interface in
`cybercross_core.h`; the shapes here follow that header.

## Driving a session

```rust
let mut host = Session::host(SessionConfig::new(&invite, "V", Platform::Linux, 2500))?;
let mut guest = Session::join(config, now, &[Path::Direct(host_addr), Path::Relay(link)])?;

session.handle_datagram(now, path, &bytes);   // every datagram received (relay envelope removed)
session.handle_timeout(now);                  // when next_timeout() is reached
session.set_local_state(now, local_state)?;   // the newest sample of the local player, every frame
session.send(now, &Outgoing::Chat { text })?; // CC_OUT_* messages
session.add_path(now, path)?;                 // a candidate learned later (guest)
session.leave(now);
while let Some(t) = session.poll_transmit(now) { send(t.path, &t.data) }  // wrap Relay paths yourself
while let Some(e) = session.poll_event() { handle(e) }
let wake_at = session.next_timeout();
```

`Time` is a `Duration` since any origin and must not run backwards (an earlier value is
treated as the latest seen). Drain `poll_transmit` and `poll_event` after every call above.

| Piece | Mirrors | Notes |
| --- | --- | --- |
| `Event` | `CC_EV_*` | `Event::slots()` gives the `u32`/`u64`/`f32`/string slots of `cc_event_*` |
| `Outgoing` | `CC_OUT_*` | `Outgoing::from_slots(..)` builds one from the `cc_send_*` slots |
| `LocalState` | `CC_F_*` settable fields | `set_f32`, `set_u32`, `set_u64` take field ids like `cc_local_*` |
| `RemoteView` | `CC_F_*` readable fields | `f32_field`, `u32_field`, `u64_field`, `str_field` take field ids like `cc_remote_*` |
| `Error` | `CC_ERR_*` | `code()` and `from_code()` |
| `SessionState`, `PathKind`, `SessionStats::get` | `CC_STATE_*`, `CC_EV_PATH`, `cc_stat_u32` | `CC_STAT_HUB_OK` is not this crate's and reads 0 |
| `abi` | every numeric id of the header | a test compares it with the header file |

`Session` events: a guest raises `State { Joined }` when the host accepts it and
`State { Offline, error }` when the session ends because of a failure; leaving by the
caller's own call raises nothing. A host raises no `State` events, so whoever creates it
decides when the state becomes `Hosting`.

## Host behaviour

The host judges each `Hello` in this order: wire version range, name rules, game patch
(equal, or either side 0), install ids kicked earlier in the session, session full; the
refusal is the `Welcome` status for the first that fails. Ids 2 to 8 are handed out lowest
free first, so a freed id is reused. A guest takes a place when accepted but counts as
present only when the transport reports it connected; only then does it get the join picture
and are the others told.

Join picture, in this order: `PeerJoined` for the host, every present guest and the new guest itself, then for each
of those players, in id order, the last `Equip`, `Health`, `VehicleEnter` and `Appearance`
held (a `VehicleExit` clears the held vehicle), then `Settings`, then `WorldTime` (unreliable)
if the host has sent one. Everything but `WorldTime` is reliable and ordered.

From a guest the host stamps the real id into every `id`/`from`/`owner` field, then uses and
forwards: `PlayerState`, `VehicleState`, `Fire`, `Chat`, `Equip`, `Health`, `VehicleEnter`,
`VehicleExit`, `Marker`, `Appearance` to every other guest; `Hit` only to its target and
only while friendly fire is on (a hit at the host becomes `Event::Hit`; a hit at itself, at
nobody or at an id that left is dropped without a strike). The host raises the same events
for its own game and feeds its playback. Host-only messages, malformed known messages and a
known type on the wrong kind of frame earn a strike; eight close the guest with a protocol
error. Unknown types are ignored. Limits per guest (token buckets holding one second): 30
`PlayerState`, 30 `VehicleState`, 30 `Fire`, 60 reliable messages (chat included) and 4 `Chat`
a second; the excess is dropped without a strike. `Kick` closes the connection with reason 3
and remembers the install id (the newest 256).

## Guest behaviour

Failures map to `Error`: `Full`, `Kicked`, `GamePatch`, `WireVersion`, `NameRejected` from the
`Welcome` status, `Timeout` when the host never answers, `ConnectionLost` for a transport
timeout after joining, `HostLeft` for a close with reason 0 or 4, `Kicked` for reason 3 and
`Protocol` for reason 2 or eight strikes against the host. The roster follows `PeerJoined` and
`PeerLeft`; `PeerJoined` is flagged `already_present` until the host's first `Settings`
(the end of the join picture) and never raised for the local player. Messages that name a
player the roster does not hold are dropped.

## Sending the local state

`set_local_state` stores the newest sample. `PlayerState` goes out 20 times a second while
position, angles or flags change and 5 times a second after 250 ms without a change;
`VehicleState` goes out 20 times a second while the driving flag is set. Sends sit on a fixed
grid, so a frame rate that does not divide 50 ms keeps the average. The teleported flag
is latched by the sample that carries it and rides on the next state that actually goes out;
the layer that keeps a `LocalState` between frames calls `clear_one_shot` after each commit.
`t_ms` is the caller's clock in milliseconds plus `SessionConfig::clock_origin`, wrapping.
A sample with a position that is not finite or beyond 100 000 units is refused.

## Playback

`Playback` is what the session feeds and the layer that draws reads from another thread
(`Session::playback()` returns an `Arc<Mutex<Playback>>`; the session holds the lock only
for a push). `view(player, now)` advances it and returns a `RemoteView`: call it once per
frame and player.

- Per sender, the clock offset is the minimum of `arrival - t_ms` over the last ten seconds
  of arrivals, computed on a `t_ms` unwrapped across the `u32` wrap. A sample more than two
  seconds older than the newest means the sender's clock restarted and the track starts over.
- 32 samples per stream are kept in `t_ms` order; duplicates and samples older than a full
  buffer are dropped, late ones are inserted.
- The player is drawn at `now - delay` (120 ms; `SessionConfig::playback_delay`, `set_delay`).
  Position, velocity and pitch interpolate linearly, yaw along the shorter arc, vehicle
  rotation by normalised linear interpolation on the nearer hemisphere. Past the newest
  sample the position follows the velocity for at most 250 ms and is then held with zero
  velocity. Yaw, flags, health, move and seat come from the sample at or before the
  instant.
- A sample with the teleported flag, or more than 8 m (3D) from the one before, is applied
  at once: the view holds the earlier sample until the instant reaches the jump, then
  moves. `snap` is set for exactly the view call in which the display time crosses the
  jump, for the first view with a state, and for a jump that arrived after its own time.
  A vehicle jump sets it too. The teleported bit is never in the view's flags.
- `age_ms` counts from the last `PlayerState` arrival; `has_state` turns on with the first.
- The vehicle is valid while its newest state arrived within a second, the displayed player
  sample has the driving flag and `clear_vehicle` was not called since (the session calls it
  on `VehicleExit`).
- Roster facts (name, platform, body, record, weapon from the last `Equip`, health state from
  the last `Health`, ping) are part of the view. A player must be added before samples are
  accepted, so a late datagram of a player who left is dropped.

## Bounds

Event queue 4096 (oldest dropped, counted in `SessionStats::events_dropped`), 7 guests, 256
remembered install ids, 8 playback tracks of 2 x 32 samples, offset window of 1024 entries.
Rate limits and strikes are per guest. No `unwrap`, `expect`, `panic!` or slice indexing in
non-test code (denied by lint).

## Tests

`cargo test -p cc-session` runs unit tests and integration tests over a deterministic star
network (`tests/common`, virtual time, latency, jitter, loss, per-link switches) with
transport-only peers that send arbitrary bytes. They cover joining (one, three and seven
guests, a full session, wrong patch and wire version, names, the join picture order, a guest
that never reports in), state exchange and the send rates, the forwarding matrix, forged ids,
every rate limit, strikes on both sides, kick and re-join, leaving, timing out, the host
leaving, id reuse, bounded tables under random valid and invalid input, the playback
(steady motion at several latencies with jitter and loss, the `u32` wrap, late and duplicate
samples, extrapolation, snap, yaw seam, vehicle rotation) and the constants against the header.

Not covered here: sockets, the hub and relay envelope, a real game, wall-clock behaviour.
`Session` has no test over a `Path::Relay`; `cc-net` covers path handling.
