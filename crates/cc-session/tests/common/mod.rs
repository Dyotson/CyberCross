//! A deterministic star network for driving sessions in virtual time: one host, any
//! number of guests, each on its own link with latency, jitter, loss and a switch.
#![allow(dead_code, missing_docs)]

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

use cc_net::{CloseReason, Config, ConnId, Endpoint, Event as NetEvent, Path, Time};
use cc_session::{Event, LocalState, Outgoing, Session, SessionConfig};
use cc_wire::{
    BodyType, Decoded, Hello, Invite, Message, Platform, SettingsFlags, Welcome, WelcomeStatus,
};

pub const PATCH: u16 = 2500;

pub fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

pub fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

pub fn invite() -> Invite {
    Invite::generate([7, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 0xA0])
}

/// Splitmix64.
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

    pub fn unit(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) / (1u64 << 24) as f32
    }
}

pub fn host_config(name: &str) -> SessionConfig {
    let mut c = SessionConfig::new(&invite(), name, Platform::Linux, PATCH);
    c.install_id = [0xEE; 16];
    c
}

pub fn guest_config(name: &str, install: u8) -> SessionConfig {
    let mut c = SessionConfig::new(&invite(), name, Platform::Windows, PATCH);
    c.install_id = [install; 16];
    c.body = BodyType::Feminine;
    c.record = 0x1000 + u64::from(install);
    c
}

/// The bytes of a `Hello` as a guest with these facts would send them.
pub fn hello_bytes(name: &str, install: u8, patch: u16, wire: u16, min_wire: u16) -> Vec<u8> {
    Hello {
        wire_version: wire,
        min_wire,
        mod_version: [0, 1, 0],
        platform: Platform::MacOs,
        game_patch: patch,
        game_build: "raw".into(),
        caps: 0,
        install_id: [install; 16],
        name: name.into(),
        body: BodyType::Masculine,
        record: 0,
    }
    .encode()
    .unwrap()
}

#[derive(Clone, Debug)]
pub struct Link {
    pub latency: Duration,
    pub jitter: Duration,
    pub loss: f64,
    pub up: bool,
    /// Drops guest-to-host traffic only.
    pub block_to_host: bool,
}

impl Link {
    pub fn clean(latency_ms: u64) -> Link {
        Link {
            latency: ms(latency_ms),
            jitter: Duration::ZERO,
            loss: 0.0,
            up: true,
            block_to_host: false,
        }
    }

    pub fn lossy(latency_ms: u64, jitter_ms: u64, loss: f64) -> Link {
        Link {
            latency: ms(latency_ms),
            jitter: ms(jitter_ms),
            loss,
            up: true,
            block_to_host: false,
        }
    }
}

/// A bare transport endpoint that plays either side without any session logic, so tests
/// can send arbitrary bytes and see exactly what arrives.
pub struct Raw {
    pub ep: Endpoint,
    pub conn: Option<ConnId>,
    pub host_mode: bool,
    welcome_to_send: Vec<u8>,
    pub welcome: Option<Welcome>,
    pub rejected: Option<Welcome>,
    pub connected: bool,
    pub closed: Option<(CloseReason, bool)>,
    pub inbox: Vec<(bool, Vec<u8>)>,
    pub hellos: Vec<Vec<u8>>,
    /// Host mode: refuse every guest with the prepared `Welcome` instead of accepting.
    pub refuse: bool,
}

impl Raw {
    pub fn messages(&self) -> Vec<Message> {
        self.inbox
            .iter()
            .filter_map(|(_, d)| match Message::decode(d) {
                Decoded::Message(m) => Some(m),
                _ => None,
            })
            .collect()
    }

    pub fn take_messages(&mut self) -> Vec<Message> {
        let m = self.messages();
        self.inbox.clear();
        m
    }

