# cc-hub

The CyberCross hub is an optional rendezvous and relay server. Players who cannot reach
each other directly (most home networks) use one to find the host, open a path through
their routers, and, when no direct path works, to pass packets along. This crate holds the
hub server (`cc-hub`) and the library the game side uses to talk to it: the wire
encoding (`proto`), the host and guest client state machines (`client`) and the hub logic
itself (`server`, a sans-I/O state machine).

Running a hub is entirely optional. A host with a reachable address can hand out an invite
with a direct address and no hub is involved.

## What a hub can and cannot see

A hub sees, for each room:

- the room id, a hash derived from the invite (it does not reveal the invite),
- the public address and the self-reported local addresses of the host and of each guest,
- the size and timing of relayed packets.

A hub never sees the invite, the pre-shared key or any key. Everything the players say to
each other is encrypted and authenticated end to end with keys only invite holders can
derive, so a hub cannot read, forge or alter session traffic. It can drop packets or
refuse service, which at worst forces players back to a direct connection.

The server keeps no files and no database. Rooms, links and rate limit state live in
memory and expire on their own (30 seconds after the last refresh). By default it does not
write client addresses to its log: it prints a short hash that changes on every start,
and only `--log-level debug` shows addresses.

## Running the binary

```
cargo build --release -p cc-hub
./target/release/cc-hub --listen 0.0.0.0:27077
```

| Option | Environment | Default | Meaning |
| --- | --- | --- | --- |
| `--listen ADDR:PORT` | `CC_HUB_LISTEN` | `0.0.0.0:27077` | UDP address to bind |
| `--max-rooms N` | `CC_HUB_MAX_ROOMS` | `4096` | rooms held at once |
| `--relay-kbps N` | `CC_HUB_RELAY_KBPS` | `512` | relay budget per link, both directions together; `0` turns the relay off |
| `--log-level L` | `CC_HUB_LOG_LEVEL` | `info` | `error`, `warn`, `info` or `debug` |

With an unspecified listen address (`0.0.0.0` or `[::]`) the hub binds IPv6 first and
then IPv4 on the same port, so it serves both wherever the system allows it. Pass a
specific address to bind just that one.

Other limits follow the protocol defaults: 8 links per room, 20 requests per second and 4
new rooms per minute per source address (an IPv6 prefix of /64 counts as one source).

The hub logs one line at startup and one line of statistics a minute (rooms, links,
relayed bytes, drops). It ends on SIGINT or SIGTERM; it has no state to save. As the first
process of a container it needs an init process for that (see below).

A relay costs bandwidth: a link used at full budget is 512 kbit/s in each direction of the
hub's uplink, so size `--max-rooms` and `--relay-kbps` to the connection you have. With
`--relay-kbps 0` the hub only introduces players and helps open NAT mappings, which costs
almost nothing.

## Running in a container

```
docker build -f crates/cc-hub/Dockerfile -t cc-hub .
docker run -d --init --name cc-hub --restart unless-stopped -p 27077:27077/udp cc-hub
```

Build from the repository root, because the image is built from the whole workspace. The
image holds the single binary and runs as an unprivileged user. Settings go in as
environment variables, for example `-e CC_HUB_RELAY_KBPS=256 -e CC_HUB_MAX_ROOMS=1024`.
Memory use is small and bounded; a few tens of megabytes is plenty. `--init` (or
`init: true` in a compose file) is there because the hub installs no signal handler: as
process 1 of a container it would ignore the stop signal and be killed after the timeout.

## Network setup

- Open UDP port 27077 (or the port you chose) in the host firewall.
- Behind a home router, forward that UDP port to the machine running the hub.
- Players use the hub with an invite of the form `CODE@your.host.name` (add `:port` if you
  changed the port), or set it as their default hub in the CyberCross configuration.
- Use a stable address. The hub does not need a certificate or a domain, only a UDP port
  that is reachable from the internet.

The hub answers an address it has not yet verified with a response no larger than the
request, and only after it proves it receives replies there with a short-lived cookie, so
it cannot be used to amplify traffic towards a spoofed address.

## Behind a tunnel

A hub can sit behind a UDP tunnel service instead of a forwarded port. This was run with a
custom UDP tunnel of playit.gg. Two things are different from a hub with its own address:

- The hub sees the tunnel's agent, not the players, so it cannot tell the players each
  other's public addresses. Players on different networks never get a direct path: their
  session goes through the hub's relay (`path relayed`), within the relay budget per link,
  and every packet crosses the tunnel twice. Players on one network still connect directly.
- The tunnel service picks the public host and port. Players use them as
  `CODE@host:port`, or as the `hub` key of their configuration.

Let the hub listen on loopback only and point the tunnel at that address, so nothing but
the tunnel's agent on the same machine can reach it. Leave the tunnel's PROXY protocol
option off: the hub cannot read it. A compose file for that:

```yaml
services:
  cc-hub:
    image: gcr.io/distroless/cc-debian12:nonroot
    container_name: cc-hub
    restart: unless-stopped
    network_mode: host
    init: true
    entrypoint: ["/opt/cc-hub/cc-hub"]
    environment:
      CC_HUB_LISTEN: "127.0.0.1:27077"
      CC_HUB_MAX_ROOMS: "32"
    volumes:
      - ./bin:/opt/cc-hub:ro   # the cc-hub binary of the Linux tools archive
    read_only: true
    cap_drop: [ALL]
    mem_limit: 128m
```

The binary of the tools archive needs glibc 2.34 or newer, which this image has and
Alpine does not. Anyone who knows the public address can open rooms and relay through
them, within the hub's limits, so on a home connection keep `CC_HUB_MAX_ROOMS` small.

Confirmed with the headless player: a host and a guest that could not reach each other
directly joined through a hub behind such a tunnel and stayed in the session for three
minutes, with `path relayed` on both sides, nothing dropped by the hub, and a ping of about
120 ms where the direct path has a few.

## Using the library

`client::HostRegistration` and `client::GuestJoin` are driven from the game's own socket
loop: feed them hub datagrams and the current time, send what `poll_transmit` returns to
the hub, and react to `poll_event`. `client::PunchSchedule` produces the NAT punching
datagrams. `proto::encode_relay` and `proto::parse_relay` wrap and unwrap relayed
datagrams without copying more than needed.
