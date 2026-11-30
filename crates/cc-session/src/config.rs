use std::fmt;
use std::time::Duration;

use cc_wire::{validate_name, BodyType, Invite, Platform, SettingsFlags, MAX_PLAYERS};

use crate::error::Error;
use crate::playback::DEFAULT_DELAY;

/// Everything a session needs to know about the local installation and the session it
/// takes part in.
#[derive(Clone)]
pub struct SessionConfig {
    /// Pre-shared key derived from the invite.
    pub psk: [u8; 32],
    /// Room id derived from the invite.
    pub room_id: u64,
    /// Wire version this build speaks.
    pub wire_version: u16,
    /// Lowest wire version this build still speaks.
    pub min_wire: u16,
    /// Local player name, 1 to 24 bytes.
    pub name: String,
    /// Platform of the local game.
    pub platform: Platform,
    /// Content patch times 1000, or 0 for a tool without a game.
    pub game_patch: u16,
    /// The platform's own build string, informational.
    pub game_build: String,
    /// Mod version as major, minor, patch.
    pub mod_version: [u8; 3],
    /// Capability bits.
    pub caps: u64,
    /// Random value stored in the local configuration; a host remembers it to keep kicked
    /// players out.
    pub install_id: [u8; 16],
    /// Body type the local player wants to be shown with.
    pub body: BodyType,
    /// TweakDB character record the local player wants to be shown as, or 0.
    pub record: u64,
    /// Settings a hosted session starts with.
    pub settings: SettingsFlags,
    /// Players the hosted session allows, host included (at most `MAX_PLAYERS`).
    pub max_players: u8,
    /// How far behind the present remote players are drawn.
    pub playback_delay: Duration,
    /// Added to the caller's clock to form the `t_ms` this side stamps on its states. Any
    /// value is allowed; the receiver only uses differences.
    pub clock_origin: u32,
}

impl SessionConfig {
    /// A configuration for the session an invite names, with the protocol's defaults:
    /// current wire version, friendly fire off, host clock on, eight players, 120 ms
    /// playback delay.
    pub fn new(invite: &Invite, name: &str, platform: Platform, game_patch: u16) -> Self {
        Self {
            psk: invite.psk(),
            room_id: invite.room_id(),
            wire_version: cc_wire::WIRE_VERSION,
            min_wire: cc_wire::MIN_WIRE_VERSION,
            name: name.to_owned(),
            platform,
            game_patch,
            game_build: String::new(),
            mod_version: [0, 1, 0],
            caps: 0,
            install_id: [0; 16],
            body: BodyType::Unknown,
            record: 0,
            settings: SettingsFlags::HOST_CLOCK,
            max_players: MAX_PLAYERS,
            playback_delay: DEFAULT_DELAY,
            clock_origin: 0,
        }
    }

    pub(crate) fn check(&self) -> Result<(), Error> {
        validate_name(&self.name).map_err(|_| Error::BadName)?;
        if self.max_players < 2
            || self.max_players > MAX_PLAYERS
            || self.min_wire > self.wire_version
        {
            return Err(Error::BadArgument);
        }
        Ok(())
    }
}

impl fmt::Debug for SessionConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionConfig")
            .field("psk", &"<redacted>")
            .field("room_id", &self.room_id)
            .field("name", &self.name)
            .field("platform", &self.platform)
            .field("game_patch", &self.game_patch)
            .field("max_players", &self.max_players)
            .finish_non_exhaustive()
    }
}
