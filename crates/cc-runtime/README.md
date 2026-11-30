# cc-runtime

The layer between the protocol crates and the C interface. `Client` is the object behind
`cybercross_core.h`: one method per C function, with the behaviour the header documents.
`cc-ffi` wraps it in `extern "C"`; `cc-bot` uses it directly. The session logic
(`cc-session`), the transport (`cc-net`) and the hub client state machines (`cc-hub`) do no
I/O; this crate adds the sockets, the thread, the clock, the settings file, the log file and
the clipboard.

```rust
let mut client = Client::new(ClientParams { data_dir, platform: abi::PLATFORM_LINUX, game_patch: 2500, game_build })?;
client.host();                       // or client.join(invite); state is CONNECTING until the first frame
loop {
    client.local_f32(abi::F_POS_X, x); // ... then once per frame:
    client.local_commit();
    client.frame(dt);                // events and remote players become visible here
    while client.event_next() != abi::EV_NONE { /* event_u32, event_str, ... */ }
    for i in 0..client.remote_count() { client.remote_select(client.remote_id_at(i)); /* remote_f32 ... */ }
}
```

## Threads

One session has one **network thread** (`cybercross-net`) and one small reader thread per
socket (`cybercross-recv`), which only moves datagrams into a bounded queue so the network
thread can block on a single place. Name lookups run on a short-lived thread of their own
(`cybercross-resolve`), so neither the game thread nor the network thread waits on DNS. The
game thread calls `Client` methods only.

The network thread owns the `Session`, the hub client machines and the send side of the
sockets. It sleeps in `recv_timeout` until the earliest of: the session's next timeout, the hub
machines' deadlines, the next punch round, a held-back path, the join deadline, or half a
second. The game thread wakes it when it changes the mailbox. Datagrams are stamped when the
reader receives them, and that stamp is the arrival time the session sees.

The two threads meet in the **mailbox**, one mutex-protected record:

| Direction | Content | Bound |
| --- | --- | --- |
| game to network | newest local state (a teleport flag is kept until collected) | one |
| game to network | outgoing messages | 512, `send_commit` fails beyond |
| network to game | events | 4096, the oldest is dropped and counted |
| network to game | state, error, statistics, hub status, table sizes | one |
| network to game | the session's `SharedPlayback` handle | one |

`frame` takes the events, then locks the playback and asks it for each remote player's view
at the current instant (`Instant` since the session clock started, the same clock the network
thread uses), so interpolation is exact for the frame and costs the network thread nothing.
The session, including the host's forwarding, runs on the network thread and does not need
`frame` to be called: a paused game changes nothing but the age of the events it has not
taken. A pause test (`tests/sessions.rs`) checks this and the bounds.

`host`/`join` start a session and return; `leave` hands the shutdown to the network thread,
which sends the closing packets (and `LEAVE` to the hub) in the background. Starting another
session waits up to 600 ms for the previous thread to release its socket, which matters when
the configured port is fixed. `shutdown` (and `Drop`) waits up to 2 s.

## Sockets and the hub

An IPv4 socket and, if binding works, an IPv6 socket; each is used only for its own family.
The standard library cannot set `IPV6_V6ONLY`, so where a v6 socket is dual-stack by default
(Linux) it cannot share the v4 port and gets its own; it can then also receive IPv4-mapped
packets on that port, which are treated as the IPv4 address. Everything that leaves for a
given family, including hub traffic, relay envelopes and punch packets, leaves from that
family's one socket, so the hub and the peers see one source address.

- Host without a hub: the invite is `CODE#ip:port` with the machine's LAN address (found by
  asking the routing table, which sends nothing) and the bound port; `127.0.0.1` when there is
  no route. A configured port that is taken is replaced by a free one with a warning.
- Host with a hub (`hub` setting): the invite is `CODE@hub` and a `HostRegistration` keeps the
  room alive; its candidates are the LAN address and port, plus a global IPv6 address if any.
  `CC_STAT_HUB_OK` follows the registration's health.
