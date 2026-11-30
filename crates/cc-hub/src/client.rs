//! Sans-I/O state machines that talk to a hub on behalf of a host or a guest.
//!
//! The caller owns the socket and the clock. It feeds every datagram that arrives from
//! the hub to `handle_input`, calls `handle_timeout` when the time reported by
//! `poll_timeout` has come, and after either call drains `poll_transmit` (datagrams to
//! send to the hub) and `poll_event`. Times are [`Duration`]s since any origin the
//! caller picks, as long as it never changes.

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::time::Duration;

use crate::proto::{
    self, op, Cookie, ErrorCode, Request, RequestBody, Response, MAX_CANDIDATES, PUNCH_LEN,
};

/// How often a registration or join is refreshed while the hub answers.
pub const REFRESH_INTERVAL: Duration = Duration::from_secs(10);
/// How long to wait for an answer before sending a request again.
pub const RETRY_INTERVAL: Duration = Duration::from_secs(1);
/// How long to wait before trying again after the hub refused a request.
pub const ERROR_RETRY_INTERVAL: Duration = Duration::from_secs(2);
/// Without an answer for this long the hub counts as unreachable.
pub const HEALTH_TIMEOUT: Duration = Duration::from_secs(25);
/// Time between two rounds of `PUNCH` datagrams.
pub const PUNCH_INTERVAL: Duration = Duration::from_millis(100);
/// Number of `PUNCH` rounds: ten a second for five seconds.
pub const PUNCH_ROUNDS: u32 = 50;

/// Fastest a client answers a changed cookie, so a hub that keeps rejecting cookies
/// cannot make it spin.
const COOKIE_RESEND_GAP: Duration = Duration::from_millis(250);
const MAX_SEEN_PEERS: usize = 16;

/// Request/response bookkeeping shared by both roles.
struct Engine {
    cookie: Option<Cookie>,
    next_send: Duration,
    last_sent: Option<Duration>,
    last_ok: Option<Duration>,
    healthy: bool,
    closed: bool,
    transmits: VecDeque<Vec<u8>>,
}

impl Engine {
    fn new(now: Duration) -> Engine {
        Engine {
            cookie: None,
            next_send: now,
            last_sent: None,
            last_ok: None,
            healthy: false,
            closed: false,
            transmits: VecDeque::new(),
        }
    }

    fn queue(&mut self, cookie: Cookie, body: RequestBody) {
        let mut data = Vec::with_capacity(proto::MIN_REQUEST_LEN);
        Request { cookie, body }.encode(&mut data);
        self.transmits.push_back(data);
    }

    /// Sends `HELLO` or the real request when its time has come.
    fn drive(&mut self, now: Duration, request: impl FnOnce() -> RequestBody) {
        if self.closed || now < self.next_send {
            return;
        }
        match self.cookie {
            None => self.queue([0; proto::COOKIE_LEN], RequestBody::Hello),
            Some(c) => self.queue(c, request()),
        }
        self.last_sent = Some(now);
        self.next_send = now + RETRY_INTERVAL;
    }

    fn cookie_received(&mut self, now: Duration, cookie: Cookie) {
        let renewal = self.cookie.is_some();
        self.cookie = Some(cookie);
        self.next_send = match (renewal, self.last_sent) {
            (true, Some(sent)) => now.max(sent + COOKIE_RESEND_GAP),
            _ => now,
        };
    }

    /// Records a successful answer; returns true when health just turned on.
    fn succeeded(&mut self, now: Duration) -> bool {
        self.last_ok = Some(now);
        self.next_send = now + REFRESH_INTERVAL;
        !std::mem::replace(&mut self.healthy, true)
    }

    fn refused(&mut self, now: Duration) {
        self.next_send = now + ERROR_RETRY_INTERVAL;
    }

    /// Returns true when health just turned off.
    fn check_health(&mut self, now: Duration) -> bool {
        let stale = match self.last_ok {
            Some(t) => now.saturating_sub(t) >= HEALTH_TIMEOUT,
            None => false,
        };
        stale && std::mem::replace(&mut self.healthy, false)
    }

    fn timeout(&self) -> Option<Duration> {
        if self.closed {
            return None;
        }
        let health = self
            .last_ok
            .filter(|_| self.healthy)
            .map(|t| t + HEALTH_TIMEOUT);
        Some(health.map_or(self.next_send, |h| h.min(self.next_send)))
    }
}

