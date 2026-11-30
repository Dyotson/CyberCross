//! One established connection: packet protection, acknowledgements, reliable channels,
//! loss recovery, keepalive and path handling.

use std::collections::VecDeque;
use std::time::Duration;

use crate::crypto::{Keys, PacketCipher};
use crate::paths::PathSet;
use crate::reliable::{Received, RecvChannel, SendChannel};
use crate::replay::ReplayWindow;
use crate::rtt::Rtt;
use crate::wire::{self, Frame};
use crate::{
    CloseReason, Config, ConnId, Error, Event, Path, Stats, Time, Transmit, CHANNELS, MAX_MESSAGE,
    MAX_QUEUED_BYTES, MAX_QUEUED_MESSAGES,
};

/// Packets are never sent with counters at or beyond this, far below where the 64-bit
/// nonce space or the 32-bit ack field could be a problem.
const COUNTER_LIMIT: u64 = 1 << 40;
/// Sent packets remembered for loss detection.
const MAX_TRACKED_PACKETS: usize = 4096;
/// Outstanding probes remembered.
const MAX_PINGS: usize = 32;
/// Pong replies waiting to go out.
const MAX_PONGS: usize = 16;
/// How long an unanswered probe is remembered.
const PING_LIFETIME: Duration = Duration::from_secs(10);

/// Events waiting for the application, with a bound.
pub(crate) struct EventQueue {
    queue: VecDeque<Event>,
    cap: usize,
}

impl EventQueue {
    pub(crate) fn new(cap: usize) -> Self {
        EventQueue {
            queue: VecDeque::new(),
            cap,
        }
    }

    /// Queues a control event, which is never dropped.
    pub(crate) fn push(&mut self, event: Event) {
        self.queue.push_back(event);
    }

    /// Whether application messages should be shed.
    pub(crate) fn full(&self) -> bool {
        self.queue.len() >= self.cap
    }

    pub(crate) fn pop(&mut self) -> Option<Event> {
        self.queue.pop_front()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }
}

/// Which side of the handshake this connection is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Role {
    Guest,
    Host,
}

struct SentPacket {
    counter: u64,
    sent_at: Time,
    reliable: Vec<(u8, u16)>,
    path: Path,
    /// Sent on the path that was active at the time, so its round trip describes the
    /// connection.
    on_active: bool,
}

struct PingRecord {
    id: u32,
    path: Path,
    sent_at: Time,
    on_active: bool,
}

/// Everything needed to create a connection after a finished handshake.
pub(crate) struct NewConn<'a> {
    pub(crate) id: u32,
    pub(crate) remote_id: u32,
    pub(crate) role: Role,
    pub(crate) keys: Keys,
    pub(crate) now: Time,
    pub(crate) paths: &'a [Path],
    /// Path on which the handshake itself was authenticated, if it counts as heard from.
    pub(crate) heard_on: Option<Path>,
    pub(crate) rtt_sample: Option<Duration>,
}

pub(crate) struct Connection {
    id: u32,
    remote_id: u32,
    role: Role,
    send: PacketCipher,
    recv: PacketCipher,
    next_counter: u64,
    replay: ReplayWindow,
    paths: PathSet,
    created: Time,
    last_rx: Time,
    /// Last packet sent on the active path; probes elsewhere do not count as keepalive.
    last_active_tx: Option<Time>,
    /// A newly active path is owed a `PING` of its own, even if a `PONG` already went
    /// out on it, so its round trip is measured at once.
    probe_active: bool,
    confirmed: bool,
    ack_due: Option<Time>,
    unreliable: VecDeque<Vec<u8>>,
    tx: Vec<SendChannel>,
    rx: Vec<RecvChannel>,
    next_channel: usize,
    sent: VecDeque<SentPacket>,
    largest_acked: Option<u64>,
    rtt: Rtt,
    pongs: VecDeque<(Path, u32)>,
    pings: VecDeque<PingRecord>,
    next_ping: u32,
    extra: VecDeque<Transmit>,
    loss: f32,
    scratch: Vec<u8>,
    /// Set when the connection must end; the endpoint reaps it.
    pub(crate) closing: Option<(CloseReason, bool)>,
    bytes_in: u64,
    bytes_out: u64,
    packets_in: u64,
    packets_out: u64,
    dropped_replay: u64,
    dropped_auth: u64,
    dropped_messages: u64,
}

