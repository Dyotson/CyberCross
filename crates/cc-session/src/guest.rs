//! The guest side: joining a host and following its messages.

use std::collections::BTreeMap;

use cc_net::{CloseReason as NetClose, Config as NetConfig, ConnId, Endpoint, Event as NetEvent};
use cc_net::{Path, Time};
use cc_wire::{
    Decoded, Hello, Message, SettingsFlags, Welcome, WelcomeStatus, HOST_ID, MAX_STRIKES,
};

use crate::config::SessionConfig;
use crate::core::Core;
use crate::error::Error;
use crate::event::{Event, PathKind, SessionState};
use crate::host::{negotiate, path_kind};
use crate::outgoing::Outgoing;
use crate::playback::{PeerInfo, Playback};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Phase {
    /// The handshake is running.
    Connecting,
    Joined,
    /// Over, for the reason in the last `State` event or because the caller left.
    Done,
}

#[derive(Debug)]
pub(crate) struct Guest {
    pub(crate) core: Core,
    cfg: SessionConfig,
    conn: ConnId,
    pub(crate) phase: Phase,
    local_id: u8,
    settings: SettingsFlags,
    roster: BTreeMap<u8, String>,
    picture_done: bool,
    strikes: u32,
    path: Option<PathKind>,
    max_players: u8,
    bytes_in: u64,
    bytes_out: u64,
    rtt_ms: u32,
}

impl Guest {
    /// Starts the handshake on every candidate path.
    pub(crate) fn new(cfg: SessionConfig, now: Time, candidates: &[Path]) -> Result<Self, Error> {
        cfg.check()?;
        let hello = Hello {
            wire_version: cfg.wire_version,
            min_wire: cfg.min_wire,
            mod_version: cfg.mod_version,
            platform: cfg.platform,
            game_patch: cfg.game_patch,
            game_build: cfg.game_build.clone(),
            caps: cfg.caps,
            install_id: cfg.install_id,
            name: cfg.name.clone(),
            body: cfg.body,
            record: cfg.record,
        }
        .encode()
        .map_err(|_| Error::BadName)?;
        let mut net = NetConfig::new(cfg.psk, cfg.room_id, cfg.wire_version);
        net.listen = false;
        let mut ep = Endpoint::new(net);
        let conn = ep.connect(now, &hello, candidates).map_err(|e| match e {
            cc_net::Error::NoPaths => Error::NoPaths,
            _ => Error::Internal,
        })?;
        let playback = Playback::shared(cfg.playback_delay);
        let mut core = Core::new(ep, playback, cfg.clock_origin);
        core.advance(now);
        Ok(Self {
            core,
            cfg,
            conn,
            phase: Phase::Connecting,
            local_id: 0,
            settings: SettingsFlags::EMPTY,
            roster: BTreeMap::new(),
            picture_done: false,
            strikes: 0,
            path: None,
            max_players: 0,
            bytes_in: 0,
            bytes_out: 0,
            rtt_ms: 0,
        })
    }

    pub(crate) fn local_id(&self) -> u8 {
        if self.phase == Phase::Joined {
            self.local_id
        } else {
            0
        }
    }

    pub(crate) fn state(&self) -> SessionState {
        match self.phase {
            Phase::Connecting => SessionState::Connecting,
            Phase::Joined => SessionState::Joined,
            Phase::Done => SessionState::Offline,
        }
    }

    pub(crate) fn settings(&self) -> SettingsFlags {
        self.settings
    }

    pub(crate) fn player_count(&self) -> usize {
        if self.phase == Phase::Joined {
            1 + self.roster.len()
        } else {
            0
        }
    }

    pub(crate) fn path(&self) -> Option<PathKind> {
        self.path
    }

    pub(crate) fn rtt_ms(&self) -> u32 {
        self.rtt_ms
    }

    pub(crate) fn max_players(&self) -> u8 {
        self.max_players
    }

    // ---- driving -------------------------------------------------------------------

    pub(crate) fn service(&mut self) {
        self.pump();
        if self.phase == Phase::Joined {
            let now = self.core.now;
            for msg in self.core.sender.due(now, self.local_id) {
                if let Ok(bytes) = msg.encode() {
                    let _ = if msg.is_reliable() {
                        self.core.ep.send_reliable(now, self.conn, 0, &bytes)
                    } else {
                        self.core.ep.send_unreliable(now, self.conn, &bytes)
                    };
                }
            }
            if self.core.stats_due() {
                self.refresh_stats();
            }
        }
        self.pump();
    }

    pub(crate) fn next_due(&self) -> Option<Time> {
        if self.phase != Phase::Joined {
            return None;
        }
        self.core.sender.next_due(self.core.now)
    }

