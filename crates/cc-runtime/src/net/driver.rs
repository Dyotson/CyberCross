//! The network thread's loop.
//!
//! One thread owns the session, the hub client state machines and the sockets' send side.
//! It blocks on the datagram queue for exactly as long as the earliest deadline of any of
//! them allows, feeds what arrives to the right machine, and sends what they produce. The
//! game thread reaches it only through the mailbox, so a game that stops calling `frame`
//! changes nothing here.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TryRecvError};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use cc_hub::client::{
    punch_targets, GuestConfig, GuestEvent, GuestJoin, HostConfig, HostEvent, HostRegistration,
    PunchSchedule,
};
use cc_hub::proto::{self, ErrorCode, PUNCH_LEN};
use cc_net::{Path, Transmit};
use cc_session::{abi, Event, EventSlots, LocalState, Session, SessionConfig, SessionState};
use cc_wire::{DEFAULT_HUB_PORT, MAX_DATAGRAM};

use super::resolve::{self, Lookup, What};
use super::sockets::{usable_target, Sockets};
use super::{Input, NetOptions, Wires};
use crate::errors::error_text;
use crate::logger::{Level, Logger};
use crate::mailbox::Shared;

/// Longest the thread sleeps without looking at the mailbox, whatever the deadlines say.
const MAX_IDLE: Duration = Duration::from_millis(500);
/// Shortest wait, so a deadline that does not move cannot make the thread spin.
const MIN_WAIT: Duration = Duration::from_millis(1);
/// How long a joining player waits for the hub to produce a way to reach the host.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(12);
/// Datagrams handled between two looks at the timers.
const BATCH: usize = 256;
const MAX_PUNCHES: usize = 16;
/// Ways to reach the host a joining player keeps; a hub that keeps inventing addresses
/// cannot make the lists grow past this.
const MAX_PATHS: usize = 16;
const SEND_WARN_GAP: Duration = Duration::from_secs(5);
/// How long the hub may keep saying it does not know the room before a join gives up. A guest
/// that joins within moments of the host starting can ask before the host's registration
/// has reached the hub.
const ROOM_GRACE: Duration = Duration::from_secs(3);

/// What the thread is asked to do.
pub(crate) enum Role {
    /// Host a session; the session is already built so the game can read its playback.
    Host(Box<Session>),
    /// Join a session described by the configuration.
    Guest(Box<SessionConfig>),
}

/// Everything the thread needs, decided by the game thread before it starts.
pub(crate) struct Plan {
    pub role: Role,
    pub room_id: u64,
    pub wire_version: u16,
    pub max_players: u8,
    /// Hub as `host[:port]`.
    pub hub: Option<String>,
    /// Direct address of the host as `host[:port]` (guest).
    pub direct: Option<String>,
    /// Addresses to tell the hub about.
    pub candidates: Vec<std::net::SocketAddr>,
    pub options: NetOptions,
}

/// The loop's state.
pub(crate) struct Driver {
    shared: Arc<Shared>,
    logger: Arc<Logger>,
    sockets: Sockets,
    rx: Receiver<Input>,
    tx: SyncSender<Input>,
    stop_readers: Arc<AtomicBool>,
    readers: Vec<JoinHandle<()>>,

    is_host: bool,
    room_id: u64,
    wire_version: u16,
    max_players: u8,
    candidates: Vec<std::net::SocketAddr>,
    options: NetOptions,
    guest_cfg: Option<SessionConfig>,
    session: Option<Session>,

    hub_name: Option<String>,
    hub_addr: Option<std::net::SocketAddr>,
    hub_pending: bool,
    hub_failed: bool,
    direct_name: Option<String>,
    direct_pending: bool,
    direct_failed: bool,
    host_reg: Option<HostRegistration>,
    guest_join: Option<GuestJoin>,
    hub_error: Option<i32>,
    room_missing_since: Option<Duration>,

    paths: Vec<Path>,
    held: Vec<(Duration, Path)>,
    punches: Vec<PunchSchedule>,
    pending_local: Option<LocalState>,

    connect_deadline: Duration,
    leaving: bool,
    fatal: Option<i32>,
    last_send_warn: Option<Instant>,
    last_local_warn: Option<Instant>,
}

