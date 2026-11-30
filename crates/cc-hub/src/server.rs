//! The hub as a sans-I/O state machine.
//!
//! [`Hub::handle`] takes the current time, the source address and one datagram, and
//! appends the datagrams to send to a caller supplied list. Nothing here touches a
//! socket or a clock, which keeps the logic testable and lets the same code run behind
//! any transport.
//!
//! Every table is bounded: rooms by [`HubConfig::max_rooms`], links per room, tracked
//! sources by [`HubConfig::max_sources`], and everything else is a fixed size. All of
//! them expire, so no input can make memory grow without limit.

use std::collections::hash_map::RandomState;
use std::collections::HashMap;
use std::hash::BuildHasher;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use blake2::digest::consts::U8;
use blake2::digest::{Digest, Mac};
use blake2::{Blake2s256, Blake2sMac};

use crate::proto::{
    self, op, Cookie, ErrorCode, RequestBody, RequestHeader, Response, MAX_DATAGRAM, MAX_PLAYERS,
    MIN_REQUEST_LEN,
};

const SECRET_LEN: usize = 32;
const MAINTENANCE_INTERVAL: Duration = Duration::from_secs(1);
const SOURCE_PURGE_INTERVAL: Duration = Duration::from_secs(10);
/// A source that has been quiet this long has all its buckets full again.
const SOURCE_IDLE: Duration = Duration::from_secs(120);
const MIN_RELAY_BURST: f64 = 4.0 * MAX_DATAGRAM as f64;

/// Tunable limits of a hub. [`HubConfig::default`] holds the values from PROTOCOL.md.
#[derive(Clone, Debug)]
pub struct HubConfig {
    /// Rooms held at once.
    pub max_rooms: usize,
    /// Links per room; a room also never exceeds its host's `max_players - 1`.
    pub max_links_per_room: usize,
    /// Requests per second one source address may send once it has a cookie.
    pub requests_per_sec: u32,
    /// Rooms one source address may create per minute.
    pub new_rooms_per_min: u32,
    /// Relay budget of each link in kbit/s, both directions together. Zero turns the
    /// relay off and leaves a rendezvous-only hub.
    pub relay_kbps: u32,
    /// How long a room lives past its last `REGISTER`.
    pub room_ttl: Duration,
    /// How long a link lives past its last `JOIN`.
    pub link_ttl: Duration,
    /// How often the cookie secret rotates.
    pub cookie_rotation: Duration,
    /// Highest wire version accepted in `REGISTER` and `JOIN`.
    pub max_wire_version: u16,
    /// Source addresses tracked for rate limiting.
    pub max_sources: usize,
    /// Cookie-less requests answered per second across all sources together.
    pub unverified_per_sec: u32,
}

impl Default for HubConfig {
    fn default() -> Self {
        HubConfig {
            max_rooms: 4096,
            max_links_per_room: 8,
            requests_per_sec: 20,
            new_rooms_per_min: 4,
            relay_kbps: 512,
            room_ttl: Duration::from_secs(30),
            link_ttl: Duration::from_secs(30),
            cookie_rotation: Duration::from_secs(60),
            max_wire_version: proto::WIRE_VERSION,
            max_sources: 65_536,
            unverified_per_sec: 2_000,
        }
    }
}

/// A datagram the hub wants sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outgoing {
    /// Where to send it.
    pub dest: SocketAddr,
    /// The payload.
    pub data: Vec<u8>,
}

/// Counters and table sizes, for the periodic stats line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HubStats {
    /// Live rooms.
    pub rooms: usize,
    /// Live links over all rooms.
    pub links: usize,
    /// Source addresses currently tracked for rate limiting.
    pub sources: usize,
    /// Bytes forwarded by the relay since start.
    pub relayed_bytes: u64,
    /// Datagrams forwarded by the relay since start.
    pub relayed_packets: u64,
    /// Relay datagrams dropped for any reason.
    pub relay_dropped: u64,
    /// Requests refused because a source or the unverified pool ran out of budget.
    pub rate_limited: u64,
    /// Datagrams dropped as malformed or unusable.
    pub dropped: u64,
    /// Rooms created since start.
    pub rooms_created: u64,
    /// Registrations refused because the hub was full.
    pub hub_full: u64,
}

#[derive(Clone, Copy)]
struct Bucket {
    tokens: f64,
    last: Duration,
}

impl Bucket {
    fn full(cap: f64, now: Duration) -> Self {
        Bucket {
            tokens: cap,
            last: now,
        }
    }

