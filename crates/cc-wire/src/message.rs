use crate::codec::{check_finite, Reader, WireError, Writer};
use crate::enums::{
    BodyType, CloseReason, HealthState, HitFlags, MoveState, Platform, PlayerFlags, SettingsFlags,
};
use crate::text::{validate_chat, validate_name};
use crate::{CHAT_MAX, MAX_MESSAGE, NAME_MAX};

mod ty {
    pub const PEER_JOINED: u8 = 0x01;
    pub const PEER_LEFT: u8 = 0x02;
    pub const CHAT: u8 = 0x03;
    pub const EQUIP: u8 = 0x04;
    pub const HIT: u8 = 0x06;
    pub const HEALTH: u8 = 0x07;
    pub const VEHICLE_ENTER: u8 = 0x08;
    pub const VEHICLE_EXIT: u8 = 0x09;
    pub const KICK: u8 = 0x0A;
    pub const SETTINGS: u8 = 0x0B;
    pub const MARKER: u8 = 0x0C;
    pub const APPEARANCE: u8 = 0x0D;
    pub const PLAYER_STATE: u8 = 0x20;
    pub const VEHICLE_STATE: u8 = 0x21;
    pub const WORLD_TIME: u8 = 0x22;
    pub const FIRE: u8 = 0x23;
}

/// Quaternions are sent as 4 x i16 scaled by 32767; a sender whose squared length strays
/// further than this from one is not sending a rotation.
const QUAT_NORM2_RANGE: (f32, f32) = (0.75, 1.25);

/// Reliable messages travel on channel 0, types `0x01` to `0x1F`.
pub fn is_reliable(msg_type: u8) -> bool {
    (0x01..=0x1F).contains(&msg_type)
}

/// Messages only the host may send: `PeerJoined`, `PeerLeft`, `Kick`, `Settings` and
/// `WorldTime`.
pub fn is_host_only(msg_type: u8) -> bool {
    matches!(
        msg_type,
        ty::PEER_JOINED | ty::PEER_LEFT | ty::KICK | ty::SETTINGS | ty::WORLD_TIME
    )
}

/// Unreliable `PlayerState`, sent about 20 times a second. Quantised fields are kept in wire units; see `quant`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerState {
    /// Player the state belongs to.
    pub id: u8,
    /// Sender clock in milliseconds, wrapping.
    pub t_ms: u32,
    /// Status bits.
    pub flags: PlayerFlags,
    /// World position.
    pub pos: [f32; 3],
    /// Velocity in cm/s.
    pub vel: [i16; 3],
    /// Yaw in degrees scaled by 32768/180.
    pub yaw: i16,
    /// Pitch in degrees scaled by 32768/180.
    pub pitch: i16,
    /// Health, 0 to 255 for 0 to 100 percent.
    pub health: u8,
    /// Locomotion state.
    pub move_state: MoveState,
    /// Seat index, `0xFF` on foot.
    pub seat: u8,
}

/// Unreliable `VehicleState`. Quantised fields are kept in wire units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VehicleState {
    /// Player that drives the vehicle.
    pub owner: u8,
    /// Sender clock in milliseconds, wrapping.
    pub t_ms: u32,
    /// TweakDB vehicle record.
    pub record: u64,
    /// World position.
    pub pos: [f32; 3],
    /// Unit quaternion (i, j, k, r) scaled by 32767.
    pub rot: [i16; 4],
    /// Velocity in cm/s.
    pub vel: [i16; 3],
    /// Angular velocity in hundredths of a radian per second.
    pub ang_vel: [i16; 3],
    /// Vehicle status bits.
    pub flags: u8,
    /// Health, 0 to 255.
    pub health: u8,
}

/// Unreliable `WorldTime`, sent by the host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorldTime {
    /// Host clock in milliseconds.
    pub t_ms: u32,
    /// In-game seconds.
    pub game_seconds: u32,
    /// Weather record.
    pub weather: u64,
}

