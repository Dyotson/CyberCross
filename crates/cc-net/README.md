# cc-net

The peer transport of CyberCross: section 6 of `docs/PROTOCOL.md` as a state machine with
no I/O. It performs the Noise handshake, seals and opens `DATA` packets, delivers
messages on four reliable ordered channels and one unreliable one, and keeps a connection
alive across paths (direct addresses and the hub relay). It knows nothing about sockets,
hubs, threads or game messages: the caller supplies the time and the datagrams.

## Driving an endpoint

```rust
let mut ep = Endpoint::new(Config::new(psk, room_id, WIRE_VERSION));

// every received datagram, with the path it arrived on (relay envelope already removed)
ep.handle_datagram(now, Path::Direct(addr), &bytes);
// when next_timeout() is reached
ep.handle_timeout(now);
// drain after every call above and after every send
while let Some(t) = ep.poll_transmit(now) { send(t.path, &t.data) }   // wrap Relay paths yourself
while let Some(e) = ep.poll_event() { handle(e) }
let wake_at = ep.next_timeout();                                      // None: nothing scheduled
```

`Time` is a `Duration` since any origin; it must not run backwards (an earlier value is
ignored, the endpoint keeps the latest it has seen). Every call that can change state takes
`now`, so there is no hidden clock.

`Path` is `Direct(SocketAddr)` or `Relay(u16)`. The endpoint only compares paths and prefers
direct ones. A datagram on a relay path is produced at most `MAX_INNER_DATAGRAM` (1189)
bytes long, so wrapping it in the 11-byte envelope never exceeds `MAX_DATAGRAM`.

### Guest

`connect(now, hello, candidates)` creates the single outbound connection and sends `HS_INIT`
on every candidate (every 250 ms, backing off to 1 s, for 10 s). The outcome is one of
`Connected { payload: welcome }`, `Rejected { payload }` or `Closed { reason: Timeout }`.
`add_path` hands in candidates learned later; during the handshake they receive `HS_INIT`
at once. A guest-only endpoint sets `Config::listen = false`.

### Host

A valid `HS_INIT` becomes `Incoming { token, hello, wire_version, path }`. Answer it with
`accept(now, token, welcome)`, which returns the `ConnId`, or `reject(now, token, welcome)`.
A reject still sends `HS_RESP` so the guest learns why, and creates no connection. Repeated
`HS_INIT`s get the identical cached reply. `Connected` fires on the host when the guest's
first authenticated packet arrives (its payload is empty).

The connection can be written to as soon as `accept` returns, but it has no path yet: the
addresses an `HS_INIT` came from only receive the `HS_RESP` (one per `HS_INIT`), and the
first authenticated `DATA` packet gives the connection its first path. Until then queued
messages wait, nothing is sent and `next_timeout` does not ask for a wake-up on their
account; a connection whose guest never answers closes with `Timeout` after the handshake
timeout.

The connection ids and the response code are authenticated. `init_conn` is part of the Noise
prologue (`"CyberCross" || wire_version:2 || room_id:8 || init_conn:4`, little-endian), so a
copy of an `HS_INIT` with another id does not open and leaves no trace. `HS_RESP` is
`[0x11][init_conn:4][noise message 2]` and its encrypted payload is `resp_conn:4 || Welcome`;
`resp_conn = 0` means refused. `accept` and `reject` take only the `Welcome`, at most
`MAX_HANDSHAKE_PAYLOAD - 4` bytes (`Error::PayloadTooLarge` otherwise), and the guest gets it
back in `Connected` or `Rejected` without the id.

### Connections

| Call | Notes |
| --- | --- |
| `send_unreliable(now, conn, data)` | At most `MAX_MESSAGE` bytes. At 256 queued the oldest is dropped. |
| `send_reliable(now, conn, channel, data)` | Channels 0 to 3. Over 4096 messages or 1 MiB queued it closes the connection and returns `Error::Overflow`. |
| `close(now, conn, reason)` | Sends `CLOSE` twice on the working paths; queued data is discarded. |
| `stats(conn)` | Smoothed RTT, active path, bytes in and out, loss estimate, drop counters. |

Events: `Incoming`, `Connected`, `Rejected`, `Message { reliable, channel, data }`,
`PathChanged`, `Closed { reason, by_peer }`. Messages are delivered once; reliable ones in
order per channel. Keep draining events: if more than `max_pending_events` pile up,
unreliable messages are shed and a reliable one closes the connection with `Overflow`.

## Security properties

- Noise `NNpsk0` with the prologue of 6.1. The first message is opened with one hash and one
  AEAD check; a stranger gets no reply, no state and costs no X25519.
- `DATA` is ChaCha20-Poly1305 with the packet counter as nonce and the 13-byte header as
  associated data. Counters are checked against a 2048-wide window before decryption and
  recorded only after it succeeds; a connection ends long before 2^40 packets.
- A path becomes valid only through an authenticated, non-replayed packet. A new direct path
  carries traffic only once a probe sent to it has been answered, so a copied packet cannot
  steer a session to another address.
- Bounded state: pending handshakes (16, 4 per source), connections (16), answered-handshake
  cache (64), tracked packets, probes, paths per connection (8), reorder buffers (512 per
  channel), reliable queues and the event queue. Every length is checked, malformed input is
  dropped, and an authenticated packet with broken framing closes the connection with
  `ProtocolError`. No unsafe code; `unwrap`, `expect`, `panic!` and slice indexing are denied
  by lint outside tests.

## Tests

`cargo test -p cc-net` runs unit tests and integration tests over a deterministic network
simulator (`tests/common`) with latency, jitter, loss, duplication, reordering, link failure
and a relay model, in virtual time with a small PRNG.