impl Driver {
    pub(crate) fn new(
        plan: Plan,
        shared: Arc<Shared>,
        logger: Arc<Logger>,
        sockets: Sockets,
        wires: Wires,
    ) -> Driver {
        let Wires {
            rx,
            tx,
            stop: stop_readers,
            readers,
        } = wires;
        let (is_host, session, guest_cfg) = match plan.role {
            Role::Host(s) => (true, Some(*s), None),
            Role::Guest(c) => (false, None, Some(*c)),
        };
        Driver {
            shared,
            logger,
            sockets,
            rx,
            tx,
            stop_readers,
            readers,
            is_host,
            room_id: plan.room_id,
            wire_version: plan.wire_version,
            max_players: plan.max_players,
            candidates: plan.candidates,
            options: plan.options,
            guest_cfg,
            session,
            hub_name: plan.hub,
            hub_addr: None,
            hub_pending: false,
            hub_failed: false,
            direct_name: plan.direct,
            direct_pending: false,
            direct_failed: false,
            host_reg: None,
            guest_join: None,
            hub_error: None,
            room_missing_since: None,
            paths: Vec::new(),
            held: Vec::new(),
            punches: Vec::new(),
            pending_local: None,
            connect_deadline: Duration::ZERO,
            leaving: false,
            fatal: None,
            last_send_warn: None,
            last_local_warn: None,
        }
    }

    fn log(&self, level: Level, msg: &str) {
        self.logger.log(level, "net", msg);
    }

    fn now(&self) -> Duration {
        self.shared.now()
    }