/// The addresses the other side can be reached at, observed one first.
pub fn punch_targets(observed: SocketAddr, candidates: &[SocketAddr]) -> Vec<SocketAddr> {
    let mut v = Vec::with_capacity(1 + candidates.len());
    v.push(observed);
    for c in candidates.iter().take(MAX_CANDIDATES) {
        if !v.contains(c) {
            v.push(*c);
        }
    }
    v
}

/// Schedule of `PUNCH` datagrams toward a set of addresses.
///
/// Both host and guest start one when the hub introduces them. The datagrams only
/// serve to open NAT mappings, so the payload is fixed and a late poll sends one round
/// and skips the rounds it missed.
#[derive(Clone, Debug)]
pub struct PunchSchedule {
    datagram: [u8; PUNCH_LEN],
    targets: Vec<SocketAddr>,
    start: Duration,
    next_round: u32,
}

impl PunchSchedule {
    /// Plans rounds starting at `now`; the first round is due immediately.
    pub fn new(room_id: u64, targets: Vec<SocketAddr>, now: Duration) -> PunchSchedule {
        PunchSchedule {
            datagram: proto::encode_punch(room_id),
            targets,
            start: now,
            next_round: 0,
        }
    }

    /// Appends the `(destination, datagram)` pairs that are due at `now` to `out`.
    pub fn poll(&mut self, now: Duration, out: &mut Vec<(SocketAddr, [u8; PUNCH_LEN])>) {
        if self.is_done() || now < self.due(self.next_round) {
            return;
        }
        out.extend(self.targets.iter().map(|t| (*t, self.datagram)));
        let elapsed = now.saturating_sub(self.start).as_millis() / PUNCH_INTERVAL.as_millis();
        let current = u32::try_from(elapsed).unwrap_or(u32::MAX);
        self.next_round = self
            .next_round
            .saturating_add(1)
            .max(current.saturating_add(1));
    }

    /// When the next round is due, or `None` once all rounds went out.
    pub fn next_deadline(&self) -> Option<Duration> {
        (!self.is_done()).then(|| self.due(self.next_round))
    }

    /// True after the last round.
    pub fn is_done(&self) -> bool {
        self.next_round >= PUNCH_ROUNDS
    }

    fn due(&self, round: u32) -> Duration {
        self.start + PUNCH_INTERVAL * round
    }
}

/// What a [`HostRegistration`] reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostEvent {
    /// The hub accepted the room, or the host's public address changed.
    Registered {
        /// Public address of the host as the hub sees it.
        observed: SocketAddr,
        /// How long the room lives without a refresh.
        ttl: Duration,
    },
    /// A guest joined through the hub. Start a [`PunchSchedule`] toward it and expect
    /// relayed datagrams under `link`.
    Guest {
        /// Link that identifies the guest in `RELAY` envelopes.
        link: u16,
        /// The guest's public address.
        observed: SocketAddr,
        /// The guest's local addresses.
        candidates: Vec<SocketAddr>,
    },
    /// The hub started or stopped answering.
    HealthChanged(bool),
    /// The hub refused the registration.
    Error(ErrorCode),
}

/// What the host registers.
#[derive(Clone, Debug)]
pub struct HostConfig {
    /// Room id derived from the invite.
    pub room_id: u64,
    /// Random token that proves ownership of the room.
    pub host_token: u64,
    /// Wire version the host speaks.
    pub wire_version: u16,
    /// Players the session accepts, 1 to 8.
    pub max_players: u8,
    /// Local addresses guests on the same network can use, at most four.
    pub candidates: Vec<SocketAddr>,
}

/// Keeps a room registered with a hub.
pub struct HostRegistration {
    cfg: HostConfig,
    engine: Engine,
    observed: Option<SocketAddr>,
    seen_peers: VecDeque<(u16, SocketAddr, Vec<SocketAddr>)>,
    events: VecDeque<HostEvent>,
}

