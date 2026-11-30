//! The host side of sections 7.1, 7.5 and 7.6.

use std::collections::{BTreeMap, HashMap, VecDeque};

use cc_net::{CloseReason as NetClose, Config as NetConfig, ConnId, Endpoint, Event as NetEvent};
use cc_net::{Path, Time, Token};
use cc_wire::{
    CloseReason, Decoded, Hello, Message, SettingsFlags, Welcome, WelcomeStatus, WorldTime,
    HOST_ID, MAX_STRIKES,
};

use crate::config::SessionConfig;
use crate::core::Core;
use crate::error::Error;
use crate::event::{Event, PathKind};
use crate::limits::Limits;
use crate::outgoing::Outgoing;
use crate::playback::{PeerInfo, Playback};
use crate::roster::{is_weapon_slot, Held, PeerRecord};

/// Install ids remembered for kicked players.
const MAX_KICKED: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Accepted at the handshake; present only once the transport reports it connected.
    Pending,
    Active,
    /// Closing; whatever else arrives from it is ignored.
    Leaving,
}

#[derive(Debug)]
struct GuestSlot {
    conn: ConnId,
    phase: Phase,
    rec: PeerRecord,
    install_id: [u8; 16],
    held: Held,
    strikes: u32,
    limits: Limits,
    path: Option<PathKind>,
    bytes_in: u64,
    bytes_out: u64,
}

pub(crate) fn wire_reason(r: NetClose) -> CloseReason {
    CloseReason::from_wire(r.to_wire()).unwrap_or(CloseReason::Normal)
}

pub(crate) fn path_kind(p: Path) -> PathKind {
    if p.is_direct() {
        PathKind::Direct
    } else {
        PathKind::Relayed
    }
}

/// The common wire version of two sides, if there is one.
pub(crate) fn negotiate(our_min: u16, our_max: u16, their_min: u16, their_max: u16) -> Option<u16> {
    let v = our_max.min(their_max);
    (v >= our_min && v >= their_min).then_some(v)
}

/// The lowest wire version a `Hello` claims to speak, read without decoding the rest, so a
/// guest of another version can still be answered.
fn raw_min_wire(hello: &[u8]) -> Option<u16> {
    if hello.get(..4)? != b"CCX1" {
        return None;
    }
    let b = hello.get(6..8)?;
    Some(u16::from_le_bytes([*b.first()?, *b.get(1)?]))
}

/// Section 7.1: true when the `Hello` fails to decode only because of its name (invalid
/// UTF-8, too long, or breaking the text rules). Replaces the name with a valid one and
/// decodes again; every other fault stays a wire-version refusal.
fn name_alone_is_bad(hello: &[u8]) -> bool {
    // magic 4, wire 2, min 2, mod_version 3, platform 1, game_patch 2, then game_build.
    let Some(&build_len) = hello.get(14) else {
        return false;
    };
    // game_build bytes, caps 8, install_id 16, then the name's length byte.
    let name_at = 15 + usize::from(build_len) + 8 + 16;
    let Some(&name_len) = hello.get(name_at) else {
        return false;
    };
    let after = name_at + 1 + usize::from(name_len);
    let (Some(head), Some(tail)) = (hello.get(..name_at), hello.get(after..)) else {
        return false;
    };
    let mut fixed = head.to_vec();
    fixed.extend_from_slice(&[1, b'a']);
    fixed.extend_from_slice(tail);
    Hello::decode(&fixed).is_ok()
}

#[derive(Debug)]
pub(crate) struct Host {
    pub(crate) core: Core,
    cfg: SessionConfig,
    settings: SettingsFlags,
    world: Option<WorldTime>,
    guests: BTreeMap<u8, GuestSlot>,
    conns: HashMap<ConnId, u8>,
    held: Held,
    kicked: VecDeque<[u8; 16]>,
    pub(crate) finished: bool,
}