impl Connection {
    pub(crate) fn new(p: NewConn<'_>, cfg: &Config) -> Self {
        let mut paths = PathSet::new();
        for path in p.paths {
            paths.add(*path, p.now);
        }
        if let Some(path) = p.heard_on {
            paths.received(path, p.now);
        }
        let mut rtt = Rtt::new();
        if let Some(sample) = p.rtt_sample {
            rtt.sample(sample);
            if let Some(path) = p.heard_on {
                paths.rtt_sample(path, sample);
            }
        }
        let mut conn = Connection {
            id: p.id,
            remote_id: p.remote_id,
            role: p.role,
            send: PacketCipher::new(&p.keys.send),
            recv: PacketCipher::new(&p.keys.recv),
            next_counter: 0,
            replay: ReplayWindow::new(),
            paths,
            created: p.now,
            last_rx: p.now,
            last_active_tx: None,
            probe_active: false,
            confirmed: p.role == Role::Guest,
            ack_due: None,
            unreliable: VecDeque::new(),
            tx: (0..CHANNELS).map(|_| SendChannel::new()).collect(),
            rx: (0..CHANNELS).map(|_| RecvChannel::new()).collect(),
            next_channel: 0,
            sent: VecDeque::new(),
            largest_acked: None,
            rtt,
            pongs: VecDeque::new(),
            pings: VecDeque::new(),
            next_ping: 1,
            extra: VecDeque::new(),
            loss: 0.0,
            scratch: Vec::new(),
            closing: None,
            bytes_in: 0,
            bytes_out: 0,
            packets_in: 0,
            packets_out: 0,
            dropped_replay: 0,
            dropped_auth: 0,
            dropped_messages: 0,
        };
        // Takes the heard-from path into use right away.
        conn.paths.reselect(p.now, cfg);
        conn
    }

    pub(crate) fn role(&self) -> Role {
        self.role
    }

    pub(crate) fn conn_id(&self) -> ConnId {
        ConnId(self.id)
    }

    pub(crate) fn add_path(&mut self, path: Path, now: Time) {
        self.paths.add(path, now);
    }

    pub(crate) fn stats(&self) -> Stats {
        Stats {
            rtt: self.rtt.smoothed(),
            path: self.paths.active(),
            bytes_in: self.bytes_in,
            bytes_out: self.bytes_out,
            loss: self.loss,
            packets_in: self.packets_in,
            packets_out: self.packets_out,
            dropped_replay: self.dropped_replay,
            dropped_auth: self.dropped_auth,
            dropped_messages: self.dropped_messages,
        }
    }

    // ---- application input -------------------------------------------------------

    pub(crate) fn send_unreliable(&mut self, data: &[u8], cfg: &Config) -> Result<(), Error> {
        if data.len() > MAX_MESSAGE {
            return Err(Error::MessageTooLarge);
        }
        if self.unreliable.len() >= cfg.max_unreliable_queue.max(1) {
            // Newest wins: a stale state update is worth less than a fresh one.
            self.unreliable.pop_front();
            self.dropped_messages += 1;
        }
        self.unreliable.push_back(data.to_vec());
        Ok(())
    }

    pub(crate) fn send_reliable(&mut self, channel: u8, data: &[u8]) -> Result<(), Error> {
        let ch = usize::from(channel);
        if ch >= CHANNELS {
            return Err(Error::InvalidChannel);
        }
        if data.len() > MAX_MESSAGE {
            return Err(Error::MessageTooLarge);
        }
        let msgs: usize = self.tx.iter().map(SendChannel::len).sum();
        let bytes: usize = self.tx.iter().map(SendChannel::bytes).sum();
        if msgs >= MAX_QUEUED_MESSAGES || bytes + data.len() > MAX_QUEUED_BYTES {
            self.closing = Some((CloseReason::Overflow, false));
            return Err(Error::Overflow);
        }
        match self.tx.get_mut(ch) {
            Some(channel) => channel.push(data.to_vec()),
            None => return Err(Error::InvalidChannel),
        }
        Ok(())
    }

    // ---- receiving ---------------------------------------------------------------