    /// Runs until the session is over, then releases the sockets.
    pub(crate) fn run(mut self) {
        self.start();
        loop {
            if self.step() {
                break;
            }
            let wait = self.next_wait();
            match self.rx.recv_timeout(wait) {
                Ok(first) => {
                    self.handle_input(first);
                    for _ in 0..BATCH {
                        match self.rx.try_recv() {
                            Ok(i) => self.handle_input(i),
                            Err(TryRecvError::Empty) => break,
                            Err(TryRecvError::Disconnected) => return self.end(),
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        self.end();
    }

    /// Marks the session over and gives the sockets back.
    pub(crate) fn end(mut self) {
        self.stop_readers.store(true, Ordering::Relaxed);
        {
            let mut m = self.shared.lock();
            m.state = SessionState::Offline;
            m.finished = true;
            m.stats.players = 0;
        }
        self.rx = std::sync::mpsc::sync_channel(1).1;
        for r in self.readers.drain(..) {
            let _ = r.join();
        }
    }

    // ---- start-up -----------------------------------------------------------------

    fn start(&mut self) {
        let now = self.now();
        self.connect_deadline = now + CONNECT_TIMEOUT;
        if self.is_host {
            self.shared
                .lock()
                .push_event(state_event(abi::STATE_HOSTING, 0));
            self.log(Level::Info, "hosting");
        }
        if let Some(name) = self.direct_name.clone() {
            self.direct_pending = true;
            self.begin_lookup(What::Direct, &name, cc_wire::DEFAULT_GAME_PORT);
        }
        if let Some(name) = self.hub_name.clone() {
            self.hub_pending = true;
            self.begin_lookup(What::Hub, &name, DEFAULT_HUB_PORT);
        }
    }

    fn begin_lookup(&mut self, what: What, text: &str, default_port: u16) {
        match resolve::classify(text, default_port) {
            Some(Lookup::Ready(addr)) => self.on_resolved(what, Ok(vec![addr])),
            Some(Lookup::Name(host, port)) => {
                if let Err(e) = resolve::spawn(what, host, port, self.tx.clone()) {
                    self.on_resolved(what, Err(e.to_string()));
                }
            }
            None => self.on_resolved(what, Err("not an address".to_owned())),
        }
    }

    fn on_resolved(&mut self, what: What, result: Result<Vec<std::net::SocketAddr>, String>) {
        let now = self.now();
        let addrs: Vec<_> = result
            .as_ref()
            .map(|v| {
                v.iter()
                    .copied()
                    .filter(|a| usable_target(a) && self.sockets.supports(a))
                    .collect()
            })
            .unwrap_or_default();
        match what {
            What::Hub => {
                self.hub_pending = false;
                let Some(addr) = addrs.first().copied() else {
                    self.hub_failed = true;
                    self.log(Level::Warn, "the hub address could not be resolved");
                    return;
                };
                self.log(Level::Debug, &format!("hub at {addr}"));
                self.hub_addr = Some(addr);
                if self.is_host {
                    let mut token = [0u8; 8];
                    if getrandom::getrandom(&mut token).is_err() {
                        token = now.as_nanos().to_le_bytes()[..8]
                            .try_into()
                            .unwrap_or([7; 8]);
                    }
                    let cfg = HostConfig {
                        room_id: self.room_id,
                        host_token: u64::from_le_bytes(token),
                        wire_version: self.wire_version,
                        max_players: self.max_players,
                        candidates: self.candidates.clone(),
                    };
                    let mut reg = HostRegistration::new(cfg, now);
                    reg.handle_timeout(now);
                    self.host_reg = Some(reg);
                } else {
                    let cfg = GuestConfig {
                        room_id: self.room_id,
                        wire_version: self.wire_version,
                        candidates: self.candidates.clone(),
                    };
                    let mut join = GuestJoin::new(cfg, now);
                    join.handle_timeout(now);
                    self.guest_join = Some(join);
                }
            }
            What::Direct => {
                self.direct_pending = false;
                if addrs.is_empty() {
                    self.direct_failed = true;
                    self.log(Level::Warn, "the host address could not be resolved");
                    return;
                }
                for a in addrs {
                    self.offer_path(now, Path::Direct(a), false);
                }
            }
        }
    }

    // ---- one pass -----------------------------------------------------------------

    /// Runs everything that is due and flushes what it produced. Returns true when the
    /// thread is done.
    fn step(&mut self) -> bool {
        let now = self.now();
        self.sync_in(now);
        self.run_timers(now);
        self.check_connect(now);
        self.pump(now);
        self.publish();
        if self.fatal.is_some() || self.leaving {
            return true;
        }
        self.session.as_ref().is_some_and(Session::is_finished)
    }

    fn sync_in(&mut self, now: Duration) {
        self.shared.clear_kick();
        let (leave, local, outgoing) = {
            let mut m = self.shared.lock();
            (m.leave_requested(), m.take_local(), m.take_outgoing())
        };
        if let Some(l) = local {
            self.pending_local = Some(l);
        }
        if leave && !self.leaving {
            self.leaving = true;
            if let Some(s) = self.session.as_mut() {
                s.leave(now);
            }
            if let Some(r) = self.host_reg.as_mut() {
                r.close();
            }
            if let Some(g) = self.guest_join.as_mut() {
                g.close();
            }
            self.log(Level::Info, "left the session");
            return;
        }
        if let Some(session) = self.session.as_mut() {
            if let Some(l) = self.pending_local.take() {
                if let Err(e) = session.set_local_state(now, l) {
                    let quiet = self
                        .last_local_warn
                        .is_some_and(|t| t.elapsed() < SEND_WARN_GAP);
                    if !quiet {
                        self.last_local_warn = Some(Instant::now());
                        self.logger
                            .log(Level::Debug, "net", &format!("local state refused: {e}"));
                    }
                }
            }
            for msg in outgoing {
                if let Err(e) = session.send(now, &msg) {
                    self.logger.log(
                        Level::Debug,
                        "net",
                        &format!("message {} not sent: {e}", msg.code()),
                    );
                }
            }
        }
    }

    fn run_timers(&mut self, now: Duration) {
        if let Some(s) = self.session.as_mut() {
            if s.next_timeout().is_some_and(|t| t <= now) {
                s.handle_timeout(now);
            }
        }
        if let Some(r) = self.host_reg.as_mut() {
            if r.poll_timeout().is_some_and(|t| t <= now) {
                r.handle_timeout(now);
            }
        }
        if let Some(g) = self.guest_join.as_mut() {
            if g.poll_timeout().is_some_and(|t| t <= now) {
                g.handle_timeout(now);
            }
        }
        let due: Vec<Path> = {
            let (ready, wait): (Vec<_>, Vec<_>) =
                self.held.drain(..).partition(|(at, _)| *at <= now);
            self.held = wait;
            ready.into_iter().map(|(_, p)| p).collect()
        };
        for p in due {
            self.offer_path(now, p, false);
        }
        let mut out: Vec<(std::net::SocketAddr, [u8; PUNCH_LEN])> = Vec::new();
        for p in &mut self.punches {
            p.poll(now, &mut out);
        }
        self.punches.retain(|p| !p.is_done());
        for (dest, data) in out {
            self.send_raw(dest, &data);
        }
    }

    /// Fails a join that has no way left to reach the host.
    fn check_connect(&mut self, now: Duration) {
        if self.is_host || self.session.is_some() || self.fatal.is_some() || self.leaving {
            return;
        }
        let hub_possible = self.hub_name.is_some() && !self.hub_failed;
        let direct_possible = self.direct_name.is_some() && !self.direct_failed;
        if !hub_possible && !direct_possible {
            self.fail(abi::ERR_HUB_UNREACHABLE);
        } else if now >= self.connect_deadline {
            self.fail(self.hub_error.unwrap_or(abi::ERR_HUB_UNREACHABLE));
        }
    }

    fn fail(&mut self, code: i32) {
        if self.fatal.is_some() {
            return;
        }
        self.fatal = Some(code);
        self.log(
            Level::Info,
            &format!("could not join: {}", error_text(code)),
        );
        if let Some(g) = self.guest_join.as_mut() {
            g.close();
        }
        let mut m = self.shared.lock();
        m.error = code;
        m.push_event(state_event(abi::STATE_OFFLINE, code));
    }

    // ---- sending and receiving ----------------------------------------------------

    fn send_raw(&mut self, dest: std::net::SocketAddr, data: &[u8]) {
        if let Err(e) = self.sockets.send(dest, data) {
            let quiet = self
                .last_send_warn
                .is_some_and(|t| t.elapsed() < SEND_WARN_GAP);
            if !quiet {
                self.last_send_warn = Some(Instant::now());
                self.log(Level::Debug, &format!("send to {dest} failed: {e}"));
            }
        }
    }

    fn send_transmit(&mut self, t: Transmit) {
        match t.path {
            Path::Direct(a) => self.send_raw(a, &t.data),
            Path::Relay(link) => {
                let Some(hub) = self.hub_addr else {
                    return;
                };
                let mut buf = Vec::with_capacity(t.data.len() + cc_wire::RELAY_OVERHEAD);
                if proto::encode_relay(self.room_id, link, &t.data, &mut buf).is_ok() {
                    self.send_raw(hub, &buf);
                }
            }
        }
    }

    fn handle_input(&mut self, input: Input) {
        match input {
            Input::Datagram { src, at, data } => self.on_datagram(src, at, &data),
            Input::Resolved { what, result } => self.on_resolved(what, result),
            Input::Kick => {}
        }
    }

    fn on_datagram(&mut self, src: std::net::SocketAddr, at: Instant, data: &[u8]) {
        if data.len() > MAX_DATAGRAM {
            return;
        }
        let Some(&kind) = data.first() else {
            return;
        };
        let t = at.saturating_duration_since(self.shared.origin);
        if Some(src) == self.hub_addr {
            match kind {
                proto::KIND_HUB_RSP => {
                    let now = self.now();
                    if let Some(r) = self.host_reg.as_mut() {
                        r.handle_input(now, data);
                    }
                    if let Some(g) = self.guest_join.as_mut() {
                        g.handle_input(now, data);
                    }
                }
                proto::KIND_RELAY => {
                    let Ok(rel) = proto::parse_relay(data) else {
                        return;
                    };
                    if rel.room_id != self.room_id || rel.link == 0 {
                        return;
                    }
                    if !self.is_host && !self.paths.contains(&Path::Relay(rel.link)) {
                        return;
                    }
                    if let Some(s) = self.session.as_mut() {
                        s.handle_datagram(t, Path::Relay(rel.link), rel.inner);
                    }
                }
                _ => {}
            }
            return;
        }
        match kind {
            0x10..=0x12 => {
                if let Some(s) = self.session.as_mut() {
                    s.handle_datagram(t, Path::Direct(src), data);
                }
            }
            proto::KIND_PUNCH => {
                self.log(Level::Debug, &format!("punch from {src}"));
            }
            _ => {}
        }
    }

    /// Moves what the machines produced to where it goes, until nothing more comes out.
    fn pump(&mut self, now: Duration) {
        for _ in 0..8 {
            let mut progress = false;
            while let Some(t) = self.session.as_mut().and_then(|s| s.poll_transmit(now)) {
                self.send_transmit(t);
                progress = true;
            }
            while let Some(ev) = self.session.as_mut().and_then(Session::poll_event) {
                self.on_session_event(ev);
                progress = true;
            }
            if self.pump_hub(now) {
                progress = true;
            }
            if !progress {
                break;
            }
        }
        let finished = self.session.as_ref().is_some_and(Session::is_finished);
        if finished {
            if let Some(g) = self.guest_join.as_mut() {
                g.close();
            }
            if let Some(r) = self.host_reg.as_mut() {
                r.close();
            }
            self.pump_hub(now);
        }
    }

    fn pump_hub(&mut self, now: Duration) -> bool {
        let mut progress = false;
        let mut datagrams = Vec::new();
        if let Some(r) = self.host_reg.as_mut() {
            while let Some(d) = r.poll_transmit() {
                datagrams.push(d);
            }
        }
        if let Some(g) = self.guest_join.as_mut() {
            while let Some(d) = g.poll_transmit() {
                datagrams.push(d);
            }
        }
        if let Some(hub) = self.hub_addr {
            for d in datagrams {
                self.send_raw(hub, &d);
                progress = true;
            }
        }
        let mut host_events = Vec::new();
        if let Some(r) = self.host_reg.as_mut() {
            while let Some(e) = r.poll_event() {
                host_events.push(e);
            }
        }
        for e in host_events {
            self.on_host_event(now, e);
            progress = true;
        }
        let mut guest_events = Vec::new();
        if let Some(g) = self.guest_join.as_mut() {
            while let Some(e) = g.poll_event() {
                guest_events.push(e);
            }
        }
        for e in guest_events {
            self.on_guest_event(now, e);
            progress = true;
        }
        progress
    }

    // ---- hub events ---------------------------------------------------------------

    fn on_host_event(&mut self, now: Duration, ev: HostEvent) {
        match ev {
            HostEvent::Registered { observed, .. } => {
                self.log(Level::Info, "registered with the hub");
                self.log(Level::Debug, &format!("public address {observed}"));
            }
            HostEvent::Guest {
                link,
                observed,
                candidates,
            } => {
                self.log(Level::Debug, &format!("guest link {link} at {observed}"));
                if self.options.use_direct {
                    self.start_punch(now, observed, &candidates);
                }
            }
            HostEvent::HealthChanged(ok) => {
                self.log(
                    Level::Info,
                    if ok {
                        "the hub answers"
                    } else {
                        "the hub stopped answering"
                    },
                );
            }
            HostEvent::Error(code) => {
                self.log(Level::Warn, &format!("the hub refused the room: {code}"));
            }
        }
    }

    fn on_guest_event(&mut self, now: Duration, ev: GuestEvent) {
        match ev {
            GuestEvent::Joined {
                link,
                host_observed,
                host_candidates,
            } => {
                self.log(
                    Level::Debug,
                    &format!("hub link {link}, host at {host_observed}"),
                );
                self.offer_path(now, Path::Relay(link), false);
                if self.options.use_direct {
                    for a in punch_targets(host_observed, &host_candidates) {
                        if usable_target(&a) && self.sockets.supports(&a) {
                            self.offer_path(now, Path::Direct(a), true);
                        }
                    }
                    self.start_punch(now, host_observed, &host_candidates);
                }
            }
            GuestEvent::HealthChanged(ok) => {
                self.log(
                    Level::Info,
                    if ok {
                        "the hub answers"
                    } else {
                        "the hub stopped answering"
                    },
                );
            }
            GuestEvent::Error(code) => {
                self.log(Level::Info, &format!("the hub refused the join: {code}"));
                let mapped = match code {
                    ErrorCode::ROOM_NOT_FOUND => abi::ERR_ROOM_NOT_FOUND,
                    ErrorCode::ROOM_FULL => abi::ERR_FULL,
                    ErrorCode::VERSION_NOT_SUPPORTED => abi::ERR_WIRE_VERSION,
                    _ => abi::ERR_HUB_UNREACHABLE,
                };
                if self.session.is_some() {
                    return;
                }
                self.hub_error = Some(mapped);
                let direct_possible = self.direct_name.is_some() && !self.direct_failed;
                let settled = match code {
                    ErrorCode::ROOM_NOT_FOUND => {
                        let since = *self.room_missing_since.get_or_insert(now);
                        now.saturating_sub(since) >= ROOM_GRACE
                    }
                    _ => mapped != abi::ERR_HUB_UNREACHABLE,
                };
                if settled && !direct_possible {
                    self.fail(mapped);
                }
            }
        }
    }

    fn start_punch(
        &mut self,
        now: Duration,
        observed: std::net::SocketAddr,
        candidates: &[std::net::SocketAddr],
    ) {
        let targets: Vec<_> = punch_targets(observed, candidates)
            .into_iter()
            .filter(|a| usable_target(a) && self.sockets.supports(a))
            .collect();
        if targets.is_empty() {
            return;
        }
        if self.punches.len() >= MAX_PUNCHES {
            self.punches.remove(0);
        }
        self.punches
            .push(PunchSchedule::new(self.room_id, targets, now));
    }

    // ---- paths and the session ----------------------------------------------------

    /// Hands a way to reach the host to the session, or holds it back when direct paths
    /// are delayed. Guests only.
    fn offer_path(&mut self, now: Duration, path: Path, delayable: bool) {
        if self.is_host || self.paths.contains(&path) {
            return;
        }
        if delayable && path.is_direct() && !self.options.direct_delay.is_zero() {
            if self.held.len() < MAX_PATHS && !self.held.iter().any(|(_, p)| *p == path) {
                self.held.push((now + self.options.direct_delay, path));
            }
            return;
        }
        if self.paths.len() >= MAX_PATHS {
            return;
        }
        self.paths.push(path);
        match self.session.as_mut() {
            Some(s) => {
                let _ = s.add_path(now, path);
            }
            None => self.ensure_session(now),
        }
    }

    fn ensure_session(&mut self, now: Duration) {
        if self.session.is_some() || self.paths.is_empty() {
            return;
        }
        let Some(cfg) = self.guest_cfg.clone() else {
            return;
        };
        match Session::join(cfg, now, &self.paths) {
            Ok(s) => {
                self.shared.lock().playback = Some(s.playback());
                self.session = Some(s);
                self.log(Level::Info, "joining");
            }
            Err(e) => self.fail(e.code()),
        }
    }

    fn on_session_event(&mut self, ev: Event) {
        match &ev {
            Event::State { state, error } => {
                if *state == SessionState::Joined {
                    self.log(Level::Info, "joined the session");
                }
                if let Some(e) = error {
                    self.log(
                        Level::Info,
                        &format!("session ended: {}", error_text(e.code())),
                    );
                    self.shared.lock().error = e.code();
                }
            }
            Event::PeerJoined { id, name, .. } => {
                self.log(Level::Info, &format!("player {id} joined: {name}"));
            }
            Event::PeerLeft { id, name, .. } => {
                self.log(Level::Info, &format!("player {id} left: {name}"));
            }
            Event::Path { peer, kind } => {
                self.log(
                    Level::Info,
                    &format!("path to player {peer}: {}", kind_name(kind.code())),
                );
            }
            _ => {}
        }
        self.shared.lock().push_event(ev.slots());
    }

    // ---- timing and publishing ----------------------------------------------------

    fn next_wait(&self) -> Duration {
        let now = self.now();
        let mut deadline = now + MAX_IDLE;
        let mut consider = |t: Option<Duration>| {
            if let Some(t) = t {
                deadline = deadline.min(t);
            }
        };
        consider(self.session.as_ref().and_then(Session::next_timeout));
        consider(
            self.host_reg
                .as_ref()
                .and_then(HostRegistration::poll_timeout),
        );
        consider(self.guest_join.as_ref().and_then(GuestJoin::poll_timeout));
        for p in &self.punches {
            consider(p.next_deadline());
        }
        for (at, _) in &self.held {
            consider(Some(*at));
        }
        if !self.is_host && self.session.is_none() {
            consider(Some(self.connect_deadline));
        }
        deadline.saturating_sub(now).max(MIN_WAIT)
    }

    fn publish(&mut self) {
        let hub_ok = self
            .host_reg
            .as_ref()
            .map(HostRegistration::is_healthy)
            .or_else(|| self.guest_join.as_ref().map(GuestJoin::is_healthy))
            .unwrap_or(false);
        let mut m = self.shared.lock();
        m.hub_ok = hub_ok;
        match self.session.as_ref() {
            Some(s) => {
                m.state = if self.fatal.is_some() || self.leaving {
                    SessionState::Offline
                } else {
                    s.state()
                };
                m.local_id = s.local_id();
                m.stats = s.stats();
                m.footprint = s.footprint();
            }
            None => {
                m.state = if self.fatal.is_some() || self.leaving {
                    SessionState::Offline
                } else {
                    SessionState::Connecting
                };
                m.local_id = 0;
            }
        }
    }
}

fn state_event(state: i32, error: i32) -> EventSlots {
    EventSlots {
        code: abi::EV_STATE,
        u32s: [state as u32, error as u32, 0, 0],
        ..EventSlots::default()
    }
}

fn kind_name(code: u32) -> &'static str {
    if code == 1 {
        "direct"
    } else {
        "relayed"
    }
}