/// Unreliable `Fire`: a shot.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fire {
    /// Shooter.
    pub id: u8,
    /// Weapon record.
    pub weapon: u64,
    /// Muzzle position.
    pub origin: [f32; 3],
    /// Aimed-at position.
    pub target: [f32; 3],
    /// Fire mode bits.
    pub flags: u8,
}

/// Every session message of sections 7.2 and 7.3.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// A player entered the session (host only).
    PeerJoined {
        /// The new player.
        id: u8,
        /// Their platform.
        platform: Platform,
        /// Display name.
        name: String,
        /// Body type.
        body: BodyType,
        /// Character record or 0.
        record: u64,
    },
    /// A player left the session (host only).
    PeerLeft {
        /// The player that left.
        id: u8,
        /// Why.
        reason: CloseReason,
    },
    /// Chat text.
    Chat {
        /// Author.
        from: u8,
        /// Text, 1 to 200 bytes.
        text: String,
    },
    /// An item was equipped.
    Equip {
        /// Player.
        id: u8,
        /// Slot index.
        slot: u8,
        /// Item record.
        item: u64,
    },
    /// Damage dealt to another player.
    Hit {
        /// Attacker.
        from: u8,
        /// Victim.
        target: u8,
        /// Damage, finite and not negative.
        damage: f32,
        /// How the hit landed.
        flags: HitFlags,
    },
    /// Health summary.
    Health {
        /// Player.
        id: u8,
        /// Percentage, 0 to 100.
        percent: u8,
        /// Alive, downed or dead.
        state: HealthState,
    },
    /// A player got into a vehicle.
    VehicleEnter {
        /// Player.
        id: u8,
        /// Vehicle record.
        record: u64,
        /// Seat index.
        seat: u8,
    },
    /// A player left their vehicle.
    VehicleExit {
        /// Player.
        id: u8,
    },
    /// Remove a player (host only).
    Kick {
        /// The player to remove.
        target: u8,
    },
    /// Session settings (host only).
    Settings {
        /// Setting bits.
        flags: SettingsFlags,
    },
    /// A map marker.
    Marker {
        /// Who placed it.
        from: u8,
        /// Marker kind.
        kind: u8,
        /// World position.
        pos: [f32; 3],
    },
    /// A player's appearance changed.
    Appearance {
        /// Player.
        id: u8,
        /// Body type.
        body: BodyType,
        /// Character record or 0.
        record: u64,
    },
    /// See [`PlayerState`].
    PlayerState(PlayerState),
    /// See [`VehicleState`].
    VehicleState(VehicleState),
    /// See [`WorldTime`].
    WorldTime(WorldTime),
    /// See [`Fire`].
    Fire(Fire),
}

/// Result of decoding a message.
#[derive(Debug, Clone, PartialEq)]
pub enum Decoded {
    /// A valid message.
    Message(Message),
    /// A type this build does not know; ignore it, no strike.
    Unknown(u8),
    /// A known type that failed to decode; earns a strike.
    Malformed(WireError),
}

fn bad<T>(what: &'static str) -> Result<T, WireError> {
    Err(WireError::BadEnum(what))
}

fn check_quat(q: [i16; 4]) -> Result<[i16; 4], WireError> {
    let n2: f32 = q
        .iter()
        .map(|&c| {
            let f = f32::from(c) / 32767.0;
            f * f
        })
        .sum();
    if n2 < QUAT_NORM2_RANGE.0 || n2 > QUAT_NORM2_RANGE.1 {
        return Err(WireError::OutOfRange("rotation"));
    }
    Ok(q)
}

fn check_damage(d: f32) -> Result<f32, WireError> {
    if check_finite(d)? < 0.0 {
        return Err(WireError::OutOfRange("damage"));
    }
    Ok(d)
}