impl Host {
    pub(crate) fn new(cfg: SessionConfig) -> Result<Self, Error> {
        cfg.check()?;
        let ep = Endpoint::new(NetConfig::new(cfg.psk, cfg.room_id, cfg.wire_version));
        let playback = Playback::shared(cfg.playback_delay);
        Ok(Self {
            core: Core::new(ep, playback, cfg.clock_origin),
            settings: cfg.settings,
            cfg,
            world: None,
            guests: BTreeMap::new(),
            conns: HashMap::new(),
            held: Held::default(),
            kicked: VecDeque::new(),
            finished: false,
        })
    }

    pub(crate) fn settings(&self) -> SettingsFlags {
        self.settings
    }

    pub(crate) fn player_count(&self) -> usize {
        1 + self.active().count()
    }

    pub(crate) fn max_players(&self) -> u8 {
        self.cfg.max_players
    }

    pub(crate) fn guest_slots(&self) -> usize {
        self.guests.len()
    }

    pub(crate) fn kicked_len(&self) -> usize {
        self.kicked.len()
    }

    fn active(&self) -> impl Iterator<Item = (u8, &GuestSlot)> {
        self.guests
            .iter()
            .filter(|(_, g)| g.phase == Phase::Active)
            .map(|(id, g)| (*id, g))
    }

    fn host_record(&self) -> PeerRecord {
        PeerRecord {
            platform: self.cfg.platform,
            name: self.cfg.name.clone(),
            body: self.cfg.body,
            record: self.cfg.record,
        }
    }

    // ---- driving -------------------------------------------------------------------

    pub(crate) fn service(&mut self) {
        self.pump();
        if self.finished {
            return;
        }
        let now = self.core.now;
        if self.active().next().is_some() {
            for msg in self.core.sender.due(now, HOST_ID) {
                if let Ok(bytes) = msg.encode() {
                    self.broadcast(None, &bytes, msg.is_reliable());
                }
            }
        }
        if self.core.stats_due() {
            self.refresh_stats();
        }
        self.pump();
    }

    pub(crate) fn next_due(&self) -> Option<Time> {
        if self.finished || self.active().next().is_none() {
            return None;
        }
        self.core.sender.next_due(self.core.now)
    }

    fn pump(&mut self) {
        while let Some(ev) = self.core.ep.poll_event() {
            match ev {
                NetEvent::Incoming {
                    token,
                    hello,
                    wire_version,
                    ..
                } => self.on_incoming(token, &hello, wire_version),
                NetEvent::Connected { conn, .. } => self.on_connected(conn),
                NetEvent::Message {
                    conn,
                    reliable,
                    channel,
                    data,
                } => self.on_message(conn, reliable, channel, &data),
                NetEvent::PathChanged { conn, path } => self.on_path(conn, path),
                NetEvent::Closed { conn, reason, .. } => self.on_closed(conn, reason),
                NetEvent::Rejected { .. } => {}
            }
        }
    }

    fn refresh_stats(&mut self) {
        let now = self.core.now;
        let mut total_in = self.core.closed_in;
        let mut total_out = self.core.closed_out;
        let mut pings: Vec<(u8, u32)> = Vec::new();
        for (id, slot) in &mut self.guests {
            if let Some(st) = self.core.ep.stats(slot.conn) {
                slot.bytes_in = st.bytes_in;
                slot.bytes_out = st.bytes_out;
                if let Some(rtt) = st.rtt {
                    pings.push((*id, rtt.as_millis().min(u128::from(u32::MAX)) as u32));
                }
            }
            total_in = total_in.saturating_add(slot.bytes_in);
            total_out = total_out.saturating_add(slot.bytes_out);
        }
        self.core.traffic.update(now, total_in, total_out);
        let mut pb = self.core.pb();
        for (id, ms) in pings {
            pb.update(id, |i| i.ping_ms = ms);
        }
    }

    // ---- handshake -----------------------------------------------------------------

