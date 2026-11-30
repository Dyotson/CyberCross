use std::fmt;

/// Why a call into the endpoint was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// No such connection, or it has already closed.
    UnknownConnection,
    /// The connection is still handshaking.
    NotConnected,
    /// The message is longer than `MAX_MESSAGE`.
    MessageTooLarge,
    /// Channel number is not below `CHANNELS`.
    InvalidChannel,
    /// The reliable queue exceeded its limits; the connection has been closed.
    Overflow,
    /// An outbound connection is already in progress or established.
    Busy,
    /// `connect` was called without candidate paths.
    NoPaths,
    /// A handshake payload is longer than `MAX_HANDSHAKE_PAYLOAD`.
    PayloadTooLarge,
    /// The token does not name a pending handshake (it was answered or has expired).
    UnknownToken,
    /// The endpoint already holds its maximum number of connections.
    ConnectionLimit,
    /// The cryptographic layer failed (random source unavailable or handshake error).
    Crypto,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Error::UnknownConnection => "unknown or closed connection",
            Error::NotConnected => "connection is not established yet",
            Error::MessageTooLarge => "message exceeds the maximum size",
            Error::InvalidChannel => "invalid reliable channel",
            Error::Overflow => "reliable queue overflow, connection closed",
            Error::Busy => "an outbound connection already exists",
            Error::NoPaths => "no candidate paths",
            Error::PayloadTooLarge => "handshake payload too large",
            Error::UnknownToken => "unknown or expired handshake token",
            Error::ConnectionLimit => "connection limit reached",
            Error::Crypto => "cryptographic failure",
        };
        f.write_str(text)
    }
}

impl std::error::Error for Error {}