    /// Handles a `DATA` datagram already matched to this connection by its id.
    pub(crate) fn handle_data(
        &mut self,
        now: Time,
        path: Path,
        dgram: &[u8],
        cfg: &Config,
        events: &mut EventQueue,
    ) {
        if self.closing.is_some() || dgram.len() < wire::DATA_MIN {
            return;
        }
        let (Some(header), Some(sealed), Some(counter)) = (
            dgram.get(..wire::DATA_HEADER),
            dgram.get(wire::DATA_HEADER..),
            wire::read_u64(dgram, 5),
        ) else {
            return;
        };
        if !self.replay.check(counter) {
            self.dropped_replay += 1;
            return;
        }
        let mut plain = std::mem::take(&mut self.scratch);
        if self.recv.open(counter, header, sealed, &mut plain).is_err() {
            self.dropped_auth += 1;
            self.scratch = plain;
            return;
        }
        self.replay.insert(counter);
        self.last_rx = now;
        self.bytes_in += dgram.len() as u64;
        self.packets_in += 1;
        self.paths.received(path, now);
        self.process_plaintext(now, path, &plain, cfg, events);
        self.scratch = plain;
        self.update_paths(now, cfg, events);
    }

    fn process_plaintext(
        &mut self,
        now: Time,
        path: Path,
        plain: &[u8],
        cfg: &Config,
        events: &mut EventQueue,
    ) {
        let (Some(&flags), Some(ack_base), Some(ack_bits), Some(body)) = (
            plain.first(),
            wire::read_u32(plain, 1),
            wire::read_u32(plain, 5),
            plain.get(wire::ACK_FIELDS..),
        ) else {
            self.closing = Some((CloseReason::ProtocolError, false));
            return;
        };
        let mut frames = Vec::new();
        if wire::parse_frames(body, &mut frames).is_err() {
            self.closing = Some((CloseReason::ProtocolError, false));
            return;
        }
        if !self.confirmed {
            self.confirmed = true;
            events.push(Event::Connected {
                conn: self.conn_id(),
                payload: Vec::new(),
            });
        }
        if flags & wire::FLAG_ACK != 0 {
            self.on_ack(now, path, ack_base, ack_bits, cfg);
        }
        let mut eliciting = false;
        let conn = self.conn_id();
        for frame in frames {
            match frame {
                Frame::Unreliable(data) => {
                    if events.full() {
                        self.dropped_messages += 1;
                    } else {
                        events.push(Event::Message {
                            conn,
                            reliable: false,
                            channel: 0,
                            data: data.to_vec(),
                        });
                    }
                }
                Frame::Reliable { channel, seq, data } => {
                    eliciting = true;
                    let Some(rx) = self.rx.get_mut(usize::from(channel)) else {
                        self.closing = Some((CloseReason::ProtocolError, false));
                        return;
                    };
                    let mut deliver = |data: Vec<u8>| {
                        events.push(Event::Message {
                            conn,
                            reliable: true,
                            channel,
                            data,
                        });
                    };
                    if rx.receive(seq, data, &mut deliver) == Received::OutOfWindow {
                        self.closing = Some((CloseReason::ProtocolError, false));
                        return;
                    }
                    if events.full() {
                        // The application is not draining events; the sender already
                        // considers this message delivered, so it cannot be shed.
                        self.closing = Some((CloseReason::Overflow, false));
                        return;
                    }
                }
                Frame::Ping(id) => {
                    eliciting = true;
                    if self.pongs.len() < MAX_PONGS {
                        self.pongs.push_back((path, id));
                    }
                }
                Frame::Pong(id) => self.on_pong(now, path, id),
                Frame::Close(reason) => {
                    self.closing = Some((CloseReason::from_wire(reason), true));
                    return;
                }
            }
        }
        if eliciting && self.ack_due.is_none() {
            self.ack_due = Some(now.saturating_add(cfg.ack_delay));
        }
    }

    fn on_pong(&mut self, now: Time, path: Path, id: u32) {
        let Some(pos) = self.pings.iter().position(|p| p.id == id) else {
            return;
        };
        let Some(rec) = self.pings.remove(pos) else {
            return;
        };
        if rec.path != path {
            return;
        }
        let sample = now.saturating_sub(rec.sent_at);
        self.paths.rtt_sample(path, sample);
        if rec.on_active {
            self.rtt.sample(sample);
        }
    }