    fn refusal(&self, status: WelcomeStatus) -> Vec<u8> {
        Welcome {
            status,
            wire_version: self.cfg.wire_version,
            game_patch: self.cfg.game_patch,
            your_id: 0,
            max_players: 0,
            settings: SettingsFlags::EMPTY,
            host_name: String::new(),
        }
        .encode()
        .unwrap_or_default()
    }

    /// Section 7.1: the guest's `Hello` against this host. Returns the decoded `Hello` and
    /// the wire version both sides will speak, or the status that refuses it.
    fn judge(&self, hello: &[u8], wire: u16) -> Result<(Hello, u16), WelcomeStatus> {
        let decoded = Hello::decode(hello);
        let their_min = match &decoded {
            Ok(h) => h.min_wire,
            Err(_) => raw_min_wire(hello).ok_or(WelcomeStatus::WireVersion)?,
        };
        let version = negotiate(self.cfg.min_wire, self.cfg.wire_version, their_min, wire)
            .ok_or(WelcomeStatus::WireVersion)?;
        let h = match decoded {
            Ok(h) => h,
            Err(_) if name_alone_is_bad(hello) => return Err(WelcomeStatus::NameRejected),
            Err(_) => return Err(WelcomeStatus::WireVersion),
        };
        if self.cfg.game_patch != 0 && h.game_patch != 0 && h.game_patch != self.cfg.game_patch {
            return Err(WelcomeStatus::GamePatch);
        }
        if self.kicked.contains(&h.install_id) {
            return Err(WelcomeStatus::Kicked);
        }
        if self.guests.len() + 1 >= usize::from(self.cfg.max_players) {
            return Err(WelcomeStatus::Full);
        }
        Ok((h, version))
    }

    fn free_id(&self) -> Option<u8> {
        (2..=self.cfg.max_players).find(|id| !self.guests.contains_key(id))
    }

    fn on_incoming(&mut self, token: Token, hello: &[u8], wire: u16) {
        if self.finished {
            return;
        }
        let now = self.core.now;
        let decision = self.judge(hello, wire).and_then(|(h, v)| {
            let id = self.free_id().ok_or(WelcomeStatus::Full)?;
            Ok((h, v, id))
        });
        let (h, version, id) = match decision {
            Ok(d) => d,
            Err(status) => {
                let bytes = self.refusal(status);
                let _ = self.core.ep.reject(now, token, &bytes);
                return;
            }
        };
        let welcome = Welcome {
            status: WelcomeStatus::Accepted,
            wire_version: version,
            game_patch: self.cfg.game_patch,
            your_id: id,
            max_players: self.cfg.max_players,
            settings: self.settings,
            host_name: self.cfg.name.clone(),
        }
        .encode();
        let accepted = welcome
            .ok()
            .and_then(|bytes| self.core.ep.accept(now, token, &bytes).ok());
        let Some(conn) = accepted else {
            let bytes = self.refusal(WelcomeStatus::Full);
            let _ = self.core.ep.reject(now, token, &bytes);
            return;
        };
        self.conns.insert(conn, id);
        self.guests.insert(
            id,
            GuestSlot {
                conn,
                phase: Phase::Pending,
                rec: PeerRecord {
                    platform: h.platform,
                    name: h.name,
                    body: h.body,
                    record: h.record,
                },
                install_id: h.install_id,
                held: Held::default(),
                strikes: 0,
                limits: Limits::new(),
                path: None,
                bytes_in: 0,
                bytes_out: 0,
            },
        );
    }