- Join: `CODE#host` resolves and tries the host directly; `CODE@hub` (or a bare `CODE` with a
  hub in the settings) runs a `GuestJoin`; the session starts when the hub reports the relay
  link and the host's addresses, with the relay and every direct address as candidates.
  Direct addresses and the host's reply both start `PunchSchedule`s. `CODE@hub#host` does both.
  Paths learned later are added to the running session with `add_path`.
- Failures map to codes: an unresolvable or silent hub or host name is
  `CC_ERR_HUB_UNREACHABLE` after at most 12 s, a hub that keeps saying it does not know the room for three seconds (a guest can ask before
  the host's registration has arrived) is `ROOM_NOT_FOUND`, a full room `FULL`, an unsupported version `WIRE_VERSION`; a host
  that never answers the handshake is `TIMEOUT` (from the session after 10 s).
- Relay datagrams are accepted only from the hub's resolved address, only for this session's
  room and, on a guest, only for the link the hub gave it.
- Receive errors are not fatal: the ICMP port-unreachable that Windows reports from `recv`
  (`WSAECONNRESET`) counts as "no datagram". Send errors are logged at debug level at most
  every five seconds.

`NetOptions` exists for tests and tools (bind address, no IPv6, fixed advertised addresses, no
direct paths from the hub, a delay before direct paths are used); the defaults are what the
game uses.

## Files

`cybercross.cfg` in the data directory is `key = value` lines, parsed by hand. Keys: `name`,
`hub`, `port`, `body`, `record`, `settings` (as in the header) and `log_level` (`error`,
`warn`, `info`, `debug`; not in the header, readable and settable through `cc_config_*`). The
install id is created on the first run and stored as `install_id`; it is not reachable through
the C interface. Values are validated when set (names with the rules of `cc-wire`); a bad value
in a hand-edited file is ignored with a log warning. Comments, blank lines, unknown keys and
unchanged lines survive a rewrite byte for byte. The file is written through a temporary file
and a rename; if the directory cannot be written the settings stay in memory.

`cybercross.log` has a UTC timestamp, a level and a target on each line, one line per call.
It rotates once at 256 KiB (`cybercross.log.1` is replaced), so at most about 512 KiB stay on
disk. The invite and the key are never logged. Addresses of other players and of the hub
appear only at debug level. The `log` macros of the other crates are routed to the file.

## Clipboard

`clipboard::get` and `set` use the `arboard` crate (MIT or Apache-2.0, default features off,
so no image support) on Windows and macOS targets, and report "unavailable" elsewhere. Text
from the clipboard is cut at 4096 bytes.

## Error texts

`error_text(code)` gives a sentence for every `CC_ERR_*` code, for example "The host is
running a different game patch." The `cc-ffi` tests check that every code from 0 to 20 has
a text of its own.

## Tests

`cargo test -p cc-runtime` uses real UDP on 127.0.0.1 and a real hub (`cc-hub`'s server in a
thread). Covered: host plus two guests through a hub and without one, all three seeing each
other's interpolated positions move; a guest with only the relay staying connected and the
statistic saying relayed; the direct path taking over and the statistic saying direct; chat and
a marker in both directions; the host leaving (guests get `HOST_LEFT`) and a guest leaving
(others get `PeerLeft`); a wrong invite secret timing out (about ten seconds); an unknown room,
an unreachable hub and an unresolvable name; a different game patch; a game thread that stops
calling `frame` for six seconds; the settings file round trip with unknown keys; log rotation;
no invite and no addresses in the log at info level; the mailbox bounds.

Not covered: the clipboard on Windows and macOS (the code is a few lines but was never
compiled in this environment), IPv6 sockets and addresses, NAT traversal and the hub across a
real network, the ICMP behaviour on Windows, and everything involving the game.