    fn on_ack(&mut self, now: Time, path: Path, base32: u32, bits: u32, cfg: &Config) {
        let Some(highest_sent) = self.next_counter.checked_sub(1) else {
            return;
        };
        let mut hi = (highest_sent & !0xFFFF_FFFF) | u64::from(base32);
        if hi > highest_sent {
            match hi.checked_sub(1 << 32) {
                Some(lower) => hi = lower,
                None => return,
            }
        }
        if hi > highest_sent {
            return;
        }
        self.largest_acked = Some(self.largest_acked.map_or(hi, |l| l.max(hi)));

        let is_acked = |c: u64| -> bool {
            if c == hi {
                return true;
            }
            match hi.checked_sub(c).and_then(|d| d.checked_sub(1)) {
                Some(i) if i < 32 => (bits >> i) & 1 == 1,
                _ => false,
            }
        };
        let start = self
            .sent
            .partition_point(|p| p.counter.saturating_add(33) < hi);
        let mut idx = start;
        let mut newest: Option<(u64, Time, bool, Path)> = None;
        while let Some(p) = self.sent.get(idx) {
            if p.counter > hi {
                break;
            }
            if !is_acked(p.counter) {
                idx += 1;
                continue;
            }
            let Some(p) = self.sent.remove(idx) else {
                break;
            };
            if newest.is_none_or(|(c, ..)| p.counter > c) {
                newest = Some((p.counter, p.sent_at, p.on_active, p.path));
            }
            self.loss *= 15.0 / 16.0;
            for (ch, seq) in p.reliable {
                if let Some(channel) = self.tx.get_mut(usize::from(ch)) {
                    channel.acked(seq);
                }
            }
        }
        if let Some((_, sent_at, on_active, sent_on)) = newest {
            let sample = now.saturating_sub(sent_at);
            // Only an answer on the path the packet went out on says anything about it.
            if sent_on == path {
                self.paths.rtt_sample(path, sample);
            }
            if on_active {
                self.rtt.sample(sample);
            }
        }
        self.detect_loss(now, cfg);
    }

    /// Declares packets lost by the three-packets-later rule or by timeout, and puts
    /// their reliable messages back in the queue.
    fn detect_loss(&mut self, now: Time, cfg: &Config) {
        let rto = self.rtt.rto(cfg);
        let mut timed_out = false;
        while let Some(front) = self.sent.front() {
            let by_order = self
                .largest_acked
                .is_some_and(|l| front.counter.saturating_add(3) <= l);
            let by_time = now.saturating_sub(front.sent_at) >= rto;
            if !by_order && !by_time {
                break;
            }
            let Some(p) = self.sent.pop_front() else {
                break;
            };
            timed_out |= !by_order;
            self.loss = self.loss * (15.0 / 16.0) + 1.0 / 16.0;
            for (ch, seq) in p.reliable {
                if let Some(channel) = self.tx.get_mut(usize::from(ch)) {
                    channel.lost(seq);
                }
            }
        }
        if timed_out {
            self.rtt.back_off();
        }
    }

    // ---- timers ------------------------------------------------------------------

    fn idle_deadline(&self, cfg: &Config) -> Time {
        if self.confirmed {
            self.last_rx.saturating_add(cfg.idle_timeout)
        } else {
            self.created.saturating_add(cfg.handshake_timeout)
        }
    }

    pub(crate) fn on_timeout(&mut self, now: Time, cfg: &Config, events: &mut EventQueue) {
        if self.closing.is_some() {
            return;
        }
        if now >= self.idle_deadline(cfg) {
            self.closing = Some((CloseReason::Timeout, false));
            return;
        }
        self.detect_loss(now, cfg);
        while self
            .pings
            .front()
            .is_some_and(|p| now.saturating_sub(p.sent_at) > PING_LIFETIME)
        {
            self.pings.pop_front();
        }
        self.update_paths(now, cfg, events);
    }

    fn update_paths(&mut self, now: Time, cfg: &Config, events: &mut EventQueue) {
        if let Some(change) = self.paths.reselect(now, cfg) {
            // A new active path starts with a probe so its round trip is measured at once.
            self.last_active_tx = None;
            self.probe_active = change.is_some();
            if let Some(path) = change {
                events.push(Event::PathChanged {
                    conn: self.conn_id(),
                    path,
                });
            }
        }
    }

    /// Earliest time `on_timeout` or `next_transmit` has something to do.
    pub(crate) fn next_timeout(&self, now: Time, cfg: &Config) -> Time {
        let mut best = self.idle_deadline(cfg);
        let mut take = |t: Time| best = best.min(t);
        if let Some(t) = self.ack_due {
            take(t);
        }
        if self.paths.active().is_some() {
            if self.probe_active {
                take(now);
            }
            take(
                self.last_active_tx
                    .map_or(now, |t| t.saturating_add(cfg.keepalive_interval)),
            );
        }
        if let Some(front) = self.sent.front() {
            take(front.sent_at.saturating_add(self.rtt.rto(cfg)));
        }
        if let Some(t) = self.paths.next_timeout(now, cfg) {
            take(t);
        }
        // With no known path nothing can be sent, so queued data must not keep the
        // driver spinning; the first authenticated packet gives the connection a path.
        if !self.paths.is_empty() {
            if !self.pongs.is_empty() || !self.extra.is_empty() || !self.unreliable.is_empty() {
                take(now);
            }
            if self.tx.iter().any(SendChannel::has_ready_hint) {
                take(now);
            }
        }
        best
    }