    /// The guest's first packet arrived: it is in. Send it the picture of the session
    /// (section 7.5), then tell the others about it.
    fn on_connected(&mut self, conn: ConnId) {
        let Some(&id) = self.conns.get(&conn) else {
            return;
        };
        let Some(slot) = self.guests.get_mut(&id) else {
            return;
        };
        if slot.phase != Phase::Pending {
            return;
        }
        slot.phase = Phase::Active;
        let rec = slot.rec.clone();
        let path = slot.path;

        let mut roster: Vec<(u8, PeerRecord, Held)> =
            vec![(HOST_ID, self.host_record(), self.held.clone())];
        roster.extend(
            self.active()
                .filter(|(other, _)| *other != id)
                .map(|(other, g)| (other, g.rec.clone(), g.held.clone())),
        );
        // Section 7.5: a PeerJoined for every player including the new guest, in id order.
        let mut joined: Vec<(u8, Message)> =
            roster.iter().map(|(i, r, _)| (*i, r.joined(*i))).collect();
        joined.push((id, rec.joined(id)));
        joined.sort_by_key(|(i, _)| *i);
        let mut picture: Vec<Message> = joined.into_iter().map(|(_, m)| m).collect();
        for (i, _, held) in &roster {
            picture.extend(held.messages(*i));
        }
        picture.push(Message::Settings {
            flags: self.settings,
        });
        for msg in &picture {
            if let Ok(bytes) = msg.encode() {
                self.send_to(id, &bytes, true);
            }
        }
        if let Some(mut t) = self.world {
            t.t_ms = self.core.sender.clock_ms(self.core.now);
            if let Ok(bytes) = Message::WorldTime(t).encode() {
                self.send_to(id, &bytes, false);
            }
        }
        if let Ok(bytes) = rec.joined(id).encode() {
            self.broadcast(Some(id), &bytes, true);
        }

        self.core.pb().add(
            id,
            PeerInfo::new(&rec.name, rec.platform, rec.body, rec.record),
        );
        self.core.events.push(Event::PeerJoined {
            id,
            platform: rec.platform,
            body: rec.body,
            already_present: false,
            record: rec.record,
            name: rec.name,
        });
        if let Some(kind) = path {
            self.core.events.push(Event::Path { peer: id, kind });
        }
    }

    fn on_path(&mut self, conn: ConnId, path: Path) {
        let Some(&id) = self.conns.get(&conn) else {
            return;
        };
        let Some(slot) = self.guests.get_mut(&id) else {
            return;
        };
        let kind = path_kind(path);
        slot.path = Some(kind);
        if slot.phase == Phase::Active {
            self.core.events.push(Event::Path { peer: id, kind });
        }
    }

    fn on_closed(&mut self, conn: ConnId, reason: NetClose) {
        let Some(id) = self.conns.remove(&conn) else {
            return;
        };
        let Some(slot) = self.guests.remove(&id) else {
            return;
        };
        self.core.closed_in = self.core.closed_in.saturating_add(slot.bytes_in);
        self.core.closed_out = self.core.closed_out.saturating_add(slot.bytes_out);
        if slot.phase == Phase::Pending {
            return;
        }
        let reason = wire_reason(reason);
        self.core.pb().remove(id);
        if let Ok(bytes) = (Message::PeerLeft { id, reason }).encode() {
            self.broadcast(None, &bytes, true);
        }
        self.core.events.push(Event::PeerLeft {
            id,
            reason,
            name: slot.rec.name,
        });
    }

    // ---- sending -------------------------------------------------------------------

    fn send_to(&mut self, id: u8, bytes: &[u8], reliable: bool) {
        let now = self.core.now;
        let Some(conn) = self.guests.get(&id).map(|g| g.conn) else {
            return;
        };
        let _ = if reliable {
            self.core.ep.send_reliable(now, conn, 0, bytes)
        } else {
            self.core.ep.send_unreliable(now, conn, bytes)
        };
    }

    /// Sends to every present guest except `exclude`.
    fn broadcast(&mut self, exclude: Option<u8>, bytes: &[u8], reliable: bool) {
        let ids: Vec<u8> = self
            .active()
            .map(|(id, _)| id)
            .filter(|id| Some(*id) != exclude)
            .collect();
        for id in ids {
            self.send_to(id, bytes, reliable);
        }
    }

