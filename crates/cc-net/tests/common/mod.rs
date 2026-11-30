//! A deterministic network simulator for driving `Endpoint`s in virtual time.
#![allow(dead_code, missing_docs)]

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use cc_net::{
    CloseReason, Config, ConnId, Endpoint, Event, Path, Time, Transmit, MAX_DATAGRAM,
    RELAY_OVERHEAD,
};

pub const PSK: [u8; 32] = [0x5a; 32];
pub const ROOM: u64 = 0xC0FFEE;

pub fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

pub fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

pub fn addr(host: u8, port: u16) -> SocketAddr {
    SocketAddr::from((Ipv4Addr::new(10, 0, 0, host), port))
}

pub fn config() -> Config {
    Config::new(PSK, ROOM, 1)
}

/// Splitmix64: small, fast and good enough to drive a simulation.
#[derive(Clone)]
pub struct Rng(pub u64);

impl Rng {
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 {
            0
        } else {
            self.next_u64() % n
        }
    }

    pub fn chance(&mut self, p: f64) -> bool {
        ((self.next_u64() >> 11) as f64 / (1u64 << 53) as f64) < p
    }

    pub fn fill(&mut self, buf: &mut [u8]) {
        for b in buf {
            *b = self.next_u64() as u8;
        }
    }
}

#[derive(Clone, Debug)]
pub struct Link {
    pub latency: Duration,
    pub jitter: Duration,
    pub loss: f64,
    pub dup: f64,
    /// Probability that a datagram is held back, so it arrives after later ones.
    pub reorder: f64,
    pub reorder_delay: Duration,
    pub up: bool,
}

impl Link {
    pub fn clean(latency_ms: u64) -> Link {
        Link {
            latency: ms(latency_ms),
            jitter: Duration::ZERO,
            loss: 0.0,
            dup: 0.0,
            reorder: 0.0,
            reorder_delay: Duration::ZERO,
            up: true,
        }
    }

    pub fn hostile(latency_ms: u64) -> Link {
        Link {
            latency: ms(latency_ms),
            jitter: ms(latency_ms / 2 + 1),
            loss: 0.30,
            dup: 0.15,
            reorder: 0.20,
            reorder_delay: ms(latency_ms * 3 + 10),
            up: true,
        }
    }
}

struct Route {
    node: usize,
    path: Path,
    link: usize,
}

struct Arrival {
    at: Time,
    seq: u64,
    node: usize,
    path: Path,
    data: Vec<u8>,
}

impl PartialEq for Arrival {
    fn eq(&self, other: &Self) -> bool {
        (self.at, self.seq) == (other.at, other.seq)
    }
}
impl Eq for Arrival {}
impl PartialOrd for Arrival {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Arrival {
    fn cmp(&self, other: &Self) -> Ordering {
        // Reversed: BinaryHeap is a max-heap and the earliest arrival must come first.
        (other.at, other.seq).cmp(&(self.at, self.seq))
    }
}

#[derive(Clone, Debug)]
pub struct Logged {
    pub at: Time,
    pub from: usize,
    pub path: Path,
    pub data: Vec<u8>,
}

pub struct Net {
    pub now: Time,
    pub eps: Vec<Endpoint>,
    pub events: Vec<Vec<Event>>,
    routes: Vec<HashMap<Path, Route>>,
    pub links: Vec<Link>,
    /// Datagrams handed to each link (before loss).
    pub link_sent: Vec<u64>,
    queue: BinaryHeap<Arrival>,
    seq: u64,
    pub rng: Rng,
    pub unroutable: u64,
    pub largest_direct: usize,
    pub largest_relay_wrapped: usize,
    pub log: Option<Vec<Logged>>,
    /// Datagrams each node sent, whatever happened to them afterwards.
    pub node_sent: Vec<u64>,
}

impl Net {
    pub fn new(seed: u64) -> Net {
        Net {
            now: Duration::ZERO,
            eps: Vec::new(),
            events: Vec::new(),
            routes: Vec::new(),
            links: Vec::new(),
            link_sent: Vec::new(),
            queue: BinaryHeap::new(),
            seq: 0,
            rng: Rng(seed),
            unroutable: 0,
            largest_direct: 0,
            largest_relay_wrapped: 0,
            log: None,
            node_sent: Vec::new(),
        }
    }

