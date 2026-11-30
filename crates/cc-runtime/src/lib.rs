//! CyberCross runtime: the layer between the C interface and the protocol crates.
//!
//! [`Client`] is the object behind `cybercross_core.h`, one method per function, with the
//! documented behaviour. It owns one network thread per session, which runs the session
//! from `cc-session`, the hub client state machines from `cc-hub` and the UDP sockets. The
//! game thread and the network thread meet in a small mutex-protected mailbox (newest local
//! state in, messages in, events and statistics out); remote players are played back from
//! the session's shared [`cc_session::Playback`] at the exact time of each `frame` call.
//!
//! Besides the client, the crate holds the pieces the core needs around it: the settings
//! file ([`config`]), the log file ([`logger`]), the clipboard ([`clipboard`]) and the
//! player-facing error texts ([`error_text`]).

#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

mod client;
pub mod clipboard;
pub mod config;
mod errors;
pub mod logger;
mod mailbox;
mod net;

pub use cc_session::abi;
pub use client::{version, Client, ClientParams, Diagnostics, LOG_FILE};
pub use errors::error_text;
pub use mailbox::{MAX_EVENTS, MAX_OUTGOING};
pub use net::NetOptions;

/// `CC_ABI_VERSION`: the version of the C interface this core implements.
pub const ABI_VERSION: u32 = 1;