    pub(crate) fn send(&mut self, out: &Outgoing) -> Result<(), Error> {
        if self.finished {
            return Err(Error::NotConnected);
        }
        out.validate()?;
        match out {
            Outgoing::Kick { target } => return self.kick(*target),
            Outgoing::Hit { target, .. } => {
                if *target == HOST_ID {
                    return Err(Error::BadArgument);
                }
                let msg = out
                    .to_message(HOST_ID, 0)
                    .ok_or(Error::Internal)?
                    .encode()
                    .map_err(|_| Error::BadArgument)?;
                if !self
                    .guests
                    .get(target)
                    .is_some_and(|g| g.phase == Phase::Active)
                {
                    return Err(Error::BadArgument);
                }
                if self.settings.contains(SettingsFlags::FRIENDLY_FIRE) {
                    self.send_to(*target, &msg, true);
                }
                return Ok(());
            }
            _ => {}
        }
        let t_ms = self.core.sender.clock_ms(self.core.now);
        let msg = out.to_message(HOST_ID, t_ms).ok_or(Error::Internal)?;
        match &msg {
            Message::Equip { slot, item, .. } if is_weapon_slot(*slot) => {
                self.held.equip = Some((*slot, *item));
            }
            Message::Health { percent, state, .. } => self.held.health = Some((*percent, *state)),
            Message::VehicleEnter { record, seat, .. } => {
                self.held.vehicle = Some((*record, *seat));
            }
            Message::VehicleExit { .. } => self.held.vehicle = None,
            Message::Appearance { body, record, .. } => {
                self.held.appearance = Some((*body, *record));
            }
            Message::Settings { flags } => self.settings = *flags,
            Message::WorldTime(t) => self.world = Some(*t),
            _ => {}
        }
        let bytes = msg.encode().map_err(|_| Error::BadArgument)?;
        self.broadcast(None, &bytes, msg.is_reliable());
        Ok(())
    }

    fn kick(&mut self, target: u8) -> Result<(), Error> {
        let now = self.core.now;
        let slot = self
            .guests
            .get_mut(&target)
            .filter(|g| g.phase == Phase::Active)
            .ok_or(Error::BadArgument)?;
        slot.phase = Phase::Leaving;
        let (conn, install_id) = (slot.conn, slot.install_id);
        if self.kicked.len() >= MAX_KICKED {
            self.kicked.pop_front();
        }
        self.kicked.push_back(install_id);
        let _ = self.core.ep.close(now, conn, NetClose::Kicked);
        Ok(())
    }

    pub(crate) fn leave(&mut self) {
        if self.finished {
            return;
        }
        let now = self.core.now;
        for slot in self.guests.values() {
            let _ = self.core.ep.close(now, slot.conn, NetClose::SessionEnded);
        }
        self.finished = true;
        self.guests.clear();
        self.conns.clear();
        self.core.pb().clear();
    }

    // ---- receiving -----------------------------------------------------------------

    fn strike(&mut self, id: u8) {
        let now = self.core.now;
        let Some(slot) = self.guests.get_mut(&id) else {
            return;
        };
        slot.strikes += 1;
        if slot.strikes >= MAX_STRIKES && slot.phase == Phase::Active {
            log::warn!("closing guest {id}: {} protocol strikes", slot.strikes);
            slot.phase = Phase::Leaving;
            let _ = self.core.ep.close(now, slot.conn, NetClose::ProtocolError);
        }
    }

    fn on_message(&mut self, conn: ConnId, reliable: bool, channel: u8, data: &[u8]) {
        let now = self.core.now;
        let Some(&id) = self.conns.get(&conn) else {
            return;
        };
        let Some(slot) = self.guests.get_mut(&id) else {
            return;
        };
        if slot.phase != Phase::Active || (reliable && channel != 0) {
            return;
        }
        let msg_type = data.first().copied().unwrap_or(0);
        if !slot.limits.allow(msg_type, reliable, now) {
            return;
        }
        match Message::decode(data) {
            Decoded::Unknown(_) => {}
            Decoded::Malformed(e) => {
                log::debug!("malformed message from guest {id}: {e}");
                self.strike(id);
            }
            Decoded::Message(m) => {
                if m.is_host_only() || m.is_reliable() != reliable {
                    self.strike(id);
                } else {
                    self.on_guest_message(id, m);
                }
            }
        }
    }