    // ---- sending -----------------------------------------------------------------

    fn has_data(&mut self) -> bool {
        !self.unreliable.is_empty() || self.tx.iter_mut().any(SendChannel::has_ready)
    }

    fn new_ping(&mut self, path: Path, now: Time) -> u32 {
        let id = self.next_ping;
        self.next_ping = self.next_ping.wrapping_add(1).max(1);
        if self.pings.len() >= MAX_PINGS {
            self.pings.pop_front();
        }
        let on_active = self.paths.active() == Some(path);
        self.pings.push_back(PingRecord {
            id,
            path,
            sent_at: now,
            on_active,
        });
        id
    }

    /// Seals `body` into one datagram for `path`.
    fn build_packet(
        &mut self,
        now: Time,
        path: Path,
        body: &[u8],
        reliable: Vec<(u8, u16)>,
    ) -> Option<Transmit> {
        if self.next_counter >= COUNTER_LIMIT {
            self.closing = Some((CloseReason::Overflow, false));
            return None;
        }
        let counter = self.next_counter;
        self.next_counter += 1;
        let header = wire::data_header(self.remote_id, counter);
        let mut plain = Vec::with_capacity(wire::ACK_FIELDS + body.len() + wire::TAG_LEN);
        match self.replay.ack_fields() {
            Some((base, bits)) => {
                plain.push(wire::FLAG_ACK);
                plain.extend_from_slice(&base.to_le_bytes());
                plain.extend_from_slice(&bits.to_le_bytes());
            }
            None => plain.extend_from_slice(&[0u8; wire::ACK_FIELDS]),
        }
        plain.extend_from_slice(body);
        self.send.seal(counter, &header, &mut plain).ok()?;
        let mut data = Vec::with_capacity(wire::DATA_HEADER + plain.len());
        data.extend_from_slice(&header);
        data.extend_from_slice(&plain);
        if data.len() > path.max_datagram() {
            // Cannot happen with the budgets used by the callers; refuse rather than
            // exceed the path's limit.
            return None;
        }
        let on_active = self.paths.active() == Some(path);
        // A probe or pong elsewhere must not swallow the acknowledgement owed on the
        // path that carries the traffic.
        if on_active || self.paths.active().is_none() {
            self.ack_due = None;
        }
        if on_active {
            self.last_active_tx = Some(now);
        }
        self.bytes_out += data.len() as u64;
        self.packets_out += 1;
        if !reliable.is_empty() {
            if self.sent.len() >= MAX_TRACKED_PACKETS {
                if let Some(old) = self.sent.pop_front() {
                    for (ch, seq) in old.reliable {
                        if let Some(channel) = self.tx.get_mut(usize::from(ch)) {
                            channel.lost(seq);
                        }
                    }
                }
            }
            self.sent.push_back(SentPacket {
                counter,
                sent_at: now,
                path,
                reliable,
                on_active,
            });
        }
        Some(Transmit { path, data })
    }

    /// Moves queued frames into a packet body that fits `budget` bytes.
    fn fill_body(&mut self, mut budget: usize) -> (Vec<u8>, Vec<(u8, u16)>) {
        let mut body = Vec::new();
        let mut list = Vec::new();
        let start = self.next_channel;
        self.next_channel = (start + 1) % CHANNELS;
        for k in 0..CHANNELS {
            let ch = (start + k) % CHANNELS;
            let Some(channel) = self.tx.get_mut(ch) else {
                continue;
            };
            while let Some((_, len)) = channel.peek_ready() {
                let need = wire::RELIABLE_OVERHEAD + len;
                if need > budget {
                    break;
                }
                let Some((seq, data)) = channel.take_ready() else {
                    break;
                };
                wire::put_reliable(&mut body, ch as u8, seq, data);
                list.push((ch as u8, seq));
                budget -= need;
            }
        }
        while let Some(front) = self.unreliable.front() {
            let need = wire::UNRELIABLE_OVERHEAD + front.len();
            if need > budget {
                break;
            }
            if let Some(msg) = self.unreliable.pop_front() {
                wire::put_unreliable(&mut body, &msg);
                budget -= need;
            }
        }
        (body, list)
    }

