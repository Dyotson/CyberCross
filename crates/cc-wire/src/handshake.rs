use crate::codec::{Reader, WireError, Writer};
use crate::enums::{BodyType, Platform, SettingsFlags, WelcomeStatus};
use crate::text::{validate_info, validate_name};
use crate::{GAME_BUILD_MAX, MAX_PLAYERS, NAME_MAX};

const MAGIC: &[u8; 4] = b"CCX1";

/// The guest's opening payload, carried in the first Noise message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hello {
    /// Wire version the guest wants to speak.
    pub wire_version: u16,
    /// Lowest wire version the guest still speaks.
    pub min_wire: u16,
    /// Mod version as major, minor, patch.
    pub mod_version: [u8; 3],
    /// Platform of the guest.
    pub platform: Platform,
    /// Content patch times 1000, or 0 for tools without a game.
    pub game_patch: u16,
    /// Platform-specific build string, informational.
    pub game_build: String,
    /// Capability bits.
    pub caps: u64,
    /// Random value stored in the guest's local configuration.
    pub install_id: [u8; 16],
    /// Display name.
    pub name: String,
    /// Body type the guest wants to be shown with.
    pub body: BodyType,
    /// TweakDB character record, or 0 for the default.
    pub record: u64,
}

impl Hello {
    /// Serialises the payload.
    pub fn encode(&self) -> Result<Vec<u8>, WireError> {
        let mut w = Writer::new();
        w.bytes(MAGIC)?;
        w.u16(self.wire_version)?;
        w.u16(self.min_wire)?;
        if self.min_wire > self.wire_version {
            return Err(WireError::OutOfRange("min_wire"));
        }
        w.bytes(&self.mod_version)?;
        w.u8(self.platform.to_wire())?;
        w.u16(self.game_patch)?;
        validate_info(&self.game_build, GAME_BUILD_MAX)?;
        w.str8(&self.game_build, GAME_BUILD_MAX)?;
        w.u64(self.caps)?;
        w.bytes(&self.install_id)?;
        validate_name(&self.name)?;
        w.str8(&self.name, NAME_MAX)?;
        w.u8(self.body.to_wire())?;
        w.u64(self.record)?;
        Ok(w.into_bytes())
    }

    /// Parses and validates the payload.
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        let mut r = Reader::new(buf);
        if &r.array::<4>()? != MAGIC {
            return Err(WireError::BadMagic);
        }
        let wire_version = r.u16()?;
        let min_wire = r.u16()?;
        if min_wire > wire_version {
            return Err(WireError::OutOfRange("min_wire"));
        }
        let mod_version = r.array()?;
        let platform = Platform::from_wire(r.u8()?).ok_or(WireError::BadEnum("platform"))?;
        let game_patch = r.u16()?;
        let game_build = r.str8(GAME_BUILD_MAX)?.to_owned();
        validate_info(&game_build, GAME_BUILD_MAX)?;
        let caps = r.u64()?;
        let install_id = r.array()?;
        let name = r.str8(NAME_MAX)?.to_owned();
        validate_name(&name)?;
        let body = BodyType::from_wire(r.u8()?).ok_or(WireError::BadEnum("body"))?;
        let record = r.u64()?;
        r.finish()?;
        Ok(Self {
            wire_version,
            min_wire,
            mod_version,
            platform,
            game_patch,
            game_build,
            caps,
            install_id,
            name,
            body,
            record,
        })
    }
}

/// The host's answer, carried in the second Noise message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Welcome {
    /// Outcome of the join attempt.
    pub status: WelcomeStatus,
    /// Wire version of the host.
    pub wire_version: u16,
    /// Content patch of the host times 1000.
    pub game_patch: u16,
    /// Id assigned to the guest (2 to 8); zero when not accepted.
    pub your_id: u8,
    /// Player limit of the session.
    pub max_players: u8,
    /// Host settings in force.
    pub settings: SettingsFlags,
    /// Display name of the host. May be empty when the status is not `Accepted`.
    pub host_name: String,
}

impl Welcome {
    fn check(&self) -> Result<(), WireError> {
        if self.status == WelcomeStatus::Accepted {
            if !(2..=MAX_PLAYERS).contains(&self.your_id) {
                return Err(WireError::BadId(self.your_id));
            }
            if !(1..=MAX_PLAYERS).contains(&self.max_players) {
                return Err(WireError::OutOfRange("max_players"));
            }
            validate_name(&self.host_name)?;
        } else if !self.host_name.is_empty() {
            validate_name(&self.host_name)?;
        }
        Ok(())
    }

    /// Serialises the payload.
    pub fn encode(&self) -> Result<Vec<u8>, WireError> {
        self.check()?;
        let mut w = Writer::new();
        w.u8(self.status.to_wire())?;
        w.u16(self.wire_version)?;
        w.u16(self.game_patch)?;
        w.u8(self.your_id)?;
        w.u8(self.max_players)?;
        w.u32(self.settings.bits())?;
        w.str8(&self.host_name, NAME_MAX)?;
        Ok(w.into_bytes())
    }

    /// Parses and validates the payload.
    pub fn decode(buf: &[u8]) -> Result<Self, WireError> {
        let mut r = Reader::new(buf);
        let status = WelcomeStatus::from_wire(r.u8()?).ok_or(WireError::BadEnum("status"))?;
        let wire_version = r.u16()?;
        let game_patch = r.u16()?;
        let your_id = r.u8()?;
        let max_players = r.u8()?;
        let settings = SettingsFlags::from_bits(r.u32()?).ok_or(WireError::BadEnum("settings"))?;
        let host_name = r.str8(NAME_MAX)?.to_owned();
        r.finish()?;
        let w = Self {
            status,
            wire_version,
            game_patch,
            your_id,
            max_players,
            settings,
            host_name,
        };
        w.check()?;
        Ok(w)
    }
}