    fn take(&mut self, now: Duration, cost: f64, rate: f64, cap: f64) -> bool {
        let dt = now.saturating_sub(self.last).as_secs_f64();
        self.tokens = (self.tokens + dt * rate).min(cap);
        self.last = self.last.max(now);
        if self.tokens >= cost {
            self.tokens -= cost;
            true
        } else {
            false
        }
    }
}

struct Source {
    requests: Bucket,
    new_rooms: Bucket,
    seen: Duration,
}

struct Link {
    id: u16,
    addr: SocketAddr,
    candidates: Vec<SocketAddr>,
    expires: Duration,
    meter: Bucket,
}

struct Room {
    host: SocketAddr,
    token: u64,
    candidates: Vec<SocketAddr>,
    max_players: u8,
    expires: Duration,
    links: Vec<Link>,
    next_link: u16,
}

impl Room {
    fn link_cap(&self, cfg: &HubConfig) -> usize {
        cfg.max_links_per_room
            .min(usize::from(self.max_players.saturating_sub(1)))
    }

    fn alloc_link(&mut self) -> Option<u16> {
        for _ in 0..=u16::MAX {
            let id = self.next_link.max(1);
            self.next_link = id.checked_add(1).unwrap_or(1);
            if !self.links.iter().any(|l| l.id == id) {
                return Some(id);
            }
        }
        None
    }
}

/// Maps an IPv4-mapped IPv6 address back to IPv4, so a dual-stack socket and an IPv4
/// socket see the same peer.
pub fn canonical(addr: SocketAddr) -> SocketAddr {
    match addr {
        SocketAddr::V6(a) => match a.ip().to_ipv4_mapped() {
            Some(ip) => SocketAddr::new(IpAddr::V4(ip), a.port()),
            None => SocketAddr::V6(a),
        },
        v4 => v4,
    }
}

/// Rate limiting works on /64 prefixes for IPv6, since one subscriber holds that many.
fn source_key(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from(u128::from(v6) & (!0u128 << 64))),
        v4 => v4,
    }
}

fn fresh_secret(previous: &[u8; SECRET_LEN]) -> [u8; SECRET_LEN] {
    let mut s = [0u8; SECRET_LEN];
    if getrandom::getrandom(&mut s).is_ok() {
        return s;
    }
    // Without an entropy source the chain from the previous secret still cannot be
    // predicted by anyone who has only seen cookies.
    let mut h = Blake2s256::new();
    h.update(b"cc-hub secret chain");
    h.update(previous);
    s.copy_from_slice(&h.finalize());
    s
}

fn cookie_for(secret: &[u8; SECRET_LEN], addr: SocketAddr) -> Cookie {
    let mut mac = <Blake2sMac<U8> as Mac>::new_from_slice(secret)
        .unwrap_or_else(|_| unreachable!("a 32 byte key is valid for BLAKE2s"));
    match addr.ip() {
        IpAddr::V4(ip) => mac.update(&ip.octets()),
        IpAddr::V6(ip) => mac.update(&ip.octets()),
    }
    mac.update(&addr.port().to_le_bytes());
    let mut out = [0u8; 8];
    out.copy_from_slice(&mac.finalize().into_bytes());
    out
}