    /// The next datagram this connection wants to send now, if any.
    pub(crate) fn next_transmit(&mut self, now: Time, cfg: &Config) -> Option<Transmit> {
        if let Some(t) = self.extra.pop_front() {
            return Some(t);
        }
        if self.closing.is_some() {
            return None;
        }
        if let Some((path, id)) = self.pongs.pop_front() {
            let mut body = Vec::new();
            wire::put_pong(&mut body, id);
            return self.build_packet(now, path, &body, Vec::new());
        }
        if let Some(path) = self.paths.probe_due(now, cfg) {
            self.paths.probed(path, now);
            let id = self.new_ping(path, now);
            let mut body = Vec::new();
            wire::put_ping(&mut body, id);
            return self.build_packet(now, path, &body, Vec::new());
        }

        if self.probe_active {
            self.probe_active = false;
            if let Some(path) = self.paths.active() {
                let id = self.new_ping(path, now);
                let mut body = Vec::new();
                wire::put_ping(&mut body, id);
                return self.build_packet(now, path, &body, Vec::new());
            }
        }

        let targets = self.paths.send_targets();
        let smallest = targets.iter().map(Path::max_datagram).min()?;
        let ack_due = self.ack_due.is_some_and(|t| t <= now);
        let keepalive = self.paths.active().is_some()
            && self
                .last_active_tx
                .is_none_or(|t| now.saturating_sub(t) >= cfg.keepalive_interval);
        if !(ack_due || keepalive || self.has_data()) {
            return None;
        }
        let budget = smallest.saturating_sub(wire::DATA_HEADER + wire::ACK_FIELDS + wire::TAG_LEN);
        let (mut body, reliable) = self.fill_body(budget);
        if body.is_empty() {
            match self.paths.active() {
                Some(path) if keepalive => {
                    let id = self.new_ping(path, now);
                    wire::put_ping(&mut body, id);
                }
                _ if ack_due => {}
                _ => return None,
            }
        }

        let mut first = None;
        for (i, path) in targets.iter().enumerate() {
            if i > 0 {
                for (ch, seq) in &reliable {
                    if let Some(channel) = self.tx.get_mut(usize::from(*ch)) {
                        channel.add_copy(*seq);
                    }
                }
            }
            let Some(t) = self.build_packet(now, *path, &body, reliable.clone()) else {
                continue;
            };
            if first.is_none() {
                first = Some(t);
            } else {
                self.extra.push_back(t);
            }
        }
        first
    }