fn check_percent(p: u8) -> Result<u8, WireError> {
    if p > 100 {
        return Err(WireError::OutOfRange("percent"));
    }
    Ok(p)
}

impl Message {
    /// The type byte of this message.
    pub fn msg_type(&self) -> u8 {
        match self {
            Self::PeerJoined { .. } => ty::PEER_JOINED,
            Self::PeerLeft { .. } => ty::PEER_LEFT,
            Self::Chat { .. } => ty::CHAT,
            Self::Equip { .. } => ty::EQUIP,
            Self::Hit { .. } => ty::HIT,
            Self::Health { .. } => ty::HEALTH,
            Self::VehicleEnter { .. } => ty::VEHICLE_ENTER,
            Self::VehicleExit { .. } => ty::VEHICLE_EXIT,
            Self::Kick { .. } => ty::KICK,
            Self::Settings { .. } => ty::SETTINGS,
            Self::Marker { .. } => ty::MARKER,
            Self::Appearance { .. } => ty::APPEARANCE,
            Self::PlayerState(_) => ty::PLAYER_STATE,
            Self::VehicleState(_) => ty::VEHICLE_STATE,
            Self::WorldTime(_) => ty::WORLD_TIME,
            Self::Fire(_) => ty::FIRE,
        }
    }

    /// True for messages sent in reliable frames.
    pub fn is_reliable(&self) -> bool {
        is_reliable(self.msg_type())
    }

    /// True for messages only the host may send.
    pub fn is_host_only(&self) -> bool {
        is_host_only(self.msg_type())
    }

    /// The id of the player this message speaks for (`id`, `from` or `owner`), if it has
    /// such a field.
    pub fn sender(&self) -> Option<u8> {
        match self {
            Self::Chat { from, .. } | Self::Hit { from, .. } | Self::Marker { from, .. } => {
                Some(*from)
            }
            Self::Equip { id, .. }
            | Self::Health { id, .. }
            | Self::VehicleEnter { id, .. }
            | Self::VehicleExit { id }
            | Self::Appearance { id, .. } => Some(*id),
            Self::PlayerState(s) => Some(s.id),
            Self::VehicleState(s) => Some(s.owner),
            Self::Fire(f) => Some(f.id),
            Self::PeerJoined { .. }
            | Self::PeerLeft { .. }
            | Self::Kick { .. }
            | Self::Settings { .. }
            | Self::WorldTime(_) => None,
        }
    }

    /// Overwrites the sender field, as the host does before using or forwarding a guest's
    /// message. Returns false, leaving the message untouched, when the type has no sender
    /// field.
    pub fn set_sender(&mut self, sender: u8) -> bool {
        match self {
            Self::Chat { from, .. } | Self::Hit { from, .. } | Self::Marker { from, .. } => {
                *from = sender;
            }
            Self::Equip { id, .. }
            | Self::Health { id, .. }
            | Self::VehicleEnter { id, .. }
            | Self::VehicleExit { id }
            | Self::Appearance { id, .. } => *id = sender,
            Self::PlayerState(s) => s.id = sender,
            Self::VehicleState(s) => s.owner = sender,
            Self::Fire(f) => f.id = sender,
            Self::PeerJoined { .. }
            | Self::PeerLeft { .. }
            | Self::Kick { .. }
            | Self::Settings { .. }
            | Self::WorldTime(_) => return false,
        }
        true
    }