    /// Uses and forwards a guest's message with the real sender stamped in (section 7.5).
    fn on_guest_message(&mut self, id: u8, mut m: Message) {
        let now = self.core.now;
        m.set_sender(id);
        let reliable = m.is_reliable();
        match &m {
            Message::PlayerState(s) => {
                self.core.pb().push(id, *s, now);
            }
            Message::VehicleState(s) => {
                self.core.pb().push_vehicle(id, *s, now);
            }
            Message::Fire(f) => self.core.events.push(Event::Fire {
                id,
                flags: f.flags,
                weapon: f.weapon,
                origin: f.origin,
                target: f.target,
            }),
            Message::Chat { text, .. } => self.core.events.push(Event::Chat {
                from: id,
                text: text.clone(),
            }),
            Message::Equip { slot, item, .. } => {
                if is_weapon_slot(*slot) {
                    if let Some(g) = self.guests.get_mut(&id) {
                        g.held.equip = Some((*slot, *item));
                    }
                    self.core.pb().update(id, |i| i.weapon = *item);
                }
                self.core.events.push(Event::Equip {
                    id,
                    slot: *slot,
                    item: *item,
                });
            }
            Message::Health { percent, state, .. } => {
                if let Some(g) = self.guests.get_mut(&id) {
                    g.held.health = Some((*percent, *state));
                }
                self.core.pb().update(id, |i| i.health_state = *state);
                self.core.events.push(Event::Health {
                    id,
                    percent: *percent,
                    state: *state,
                });
            }
            Message::VehicleEnter { record, seat, .. } => {
                if let Some(g) = self.guests.get_mut(&id) {
                    g.held.vehicle = Some((*record, *seat));
                }
                self.core.events.push(Event::VehicleEnter {
                    id,
                    seat: *seat,
                    record: *record,
                });
            }
            Message::VehicleExit { .. } => {
                if let Some(g) = self.guests.get_mut(&id) {
                    g.held.vehicle = None;
                }
                self.core.pb().clear_vehicle(id);
                self.core.events.push(Event::VehicleExit { id });
            }
            Message::Marker { kind, pos, .. } => self.core.events.push(Event::Marker {
                from: id,
                kind: *kind,
                pos: *pos,
            }),
            Message::Appearance { body, record, .. } => {
                if let Some(g) = self.guests.get_mut(&id) {
                    g.held.appearance = Some((*body, *record));
                }
                self.core.pb().update(id, |i| {
                    i.body = *body;
                    i.record = *record;
                });
                self.core.events.push(Event::Appearance {
                    id,
                    body: *body,
                    record: *record,
                });
            }
            Message::Hit {
                target,
                damage,
                flags,
                ..
            } => {
                self.on_hit(id, *target, *damage, *flags, &m);
                return;
            }
            Message::PeerJoined { .. }
            | Message::PeerLeft { .. }
            | Message::Kick { .. }
            | Message::Settings { .. }
            | Message::WorldTime(_) => return,
        }
        if let Ok(bytes) = m.encode() {
            self.broadcast(Some(id), &bytes, reliable);
        }
    }

    /// A `Hit` goes only to its target, and only while friendly fire is on.
    fn on_hit(&mut self, from: u8, target: u8, damage: f32, flags: cc_wire::HitFlags, m: &Message) {
        if !self.settings.contains(SettingsFlags::FRIENDLY_FIRE) || target == from {
            return;
        }
        if target == HOST_ID {
            self.core.events.push(Event::Hit {
                from,
                flags,
                damage,
            });
        } else if self
            .guests
            .get(&target)
            .is_some_and(|g| g.phase == Phase::Active)
        {
            if let Ok(bytes) = m.encode() {
                self.send_to(target, &bytes, true);
            }
        }
    }
}
