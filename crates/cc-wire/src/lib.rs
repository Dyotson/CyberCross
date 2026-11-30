//! CyberCross wire formats: session messages, invite codes and bounded binary codecs.
//!
//! Everything here follows `docs/PROTOCOL.md`. The crate performs no I/O, holds no state
//! and never panics on any input: every read is length checked and every failure is a
//! typed error.

mod codec;
mod enums;
mod handshake;
mod invite;
mod message;
mod text;

pub use codec::{quant, Reader, WireError, Writer};
pub use enums::{
    BodyType, CloseReason, HealthState, HitFlags, MoveState, Platform, PlayerFlags, SettingsFlags,
    WelcomeStatus,
};
pub use handshake::{Hello, Welcome};
pub use invite::{split_host_port, Invite, InviteError};
pub use message::{
    is_host_only, is_reliable, Decoded, Fire, Message, PlayerState, VehicleState, WorldTime,
};
pub use text::{validate_chat, validate_name, validate_text, TextError};

/// Wire version this build speaks.
pub const WIRE_VERSION: u16 = 1;
/// Lowest wire version this build still speaks.
pub const MIN_WIRE_VERSION: u16 = 1;
/// Players in one session, host included.
pub const MAX_PLAYERS: u8 = 8;
/// Player id of the host; guests use 2 to `MAX_PLAYERS`.
pub const HOST_ID: u8 = 1;
/// Default UDP port of a hub.
pub const DEFAULT_HUB_PORT: u16 = 27077;
/// Default UDP port of a host that is reached directly.
pub const DEFAULT_GAME_PORT: u16 = 27078;
/// Largest UDP datagram, outermost.
pub const MAX_DATAGRAM: usize = 1200;
/// Bytes the relay header adds in front of an inner datagram.
pub const RELAY_OVERHEAD: usize = 11;
/// Largest datagram that still fits inside a relay datagram.
pub const MAX_INNER_DATAGRAM: usize = MAX_DATAGRAM - RELAY_OVERHEAD;
/// Largest application message.
pub const MAX_MESSAGE: usize = 1024;
/// Longest player name in bytes.
pub const NAME_MAX: usize = 24;
/// Longest chat text in bytes.
pub const CHAT_MAX: usize = 200;
/// Longest game build string in `Hello`, in bytes.
pub const GAME_BUILD_MAX: usize = 32;
/// Largest absolute coordinate a position may carry.
pub const MAX_POSITION: f32 = 100_000.0;
/// Malformed messages from one peer before its connection is closed.
pub const MAX_STRIKES: u32 = 8;