    fn refresh_stats(&mut self) {
        if let Some(st) = self.core.ep.stats(self.conn) {
            self.bytes_in = st.bytes_in;
            self.bytes_out = st.bytes_out;
            if let Some(rtt) = st.rtt {
                self.rtt_ms = rtt.as_millis().min(u128::from(u32::MAX)) as u32;
                let ms = self.rtt_ms;
                self.core.pb().update(HOST_ID, |i| i.ping_ms = ms);
            }
        }
        self.core
            .traffic
            .update(self.core.now, self.bytes_in, self.bytes_out);
    }

    pub(crate) fn add_path(&mut self, path: Path) -> Result<(), Error> {
        if self.phase == Phase::Done {
            return Err(Error::NotConnected);
        }
        let now = self.core.now;
        self.core
            .ep
            .add_path(now, self.conn, path)
            .map_err(|_| Error::NotConnected)
    }

    /// Ends the session for the reason given: tells the game layer once, closes the
    /// connection if it is still open and forgets the other players.
    fn finish(&mut self, error: Option<Error>, close: Option<NetClose>) {
        if self.phase == Phase::Done {
            return;
        }
        self.phase = Phase::Done;
        if let Some(reason) = close {
            let now = self.core.now;
            let _ = self.core.ep.close(now, self.conn, reason);
        }
        self.core.pb().clear();
        self.roster.clear();
        self.core.events.push(Event::State {
            state: SessionState::Offline,
            error,
        });
    }

    pub(crate) fn leave(&mut self) {
        if self.phase == Phase::Done {
            return;
        }
        let now = self.core.now;
        let _ = self.core.ep.close(now, self.conn, NetClose::Normal);
        self.phase = Phase::Done;
        self.core.pb().clear();
        self.roster.clear();
    }

    fn pump(&mut self) {
        while let Some(ev) = self.core.ep.poll_event() {
            match ev {
                NetEvent::Connected { payload, .. } => self.on_welcome(&payload),
                NetEvent::Rejected { payload } => self.on_rejected(&payload),
                NetEvent::Message {
                    reliable,
                    channel,
                    data,
                    ..
                } => self.on_message(reliable, channel, &data),
                NetEvent::PathChanged { path, .. } => {
                    let kind = path_kind(path);
                    self.path = Some(kind);
                    if self.phase == Phase::Joined {
                        self.core.events.push(Event::Path {
                            peer: HOST_ID,
                            kind,
                        });
                    }
                }
                NetEvent::Closed {
                    reason, by_peer, ..
                } => self.on_closed(reason, by_peer),
                NetEvent::Incoming { .. } => {}
            }
        }
    }

    fn on_closed(&mut self, reason: NetClose, by_peer: bool) {
        if self.phase == Phase::Done {
            return;
        }
        let connecting = self.phase == Phase::Connecting;
        let error = match reason {
            NetClose::Timeout if connecting => Error::Timeout,
            NetClose::Timeout | NetClose::Overflow => Error::ConnectionLost,
            NetClose::Kicked => Error::Kicked,
            NetClose::ProtocolError => Error::Protocol,
            NetClose::Normal | NetClose::SessionEnded if by_peer => Error::HostLeft,
            NetClose::Normal | NetClose::SessionEnded => Error::ConnectionLost,
        };
        self.finish(Some(error), None);
    }

    fn on_rejected(&mut self, payload: &[u8]) {
        if self.phase != Phase::Connecting {
            return;
        }
        let error = match Welcome::decode(payload).map(|w| w.status) {
            Ok(WelcomeStatus::WireVersion) => Error::WireVersion,
            Ok(WelcomeStatus::GamePatch) => Error::GamePatch,
            Ok(WelcomeStatus::Full) => Error::Full,
            Ok(WelcomeStatus::Kicked) => Error::Kicked,
            Ok(WelcomeStatus::NameRejected) => Error::NameRejected,
            Ok(WelcomeStatus::Accepted) | Err(_) => Error::Protocol,
        };
        self.finish(Some(error), None);
    }

    fn on_welcome(&mut self, payload: &[u8]) {
        if self.phase != Phase::Connecting {
            return;
        }
        let Ok(w) = Welcome::decode(payload) else {
            self.finish(Some(Error::Protocol), Some(NetClose::ProtocolError));
            return;
        };
        if w.status != WelcomeStatus::Accepted {
            self.finish(Some(Error::Protocol), Some(NetClose::ProtocolError));
            return;
        }
        let common = negotiate(
            self.cfg.min_wire,
            self.cfg.wire_version,
            w.wire_version,
            w.wire_version,
        );
        if common.is_none() {
            self.finish(Some(Error::WireVersion), Some(NetClose::Normal));
            return;
        }
        self.local_id = w.your_id;
        self.settings = w.settings;
        self.max_players = w.max_players;
        self.phase = Phase::Joined;
        self.core.events.push(Event::State {
            state: SessionState::Joined,
            error: None,
        });
        if let Some(kind) = self.path {
            self.core.events.push(Event::Path {
                peer: HOST_ID,
                kind,
            });
        }
    }

    // ---- sending -------------------------------------------------------------------

