//! The endpoint: handshakes, the connection table and the sans-IO driving interface.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::time::Duration;

use snow::HandshakeState;

use crate::conn::{Connection, EventQueue, NewConn, Role};
use crate::crypto;
use crate::paths::MAX_PATHS;
use crate::wire;
use crate::{
    CloseReason, Config, ConnId, Error, Event, Path, Stats, Time, Token, Transmit, MAX_DATAGRAM,
    MAX_HANDSHAKE_PAYLOAD,
};

/// Spacing of the sweep that expires handshakes.
const GC_INTERVAL: Duration = Duration::from_millis(100);
/// Candidate paths one pending handshake remembers.
const MAX_HANDSHAKE_PATHS: usize = 4;
/// Forged `HS_RESP`s that may cost a key agreement in a burst, and how fast the allowance
/// comes back.
const RESP_BURST: u32 = 8;
const RESP_REFILL: Duration = Duration::from_millis(25);

/// Handshake ephemeral keys remembered after their response cache entry is gone.
const MAX_SEEN_INITS: usize = 4096;

/// The ephemeral keys of the `HS_INIT`s this endpoint surfaced, most recent
/// `MAX_SEEN_INITS` of them. A recorded `HS_INIT` replayed after its cached response
/// expired must not start a new handshake, so it is checked before any key exchange.
struct SeenInits {
    order: VecDeque<[u8; wire::NOISE_EPHEMERAL]>,
    set: BTreeSet<[u8; wire::NOISE_EPHEMERAL]>,
    cap: usize,
}

impl SeenInits {
    fn new(cap: usize) -> Self {
        SeenInits {
            order: VecDeque::new(),
            set: BTreeSet::new(),
            cap,
        }
    }

    fn contains(&self, key: &[u8; wire::NOISE_EPHEMERAL]) -> bool {
        self.set.contains(key)
    }

    fn insert(&mut self, key: [u8; wire::NOISE_EPHEMERAL]) {
        if !self.set.insert(key) {
            return;
        }
        self.order.push_back(key);
        while self.order.len() > self.cap {
            if let Some(old) = self.order.pop_front() {
                self.set.remove(&old);
            }
        }
    }
}

/// Identifies a handshake by what the guest chose: the same bytes retransmitted map to
/// the same key.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct HsKey {
    init_conn: u32,
    ephemeral: [u8; wire::NOISE_EPHEMERAL],
}

enum HsState {
    /// The first message opened; the application has not answered yet.
    Pending {
        token: u64,
        hs: Box<HandshakeState>,
        paths: Vec<Path>,
    },
    /// Answered: the exact reply is kept so a retransmitted `HS_INIT` gets it again.
    Answered { response: Vec<u8> },
}

struct HsEntry {
    /// The `HS_INIT` datagram as received.
    init: Vec<u8>,
    created: Time,
    touched: Time,
    state: HsState,
}

/// A guest's attempt to connect, until the reply arrives.
struct Outbound {
    id: u32,
    hs: Box<HandshakeState>,
    init: Vec<u8>,
    paths: Vec<Path>,
    started: Time,
    next_send: Time,
    interval: Duration,
    sends: u32,
    allowance: u32,
    refilled: Time,
}

/// A sans-IO transport endpoint playing the host, the guest or both roles.
///
/// See the [crate documentation](crate) for how to drive it.
pub struct Endpoint {
    cfg: Config,
    now: Time,
    conns: BTreeMap<u32, Connection>,
    outbound: Option<Outbound>,
    handshakes: BTreeMap<HsKey, HsEntry>,
    tokens: BTreeMap<u64, HsKey>,
    seen_inits: SeenInits,
    next_token: u64,
    transmits: VecDeque<Transmit>,
    events: EventQueue,
    last_served: u32,
    next_gc: Time,
}

impl std::fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Endpoint")
            .field("connections", &self.conns.len())
            .field("handshakes", &self.handshakes.len())
            .field("connecting", &self.outbound.is_some())
            .finish_non_exhaustive()
    }
}

fn random_id() -> Option<u32> {
    let mut b = [0u8; 4];
    getrandom::getrandom(&mut b).ok()?;
    Some(u32::from_le_bytes(b))
}

