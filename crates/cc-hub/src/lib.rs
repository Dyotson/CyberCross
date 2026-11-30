//! CyberCross hub: rendezvous and relay server, plus the hub wire protocol used by clients.
//!
//! The crate has three layers that all work on plain byte slices and caller supplied time,
//! so none of them needs a socket to be tested:
//!
//! - [`proto`] encodes and decodes the hub requests, responses, `RELAY` envelope and `PUNCH`
//!   datagram of the wire protocol.
//! - [`client`] holds the state machines a game client drives to register a room as a host
//!   or to join one as a guest.
//! - [`server`] is the hub itself.
//!
//! [`udp`] is the thin socket loop the `cc-hub` binary uses to run a [`server::Hub`].

pub mod client;
pub mod proto;
pub mod server;
pub mod udp;
