use std::fmt;
use std::net::SocketAddr;
use std::time::Duration;

use crate::{MAX_DATAGRAM, RELAY_OVERHEAD};

/// Monotonic time since an origin chosen by the caller.
pub type Time = Duration;

/// A way to reach the peer.
///
/// The endpoint only compares paths and prefers direct ones over relayed ones. It never
/// opens sockets or builds relay envelopes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Path {
    /// A UDP address reached without a relay.
    Direct(SocketAddr),
    /// The hub relay, identified by the link number the hub assigned.
    Relay(u16),
}

impl Path {
    /// Whether this is a direct address.
    pub fn is_direct(&self) -> bool {
        matches!(self, Path::Direct(_))
    }

    /// Bytes the caller wraps around every datagram sent on this path.
    pub fn overhead(&self) -> usize {
        match self {
            Path::Direct(_) => 0,
            Path::Relay(_) => RELAY_OVERHEAD,
        }
    }

    /// Largest datagram the endpoint will produce for this path.
    pub fn max_datagram(&self) -> usize {
        MAX_DATAGRAM.saturating_sub(self.overhead())
    }
}

/// A datagram the caller has to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transmit {
    /// Where to send it. For [`Path::Relay`] the caller adds the relay envelope.
    pub path: Path,
    /// The datagram, without any relay envelope. At most `path.max_datagram()` bytes.
    pub data: Vec<u8>,
}

/// Identifies a connection for as long as it lives. It is the id the peer addresses its
/// packets to, so it is unique within one endpoint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ConnId(pub(crate) u32);

impl ConnId {
    /// The raw value, for logging.
    pub fn as_u32(&self) -> u32 {
        self.0
    }
}

impl fmt::Display for ConnId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:08x}", self.0)
    }
}

/// Names a handshake that is waiting for the application's decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Token(pub(crate) u64);

/// Why a connection ended. The numbers are the wire values of `CLOSE`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloseReason {
    /// Orderly shutdown.
    Normal,
    /// Nothing valid arrived for too long, or a handshake went unanswered.
    Timeout,
    /// The peer broke the protocol. Unknown wire values also map here.
    ProtocolError,
    /// The host removed the player.
    Kicked,
    /// The host ended the session.
    SessionEnded,
    /// A queue limit was exceeded.
    Overflow,
}

impl CloseReason {
    /// The value carried in a `CLOSE` frame.
    pub fn to_wire(self) -> u8 {
        match self {
            CloseReason::Normal => 0,
            CloseReason::Timeout => 1,
            CloseReason::ProtocolError => 2,
            CloseReason::Kicked => 3,
            CloseReason::SessionEnded => 4,
            CloseReason::Overflow => 5,
        }
    }

    /// Decodes a `CLOSE` frame value; anything unknown is treated as a protocol error.
    pub fn from_wire(value: u8) -> Self {
        match value {
            0 => CloseReason::Normal,
            1 => CloseReason::Timeout,
            3 => CloseReason::Kicked,
            4 => CloseReason::SessionEnded,
            5 => CloseReason::Overflow,
            _ => CloseReason::ProtocolError,
        }
    }
}

/// Something the application has to react to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A guest with the right invite wants to join (host side). Answer with
    /// [`Endpoint::accept`](crate::Endpoint::accept) or
    /// [`Endpoint::reject`](crate::Endpoint::reject).
    Incoming {
        /// Handle to pass back when answering.
        token: Token,
        /// The decrypted `Hello` payload.
        hello: Vec<u8>,
        /// The wire version the guest announced; it is authenticated, so the host can
        /// still answer a newer or older guest with a rejecting `Welcome`.
        wire_version: u16,
        /// Where the handshake arrived from.
        path: Path,
    },
    /// The connection is usable. On the guest this carries the `Welcome` payload; on the
    /// host it fires when the guest's first authenticated packet arrives and the payload
    /// is empty.
    Connected {
        /// The connection.
        conn: ConnId,
        /// The `Welcome` payload (guest) or empty (host).
        payload: Vec<u8>,
    },
    /// The host refused the join (guest side). The payload is its `Welcome`.
    Rejected {
        /// The `Welcome` payload.
        payload: Vec<u8>,
    },
    /// An application message arrived.
    Message {
        /// The connection.
        conn: ConnId,
        /// Whether it travelled on a reliable channel.
        reliable: bool,
        /// The reliable channel, or 0 for unreliable messages.
        channel: u8,
        /// The message bytes.
        data: Vec<u8>,
    },
    /// The best path to the peer changed.
    PathChanged {
        /// The connection.
        conn: ConnId,
        /// The path now used for sending.
        path: Path,
    },
    /// The connection is gone.
    Closed {
        /// The connection.
        conn: ConnId,
        /// Why.
        reason: CloseReason,
        /// True when the peer sent the `CLOSE`, false when this side decided.
        by_peer: bool,
    },
}

/// A snapshot of one connection's counters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stats {
    /// Smoothed round-trip time, once a sample exists.
    pub rtt: Option<Duration>,
    /// The path packets are currently sent on, or `None` while all known paths are used.
    pub path: Option<Path>,
    /// Datagram bytes received for this connection (authenticated packets only).
    pub bytes_in: u64,
    /// Datagram bytes sent for this connection.
    pub bytes_out: u64,
    /// Smoothed fraction of reliable packets that were lost, 0.0 to 1.0.
    pub loss: f32,
    /// Authenticated packets received.
    pub packets_in: u64,
    /// Packets sent.
    pub packets_out: u64,
    /// Packets dropped because their counter was replayed or too old.
    pub dropped_replay: u64,
    /// Packets dropped because authentication failed.
    pub dropped_auth: u64,
    /// Unreliable messages dropped because the application was not draining events.
    pub dropped_messages: u64,
}