impl HostRegistration {
    /// Starts registering; the first datagram is ready from `poll_transmit` at once
    /// after a call to [`HostRegistration::handle_timeout`].
    pub fn new(cfg: HostConfig, now: Duration) -> HostRegistration {
        HostRegistration {
            cfg,
            engine: Engine::new(now),
            observed: None,
            seen_peers: VecDeque::new(),
            events: VecDeque::new(),
        }
    }

    /// The room id this registration is for.
    pub fn room_id(&self) -> u64 {
        self.cfg.room_id
    }

    /// The host's public address, once the hub has reported it.
    pub fn observed(&self) -> Option<SocketAddr> {
        self.observed
    }

    /// False until the hub has answered and again once it stops answering.
    pub fn is_healthy(&self) -> bool {
        self.engine.healthy
    }

    /// Processes a datagram that arrived from the hub. Anything that is not a valid
    /// response for this room is ignored.
    pub fn handle_input(&mut self, now: Duration, data: &[u8]) {
        let Ok(rsp) = Response::decode(data) else {
            return;
        };
        match rsp {
            Response::Cookie { cookie, observed } => {
                self.engine.cookie_received(now, cookie);
                self.observed.get_or_insert(observed);
            }
            Response::Registered {
                room_id,
                ttl_s,
                observed,
            } if room_id == self.cfg.room_id => {
                let was_healthy = self.engine.healthy;
                if self.engine.succeeded(now) {
                    self.events.push_back(HostEvent::HealthChanged(true));
                }
                if !was_healthy || self.observed != Some(observed) {
                    self.events.push_back(HostEvent::Registered {
                        observed,
                        ttl: Duration::from_secs(u64::from(ttl_s)),
                    });
                }
                self.observed = Some(observed);
            }
            Response::Peer {
                room_id,
                link,
                guest_observed,
                candidates,
            } if room_id == self.cfg.room_id => {
                let entry = (link, guest_observed, candidates);
                if !self.seen_peers.contains(&entry) {
                    if self.seen_peers.len() >= MAX_SEEN_PEERS {
                        self.seen_peers.pop_front();
                    }
                    self.seen_peers.push_back(entry.clone());
                    self.events.push_back(HostEvent::Guest {
                        link: entry.0,
                        observed: entry.1,
                        candidates: entry.2,
                    });
                }
            }
            Response::Error { req_op, code } if req_op == op::REGISTER => {
                self.engine.refused(now);
                self.events.push_back(HostEvent::Error(code));
            }
            _ => {}
        }
        self.drive(now);
    }

    /// Runs whatever is due at `now`: a first request, a refresh or a retry.
    pub fn handle_timeout(&mut self, now: Duration) {
        if self.engine.check_health(now) {
            self.events.push_back(HostEvent::HealthChanged(false));
        }
        self.drive(now);
    }

    fn drive(&mut self, now: Duration) {
        let cfg = &self.cfg;
        self.engine.drive(now, || RequestBody::Register {
            room_id: cfg.room_id,
            host_token: cfg.host_token,
            wire_version: cfg.wire_version,
            max_players: cfg.max_players,
            candidates: cfg.candidates.clone(),
        });
    }

    /// Next datagram to send to the hub.
    pub fn poll_transmit(&mut self) -> Option<Vec<u8>> {
        self.engine.transmits.pop_front()
    }

    /// Next event for the caller.
    pub fn poll_event(&mut self) -> Option<HostEvent> {
        self.events.pop_front()
    }

    /// When `handle_timeout` next needs to run, or `None` after [`close`](Self::close).
    pub fn poll_timeout(&self) -> Option<Duration> {
        self.engine.timeout()
    }

    /// Closes the room at the hub and stops all further traffic. The `LEAVE` goes out
    /// twice because nothing confirms it.
    pub fn close(&mut self) {
        if self.engine.closed {
            return;
        }
        if let Some(cookie) = self.engine.cookie {
            for _ in 0..2 {
                self.engine.queue(
                    cookie,
                    RequestBody::Leave {
                        room_id: self.cfg.room_id,
                        link: 0,
                        host_token: self.cfg.host_token,
                    },
                );
            }
        }
        self.engine.closed = true;
    }
}