    /// Serialises the message, applying the same rules the decoder enforces.
    pub fn encode(&self) -> Result<Vec<u8>, WireError> {
        let mut w = Writer::with_limit(MAX_MESSAGE);
        w.u8(self.msg_type())?;
        match self {
            Self::PeerJoined {
                id,
                platform,
                name,
                body,
                record,
            } => {
                w.id(*id)?;
                w.u8(platform.to_wire())?;
                validate_name(name)?;
                w.str8(name, NAME_MAX)?;
                w.u8(body.to_wire())?;
                w.u64(*record)?;
            }
            Self::PeerLeft { id, reason } => {
                w.id(*id)?;
                w.u8(reason.to_wire())?;
            }
            Self::Chat { from, text } => {
                w.id(*from)?;
                validate_chat(text)?;
                w.str8(text, CHAT_MAX)?;
            }
            Self::Equip { id, slot, item } => {
                w.id(*id)?;
                w.u8(*slot)?;
                w.u64(*item)?;
            }
            Self::Hit {
                from,
                target,
                damage,
                flags,
            } => {
                w.id(*from)?;
                w.id(*target)?;
                w.f32(check_damage(*damage)?)?;
                w.u8(flags.bits())?;
            }
            Self::Health { id, percent, state } => {
                w.id(*id)?;
                w.u8(check_percent(*percent)?)?;
                w.u8(state.to_wire())?;
            }
            Self::VehicleEnter { id, record, seat } => {
                w.id(*id)?;
                w.u64(*record)?;
                w.u8(*seat)?;
            }
            Self::VehicleExit { id } => w.id(*id)?,
            Self::Kick { target } => w.id(*target)?,
            Self::Settings { flags } => w.u32(flags.bits())?,
            Self::Marker { from, kind, pos } => {
                w.id(*from)?;
                w.u8(*kind)?;
                w.pos(*pos)?;
            }
            Self::Appearance { id, body, record } => {
                w.id(*id)?;
                w.u8(body.to_wire())?;
                w.u64(*record)?;
            }
            Self::PlayerState(s) => {
                w.id(s.id)?;
                w.u32(s.t_ms)?;
                w.u16(s.flags.bits())?;
                w.pos(s.pos)?;
                w.i16x3(s.vel)?;
                w.i16(s.yaw)?;
                w.i16(s.pitch)?;
                w.u8(s.health)?;
                w.u8(s.move_state.to_wire())?;
                w.u8(s.seat)?;
                w.u8(0)?;
            }
            Self::VehicleState(s) => {
                w.id(s.owner)?;
                w.u32(s.t_ms)?;
                w.u64(s.record)?;
                w.pos(s.pos)?;
                for c in check_quat(s.rot)? {
                    w.i16(c)?;
                }
                w.i16x3(s.vel)?;
                w.i16x3(s.ang_vel)?;
                w.u8(s.flags)?;
                w.u8(s.health)?;
            }
            Self::WorldTime(t) => {
                w.u32(t.t_ms)?;
                w.u32(t.game_seconds)?;
                w.u64(t.weather)?;
            }
            Self::Fire(f) => {
                w.id(f.id)?;
                w.u64(f.weapon)?;
                w.pos(f.origin)?;
                w.pos(f.target)?;
                w.u8(f.flags)?;
            }
        }
        Ok(w.into_bytes())
    }

    /// Decodes one message. Unknown types are reported as such so the caller can ignore
    /// them; anything else that is wrong is `Malformed`.
    pub fn decode(buf: &[u8]) -> Decoded {
        if buf.len() > MAX_MESSAGE {
            return Decoded::Malformed(WireError::TooLarge);
        }
        let mut r = Reader::new(buf);
        let msg_type = match r.u8() {
            Ok(t) => t,
            Err(e) => return Decoded::Malformed(e),
        };
        match Self::decode_body(msg_type, r) {
            Ok(Some(m)) => Decoded::Message(m),
            Ok(None) => Decoded::Unknown(msg_type),
            Err(e) => Decoded::Malformed(e),
        }
    }

