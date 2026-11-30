use cc_net::{Path, Time, Transmit};
use cc_wire::SettingsFlags;

use crate::abi;
use crate::config::SessionConfig;
use crate::error::Error;
use crate::event::{Event, PathKind, SessionState};
use crate::guest::Guest;
use crate::host::Host;
use crate::local::LocalState;
use crate::outgoing::Outgoing;
use crate::playback::SharedPlayback;

/// Counters for the `CC_STAT_*` selectors and for diagnosis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SessionStats {
    /// Guest: smoothed round trip to the host in milliseconds, 0 until measured. Host: 0.
    pub ping_ms: u32,
    /// Guest: how the host is reached, `None` before a path exists. Host: `None`.
    pub path: Option<PathKind>,
    /// Players in the session including the local one; 0 once the session is over.
    pub players: u32,
    /// Bytes per second received, averaged over a few seconds.
    pub bytes_in: u32,
    /// Bytes per second sent, averaged over a few seconds.
    pub bytes_out: u32,
    /// Events dropped because the game layer did not drain them.
    pub events_dropped: u64,
}

impl SessionStats {
    /// The value for a `CC_STAT_*` selector; selectors this crate does not own (such as the
    /// hub registration) and unknown ones read as 0.
    pub fn get(&self, which: u32) -> u32 {
        match which {
            abi::STAT_PING_MS => self.ping_ms,
            abi::STAT_PATH => self.path.map_or(0, PathKind::code),
            abi::STAT_PLAYERS => self.players,
            abi::STAT_BYTES_IN => self.bytes_in,
            abi::STAT_BYTES_OUT => self.bytes_out,
            _ => 0,
        }
    }
}

/// Sizes of the tables a peer can make grow, for tests that check they stay bounded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Footprint {
    /// Guests held, accepted or present (host only).
    pub guests: usize,
    /// Install ids remembered for kicked players (host only).
    pub kicked: usize,
    /// Events waiting for the game layer.
    pub queued_events: usize,
    /// Players the playback tracks.
    pub tracked_players: usize,
    /// Connections held by the transport.
    pub connections: usize,
}

#[derive(Debug)]
enum Role {
    Host(Box<Host>),
    Guest(Box<Guest>),
}

/// One side of a session: the host or a guest.
///
/// The session owns a [`cc_net::Endpoint`] and decides everything the protocol leaves to
/// the application. It does no I/O: feed it with `handle_datagram`, `handle_timeout`,
/// `set_local_state`, `send`, `add_path` and `leave`, and drain `poll_transmit` and
/// `poll_event` after each of them. `next_timeout` says when `handle_timeout` is due.
///
/// Time is a [`Duration`](std::time::Duration) since an origin of the caller's choice and
/// must not run backwards; an earlier value is treated as the latest seen.
#[derive(Debug)]
pub struct Session {
    role: Role,
}

impl Session {
    /// Starts hosting. Fails with `BadName` or `BadArgument` for an invalid configuration.
    pub fn host(config: SessionConfig) -> Result<Self, Error> {
        Ok(Self {
            role: Role::Host(Box::new(Host::new(config)?)),
        })
    }

    /// Starts joining a host. `candidates` are the paths the handshake is sent on: direct
    /// addresses and the relay link, as many as are known now. More can follow through
    /// [`add_path`](Self::add_path).
    pub fn join(config: SessionConfig, now: Time, candidates: &[Path]) -> Result<Self, Error> {
        Ok(Self {
            role: Role::Guest(Box::new(Guest::new(config, now, candidates)?)),
        })
    }

    fn advance(&mut self, now: Time) {
        match &mut self.role {
            Role::Host(h) => h.core.advance(now),
            Role::Guest(g) => g.core.advance(now),
        }
    }

    fn service(&mut self) {
        match &mut self.role {
            Role::Host(h) => h.service(),
            Role::Guest(g) => g.service(),
        }
    }

    /// Whether this side hosts.
    pub fn is_host(&self) -> bool {
        matches!(self.role, Role::Host(_))
    }

    /// The lifecycle state, as `cc_state` reports it.
    pub fn state(&self) -> SessionState {
        match &self.role {
            Role::Host(h) if h.finished => SessionState::Offline,
            Role::Host(_) => SessionState::Hosting,
            Role::Guest(g) => g.state(),
        }
    }

    /// True once the session is over and only the final datagrams are left to send.
    pub fn is_finished(&self) -> bool {
        self.state() == SessionState::Offline
    }

    /// The local player's id: 1 for the host, the assigned id for a joined guest, 0
    /// otherwise.
    pub fn local_id(&self) -> u8 {
        match &self.role {
            Role::Host(h) if !h.finished => cc_wire::HOST_ID,
            Role::Host(_) => 0,
            Role::Guest(g) => g.local_id(),
        }
    }

    /// The session settings in force.
    pub fn settings(&self) -> SettingsFlags {
        match &self.role {
            Role::Host(h) => h.settings(),
            Role::Guest(g) => g.settings(),
        }
    }

    /// The playback of remote players. The caller locks it to read; the session locks it
    /// briefly to feed it.
    pub fn playback(&self) -> SharedPlayback {
        match &self.role {
            Role::Host(h) => h.core.playback.clone(),
            Role::Guest(g) => g.core.playback.clone(),
        }
    }