impl Endpoint {
    /// Creates an endpoint with no connections.
    pub fn new(config: Config) -> Self {
        let cap = config.max_pending_events;
        Endpoint {
            cfg: config,
            now: Time::ZERO,
            conns: BTreeMap::new(),
            outbound: None,
            handshakes: BTreeMap::new(),
            tokens: BTreeMap::new(),
            seen_inits: SeenInits::new(MAX_SEEN_INITS),
            next_token: 1,
            transmits: VecDeque::new(),
            events: EventQueue::new(cap),
            last_served: 0,
            next_gc: Time::ZERO,
        }
    }

    /// Connections currently held, handshaking ones excluded.
    pub fn connection_count(&self) -> usize {
        self.conns.len()
    }

    /// Handshakes waiting for `accept` or `reject`.
    pub fn pending_handshakes(&self) -> usize {
        self.tokens.len()
    }

    fn fresh_id(&self) -> Result<u32, Error> {
        for _ in 0..32 {
            let id = random_id().ok_or(Error::Crypto)?;
            let in_use = self.conns.contains_key(&id)
                || self.outbound.as_ref().is_some_and(|o| o.id == id)
                || self.handshakes.keys().any(|k| k.init_conn == id);
            if id != 0 && !in_use {
                return Ok(id);
            }
        }
        Err(Error::Crypto)
    }

    fn tick(&mut self, now: Time) {
        self.now = self.now.max(now);
        let now = self.now;
        self.run_outbound(now);
        if now >= self.next_gc {
            self.next_gc = now.saturating_add(GC_INTERVAL);
            self.sweep_handshakes(now);
        }
    }

    fn run_outbound(&mut self, now: Time) {
        let Some(ob) = self.outbound.as_mut() else {
            return;
        };
        if now >= ob.started.saturating_add(self.cfg.handshake_timeout) {
            let id = ob.id;
            self.outbound = None;
            self.events.push(Event::Closed {
                conn: ConnId(id),
                reason: CloseReason::Timeout,
                by_peer: false,
            });
            return;
        }
        if now >= ob.next_send {
            for path in &ob.paths {
                self.transmits.push_back(Transmit {
                    path: *path,
                    data: ob.init.clone(),
                });
            }
            ob.sends = ob.sends.saturating_add(1);
            ob.interval = ob
                .interval
                .saturating_mul(2)
                .min(self.cfg.handshake_retransmit_max);
            ob.next_send = now.saturating_add(ob.interval);
        }
    }

    fn sweep_handshakes(&mut self, now: Time) {
        let timeout = self.cfg.handshake_timeout;
        let ttl = self.cfg.response_cache_ttl;
        let mut dead = Vec::new();
        for (key, entry) in &self.handshakes {
            let expired = match &entry.state {
                HsState::Pending { .. } => now >= entry.created.saturating_add(timeout),
                HsState::Answered { .. } => now >= entry.touched.saturating_add(ttl),
            };
            if expired {
                dead.push(*key);
            }
        }
        for key in dead {
            if let Some(HsEntry {
                state: HsState::Pending { token, .. },
                ..
            }) = self.handshakes.remove(&key)
            {
                self.tokens.remove(&token);
            }
        }
    }

    // ---- guest role --------------------------------------------------------------

    /// Starts the single outbound connection: sends `HS_INIT` carrying `hello` on every
    /// candidate path and keeps repeating it until the host answers or the handshake
    /// times out. The result is a [`Event::Connected`], [`Event::Rejected`] or an
    /// [`Event::Closed`] with [`CloseReason::Timeout`].
    pub fn connect(
        &mut self,
        now: Time,
        hello: &[u8],
        candidates: &[Path],
    ) -> Result<ConnId, Error> {
        self.tick(now);
        if self.outbound.is_some() || self.conns.values().any(|c| c.role() == Role::Guest) {
            return Err(Error::Busy);
        }
        let mut paths: Vec<Path> = Vec::new();
        for p in candidates {
            if !paths.contains(p) && paths.len() < MAX_PATHS {
                paths.push(*p);
            }
        }
        if paths.is_empty() {
            return Err(Error::NoPaths);
        }
        if hello.len() > MAX_HANDSHAKE_PAYLOAD {
            return Err(Error::PayloadTooLarge);
        }
        let id = self.fresh_id()?;
        let (hs, msg1) = crypto::initiate(
            &self.cfg.psk,
            self.cfg.room_id,
            self.cfg.wire_version,
            id,
            hello,
        )
        .map_err(|_| Error::Crypto)?;
        let mut init = Vec::with_capacity(wire::HS_INIT_HEADER + msg1.len());
        init.push(wire::KIND_HS_INIT);
        init.extend_from_slice(&self.cfg.wire_version.to_le_bytes());
        init.extend_from_slice(&id.to_le_bytes());
        init.extend_from_slice(&msg1);
        let now = self.now;
        for path in &paths {
            self.transmits.push_back(Transmit {
                path: *path,
                data: init.clone(),
            });
        }
        let interval = self.cfg.handshake_retransmit_initial;
        self.outbound = Some(Outbound {
            id,
            hs: Box::new(hs),
            init,
            paths,
            started: now,
            next_send: now.saturating_add(interval),
            interval,
            sends: 1,
            allowance: RESP_BURST,
            refilled: now,
        });
        Ok(ConnId(id))
    }