    fn on_event(&mut self, now: Time, e: NetEvent) {
        match e {
            NetEvent::Connected { conn, payload } => {
                self.connected = true;
                if !self.host_mode {
                    self.conn = Some(conn);
                    self.welcome = Welcome::decode(&payload).ok();
                }
            }
            NetEvent::Rejected { payload } => self.rejected = Welcome::decode(&payload).ok(),
            NetEvent::Message { reliable, data, .. } => self.inbox.push((reliable, data)),
            NetEvent::Closed {
                reason, by_peer, ..
            } => self.closed = Some((reason, by_peer)),
            NetEvent::Incoming { token, hello, .. } => {
                self.hellos.push(hello);
                if self.refuse {
                    let _ = self.ep.reject(now, token, &self.welcome_to_send);
                } else if let Ok(c) = self.ep.accept(now, token, &self.welcome_to_send) {
                    self.conn = Some(c);
                }
            }
            NetEvent::PathChanged { .. } => {}
        }
    }
}

#[allow(clippy::large_enum_variant)]
pub enum Kind {
    Session(Session),
    Raw(Raw),
}

pub struct Node {
    pub kind: Kind,
    pub addr: SocketAddr,
    pub events: Vec<Event>,
    /// When false the harness leaves the session's events queued, as a game layer that
    /// has stopped reading would.
    pub drain: bool,
}

struct Arrival {
    at: Time,
    seq: u64,
    node: usize,
    from: SocketAddr,
    data: Vec<u8>,
}

impl PartialEq for Arrival {
    fn eq(&self, o: &Self) -> bool {
        (self.at, self.seq) == (o.at, o.seq)
    }
}
impl Eq for Arrival {}
impl PartialOrd for Arrival {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Arrival {
    fn cmp(&self, o: &Self) -> Ordering {
        (o.at, o.seq).cmp(&(self.at, self.seq))
    }
}

/// Node 0 is the host; guests follow in the order they were added.
pub struct Net {
    pub now: Time,
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
    by_addr: HashMap<SocketAddr, usize>,
    queue: BinaryHeap<Arrival>,
    seq: u64,
    pub rng: Rng,
    /// Datagrams each node handed to the network.
    pub sent: Vec<u64>,
}

pub fn host_addr() -> SocketAddr {
    SocketAddr::from((Ipv4Addr::new(10, 0, 0, 1), 27078))
}

impl Net {
    fn empty(seed: u64) -> Net {
        Net {
            now: Duration::ZERO,
            nodes: Vec::new(),
            links: Vec::new(),
            by_addr: HashMap::new(),
            queue: BinaryHeap::new(),
            seq: 0,
            rng: Rng(seed),
            sent: Vec::new(),
        }
    }

    fn push(&mut self, kind: Kind, addr: SocketAddr, link: Link) -> usize {
        self.nodes.push(Node {
            kind,
            addr,
            events: Vec::new(),
            drain: true,
        });
        self.links.push(link);
        self.sent.push(0);
        let idx = self.nodes.len() - 1;
        self.by_addr.insert(addr, idx);
        idx
    }

    /// A network whose node 0 is a hosting session.
    pub fn with_host(seed: u64, cfg: SessionConfig) -> Net {
        let mut net = Net::empty(seed);
        let host = Session::host(cfg).unwrap();
        net.push(Kind::Session(host), host_addr(), Link::clean(0));
        net
    }

    /// A network whose node 0 is a transport endpoint that accepts the first guest with
    /// `welcome` and then follows the test's instructions.
    pub fn with_raw_host(seed: u64, welcome: &Welcome) -> Net {
        Net::raw_host(seed, welcome, false)
    }

    /// Like `with_raw_host`, but the host refuses every guest with `welcome`.
    pub fn with_refusing_host(seed: u64, welcome: &Welcome) -> Net {
        Net::raw_host(seed, welcome, true)
    }

    fn raw_host(seed: u64, welcome: &Welcome, refuse: bool) -> Net {
        let mut net = Net::empty(seed);
        let mut cfg = Config::new(invite().psk(), invite().room_id(), 1);
        cfg.listen = true;
        let raw = Raw {
            ep: Endpoint::new(cfg),
            conn: None,
            host_mode: true,
            welcome_to_send: welcome.encode().unwrap(),
            welcome: None,
            rejected: None,
            connected: false,
            closed: None,
            inbox: Vec::new(),
            hellos: Vec::new(),
            refuse,
        };
        net.push(Kind::Raw(raw), host_addr(), Link::clean(0));
        net
    }

