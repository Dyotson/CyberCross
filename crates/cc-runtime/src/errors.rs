//! Text for the `CC_ERR_*` codes, written for the player.

use cc_session::abi;

/// English text for an error code. Unknown codes get a generic line.
pub fn error_text(code: i32) -> &'static str {
    match code {
        abi::OK => "No error.",
        abi::ERR_NOT_INIT => "CyberCross is not ready, or there is no active session.",
        abi::ERR_BAD_INVITE => "That is not a valid invite. Check that you copied all of it.",
        abi::ERR_BAD_NAME => {
            "That player name is not allowed. Use 1 to 24 characters without control characters."
        }
        abi::ERR_BUSY => "You are already hosting or in a session. Leave it first.",
        abi::ERR_SOCKET => {
            "CyberCross could not open a network port. Another program or a firewall may be blocking it."
        }
        abi::ERR_NO_HUB => {
            "The invite does not say where to find the host, and no default hub is set in the CyberCross settings."
        }
        abi::ERR_HUB_UNREACHABLE => {
            "Could not reach the hub or the host's address. Check the invite and your internet connection."
        }
        abi::ERR_ROOM_NOT_FOUND => {
            "The hub does not know this session. Check the invite and that the host is still online."
        }
        abi::ERR_TIMEOUT => {
            "The host did not answer. Check the invite and that the host is running and reachable."
        }
        abi::ERR_WIRE_VERSION => {
            "The host runs an incompatible CyberCross version. Both players need the same version."
        }
        abi::ERR_GAME_PATCH => "The host is running a different game patch.",
        abi::ERR_FULL => "The session is full.",
        abi::ERR_KICKED => "The host removed you from the session.",
        abi::ERR_NAME_REJECTED => "The host did not accept your player name. Choose another one.",
        abi::ERR_HOST_LEFT => "The host ended the session.",
        abi::ERR_CONNECTION_LOST => "The connection to the host was lost.",
        abi::ERR_PROTOCOL => {
            "The other side sent data CyberCross does not accept, so the connection was closed."
        }
        abi::ERR_BAD_ARGUMENT => "A value was not valid.",
        abi::ERR_NOT_HOST => "Only the host can do that.",
        abi::ERR_INTERNAL => {
            "CyberCross hit an unexpected problem. Details are in cybercross.log."
        }
        _ => "Unknown error.",
    }
}