    pub fn add_node(&mut self, cfg: Config) -> usize {
        self.eps.push(Endpoint::new(cfg));
        self.events.push(Vec::new());
        self.routes.push(HashMap::new());
        self.node_sent.push(0);
        self.eps.len() - 1
    }

    /// Wires `a` and `b` together. `a` reaches `b` by sending on `a_to_b`, and `b` sees
    /// the traffic arrive as `b_sees_a`, and the other way round.
    pub fn link(&mut self, a: usize, a_to_b: Path, b: usize, b_sees_a: Path, link: Link) -> usize {
        let idx = self.links.len();
        self.links.push(link);
        self.link_sent.push(0);
        self.routes[a].insert(
            a_to_b,
            Route {
                node: b,
                path: b_sees_a,
                link: idx,
            },
        );
        self.routes[b].insert(
            b_sees_a,
            Route {
                node: a,
                path: a_to_b,
                link: idx,
            },
        );
        idx
    }

    pub fn set_up(&mut self, link: usize, up: bool) {
        self.links[link].up = up;
    }

    pub fn conn_ids(&self, node: usize) -> usize {
        self.eps[node].connection_count()
    }

    fn route(&mut self, from: usize, t: Transmit) {
        self.node_sent[from] += 1;
        match t.path {
            Path::Direct(_) => {
                assert!(
                    t.data.len() <= MAX_DATAGRAM,
                    "direct datagram too large: {}",
                    t.data.len()
                );
                self.largest_direct = self.largest_direct.max(t.data.len());
            }
            Path::Relay(_) => {
                let wrapped = t.data.len() + RELAY_OVERHEAD;
                assert!(
                    wrapped <= MAX_DATAGRAM,
                    "relayed datagram too large: {wrapped}"
                );
                self.largest_relay_wrapped = self.largest_relay_wrapped.max(wrapped);
            }
        }
        if let Some(log) = &mut self.log {
            log.push(Logged {
                at: self.now,
                from,
                path: t.path,
                data: t.data.clone(),
            });
        }
        let Some(route) = self.routes[from].get(&t.path) else {
            self.unroutable += 1;
            return;
        };
        let (node, path, link_idx) = (route.node, route.path, route.link);
        self.link_sent[link_idx] += 1;
        let link = self.links[link_idx].clone();
        if !link.up || self.rng.chance(link.loss) {
            return;
        }
        let copies = if self.rng.chance(link.dup) { 2 } else { 1 };
        for _ in 0..copies {
            let mut delay = link.latency;
            if link.jitter > Duration::ZERO {
                delay += Duration::from_nanos(self.rng.below(link.jitter.as_nanos() as u64 + 1));
            }
            if self.rng.chance(link.reorder) {
                delay += link.reorder_delay;
            }
            self.seq += 1;
            self.queue.push(Arrival {
                at: self.now + delay,
                seq: self.seq,
                node,
                path,
                data: t.data.clone(),
            });
        }
    }

    fn pump(&mut self) {
        for n in 0..self.eps.len() {
            while let Some(t) = self.eps[n].poll_transmit(self.now) {
                self.route(n, t);
            }
            while let Some(e) = self.eps[n].poll_event() {
                self.events[n].push(e);
            }
        }
    }

    fn next_time(&self) -> Option<Time> {
        let mut best = self.queue.peek().map(|a| a.at);
        for ep in &self.eps {
            if let Some(t) = ep.next_timeout() {
                best = Some(best.map_or(t, |b| b.min(t)));
            }
        }
        best
    }

    /// Runs the simulation until virtual time `t`.
    pub fn run_until(&mut self, t: Time) {
        let mut stuck = 0u32;
        loop {
            match self.next_time() {
                Some(n) if n <= t => {
                    let n = n.max(self.now);
                    if n == self.now {
                        stuck += 1;
                        assert!(stuck < 10_000, "time does not advance at {:?}", self.now);
                    } else {
                        stuck = 0;
                    }
                    self.now = n;
                    self.step();
                }
                _ => {
                    self.now = self.now.max(t);
                    self.step();
                    return;
                }
            }
        }
    }

    pub fn run_for(&mut self, d: Duration) {
        self.run_until(self.now + d);
    }