    fn on_hs_resp(&mut self, now: Time, path: Path, data: &[u8]) {
        if data.len() < wire::HS_RESP_MIN || data.len() > MAX_DATAGRAM {
            return;
        }
        let Some(ob) = self.outbound.as_mut() else {
            return;
        };
        // The header id is authenticated by the prologue; matching it here only picks the
        // right attempt before any work is spent.
        if wire::read_u32(data, 1) != Some(ob.id) {
            return;
        }
        // Reading the reply costs a key agreement, and anyone who can guess the id can
        // make us do it, so forged replies are rationed.
        let gained = u32::try_from(
            now.saturating_sub(ob.refilled).as_millis() / RESP_REFILL.as_millis().max(1),
        )
        .unwrap_or(u32::MAX);
        if gained > 0 {
            ob.allowance = ob.allowance.saturating_add(gained).min(RESP_BURST);
            ob.refilled = now;
        }
        if ob.allowance == 0 {
            return;
        }
        ob.allowance -= 1;
        let Some(msg2) = data.get(wire::HS_RESP_HEADER..) else {
            return;
        };
        let Ok((mut payload, keys)) = crypto::complete(&mut ob.hs, msg2) else {
            return;
        };
        // The reply is authentic from here on. One too short to hold `resp_conn` comes
        // from a broken peer; the attempt is abandoned like any other protocol error.
        let Some(resp_conn) = wire::read_u32(&payload, 0) else {
            let id = ob.id;
            self.outbound = None;
            self.events.push(Event::Closed {
                conn: ConnId(id),
                reason: CloseReason::ProtocolError,
                by_peer: false,
            });
            return;
        };
        payload.drain(..wire::RESP_CONN_LEN);
        let Some(ob) = self.outbound.take() else {
            return;
        };
        if resp_conn == 0 {
            self.events.push(Event::Rejected { payload });
            return;
        }
        let rtt_sample = (ob.sends == 1).then(|| now.saturating_sub(ob.started));
        let conn = Connection::new(
            NewConn {
                id: ob.id,
                remote_id: resp_conn,
                role: Role::Guest,
                keys,
                now,
                paths: &ob.paths,
                heard_on: ob.paths.contains(&path).then_some(path),
                rtt_sample,
            },
            &self.cfg,
        );
        let active = conn.stats().path;
        self.conns.insert(ob.id, conn);
        self.events.push(Event::Connected {
            conn: ConnId(ob.id),
            payload,
        });
        if let Some(path) = active {
            self.events.push(Event::PathChanged {
                conn: ConnId(ob.id),
                path,
            });
        }
    }

    // ---- host role ---------------------------------------------------------------