fn ct_eq(a: &Cookie, b: &Cookie) -> bool {
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Slots of the per-source cookie-less budget.
const SOURCE_SLOTS: usize = 4096;

/// The hub state machine.
pub struct Hub {
    cfg: HubConfig,
    secret: [u8; SECRET_LEN],
    prev_secret: [u8; SECRET_LEN],
    rotated_at: Duration,
    rooms: HashMap<u64, Room>,
    sources: HashMap<IpAddr, Source>,
    unverified: Bucket,
    /// Cookie-less budget of each source, in fixed slots chosen by a keyed hash of the
    /// address, so tracking costs no memory that an attacker can grow.
    unverified_sources: Vec<Bucket>,
    slot_hasher: RandomState,
    last_maintenance: Duration,
    last_source_purge: Duration,
    stats: HubStats,
}

impl Hub {
    /// Creates a hub whose cookie secret comes from the operating system.
    pub fn new(cfg: HubConfig, now: Duration) -> std::io::Result<Hub> {
        let mut seed = [0u8; SECRET_LEN];
        getrandom::getrandom(&mut seed).map_err(|e| std::io::Error::other(e.to_string()))?;
        Ok(Hub::with_seed(cfg, now, seed))
    }

    /// Creates a hub with a given first cookie secret.
    pub fn with_seed(cfg: HubConfig, now: Duration, seed: [u8; SECRET_LEN]) -> Hub {
        let unverified = Bucket::full(f64::from(cfg.unverified_per_sec), now);
        Hub {
            prev_secret: fresh_secret(&seed),
            secret: seed,
            rotated_at: now,
            rooms: HashMap::new(),
            sources: HashMap::new(),
            unverified,
            unverified_sources: vec![
                Bucket::full(f64::from(cfg.requests_per_sec), now);
                SOURCE_SLOTS
            ],
            slot_hasher: RandomState::new(),
            last_maintenance: now,
            last_source_purge: now,
            stats: HubStats::default(),
            cfg,
        }
    }

    /// The limits this hub runs with.
    pub fn config(&self) -> &HubConfig {
        &self.cfg
    }

    /// Current counters and table sizes.
    pub fn stats(&self) -> HubStats {
        HubStats {
            rooms: self.rooms.len(),
            links: self.rooms.values().map(|r| r.links.len()).sum(),
            sources: self.sources.len(),
            ..self.stats
        }
    }

    /// Rotates secrets and drops expired state. [`Hub::handle`] calls it as well, so a
    /// caller only needs it to keep tables tidy while the hub is idle.
    pub fn tick(&mut self, now: Duration) {
        self.maintain(now);
    }

    fn maintain(&mut self, now: Duration) {
        if now.saturating_sub(self.last_maintenance) < MAINTENANCE_INTERVAL {
            return;
        }
        self.last_maintenance = now;
        self.run_maintenance(now);
    }

    fn run_maintenance(&mut self, now: Duration) {
        let age = now.saturating_sub(self.rotated_at);
        if age >= self.cfg.cookie_rotation {
            // After a long silence both generations are stale, so the "previous" one
            // must not be allowed to survive as well.
            self.prev_secret = if age >= self.cfg.cookie_rotation * 2 {
                fresh_secret(&self.secret)
            } else {
                self.secret
            };
            self.secret = fresh_secret(&self.prev_secret);
            self.rotated_at = now;
        }

        self.rooms.retain(|_, room| {
            if room.expires <= now {
                return false;
            }
            room.links.retain(|l| l.expires > now);
            true
        });

        if now.saturating_sub(self.last_source_purge) >= SOURCE_PURGE_INTERVAL {
            self.last_source_purge = now;
            self.purge_sources(now);
        }
    }

    fn purge_sources(&mut self, now: Duration) {
        self.sources
            .retain(|_, s| now.saturating_sub(s.seen) < SOURCE_IDLE);
    }

    /// Handles one datagram received from `src` and appends any replies to `out`.
    pub fn handle(&mut self, now: Duration, src: SocketAddr, data: &[u8], out: &mut Vec<Outgoing>) {
        self.maintain(now);
        let src = canonical(src);
        match data.first() {
            Some(&proto::KIND_HUB_REQ) => self.on_request(now, src, data, out),
            Some(&proto::KIND_RELAY) => self.on_relay(now, src, data, out),
            // PUNCH and anything else exist only for peers; the hub has nothing to say.
            _ => {}
        }
    }

    fn drop_input(&mut self) {
        self.stats.dropped += 1;
    }

    fn reply(&self, out: &mut Vec<Outgoing>, dest: SocketAddr, rsp: &Response) {
        let mut data = Vec::with_capacity(64);
        rsp.encode(&mut data);
        out.push(Outgoing { dest, data });
    }

    fn error(&self, out: &mut Vec<Outgoing>, dest: SocketAddr, req_op: u8, code: ErrorCode) {
        self.reply(out, dest, &Response::Error { req_op, code });
    }

    fn cookie_valid(&self, src: SocketAddr, cookie: &Cookie) -> bool {
        // Both candidates are always computed so timing does not reveal which matched.
        let cur = ct_eq(&cookie_for(&self.secret, src), cookie);
        let prev = ct_eq(&cookie_for(&self.prev_secret, src), cookie);
        cur | prev
    }

    fn on_request(&mut self, now: Duration, src: SocketAddr, data: &[u8], out: &mut Vec<Outgoing>) {
        // Short requests are dropped so that no reply can ever be larger than its request.
        if data.len() < MIN_REQUEST_LEN || data.len() > MAX_DATAGRAM {
            return self.drop_input();
        }
        let Ok(header) = RequestHeader::decode(data) else {
            return self.drop_input();
        };
        let known_op = matches!(header.op, op::HELLO | op::REGISTER | op::JOIN | op::LEAVE);
        if !known_op {
            return self.drop_input();
        }

        let verified = header.op != op::HELLO && self.cookie_valid(src, &header.cookie);
        if !verified {
            // A source is held to its own share first, so one address cannot empty the
            // budget that every other address depends on.
            let slot = self.slot_hasher.hash_one(source_key(src.ip())) as usize % SOURCE_SLOTS;
            let own = f64::from(self.cfg.requests_per_sec);
            if !self.unverified_sources[slot].take(now, 1.0, own, own) {
                self.stats.rate_limited += 1;
                return;
            }
            let rate = f64::from(self.cfg.unverified_per_sec);
            if !self.unverified.take(now, 1.0, rate, rate) {
                self.stats.rate_limited += 1;
                return;
            }
            let cookie = cookie_for(&self.secret, src);
            self.reply(
                out,
                src,
                &Response::Cookie {
                    cookie,
                    observed: src,
                },
            );
            return;
        }

        if !self.allow_request(now, src.ip()) {
            self.stats.rate_limited += 1;
            return self.error(out, src, header.op, ErrorCode::RATE_LIMITED);
        }
        let body = match RequestBody::decode(header.op, header.body) {
            Ok(b) => b,
            Err(_) => return self.error(out, src, header.op, ErrorCode::BAD_REQUEST),
        };
        match body {
            RequestBody::Hello => {}
            RequestBody::Register {
                room_id,
                host_token,
                wire_version,
                max_players,
                candidates,
            } => self.register(
                now,
                src,
                Register {
                    room_id,
                    token: host_token,
                    wire_version,
                    max_players,
                    candidates,
                },
                out,
            ),
            RequestBody::Join {
                room_id,
                wire_version,
                candidates,
            } => self.join(now, src, room_id, wire_version, candidates, out),
            RequestBody::Leave {
                room_id,
                link,
                host_token,
            } => self.leave(room_id, link, host_token, src),
        }
    }

    fn allow_request(&mut self, now: Duration, ip: IpAddr) -> bool {
        let key = source_key(ip);
        if !self.sources.contains_key(&key) && self.sources.len() >= self.cfg.max_sources {
            self.purge_sources(now);
            if self.sources.len() >= self.cfg.max_sources {
                return false;
            }
        }
        let rate = f64::from(self.cfg.requests_per_sec);
        let rooms_cap = f64::from(self.cfg.new_rooms_per_min);
        let s = self.sources.entry(key).or_insert_with(|| Source {
            requests: Bucket::full(rate, now),
            new_rooms: Bucket::full(rooms_cap, now),
            seen: now,
        });
        s.seen = now;
        s.requests.take(now, 1.0, rate, rate)
    }

    fn allow_new_room(&mut self, now: Duration, ip: IpAddr) -> bool {
        let cap = f64::from(self.cfg.new_rooms_per_min);
        match self.sources.get_mut(&source_key(ip)) {
            Some(s) => s.new_rooms.take(now, 1.0, cap / 60.0, cap),
            None => false,
        }
    }

    fn register(&mut self, now: Duration, src: SocketAddr, req: Register, out: &mut Vec<Outgoing>) {
        let op = op::REGISTER;
        if req.wire_version == 0 || req.wire_version > self.cfg.max_wire_version {
            return self.error(out, src, op, ErrorCode::VERSION_NOT_SUPPORTED);
        }
        if req.max_players == 0 || req.max_players > MAX_PLAYERS {
            return self.error(out, src, op, ErrorCode::BAD_REQUEST);
        }
        if self
            .rooms
            .get(&req.room_id)
            .is_some_and(|r| r.expires <= now)
        {
            self.rooms.remove(&req.room_id);
        }
        let expires = now + self.cfg.room_ttl;
        match self.rooms.get_mut(&req.room_id) {
            Some(room) => {
                if room.token != req.token {
                    return self.error(out, src, op, ErrorCode::ROOM_TAKEN);
                }
                room.host = src;
                room.candidates = req.candidates;
                room.max_players = req.max_players;
                room.expires = expires;
            }
            None => {
                if self.rooms.len() >= self.cfg.max_rooms {
                    self.run_maintenance(now);
                    if self.rooms.len() >= self.cfg.max_rooms {
                        self.stats.hub_full += 1;
                        return self.error(out, src, op, ErrorCode::HUB_FULL);
                    }
                }
                if !self.allow_new_room(now, src.ip()) {
                    self.stats.rate_limited += 1;
                    return self.error(out, src, op, ErrorCode::RATE_LIMITED);
                }
                self.stats.rooms_created += 1;
                self.rooms.insert(
                    req.room_id,
                    Room {
                        host: src,
                        token: req.token,
                        candidates: req.candidates,
                        max_players: req.max_players,
                        expires,
                        links: Vec::new(),
                        next_link: 1,
                    },
                );
            }
        }
        let ttl_s = u16::try_from(self.cfg.room_ttl.as_secs()).unwrap_or(u16::MAX);
        self.reply(
            out,
            src,
            &Response::Registered {
                room_id: req.room_id,
                ttl_s,
                observed: src,
            },
        );
    }

    fn join(
        &mut self,
        now: Duration,
        src: SocketAddr,
        room_id: u64,
        wire_version: u16,
        candidates: Vec<SocketAddr>,
        out: &mut Vec<Outgoing>,
    ) {
        let op = op::JOIN;
        if wire_version == 0 || wire_version > self.cfg.max_wire_version {
            return self.error(out, src, op, ErrorCode::VERSION_NOT_SUPPORTED);
        }
        let cfg = &self.cfg;
        let Some(room) = self.rooms.get_mut(&room_id).filter(|r| r.expires > now) else {
            return self.error(out, src, op, ErrorCode::ROOM_NOT_FOUND);
        };
        if room.host == src {
            return self.error(out, src, op, ErrorCode::BAD_REQUEST);
        }
        room.links.retain(|l| l.expires > now);
        let expires = now + cfg.link_ttl;
        let id = match room.links.iter_mut().find(|l| l.addr == src) {
            Some(link) => {
                link.candidates = candidates.clone();
                link.expires = expires;
                link.id
            }
            None => {
                if room.links.len() >= room.link_cap(cfg) {
                    return self.error(out, src, op, ErrorCode::ROOM_FULL);
                }
                let Some(id) = room.alloc_link() else {
                    return self.error(out, src, op, ErrorCode::ROOM_FULL);
                };
                let burst = (f64::from(cfg.relay_kbps) * 125.0 / 2.0).max(MIN_RELAY_BURST);
                room.links.push(Link {
                    id,
                    addr: src,
                    candidates: candidates.clone(),
                    expires,
                    meter: Bucket::full(burst, now),
                });
                id
            }
        };
        let host = room.host;
        let joined = Response::Joined {
            room_id,
            link: id,
            host_observed: host,
            candidates: room.candidates.clone(),
        };
        let peer = Response::Peer {
            room_id,
            link: id,
            guest_observed: src,
            candidates,
        };
        self.reply(out, src, &joined);
        self.reply(out, host, &peer);
    }

    fn leave(&mut self, room_id: u64, link: u16, token: u64, src: SocketAddr) {
        let Some(room) = self.rooms.get_mut(&room_id) else {
            return;
        };
        if link == 0 {
            if room.token == token {
                self.rooms.remove(&room_id);
            }
        } else {
            room.links.retain(|l| !(l.id == link && l.addr == src));
        }
    }

    fn on_relay(&mut self, now: Duration, src: SocketAddr, data: &[u8], out: &mut Vec<Outgoing>) {
        let Ok(relay) = proto::parse_relay(data) else {
            self.stats.relay_dropped += 1;
            return;
        };
        let rate = f64::from(self.cfg.relay_kbps) * 125.0;
        let burst = (rate / 2.0).max(MIN_RELAY_BURST);
        let dest = match self
            .rooms
            .get_mut(&relay.room_id)
            .filter(|r| r.expires > now)
        {
            Some(room) => {
                let host = room.host;
                let from_host = src == host;
                room.links
                    .iter_mut()
                    .find(|l| l.id == relay.link && l.expires > now && (from_host || l.addr == src))
                    .and_then(|l| {
                        if rate > 0.0 && l.meter.take(now, data.len() as f64, rate, burst) {
                            Some(if from_host { l.addr } else { host })
                        } else {
                            None
                        }
                    })
            }
            None => None,
        };
        match dest {
            Some(dest) => {
                self.stats.relayed_bytes += data.len() as u64;
                self.stats.relayed_packets += 1;
                out.push(Outgoing {
                    dest,
                    data: data.to_vec(),
                });
            }
            None => self.stats.relay_dropped += 1,
        }
    }
}

struct Register {
    room_id: u64,
    token: u64,
    wire_version: u16,
    max_players: u8,
    candidates: Vec<SocketAddr>,
}
