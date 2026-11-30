//! CyberCross secure reliable datagram transport (sans-IO).
//!
//! This crate implements section 6 of `docs/PROTOCOL.md`: the Noise handshake, encrypted
//! data packets, per-channel reliable ordered delivery and path management. It performs
//! no I/O, owns no threads and never reads a clock. The caller feeds it datagrams and the
//! current time, and drains datagrams to send and events to act on:
//!
//! ```text
//! endpoint.handle_datagram(now, path, bytes);   // for every datagram received
//! endpoint.handle_timeout(now);                 // when next_timeout() is reached
//! while let Some(t) = endpoint.poll_transmit(now) { socket.send(t) }
//! while let Some(e) = endpoint.poll_event()       { app.handle(e) }
//! ```
//!
//! Time is a [`Duration`](std::time::Duration) since an origin of the caller's choosing.
//! It must not go backwards; if it does, the endpoint keeps using the latest value it has
//! seen. A [`Path`] says where a datagram came from or has to go: a direct socket address
//! or a relay link. The relay envelope itself is the caller's business, but the endpoint
//! sizes every datagram so that it still fits `MAX_DATAGRAM` once wrapped.
//!
//! No input makes the endpoint panic: datagrams that are too short, fail authentication,
//! repeat an old counter or break the framing are dropped, or, once authenticated, close
//! the connection with a protocol error.

#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

mod config;
mod conn;
mod crypto;
mod endpoint;
mod error;
mod paths;
mod reliable;
mod replay;
mod rtt;
mod types;
mod wire;

pub use config::Config;
pub use endpoint::Endpoint;
pub use error::Error;
pub use types::{CloseReason, ConnId, Event, Path, Stats, Time, Token, Transmit};

/// Largest UDP datagram, outermost.
pub const MAX_DATAGRAM: usize = 1200;
/// Bytes the relay envelope adds in front of an inner datagram.
pub const RELAY_OVERHEAD: usize = 11;
/// Largest datagram that still fits inside a relay datagram.
pub const MAX_INNER_DATAGRAM: usize = MAX_DATAGRAM - RELAY_OVERHEAD;
/// Largest application message in bytes.
pub const MAX_MESSAGE: usize = 1024;
/// Number of reliable channels; valid channel numbers are `0..CHANNELS`.
pub const CHANNELS: usize = 4;
/// Largest `Hello` payload in bytes. A `Welcome` may be 4 bytes shorter, because the
/// response carries the host's connection id in front of it inside the same limit.
pub const MAX_HANDSHAKE_PAYLOAD: usize = 1024;
/// Reliable messages in flight per channel.
pub const RELIABLE_WINDOW: usize = 512;
/// Reliable messages a connection may hold before it is closed.
pub const MAX_QUEUED_MESSAGES: usize = 4096;
/// Reliable bytes a connection may hold before it is closed.
pub const MAX_QUEUED_BYTES: usize = 1 << 20;
/// Packets behind the highest received counter that are still checked for replay.
pub const REPLAY_WINDOW: usize = 2048;