    /// Final `CLOSE` datagrams for the paths that may still reach the peer. Each is sent
    /// twice, since nothing acknowledges it.
    pub(crate) fn close_packets(
        &mut self,
        reason: CloseReason,
        now: Time,
        cfg: &Config,
    ) -> Vec<Transmit> {
        let mut body = Vec::new();
        wire::put_close(&mut body, reason.to_wire());
        let mut out = Vec::new();
        for path in self.paths.close_targets(now, cfg) {
            for _ in 0..2 {
                if let Some(t) = self.build_packet(now, path, &body, Vec::new()) {
                    out.push(t);
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, SocketAddr};

    const SEND_KEY: [u8; 32] = [1; 32];
    const RECV_KEY: [u8; 32] = [2; 32];

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    fn cfg() -> Config {
        Config::new([0; 32], 0, 1)
    }

    fn direct() -> Path {
        Path::Direct(SocketAddr::from((Ipv4Addr::new(10, 0, 0, 1), 4000)))
    }

    fn conn(role: Role, now: Time) -> Connection {
        Connection::new(
            NewConn {
                id: 77,
                remote_id: 88,
                role,
                keys: Keys {
                    send: zeroize::Zeroizing::new(SEND_KEY),
                    recv: zeroize::Zeroizing::new(RECV_KEY),
                },
                now,
                paths: &[direct()],
                heard_on: (role == Role::Guest).then(direct),
                rtt_sample: None,
            },
            &cfg(),
        )
    }

    /// Seals an arbitrary plaintext as the peer would.
    fn seal(counter: u64, plain: &[u8]) -> Vec<u8> {
        let cipher = PacketCipher::new(&RECV_KEY);
        let header = wire::data_header(77, counter);
        let mut body = plain.to_vec();
        cipher.seal(counter, &header, &mut body).unwrap();
        let mut out = header.to_vec();
        out.extend_from_slice(&body);
        out
    }

    fn random_frames(rng: &mut Rng, out: &mut Vec<u8>) {
        for _ in 0..rng.below(6) {
            match rng.below(9) {
                0 => wire::put_unreliable(out, &vec![7; rng.below(1025) as usize]),
                1..=3 => wire::put_reliable(
                    out,
                    rng.below(5) as u8,
                    (rng.below(8) as u16)
                        .wrapping_sub(2)
                        .wrapping_add(rng.below(2) as u16 * 500),
                    &vec![9; rng.below(1025) as usize],
                ),
                4 => wire::put_ping(out, rng.next() as u32),
                5 => wire::put_pong(out, rng.below(40) as u32),
                6 => {
                    if rng.below(20) == 0 {
                        wire::put_close(out, rng.next() as u8);
                    }
                }
                7 => out.push(rng.next() as u8),
                _ => out.extend((0..rng.below(8)).map(|_| rng.next() as u8)),
            }
        }
    }

    #[test]
    fn authenticated_garbage_never_panics() {
        let cfg = cfg();
        let mut rng = Rng(0xFEED);
        let mut now = Duration::ZERO;
        let mut c = conn(Role::Host, now);
        let mut events = EventQueue::new(64);
        let mut counter = 0u64;
        let mut closes = 0u32;
        for step in 0..20_000u32 {
            now += Duration::from_millis(rng.below(30));
            let mut plain = Vec::new();
            plain.push(rng.below(2) as u8);
            plain.extend_from_slice(&(rng.next() as u32 & 0xFF).to_le_bytes());
            plain.extend_from_slice(&(rng.next() as u32).to_le_bytes());
            match rng.below(4) {
                0 => plain.extend((0..rng.below(300)).map(|_| rng.next() as u8)),
                _ => random_frames(&mut rng, &mut plain),
            }
            if rng.below(50) == 0 {
                plain.truncate(rng.below(plain.len() as u64 + 1) as usize);
            }
            // A random counter is replay-checked, the rest are fresh.
            let used = if rng.below(10) == 0 {
                rng.next() % (counter + 1)
            } else {
                counter
            };
            counter += 1;
            let pkt = seal(used, &plain);
            let path = if rng.below(5) == 0 {
                Path::Relay(rng.below(3) as u16)
            } else {
                direct()
            };
            c.handle_data(now, path, &pkt, &cfg, &mut events);
            if rng.below(4) == 0 {
                let _ = c.send_reliable(rng.below(4) as u8, &[1; 30]);
                let _ = c.send_unreliable(&[2; 30], &cfg);
            }
            if rng.below(3) == 0 {
                c.on_timeout(now, &cfg, &mut events);
            }
            while let Some(t) = c.next_transmit(now, &cfg) {
                assert!(t.data.len() <= t.path.max_datagram());
            }
            let _ = c.next_timeout(now, &cfg);
            while events.pop().is_some() {}
            assert!(c.sent.len() <= MAX_TRACKED_PACKETS);
            if c.closing.is_some() {
                closes += 1;
                c = conn(
                    if step % 2 == 0 {
                        Role::Host
                    } else {
                        Role::Guest
                    },
                    now,
                );
                counter = 0;
            }
        }
        assert!(
            closes > 10,
            "garbage should close connections now and then ({closes})"
        );
    }

    #[test]
    fn counter_space_is_never_exhausted() {
        let cfg = cfg();
        let now = Duration::from_secs(1);
        let mut c = conn(Role::Guest, now);
        c.next_counter = COUNTER_LIMIT - 1;
        c.send_unreliable(b"last", &cfg).unwrap();
        assert!(c.next_transmit(now, &cfg).is_some());
        assert_eq!(c.next_counter, COUNTER_LIMIT);
        c.send_unreliable(b"one too many", &cfg).unwrap();
        assert!(c.next_transmit(now, &cfg).is_none());
        assert_eq!(c.closing, Some((CloseReason::Overflow, false)));
    }

    #[test]
    fn reliable_frames_out_of_window_close_the_connection() {
        let cfg = cfg();
        let now = Duration::from_secs(1);
        let mut c = conn(Role::Guest, now);
        let mut events = EventQueue::new(64);
        let mut body = vec![0u8; wire::ACK_FIELDS];
        wire::put_reliable(&mut body, 0, 2000, b"too far ahead");
        c.handle_data(now, direct(), &seal(0, &body), &cfg, &mut events);
        assert_eq!(c.closing, Some((CloseReason::ProtocolError, false)));
    }

    #[test]
    fn a_stalled_application_cannot_make_the_queue_grow_without_bound() {
        let cfg = cfg();
        let now = Duration::from_secs(1);
        let mut c = conn(Role::Guest, now);
        let mut events = EventQueue::new(10);
        for i in 0..100u16 {
            let mut body = vec![0u8; wire::ACK_FIELDS];
            wire::put_unreliable(&mut body, b"state");
            wire::put_reliable(&mut body, 0, i, b"x");
            c.handle_data(now, direct(), &seal(u64::from(i), &body), &cfg, &mut events);
            if c.closing.is_some() {
                break;
            }
        }
        assert_eq!(c.closing, Some((CloseReason::Overflow, false)));
        let mut n = 0;
        while events.pop().is_some() {
            n += 1;
        }
        assert!(n <= 14, "queued {n}");
    }

    fn other_path() -> Path {
        Path::Direct(SocketAddr::from((Ipv4Addr::new(10, 0, 0, 2), 4001)))
    }

    fn drain(c: &mut Connection, now: Time, cfg: &Config) -> Vec<Path> {
        let mut paths = Vec::new();
        while let Some(t) = c.next_transmit(now, cfg) {
            paths.push(t.path);
        }
        paths
    }

    fn with_second_path(cfg: &Config) -> Connection {
        let mut c = conn(Role::Guest, Duration::from_secs(1));
        assert_eq!(c.paths.active(), Some(direct()));
        c.add_path(other_path(), Duration::from_secs(1));
        // First packets: the probe of the new path and the initial keepalive.
        let first = drain(&mut c, Duration::from_secs(1), cfg);
        assert!(first.contains(&direct()) && first.contains(&other_path()));
        c
    }

    #[test]
    fn probes_on_other_paths_do_not_postpone_the_keepalive() {
        let mut cfg = cfg();
        cfg.probe_interval = Duration::from_millis(400);
        cfg.ack_delay = Duration::from_secs(60);
        let mut c = with_second_path(&cfg);
        for ms in [1400, 1800] {
            let sent = drain(&mut c, Duration::from_millis(ms), &cfg);
            assert_eq!(sent, vec![other_path()], "only a probe at {ms} ms");
        }
        // One interval after the last packet on the active path.
        assert_eq!(
            c.next_timeout(Duration::from_millis(1800), &cfg),
            Duration::from_secs(2)
        );
        let sent = drain(&mut c, Duration::from_secs(2), &cfg);
        assert!(sent.contains(&direct()), "keepalive due on the active path");
    }

    #[test]
    fn pongs_on_other_paths_do_not_postpone_the_keepalive() {
        let mut cfg = cfg();
        cfg.probe_interval = Duration::from_secs(30);
        cfg.ack_delay = Duration::from_secs(60);
        let mut c = with_second_path(&cfg);
        let mut events = EventQueue::new(16);
        let mut body = vec![0u8; wire::ACK_FIELDS];
        wire::put_ping(&mut body, 9);
        let at = Duration::from_millis(1500);
        c.handle_data(at, other_path(), &seal(0, &body), &cfg, &mut events);
        let sent = drain(&mut c, at, &cfg);
        assert_eq!(sent, vec![other_path()], "only the PONG, on its own path");
        assert_eq!(
            c.next_timeout(at, &cfg),
            Duration::from_secs(2),
            "keepalive still measured from the last active-path packet"
        );
        let sent = drain(&mut c, Duration::from_secs(2), &cfg);
        assert!(sent.contains(&direct()), "keepalive due on the active path");
    }
    #[test]
    fn a_probe_on_another_path_does_not_swallow_the_pending_ack() {
        let mut cfg = cfg();
        cfg.probe_interval = Duration::from_millis(400);
        cfg.ack_delay = Duration::from_millis(20);
        let mut c = with_second_path(&cfg);
        let mut events = EventQueue::new(16);
        let mut body = vec![0u8; wire::ACK_FIELDS];
        wire::put_reliable(&mut body, 0, 0, b"data");
        c.handle_data(
            Duration::from_millis(1390),
            direct(),
            &seal(0, &body),
            &cfg,
            &mut events,
        );
        // The probe of the other path is due together with the acknowledgement.
        let sent = drain(&mut c, Duration::from_millis(1410), &cfg);
        assert!(sent.contains(&other_path()), "probe sent");
        assert!(
            sent.contains(&direct()),
            "ack still goes out on the active path"
        );
    }
}
