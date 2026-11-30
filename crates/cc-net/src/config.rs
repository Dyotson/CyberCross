use std::fmt;
use std::time::Duration;

use zeroize::Zeroize;

/// Settings of an [`Endpoint`](crate::Endpoint). The timing fields default to the values
/// in section 6 of the protocol; changing them is meant for tests.
#[derive(Clone)]
pub struct Config {
    /// Pre-shared key derived from the invite.
    pub psk: [u8; 32],
    /// Room id derived from the invite; part of the Noise prologue.
    pub room_id: u64,
    /// Wire version this side speaks; sent in `HS_INIT` and part of the prologue.
    pub wire_version: u16,
    /// Whether to answer incoming handshakes (host role). A guest-only endpoint sets
    /// this to false and ignores `HS_INIT` outright.
    pub listen: bool,
    /// Connections held at once (default 16).
    pub max_connections: usize,
    /// Handshakes waiting for the application's decision (default 16).
    pub max_pending_handshakes: usize,
    /// Pending handshakes per source path (default 4).
    pub max_pending_per_path: usize,
    /// Answered handshakes remembered so retransmitted `HS_INIT`s get the same reply
    /// (default 64).
    pub max_cached_responses: usize,
    /// First `HS_INIT` retransmission interval (default 250 ms).
    pub handshake_retransmit_initial: Duration,
    /// Longest `HS_INIT` retransmission interval (default 1 s).
    pub handshake_retransmit_max: Duration,
    /// How long a handshake may take on either side (default 10 s).
    pub handshake_timeout: Duration,
    /// How long an answered handshake stays in the retransmission cache (default 60 s).
    pub response_cache_ttl: Duration,
    /// Longest wait before acknowledging a packet that needs it (default 20 ms).
    pub ack_delay: Duration,
    /// Idle time before a `PING` is sent (default 1 s).
    pub keepalive_interval: Duration,
    /// Silence after which a connection is closed (default 15 s).
    pub idle_timeout: Duration,
    /// How long a path stays valid after an authenticated packet (default 5 s).
    pub path_valid_for: Duration,
    /// Silence on the active path after which another path is used (default 3 s).
    pub path_quiet_after: Duration,
    /// Probe interval for direct paths (default 1 s).
    pub probe_interval: Duration,
    /// Probe interval for the relay (default 5 s).
    pub relay_probe_interval: Duration,
    /// How long a newly learned direct path keeps being probed (default 30 s).
    pub direct_probe_window: Duration,
    /// Lower clamp of the retransmission timeout (default 100 ms).
    pub rto_min: Duration,
    /// Upper clamp of the retransmission timeout (default 2 s).
    pub rto_max: Duration,
    /// Retransmission timeout before the first round-trip sample (default 1 s).
    pub rto_initial: Duration,
    /// Events that may wait for the application (default 16384). Beyond this, unreliable
    /// messages are dropped and a reliable one closes the connection.
    pub max_pending_events: usize,
    /// Unreliable messages queued per connection; beyond this the oldest is dropped
    /// (default 256).
    pub max_unreliable_queue: usize,
}

impl Config {
    /// A configuration with the protocol's default timings.
    pub fn new(psk: [u8; 32], room_id: u64, wire_version: u16) -> Self {
        Config {
            psk,
            room_id,
            wire_version,
            listen: true,
            max_connections: 16,
            max_pending_handshakes: 16,
            max_pending_per_path: 4,
            max_cached_responses: 64,
            handshake_retransmit_initial: Duration::from_millis(250),
            handshake_retransmit_max: Duration::from_secs(1),
            handshake_timeout: Duration::from_secs(10),
            response_cache_ttl: Duration::from_secs(60),
            ack_delay: Duration::from_millis(20),
            keepalive_interval: Duration::from_secs(1),
            idle_timeout: Duration::from_secs(15),
            path_valid_for: Duration::from_secs(5),
            path_quiet_after: Duration::from_secs(3),
            probe_interval: Duration::from_secs(1),
            relay_probe_interval: Duration::from_secs(5),
            direct_probe_window: Duration::from_secs(30),
            rto_min: Duration::from_millis(100),
            rto_max: Duration::from_secs(2),
            rto_initial: Duration::from_secs(1),
            max_pending_events: 16384,
            max_unreliable_queue: 256,
        }
    }
}

impl Drop for Config {
    fn drop(&mut self) {
        self.psk.zeroize();
    }
}

impl fmt::Debug for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Config")
            .field("psk", &"<redacted>")
            .field("room_id", &self.room_id)
            .field("wire_version", &self.wire_version)
            .field("listen", &self.listen)
            .field("max_connections", &self.max_connections)
            .finish_non_exhaustive()
    }
}