    fn step(&mut self) {
        while self.queue.peek().is_some_and(|a| a.at <= self.now) {
            if let Some(a) = self.queue.pop() {
                self.eps[a.node].handle_datagram(self.now, a.path, &a.data);
            }
        }
        for ep in &mut self.eps {
            if ep.next_timeout().is_some_and(|t| t <= self.now) {
                ep.handle_timeout(self.now);
            }
        }
        self.pump();
    }

    /// Runs until `pred` holds for an event of `node`, returning that event. The event
    /// stays out of the log.
    pub fn wait_event(
        &mut self,
        node: usize,
        limit: Duration,
        mut pred: impl FnMut(&Event) -> bool,
    ) -> Option<Event> {
        let deadline = self.now + limit;
        loop {
            if let Some(pos) = self.events[node].iter().position(&mut pred) {
                return Some(self.events[node].remove(pos));
            }
            if self.now >= deadline {
                return None;
            }
            match self.next_time() {
                Some(n) if n <= deadline => self.run_until(n.max(self.now)),
                _ => {
                    self.run_until(deadline);
                    return self.events[node]
                        .iter()
                        .position(&mut pred)
                        .map(|p| self.events[node].remove(p));
                }
            }
        }
    }

    pub fn take_events(&mut self, node: usize) -> Vec<Event> {
        std::mem::take(&mut self.events[node])
    }

    /// Delivers a datagram to a node directly, as an attacker or a stray packet would.
    pub fn inject(&mut self, node: usize, path: Path, data: &[u8]) {
        self.eps[node].handle_datagram(self.now, path, data);
        self.pump();
    }
}

/// One host and its guests wired over a direct link each.
pub struct Session {
    pub net: Net,
    pub host: usize,
    pub guests: Vec<usize>,
    /// Connection id on the host for each guest, by index.
    pub host_conns: Vec<ConnId>,
    pub guest_conns: Vec<ConnId>,
    pub direct_links: Vec<usize>,
}

pub fn host_path(_host_idx: usize) -> Path {
    Path::Direct(addr(1, 27078))
}

pub fn guest_addr(i: usize) -> Path {
    Path::Direct(addr(10 + i as u8, 40000 + i as u16))
}

/// Builds a net with one host and `n` guests, each reachable directly over `link`, but
/// does not connect them.
pub fn star(seed: u64, n: usize, link: Link) -> Session {
    let mut net = Net::new(seed);
    let host = net.add_node(config());
    let mut guests = Vec::new();
    let mut direct_links = Vec::new();
    for i in 0..n {
        let mut cfg = config();
        cfg.listen = false;
        let g = net.add_node(cfg);
        let l = net.link(g, host_path(host), host, guest_addr(i), link.clone());
        guests.push(g);
        direct_links.push(l);
    }
    Session {
        net,
        host,
        guests,
        host_conns: Vec::new(),
        guest_conns: Vec::new(),
        direct_links,
    }
}

pub const HELLO: &[u8] = b"hello from the guest";
pub const WELCOME: &[u8] = b"welcome aboard";

/// Runs the whole handshake for guest `i` and returns once both sides are connected.
pub fn join(s: &mut Session, i: usize) -> (ConnId, ConnId) {
    let g = s.guests[i];
    let h = s.host;
    let gc = s.net.eps[g]
        .connect(s.net.now, HELLO, &[host_path(h)])
        .expect("connect");
    let incoming = s
        .net
        .wait_event(h, secs(10), |e| matches!(e, Event::Incoming { .. }))
        .expect("host sees Incoming");
    let Event::Incoming { token, hello, .. } = incoming else {
        unreachable!()
    };
    assert_eq!(hello, HELLO);
    let hc = s.net.eps[h]
        .accept(s.net.now, token, WELCOME)
        .expect("accept");
    let connected = s
        .net
        .wait_event(g, secs(10), |e| matches!(e, Event::Connected { .. }))
        .expect("guest connected");
    let Event::Connected { conn, payload } = connected else {
        unreachable!()
    };
    assert_eq!(conn, gc);
    assert_eq!(payload, WELCOME);
    s.net
        .wait_event(h, secs(10), |e| matches!(e, Event::Connected { .. }))
        .expect("host connected");
    s.host_conns.push(hc);
    s.guest_conns.push(gc);
    (hc, gc)
}

pub fn closed_reason(e: &Event) -> Option<(CloseReason, bool)> {
    match e {
        Event::Closed {
            reason, by_peer, ..
        } => Some((*reason, *by_peer)),
        _ => None,
    }
}