    fn on_hs_init(&mut self, now: Time, path: Path, data: &[u8]) {
        if !self.cfg.listen || data.len() < wire::HS_INIT_MIN || data.len() > MAX_DATAGRAM {
            return;
        }
        let (Some(wire_version), Some(init_conn), Some(msg1)) = (
            wire::read_u16(data, 1),
            wire::read_u32(data, 3),
            data.get(wire::HS_INIT_HEADER..),
        ) else {
            return;
        };
        let Some(ephemeral) = msg1
            .get(..wire::NOISE_EPHEMERAL)
            .and_then(|e| e.try_into().ok())
        else {
            return;
        };
        if init_conn == 0 {
            return;
        }
        let key = HsKey {
            init_conn,
            ephemeral,
        };

        if let Some(entry) = self.handshakes.get_mut(&key) {
            // Same datagram again: answer from memory, never run the handshake twice.
            if entry.init != data {
                return;
            }
            match &mut entry.state {
                HsState::Pending { paths, .. } => {
                    entry.touched = now;
                    if !paths.contains(&path) && paths.len() < MAX_HANDSHAKE_PATHS {
                        paths.push(path);
                    }
                }
                HsState::Answered { response, .. } => {
                    if response.len() <= path.max_datagram() {
                        self.transmits.push_back(Transmit {
                            path,
                            data: response.clone(),
                        });
                    }
                    // The source of a repeat is only answered, never adopted as a path
                    // of the connection: it has not proven anything yet, and the
                    // guest's real paths are learned from its authenticated packets.
                }
            }
            return;
        }

        // Not in the cache any more but surfaced before: a replay, not a new guest.
        if self.seen_inits.contains(&ephemeral) {
            return;
        }

        let pending = self.tokens.len();
        let from_path = self
            .handshakes
            .values()
            .filter(|e| matches!(&e.state, HsState::Pending { paths, .. } if paths.contains(&path)))
            .count();
        if pending >= self.cfg.max_pending_handshakes || from_path >= self.cfg.max_pending_per_path
        {
            return;
        }
        // The only work a stranger can cause: one hash and one AEAD check. Nothing is
        // stored and nothing is sent unless it passes.
        let Ok((hs, hello)) = crypto::open_first(
            &self.cfg.psk,
            self.cfg.room_id,
            wire_version,
            init_conn,
            msg1,
        ) else {
            return;
        };
        let token = self.next_token;
        self.next_token = self.next_token.wrapping_add(1).max(1);
        self.tokens.insert(token, key);
        self.seen_inits.insert(ephemeral);
        self.handshakes.insert(
            key,
            HsEntry {
                init: data.to_vec(),
                created: now,
                touched: now,
                state: HsState::Pending {
                    token,
                    hs: Box::new(hs),
                    paths: vec![path],
                },
            },
        );
        self.events.push(Event::Incoming {
            token: Token(token),
            hello,
            wire_version,
            path,
        });
    }

    /// Makes room in the retransmission cache for one more answered handshake.
    fn trim_cache(&mut self) {
        let answered = |e: &HsEntry| matches!(e.state, HsState::Answered { .. });
        while self.handshakes.values().filter(|e| answered(e)).count()
            >= self.cfg.max_cached_responses
        {
            let oldest = self
                .handshakes
                .iter()
                .filter(|(_, e)| answered(e))
                .min_by_key(|(_, e)| e.touched)
                .map(|(k, _)| *k);
            match oldest {
                Some(k) => {
                    self.handshakes.remove(&k);
                }
                None => break,
            }
        }
    }

    fn take_pending(&mut self, token: Token) -> Result<(HsKey, HsEntry), Error> {
        let key = *self.tokens.get(&token.0).ok_or(Error::UnknownToken)?;
        let entry = self.handshakes.remove(&key).ok_or(Error::UnknownToken)?;
        self.tokens.remove(&token.0);
        Ok((key, entry))
    }

    fn answer(
        &mut self,
        now: Time,
        token: Token,
        welcome: &[u8],
        accept: bool,
    ) -> Result<Option<ConnId>, Error> {
        self.tick(now);
        let now = self.now;
        if welcome.len() > MAX_HANDSHAKE_PAYLOAD - wire::RESP_CONN_LEN {
            return Err(Error::PayloadTooLarge);
        }
        if accept && self.conns.len() >= self.cfg.max_connections {
            return Err(Error::ConnectionLimit);
        }
        let (key, entry) = self.take_pending(token)?;
        let HsEntry {
            init,
            created,
            state,
            ..
        } = entry;
        let HsState::Pending { hs, paths, .. } = state else {
            return Err(Error::UnknownToken);
        };
        let conn_id = if accept { self.fresh_id()? } else { 0 };
        let mut payload = Vec::with_capacity(wire::RESP_CONN_LEN + welcome.len());
        payload.extend_from_slice(&conn_id.to_le_bytes());
        payload.extend_from_slice(welcome);
        let (msg2, keys) = crypto::respond(*hs, &payload).map_err(|_| Error::Crypto)?;
        let mut response = Vec::with_capacity(wire::HS_RESP_HEADER + msg2.len());
        response.push(wire::KIND_HS_RESP);
        response.extend_from_slice(&key.init_conn.to_le_bytes());
        response.extend_from_slice(&msg2);

        if accept {
            let conn = Connection::new(
                NewConn {
                    id: conn_id,
                    remote_id: key.init_conn,
                    role: Role::Host,
                    keys,
                    now,
                    // The addresses the HS_INIT came from are only answered; the
                    // first authenticated DATA packet teaches the connection a path.
                    paths: &[],
                    heard_on: None,
                    rtt_sample: None,
                },
                &self.cfg,
            );
            self.conns.insert(conn_id, conn);
        }
        for path in &paths {
            if response.len() <= path.max_datagram() {
                self.transmits.push_back(Transmit {
                    path: *path,
                    data: response.clone(),
                });
            }
        }
        self.trim_cache();
        self.handshakes.insert(
            key,
            HsEntry {
                init,
                created,
                touched: now,
                state: HsState::Answered { response },
            },
        );
        Ok(accept.then_some(ConnId(conn_id)))
    }