    fn next_guest_addr(&self) -> SocketAddr {
        let i = self.nodes.len() as u16;
        SocketAddr::from((Ipv4Addr::new(10, 0, 1, (i % 250) as u8), 4000 + i))
    }

    pub fn add_guest(&mut self, cfg: SessionConfig, link: Link) -> usize {
        let addr = self.next_guest_addr();
        let s = Session::join(cfg, self.now, &[Path::Direct(host_addr())]).unwrap();
        self.push(Kind::Session(s), addr, link)
    }

    /// A transport-only guest that sends `hello` and then whatever the test tells it to.
    pub fn add_raw_guest(&mut self, hello: &[u8], wire: u16, link: Link) -> usize {
        let addr = self.next_guest_addr();
        let mut cfg = Config::new(invite().psk(), invite().room_id(), wire);
        cfg.listen = false;
        let mut ep = Endpoint::new(cfg);
        let conn = ep
            .connect(self.now, hello, &[Path::Direct(host_addr())])
            .unwrap();
        let raw = Raw {
            ep,
            conn: Some(conn),
            host_mode: false,
            welcome_to_send: Vec::new(),
            welcome: None,
            rejected: None,
            connected: false,
            closed: None,
            inbox: Vec::new(),
            hellos: Vec::new(),
            refuse: false,
        };
        let idx = self.push(Kind::Raw(raw), addr, link);
        self.pump();
        idx
    }

    pub fn session(&mut self, i: usize) -> &mut Session {
        match &mut self.nodes[i].kind {
            Kind::Session(s) => s,
            Kind::Raw(_) => panic!("node {i} is raw"),
        }
    }

    pub fn raw(&mut self, i: usize) -> &mut Raw {
        match &mut self.nodes[i].kind {
            Kind::Raw(r) => r,
            Kind::Session(_) => panic!("node {i} is a session"),
        }
    }

    pub fn take_events(&mut self, i: usize) -> Vec<Event> {
        std::mem::take(&mut self.nodes[i].events)
    }

    pub fn playback(&mut self, i: usize) -> cc_session::SharedPlayback {
        self.session(i).playback()
    }

    /// The view of `player` as node `i` would draw it right now.
    pub fn view(&mut self, i: usize, player: u8) -> Option<cc_session::RemoteView> {
        let now = self.now;
        self.playback(i).lock().unwrap().view(player, now)
    }

    fn route(&mut self, from: usize, to: SocketAddr, data: Vec<u8>) {
        self.sent[from] += 1;
        let Some(&dst) = self.by_addr.get(&to) else {
            return;
        };
        let guest_end = if from == 0 { dst } else { from };
        let link = self.links[guest_end].clone();
        if !link.up || (dst == 0 && link.block_to_host) || self.rng.chance(link.loss) {
            return;
        }
        let mut delay = link.latency;
        if link.jitter > Duration::ZERO {
            delay += Duration::from_nanos(self.rng.below(link.jitter.as_nanos() as u64 + 1));
        }
        self.seq += 1;
        self.queue.push(Arrival {
            at: self.now + delay,
            seq: self.seq,
            node: dst,
            from: self.nodes[from].addr,
            data,
        });
    }

    fn pump(&mut self) {
        for n in 0..self.nodes.len() {
            let now = self.now;
            let mut out = Vec::new();
            let node = &mut self.nodes[n];
            match &mut node.kind {
                Kind::Session(s) => {
                    while let Some(t) = s.poll_transmit(now) {
                        out.push(t);
                    }
                    while node.drain {
                        let Some(e) = s.poll_event() else { break };
                        node.events.push(e);
                    }
                }
                Kind::Raw(r) => {
                    while let Some(t) = r.ep.poll_transmit(now) {
                        out.push(t);
                    }
                    while let Some(e) = r.ep.poll_event() {
                        r.on_event(now, e);
                    }
                    while let Some(t) = r.ep.poll_transmit(now) {
                        out.push(t);
                    }
                }
            }
            for t in out {
                let Path::Direct(to) = t.path else {
                    panic!("relay path in the star network")
                };
                self.route(n, to, t.data);
            }
        }
    }