    fn decode_body(msg_type: u8, mut r: Reader<'_>) -> Result<Option<Self>, WireError> {
        let msg = match msg_type {
            ty::PEER_JOINED => {
                let id = r.id()?;
                let platform =
                    Platform::from_wire(r.u8()?).ok_or(WireError::BadEnum("platform"))?;
                let name = r.str8(NAME_MAX)?.to_owned();
                validate_name(&name)?;
                let body = BodyType::from_wire(r.u8()?).ok_or(WireError::BadEnum("body"))?;
                let record = r.u64()?;
                Self::PeerJoined {
                    id,
                    platform,
                    name,
                    body,
                    record,
                }
            }
            ty::PEER_LEFT => Self::PeerLeft {
                id: r.id()?,
                reason: CloseReason::from_wire(r.u8()?).ok_or(WireError::BadEnum("reason"))?,
            },
            ty::CHAT => {
                let from = r.id()?;
                let text = r.str8(CHAT_MAX)?.to_owned();
                validate_chat(&text)?;
                Self::Chat { from, text }
            }
            ty::EQUIP => Self::Equip {
                id: r.id()?,
                slot: r.u8()?,
                item: r.u64()?,
            },
            ty::HIT => Self::Hit {
                from: r.id()?,
                target: r.id()?,
                damage: check_damage(r.f32()?)?,
                flags: match HitFlags::from_bits(r.u8()?) {
                    Some(f) => f,
                    None => return bad("hit flags"),
                },
            },
            ty::HEALTH => Self::Health {
                id: r.id()?,
                percent: check_percent(r.u8()?)?,
                state: HealthState::from_wire(r.u8()?).ok_or(WireError::BadEnum("state"))?,
            },
            ty::VEHICLE_ENTER => Self::VehicleEnter {
                id: r.id()?,
                record: r.u64()?,
                seat: r.u8()?,
            },
            ty::VEHICLE_EXIT => Self::VehicleExit { id: r.id()? },
            ty::KICK => Self::Kick { target: r.id()? },
            ty::SETTINGS => Self::Settings {
                flags: match SettingsFlags::from_bits(r.u32()?) {
                    Some(f) => f,
                    None => return bad("settings flags"),
                },
            },
            ty::MARKER => Self::Marker {
                from: r.id()?,
                kind: r.u8()?,
                pos: r.pos()?,
            },
            ty::APPEARANCE => Self::Appearance {
                id: r.id()?,
                body: BodyType::from_wire(r.u8()?).ok_or(WireError::BadEnum("body"))?,
                record: r.u64()?,
            },
            ty::PLAYER_STATE => {
                let id = r.id()?;
                let t_ms = r.u32()?;
                let flags =
                    PlayerFlags::from_bits(r.u16()?).ok_or(WireError::BadEnum("player flags"))?;
                let pos = r.pos()?;
                let vel = r.i16x3()?;
                let yaw = r.i16()?;
                let pitch = r.i16()?;
                let health = r.u8()?;
                let move_state = MoveState::from_wire(r.u8()?).ok_or(WireError::BadEnum("move"))?;
                let seat = r.u8()?;
                let _reserved = r.u8()?;
                Self::PlayerState(PlayerState {
                    id,
                    t_ms,
                    flags,
                    pos,
                    vel,
                    yaw,
                    pitch,
                    health,
                    move_state,
                    seat,
                })
            }
            ty::VEHICLE_STATE => Self::VehicleState(VehicleState {
                owner: r.id()?,
                t_ms: r.u32()?,
                record: r.u64()?,
                pos: r.pos()?,
                rot: check_quat([r.i16()?, r.i16()?, r.i16()?, r.i16()?])?,
                vel: r.i16x3()?,
                ang_vel: r.i16x3()?,
                flags: r.u8()?,
                health: r.u8()?,
            }),
            ty::WORLD_TIME => Self::WorldTime(WorldTime {
                t_ms: r.u32()?,
                game_seconds: r.u32()?,
                weather: r.u64()?,
            }),
            ty::FIRE => Self::Fire(Fire {
                id: r.id()?,
                weapon: r.u64()?,
                origin: r.pos()?,
                target: r.pos()?,
                flags: r.u8()?,
            }),
            _ => return Ok(None),
        };
        r.finish()?;
        Ok(Some(msg))
    }
}