    pub(crate) fn send(&mut self, out: &Outgoing) -> Result<(), Error> {
        if out.is_host_only() {
            return Err(Error::NotHost);
        }
        out.validate()?;
        if self.phase != Phase::Joined {
            return Err(Error::NotConnected);
        }
        let msg = out.to_message(self.local_id, 0).ok_or(Error::Internal)?;
        let bytes = msg.encode().map_err(|_| Error::BadArgument)?;
        let now = self.core.now;
        let sent = if msg.is_reliable() {
            self.core.ep.send_reliable(now, self.conn, 0, &bytes)
        } else {
            self.core.ep.send_unreliable(now, self.conn, &bytes)
        };
        sent.map_err(|_| Error::NotConnected)
    }

    // ---- receiving -----------------------------------------------------------------

    fn strike(&mut self) {
        self.strikes += 1;
        if self.strikes >= MAX_STRIKES {
            log::warn!(
                "leaving: the host broke the protocol {} times",
                self.strikes
            );
            self.finish(Some(Error::Protocol), Some(NetClose::ProtocolError));
        }
    }

    fn known(&self, id: u8) -> bool {
        self.roster.contains_key(&id)
    }

    fn on_message(&mut self, reliable: bool, channel: u8, data: &[u8]) {
        if self.phase != Phase::Joined || (reliable && channel != 0) {
            return;
        }
        let now = self.core.now;
        match Message::decode(data) {
            Decoded::Unknown(_) => {}
            Decoded::Malformed(e) => {
                log::debug!("malformed message from the host: {e}");
                self.strike();
            }
            Decoded::Message(m) => {
                if m.is_reliable() != reliable {
                    self.strike();
                    return;
                }
                self.on_host_message(m, now);
            }
        }
    }

    fn on_host_message(&mut self, m: Message, now: Time) {
        match m {
            Message::PeerJoined {
                id,
                platform,
                name,
                body,
                record,
            } => {
                if id == self.local_id || self.roster.contains_key(&id) {
                    return;
                }
                self.roster.insert(id, name.clone());
                self.core
                    .pb()
                    .add(id, PeerInfo::new(&name, platform, body, record));
                self.core.events.push(Event::PeerJoined {
                    id,
                    platform,
                    body,
                    already_present: !self.picture_done,
                    record,
                    name,
                });
            }
            Message::PeerLeft { id, reason } => {
                if let Some(name) = self.roster.remove(&id) {
                    self.core.pb().remove(id);
                    self.core.events.push(Event::PeerLeft { id, reason, name });
                }
            }
            Message::Chat { from, text } if self.known(from) => {
                self.core.events.push(Event::Chat { from, text });
            }
            Message::Equip { id, slot, item } if self.known(id) => {
                if crate::roster::is_weapon_slot(slot) {
                    self.core.pb().update(id, |i| i.weapon = item);
                }
                self.core.events.push(Event::Equip { id, slot, item });
            }
            Message::Fire(f) if self.known(f.id) => self.core.events.push(Event::Fire {
                id: f.id,
                flags: f.flags,
                weapon: f.weapon,
                origin: f.origin,
                target: f.target,
            }),
            Message::Hit {
                from,
                target,
                damage,
                flags,
            } if target == self.local_id => {
                self.core.events.push(Event::Hit {
                    from,
                    flags,
                    damage,
                });
            }
            Message::Health { id, percent, state } if self.known(id) => {
                self.core.pb().update(id, |i| i.health_state = state);
                self.core.events.push(Event::Health { id, percent, state });
            }
            Message::VehicleEnter { id, record, seat } if self.known(id) => {
                self.core
                    .events
                    .push(Event::VehicleEnter { id, seat, record });
            }
            Message::VehicleExit { id } if self.known(id) => {
                self.core.pb().clear_vehicle(id);
                self.core.events.push(Event::VehicleExit { id });
            }
            Message::Kick { target } if target == self.local_id => {
                self.finish(Some(Error::Kicked), Some(NetClose::Normal));
            }
            Message::Settings { flags } => {
                self.settings = flags;
                self.picture_done = true;
                self.core.events.push(Event::Settings { flags });
            }
            Message::Marker { from, kind, pos } if self.known(from) => {
                self.core.events.push(Event::Marker { from, kind, pos });
            }
            Message::Appearance { id, body, record } if self.known(id) => {
                self.core.pb().update(id, |i| {
                    i.body = body;
                    i.record = record;
                });
                self.core
                    .events
                    .push(Event::Appearance { id, body, record });
            }
            Message::WorldTime(t) => self.core.events.push(Event::WorldTime {
                game_seconds: t.game_seconds,
                weather: t.weather,
            }),
            Message::PlayerState(s) => {
                self.core.pb().push(s.id, s, now);
            }
            Message::VehicleState(s) => {
                self.core.pb().push_vehicle(s.owner, s, now);
            }
            _ => {}
        }
    }
}