    /// Accepts a pending handshake, answering with `welcome`, and creates the
    /// connection. The guest can be sent messages right away; [`Event::Connected`] fires
    /// once its first authenticated packet arrives.
    pub fn accept(&mut self, now: Time, token: Token, welcome: &[u8]) -> Result<ConnId, Error> {
        match self.answer(now, token, welcome, true)? {
            Some(id) => Ok(id),
            None => Err(Error::Crypto),
        }
    }

    /// Declines a pending handshake. The guest still receives `welcome` so it learns
    /// why, but no connection is created and the host keeps no state beyond the cached
    /// reply for retransmissions.
    pub fn reject(&mut self, now: Time, token: Token, welcome: &[u8]) -> Result<(), Error> {
        self.answer(now, token, welcome, false).map(|_| ())
    }

    // ---- driving -----------------------------------------------------------------

    /// Processes one received datagram. `path` says where it came from; for a relayed
    /// datagram it is the inner datagram, with the relay envelope already removed.
    pub fn handle_datagram(&mut self, now: Time, path: Path, data: &[u8]) {
        self.tick(now);
        let now = self.now;
        match data.first().copied() {
            Some(wire::KIND_HS_INIT) => self.on_hs_init(now, path, data),
            Some(wire::KIND_HS_RESP) => self.on_hs_resp(now, path, data),
            Some(wire::KIND_DATA) => {
                if data.len() > MAX_DATAGRAM {
                    return;
                }
                if let Some(conn) = wire::read_u32(data, 1).and_then(|id| self.conns.get_mut(&id)) {
                    conn.handle_data(now, path, data, &self.cfg, &mut self.events);
                }
            }
            _ => {}
        }
        self.reap();
    }

    /// Runs time-driven work: retransmissions, timeouts, path maintenance. Call it when
    /// [`next_timeout`](Self::next_timeout) is reached.
    pub fn handle_timeout(&mut self, now: Time) {
        self.tick(now);
        let now = self.now;
        for conn in self.conns.values_mut() {
            conn.on_timeout(now, &self.cfg, &mut self.events);
        }
        self.reap();
    }

    /// The time at which `handle_timeout` should next be called. Returns the latest time
    /// the endpoint has seen when output is already waiting.
    pub fn next_timeout(&self) -> Option<Time> {
        if !self.transmits.is_empty() || !self.events.is_empty() {
            return Some(self.now);
        }
        let mut best: Option<Time> = None;
        let mut take = |t: Time| best = Some(best.map_or(t, |b| b.min(t)));
        if let Some(ob) = &self.outbound {
            take(ob.next_send);
            take(ob.started.saturating_add(self.cfg.handshake_timeout));
        }
        for entry in self.handshakes.values() {
            if matches!(entry.state, HsState::Pending { .. }) {
                take(entry.created.saturating_add(self.cfg.handshake_timeout));
            }
        }
        for conn in self.conns.values() {
            take(conn.next_timeout(self.now, &self.cfg));
        }
        best
    }

    /// The next datagram to send, if any. Call until it returns `None`.
    pub fn poll_transmit(&mut self, now: Time) -> Option<Transmit> {
        self.tick(now);
        let now = self.now;
        self.reap();
        if let Some(t) = self.transmits.pop_front() {
            return Some(t);
        }
        let ids: Vec<u32> = self.conns.keys().copied().collect();
        let start = ids.iter().position(|&i| i > self.last_served).unwrap_or(0);
        let mut found = None;
        for id in ids.iter().cycle().skip(start).take(ids.len()) {
            let Some(conn) = self.conns.get_mut(id) else {
                continue;
            };
            if let Some(t) = conn.next_transmit(now, &self.cfg) {
                self.last_served = *id;
                found = Some(t);
                break;
            }
        }
        self.reap();
        found.or_else(|| self.transmits.pop_front())
    }