/// What a [`GuestJoin`] reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GuestEvent {
    /// The hub found the room, or something about it changed.
    Joined {
        /// Link to put in `RELAY` envelopes.
        link: u16,
        /// The host's public address.
        host_observed: SocketAddr,
        /// The host's local addresses.
        host_candidates: Vec<SocketAddr>,
    },
    /// The hub started or stopped answering.
    HealthChanged(bool),
    /// The hub refused the join, for example because the room does not exist (yet).
    Error(ErrorCode),
}

/// What the guest asks for.
#[derive(Clone, Debug)]
pub struct GuestConfig {
    /// Room id derived from the invite.
    pub room_id: u64,
    /// Wire version the guest speaks.
    pub wire_version: u16,
    /// Local addresses the host can try, at most four.
    pub candidates: Vec<SocketAddr>,
}

/// Joins a room through a hub and keeps the link alive.
pub struct GuestJoin {
    cfg: GuestConfig,
    engine: Engine,
    joined: Option<(u16, SocketAddr, Vec<SocketAddr>)>,
    events: VecDeque<GuestEvent>,
}

impl GuestJoin {
    /// Starts joining; call [`GuestJoin::handle_timeout`] to produce the first datagram.
    pub fn new(cfg: GuestConfig, now: Duration) -> GuestJoin {
        GuestJoin {
            cfg,
            engine: Engine::new(now),
            joined: None,
            events: VecDeque::new(),
        }
    }

    /// The room id this join is for.
    pub fn room_id(&self) -> u64 {
        self.cfg.room_id
    }

    /// The relay link, once the hub has granted one.
    pub fn link(&self) -> Option<u16> {
        self.joined.as_ref().map(|j| j.0)
    }

    /// False until the hub has answered and again once it stops answering.
    pub fn is_healthy(&self) -> bool {
        self.engine.healthy
    }

    /// Processes a datagram that arrived from the hub.
    pub fn handle_input(&mut self, now: Duration, data: &[u8]) {
        let Ok(rsp) = Response::decode(data) else {
            return;
        };
        match rsp {
            Response::Cookie { cookie, .. } => self.engine.cookie_received(now, cookie),
            Response::Joined {
                room_id,
                link,
                host_observed,
                candidates,
            } if room_id == self.cfg.room_id => {
                if self.engine.succeeded(now) {
                    self.events.push_back(GuestEvent::HealthChanged(true));
                }
                let state = (link, host_observed, candidates);
                if self.joined.as_ref() != Some(&state) {
                    self.events.push_back(GuestEvent::Joined {
                        link,
                        host_observed,
                        host_candidates: state.2.clone(),
                    });
                    self.joined = Some(state);
                }
            }
            Response::Error { req_op, code } if req_op == op::JOIN => {
                self.engine.refused(now);
                self.events.push_back(GuestEvent::Error(code));
            }
            _ => {}
        }
        self.drive(now);
    }

    /// Runs whatever is due at `now`: a first request, a refresh or a retry.
    pub fn handle_timeout(&mut self, now: Duration) {
        if self.engine.check_health(now) {
            self.events.push_back(GuestEvent::HealthChanged(false));
        }
        self.drive(now);
    }

    fn drive(&mut self, now: Duration) {
        let cfg = &self.cfg;
        self.engine.drive(now, || RequestBody::Join {
            room_id: cfg.room_id,
            wire_version: cfg.wire_version,
            candidates: cfg.candidates.clone(),
        });
    }

    /// Next datagram to send to the hub.
    pub fn poll_transmit(&mut self) -> Option<Vec<u8>> {
        self.engine.transmits.pop_front()
    }

    /// Next event for the caller.
    pub fn poll_event(&mut self) -> Option<GuestEvent> {
        self.events.pop_front()
    }

    /// When `handle_timeout` next needs to run, or `None` after [`close`](Self::close).
    pub fn poll_timeout(&self) -> Option<Duration> {
        self.engine.timeout()
    }

    /// Releases the link and stops all further traffic. Without a link nothing is sent.
    pub fn close(&mut self) {
        if self.engine.closed {
            return;
        }
        if let (Some(cookie), Some((link, ..))) = (self.engine.cookie, self.joined.as_ref()) {
            for _ in 0..2 {
                self.engine.queue(
                    cookie,
                    RequestBody::Leave {
                        room_id: self.cfg.room_id,
                        link: *link,
                        host_token: 0,
                    },
                );
            }
        }
        self.engine.closed = true;
    }
}