    fn next_time(&self) -> Option<Time> {
        let mut best = self.queue.peek().map(|a| a.at);
        for n in &self.nodes {
            let t = match &n.kind {
                Kind::Session(s) => s.next_timeout(),
                Kind::Raw(r) => r.ep.next_timeout(),
            };
            if let Some(t) = t {
                best = Some(best.map_or(t, |b| b.min(t)));
            }
        }
        best
    }

    fn step(&mut self) {
        while self.queue.peek().is_some_and(|a| a.at <= self.now) {
            let Some(a) = self.queue.pop() else { break };
            let now = self.now;
            match &mut self.nodes[a.node].kind {
                Kind::Session(s) => s.handle_datagram(now, Path::Direct(a.from), &a.data),
                Kind::Raw(r) => r.ep.handle_datagram(now, Path::Direct(a.from), &a.data),
            }
        }
        let now = self.now;
        for n in &mut self.nodes {
            match &mut n.kind {
                Kind::Session(s) => {
                    if s.next_timeout().is_some_and(|t| t <= now) {
                        s.handle_timeout(now);
                    }
                }
                Kind::Raw(r) => {
                    if r.ep.next_timeout().is_some_and(|t| t <= now) {
                        r.ep.handle_timeout(now);
                    }
                }
            }
        }
        self.pump();
    }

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

    /// Calls `f` every `step` of virtual time for `total`, running the network in between.
    pub fn drive(&mut self, total: Duration, step: Duration, mut f: impl FnMut(&mut Net, Time)) {
        let end = self.now + total;
        while self.now < end {
            let next = (self.now + step).min(end);
            self.run_until(next);
            let now = self.now;
            f(self, now);
            self.pump();
        }
    }

    pub fn set_state(&mut self, i: usize, st: LocalState) {
        let now = self.now;
        self.session(i).set_local_state(now, st).unwrap();
        self.pump();
    }

    pub fn send(&mut self, i: usize, out: Outgoing) -> Result<(), cc_session::Error> {
        let now = self.now;
        let r = self.session(i).send(now, &out);
        self.pump();
        r
    }

    pub fn leave(&mut self, i: usize) {
        let now = self.now;
        self.session(i).leave(now);
        self.pump();
    }

    pub fn raw_send(&mut self, i: usize, reliable: bool, data: &[u8]) {
        let now = self.now;
        let r = self.raw(i);
        let conn = r.conn.expect("raw node has no connection");
        let _ = if reliable {
            r.ep.send_reliable(now, conn, 0, data)
        } else {
            r.ep.send_unreliable(now, conn, data)
        };
        self.pump();
    }

    pub fn raw_send_msg(&mut self, i: usize, m: &Message) {
        let bytes = m.encode().unwrap();
        self.raw_send(i, m.is_reliable(), &bytes);
    }

    /// Runs until `pred` is true or `limit` has passed; returns whether it became true.
    pub fn run_until_true(
        &mut self,
        limit: Duration,
        mut pred: impl FnMut(&mut Net) -> bool,
    ) -> bool {
        let deadline = self.now + limit;
        loop {
            if pred(self) {
                return true;
            }
            if self.now >= deadline {
                return false;
            }
            self.run_until((self.now + ms(10)).min(deadline));
        }
    }

    pub fn joined(&mut self, i: usize) -> bool {
        self.session(i).state() == cc_session::SessionState::Joined
    }
}

/// A host and `n` session guests, all joined.
pub fn star(seed: u64, n: usize, link: impl Fn(usize) -> Link) -> Net {
    let mut net = Net::with_host(seed, host_config("Host"));
    for i in 0..n {
        let name = format!("Guest{}", i + 1);
        net.add_guest(guest_config(&name, 0x10 + i as u8), link(i));
    }
    let ok = net.run_until_true(secs(10), |n| (1..=n.nodes.len() - 1).all(|i| n.joined(i)));
    assert!(ok, "guests did not join");
    // Let the join pictures and PeerJoined announcements settle.
    net.run_for(ms(500));
    net
}

pub fn welcome_ok() -> Welcome {
    Welcome {
        status: WelcomeStatus::Accepted,
        wire_version: 1,
        game_patch: PATCH,
        your_id: 2,
        max_players: 8,
        settings: SettingsFlags::EMPTY,
        host_name: "RawHost".into(),
    }
}