    /// The next event for the application, if any.
    pub fn poll_event(&mut self) -> Option<Event> {
        self.events.pop()
    }

    /// Removes connections that decided to end, tells the peer and queues the event.
    fn reap(&mut self) {
        let ending: Vec<u32> = self
            .conns
            .iter()
            .filter(|(_, c)| c.closing.is_some())
            .map(|(id, _)| *id)
            .collect();
        for id in ending {
            let Some(mut conn) = self.conns.remove(&id) else {
                continue;
            };
            let Some((reason, by_peer)) = conn.closing.take() else {
                continue;
            };
            if !by_peer && reason != CloseReason::Timeout {
                self.transmits
                    .extend(conn.close_packets(reason, self.now, &self.cfg));
            }
            self.events.push(Event::Closed {
                conn: ConnId(id),
                reason,
                by_peer,
            });
        }
    }

    // ---- connection operations ---------------------------------------------------

    fn connection(&mut self, conn: ConnId) -> Result<&mut Connection, Error> {
        match self.conns.get_mut(&conn.0) {
            Some(c) => Ok(c),
            None if self.outbound.as_ref().is_some_and(|o| o.id == conn.0) => {
                Err(Error::NotConnected)
            }
            None => Err(Error::UnknownConnection),
        }
    }

    /// Queues an unreliable message. When the queue is full the oldest queued message is
    /// dropped, so the newest state always wins.
    pub fn send_unreliable(&mut self, now: Time, conn: ConnId, data: &[u8]) -> Result<(), Error> {
        self.tick(now);
        let cfg = &self.cfg;
        match self.conns.get_mut(&conn.0) {
            Some(c) => c.send_unreliable(data, cfg),
            None => self.connection(conn).map(|_| ()),
        }
    }

    /// Queues a message on a reliable channel. Exceeding the queue limits closes the
    /// connection and returns [`Error::Overflow`].
    pub fn send_reliable(
        &mut self,
        now: Time,
        conn: ConnId,
        channel: u8,
        data: &[u8],
    ) -> Result<(), Error> {
        self.tick(now);
        let result = self.connection(conn)?.send_reliable(channel, data);
        self.reap();
        result
    }

    /// Closes a connection. The peer is told with a `CLOSE` sent twice on the paths that
    /// work; anything still queued is discarded. Closing a handshake in progress just
    /// abandons it.
    pub fn close(&mut self, now: Time, conn: ConnId, reason: CloseReason) -> Result<(), Error> {
        self.tick(now);
        if self.outbound.as_ref().is_some_and(|o| o.id == conn.0) {
            self.outbound = None;
            self.events.push(Event::Closed {
                conn,
                reason,
                by_peer: false,
            });
            return Ok(());
        }
        let c = self.connection(conn)?;
        c.closing = Some((reason, false));
        self.reap();
        Ok(())
    }

    /// Adds a candidate path for a connection, such as an address learned from the hub
    /// after the handshake started. While the handshake is still running the path gets
    /// `HS_INIT` immediately.
    pub fn add_path(&mut self, now: Time, conn: ConnId, path: Path) -> Result<(), Error> {
        self.tick(now);
        let now = self.now;
        if let Some(ob) = self.outbound.as_mut().filter(|o| o.id == conn.0) {
            if !ob.paths.contains(&path) && ob.paths.len() < MAX_PATHS {
                ob.paths.push(path);
                self.transmits.push_back(Transmit {
                    path,
                    data: ob.init.clone(),
                });
            }
            return Ok(());
        }
        self.connection(conn)?.add_path(path, now);
        Ok(())
    }

    /// Counters of an established connection.
    pub fn stats(&self, conn: ConnId) -> Option<Stats> {
        self.conns.get(&conn.0).map(Connection::stats)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seen_inits_keep_only_the_most_recent() {
        let mut seen = SeenInits::new(8);
        for i in 0..100u8 {
            seen.insert([i; wire::NOISE_EPHEMERAL]);
            assert!(seen.order.len() <= 8);
            assert_eq!(seen.order.len(), seen.set.len());
        }
        assert!(seen.contains(&[99; wire::NOISE_EPHEMERAL]));
        assert!(seen.contains(&[92; wire::NOISE_EPHEMERAL]));
        assert!(!seen.contains(&[91; wire::NOISE_EPHEMERAL]));
        seen.insert([99; wire::NOISE_EPHEMERAL]);
        assert_eq!(seen.order.len(), 8);
    }
}