    /// Counters for `cc_stat_u32`.
    pub fn stats(&self) -> SessionStats {
        match &self.role {
            Role::Host(h) => SessionStats {
                players: if h.finished {
                    0
                } else {
                    h.player_count() as u32
                },
                bytes_in: h.core.traffic.rate_in,
                bytes_out: h.core.traffic.rate_out,
                events_dropped: h.core.events.dropped,
                ..SessionStats::default()
            },
            Role::Guest(g) => SessionStats {
                ping_ms: g.rtt_ms(),
                path: g.path(),
                players: g.player_count() as u32,
                bytes_in: g.core.traffic.rate_in,
                bytes_out: g.core.traffic.rate_out,
                events_dropped: g.core.events.dropped,
            },
        }
    }

    /// Players the session allows, host included; known to a guest once it has joined.
    pub fn max_players(&self) -> u8 {
        match &self.role {
            Role::Host(h) => h.max_players(),
            Role::Guest(g) => g.max_players(),
        }
    }

    /// Sizes of the tables that peers can make grow.
    pub fn footprint(&self) -> Footprint {
        match &self.role {
            Role::Host(h) => Footprint {
                guests: h.guest_slots(),
                kicked: h.kicked_len(),
                queued_events: h.core.events.len(),
                tracked_players: h.core.pb().len(),
                connections: h.core.ep.connection_count(),
            },
            Role::Guest(g) => Footprint {
                guests: 0,
                kicked: 0,
                queued_events: g.core.events.len(),
                tracked_players: g.core.pb().len(),
                connections: g.core.ep.connection_count(),
            },
        }
    }

    /// Processes one received datagram. `path` says where it came from; for a relayed
    /// datagram it is the inner datagram with the relay envelope already removed.
    pub fn handle_datagram(&mut self, now: Time, path: Path, data: &[u8]) {
        if self.is_finished() {
            return;
        }
        self.advance(now);
        match &mut self.role {
            Role::Host(h) => h.core.ep.handle_datagram(now, path, data),
            Role::Guest(g) => g.core.ep.handle_datagram(now, path, data),
        }
        self.service();
    }

    /// Runs time-driven work. Call it when [`next_timeout`](Self::next_timeout) is reached.
    pub fn handle_timeout(&mut self, now: Time) {
        self.advance(now);
        match &mut self.role {
            Role::Host(h) => h.core.ep.handle_timeout(now),
            Role::Guest(g) => g.core.ep.handle_timeout(now),
        }
        self.service();
    }

    /// When `handle_timeout` should next be called, or `None` when nothing is scheduled.
    pub fn next_timeout(&self) -> Option<Time> {
        let (ep, due) = match &self.role {
            Role::Host(h) => (h.core.ep.next_timeout(), h.next_due()),
            Role::Guest(g) => (g.core.ep.next_timeout(), g.next_due()),
        };
        match (ep, due) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// The next datagram to send. Call until it returns `None`. Datagrams for a
    /// [`Path::Relay`] need the relay envelope added by the caller.
    pub fn poll_transmit(&mut self, now: Time) -> Option<Transmit> {
        self.advance(now);
        self.service();
        match &mut self.role {
            Role::Host(h) => h.core.ep.poll_transmit(now),
            Role::Guest(g) => g.core.ep.poll_transmit(now),
        }
    }

    /// The next event for the game layer, if any.
    pub fn poll_event(&mut self) -> Option<Event> {
        self.service();
        match &mut self.role {
            Role::Host(h) => h.core.events.pop(),
            Role::Guest(g) => g.core.events.pop(),
        }
    }

    /// Stores the newest sample of the local player. The session decides when a state is
    /// sent: 20 times a second while the player moves, 5 while still, and the vehicle at 20
    /// while driving. A sample with a position that is not finite or lies beyond 100 000
    /// units is refused with `BadArgument`.
    pub fn set_local_state(&mut self, now: Time, state: LocalState) -> Result<(), Error> {
        self.advance(now);
        let result = match &mut self.role {
            Role::Host(h) => h.core.sender.set(now, state),
            Role::Guest(g) => g.core.sender.set(now, state),
        };
        self.service();
        result
    }

    /// Sends a message. A guest can send everything except the host-only messages
    /// (`NotHost`); anything invalid is `BadArgument`; before the session is joined or
    /// after it ended the answer is `NotConnected`.
    pub fn send(&mut self, now: Time, msg: &Outgoing) -> Result<(), Error> {
        self.advance(now);
        let result = match &mut self.role {
            Role::Host(h) => h.send(msg),
            Role::Guest(g) => g.send(msg),
        };
        self.service();
        result
    }

    /// Adds a candidate path learned later, such as a direct address or the relay link a
    /// hub reported. On a guest it is handed to the transport, which probes it; a host
    /// accepts it and does nothing, because it learns a guest's paths from the packets
    /// that arrive on them.
    pub fn add_path(&mut self, now: Time, path: Path) -> Result<(), Error> {
        self.advance(now);
        match &mut self.role {
            Role::Host(h) if h.finished => Err(Error::NotConnected),
            Role::Host(_) => Ok(()),
            Role::Guest(g) => g.add_path(path),
        }
    }

    /// Leaves the session. A host tells every guest the session ended; a guest closes its
    /// connection. Keep draining `poll_transmit` so the closing packets go out.
    pub fn leave(&mut self, now: Time) {
        self.advance(now);
        match &mut self.role {
            Role::Host(h) => h.leave(),
            Role::Guest(g) => g.leave(),
        }
        self.service();
    }
}
