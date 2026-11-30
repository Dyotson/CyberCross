//! CyberCross session logic: the host and guest sides of sections 7 and 8 of
//! `docs/PROTOCOL.md`, and the playback of remote players.
//!
//! The crate does no I/O, starts no threads and reads no clock. A [`Session`] takes
//! datagrams, time and local input and yields datagrams, [`Event`]s and, through a shared
//! [`Playback`], the state of every remote player, so the whole protocol is tested with a
//! simulated network. See the crate README for the driving loop.
//!
//! Nothing a peer sends can make the session panic: every message is decoded with
//! `cc-wire`'s bounded readers, every table is capped, and arithmetic on peer-supplied
//! numbers saturates or wraps on purpose.

#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

pub mod abi;
mod config;
mod core;
mod error;
mod event;
mod guest;
mod host;
mod limits;
mod local;
mod outgoing;
mod playback;
mod roster;
mod sender;
mod session;
mod view;

pub use config::SessionConfig;
pub use error::Error;
pub use event::{Event, EventSlots, PathKind, SessionState};
pub use local::{LocalState, LocalVehicle};
pub use outgoing::Outgoing;
pub use playback::{
    PeerInfo, Playback, SharedPlayback, BUFFER, DEFAULT_DELAY, MAX_DELAY, MAX_EXTRAPOLATION,
    OFFSET_WINDOW, SNAP_DISTANCE, VEHICLE_FRESH,
};
pub use session::{Footprint, Session, SessionStats};
pub use view::{RemoteView, VehicleView};
