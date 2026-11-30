use std::fmt;

use crate::abi;

/// Why a call failed or a session ended. Each variant maps to one `CC_ERR_*` number of the
/// C interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Error {
    /// There is no connected session to send on (`CC_ERR_NOT_INIT`).
    NotConnected,
    /// The local player name breaks the name rules (`CC_ERR_BAD_NAME`).
    BadName,
    /// No path to the host was given (`CC_ERR_NO_HUB`).
    NoPaths,
    /// The host did not answer in time (`CC_ERR_TIMEOUT`).
    Timeout,
    /// The host and this build share no wire version (`CC_ERR_WIRE_VERSION`).
    WireVersion,
    /// The host runs a different game patch (`CC_ERR_GAME_PATCH`).
    GamePatch,
    /// The session has no free place (`CC_ERR_FULL`).
    Full,
    /// The host removed this player, now or earlier in the session (`CC_ERR_KICKED`).
    Kicked,
    /// The host refused the player name (`CC_ERR_NAME_REJECTED`).
    NameRejected,
    /// The host ended the session (`CC_ERR_HOST_LEFT`).
    HostLeft,
    /// Nothing arrived from the host for too long (`CC_ERR_CONNECTION_LOST`).
    ConnectionLost,
    /// The other side broke the protocol (`CC_ERR_PROTOCOL`).
    Protocol,
    /// A value passed in is invalid (`CC_ERR_BAD_ARGUMENT`).
    BadArgument,
    /// The call is for the host only (`CC_ERR_NOT_HOST`).
    NotHost,
    /// An unexpected internal failure (`CC_ERR_INTERNAL`).
    Internal,
}

impl Error {
    /// The `CC_ERR_*` number.
    pub fn code(self) -> i32 {
        match self {
            Self::NotConnected => abi::ERR_NOT_INIT,
            Self::BadName => abi::ERR_BAD_NAME,
            Self::NoPaths => abi::ERR_NO_HUB,
            Self::Timeout => abi::ERR_TIMEOUT,
            Self::WireVersion => abi::ERR_WIRE_VERSION,
            Self::GamePatch => abi::ERR_GAME_PATCH,
            Self::Full => abi::ERR_FULL,
            Self::Kicked => abi::ERR_KICKED,
            Self::NameRejected => abi::ERR_NAME_REJECTED,
            Self::HostLeft => abi::ERR_HOST_LEFT,
            Self::ConnectionLost => abi::ERR_CONNECTION_LOST,
            Self::Protocol => abi::ERR_PROTOCOL,
            Self::BadArgument => abi::ERR_BAD_ARGUMENT,
            Self::NotHost => abi::ERR_NOT_HOST,
            Self::Internal => abi::ERR_INTERNAL,
        }
    }

    /// The error a `CC_ERR_*` number stands for, or `None` for `CC_OK` and for the numbers
    /// only the layers above this crate produce (sockets, hub, invite parsing).
    pub fn from_code(code: i32) -> Option<Self> {
        Some(match code {
            abi::ERR_NOT_INIT => Self::NotConnected,
            abi::ERR_BAD_NAME => Self::BadName,
            abi::ERR_NO_HUB => Self::NoPaths,
            abi::ERR_TIMEOUT => Self::Timeout,
            abi::ERR_WIRE_VERSION => Self::WireVersion,
            abi::ERR_GAME_PATCH => Self::GamePatch,
            abi::ERR_FULL => Self::Full,
            abi::ERR_KICKED => Self::Kicked,
            abi::ERR_NAME_REJECTED => Self::NameRejected,
            abi::ERR_HOST_LEFT => Self::HostLeft,
            abi::ERR_CONNECTION_LOST => Self::ConnectionLost,
            abi::ERR_PROTOCOL => Self::Protocol,
            abi::ERR_BAD_ARGUMENT => Self::BadArgument,
            abi::ERR_NOT_HOST => Self::NotHost,
            abi::ERR_INTERNAL => Self::Internal,
            _ => return None,
        })
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotConnected => "not connected to a session",
            Self::BadName => "the player name is not allowed",
            Self::NoPaths => "no address to reach the host",
            Self::Timeout => "the host did not answer",
            Self::WireVersion => "the host speaks an incompatible protocol version",
            Self::GamePatch => "the host runs a different game patch",
            Self::Full => "the session is full",
            Self::Kicked => "removed from the session by the host",
            Self::NameRejected => "the host rejected the player name",
            Self::HostLeft => "the host ended the session",
            Self::ConnectionLost => "the connection to the host was lost",
            Self::Protocol => "the other side broke the protocol",
            Self::BadArgument => "invalid argument",
            Self::NotHost => "only the host can do this",
            Self::Internal => "internal error",
        })
    }
}

impl std::error::Error for Error {}
