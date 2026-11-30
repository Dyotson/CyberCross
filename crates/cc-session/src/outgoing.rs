use cc_wire::{
    validate_chat, BodyType, Fire, HealthState, HitFlags, Message, SettingsFlags, WorldTime,
    MAX_PLAYERS, MAX_POSITION,
};

use crate::abi;
use crate::error::Error;

/// A message the game layer asks the session to send. One variant per `CC_OUT_*`.
#[derive(Debug, Clone, PartialEq)]
pub enum Outgoing {
    /// Chat text, 1 to 200 bytes.
    Chat {
        /// The text.
        text: String,
    },
    /// The local player equipped an item (the weapon in hand).
    Equip {
        /// Slot index.
        slot: u8,
        /// TweakDB id of the item.
        item: u64,
    },
    /// The local player fired a shot.
    Fire {
        /// Fire mode bits.
        flags: u8,
        /// TweakDB id of the weapon.
        weapon: u64,
        /// Muzzle position.
        origin: [f32; 3],
        /// Aimed-at position.
        target: [f32; 3],
    },
    /// The local player hit another player. Delivered only when friendly fire is on.
    Hit {
        /// Victim.
        target: u8,
        /// How the hit landed.
        flags: HitFlags,
        /// Damage, finite and not negative.
        damage: f32,
    },
    /// Health summary of the local player.
    Health {
        /// Percentage 0 to 100.
        percent: u8,
        /// Alive, downed or dead.
        state: HealthState,
    },
    /// The local player got into a vehicle.
    VehicleEnter {
        /// Seat index.
        seat: u8,
        /// TweakDB id of the vehicle.
        record: u64,
    },
    /// The local player left their vehicle.
    VehicleExit,
    /// The host's game time (host only).
    WorldTime {
        /// In-game seconds.
        game_seconds: u32,
        /// Weather record.
        weather: u64,
    },
    /// Remove a guest from the session (host only).
    Kick {
        /// The guest's id.
        target: u8,
    },
    /// Change the session settings (host only).
    Settings {
        /// Setting bits.
        flags: SettingsFlags,
    },
    /// A map marker.
    Marker {
        /// Marker kind.
        kind: u8,
        /// World position.
        pos: [f32; 3],
    },
    /// The local player's appearance changed.
    Appearance {
        /// Body type.
        body: BodyType,
        /// TweakDB character record, 0 for the default.
        record: u64,
    },
}

fn small(v: u32) -> Result<u8, Error> {
    u8::try_from(v).map_err(|_| Error::BadArgument)
}

impl Outgoing {
    /// The `CC_OUT_*` number.
    pub fn code(&self) -> i32 {
        match self {
            Self::Chat { .. } => abi::OUT_CHAT,
            Self::Equip { .. } => abi::OUT_EQUIP,
            Self::Fire { .. } => abi::OUT_FIRE,
            Self::Hit { .. } => abi::OUT_HIT,
            Self::Health { .. } => abi::OUT_HEALTH,
            Self::VehicleEnter { .. } => abi::OUT_VEHICLE_ENTER,
            Self::VehicleExit => abi::OUT_VEHICLE_EXIT,
            Self::WorldTime { .. } => abi::OUT_WORLD_TIME,
            Self::Kick { .. } => abi::OUT_KICK,
            Self::Settings { .. } => abi::OUT_SETTINGS,
            Self::Marker { .. } => abi::OUT_MARKER,
            Self::Appearance { .. } => abi::OUT_APPEARANCE,
        }
    }

    /// True for the messages only the host may send.
    pub fn is_host_only(&self) -> bool {
        matches!(
            self,
            Self::WorldTime { .. } | Self::Kick { .. } | Self::Settings { .. }
        )
    }

    /// Builds a message from the slots `cc_send_u32`, `cc_send_u64`, `cc_send_f32` and
    /// `cc_send_str` filled in, following the layouts in the header. Values that do not fit
    /// their wire field or name an undefined enum value are `BadArgument`.
    pub fn from_slots(
        code: i32,
        u32s: &[u32; abi::SLOTS_U32],
        u64s: &[u64; abi::SLOTS_U64],
        f32s: &[f32; abi::SLOTS_F32],
        text: &str,
    ) -> Result<Self, Error> {
        let [u0, u1, _, _] = *u32s;
        let [q0, _] = *u64s;
        let [f0, f1, f2, f3, f4, f5, _, _] = *f32s;
        Ok(match code {
            abi::OUT_CHAT => Self::Chat {
                text: text.to_owned(),
            },
            abi::OUT_EQUIP => Self::Equip {
                slot: small(u0)?,
                item: q0,
            },
            abi::OUT_FIRE => Self::Fire {
                flags: small(u0)?,
                weapon: q0,
                origin: [f0, f1, f2],
                target: [f3, f4, f5],
            },
            abi::OUT_HIT => Self::Hit {
                target: small(u0)?,
                flags: HitFlags::from_bits(small(u1)?).ok_or(Error::BadArgument)?,
                damage: f0,
            },
            abi::OUT_HEALTH => Self::Health {
                percent: small(u0)?,
                state: HealthState::from_wire(small(u1)?).ok_or(Error::BadArgument)?,
            },
            abi::OUT_VEHICLE_ENTER => Self::VehicleEnter {
                seat: small(u0)?,
                record: q0,
            },
            abi::OUT_VEHICLE_EXIT => Self::VehicleExit,
            abi::OUT_WORLD_TIME => Self::WorldTime {
                game_seconds: u0,
                weather: q0,
            },
            abi::OUT_KICK => Self::Kick { target: small(u0)? },
            abi::OUT_SETTINGS => Self::Settings {
                flags: SettingsFlags::from_bits(u0).ok_or(Error::BadArgument)?,
            },
            abi::OUT_MARKER => Self::Marker {
                kind: small(u0)?,
                pos: [f0, f1, f2],
            },
            abi::OUT_APPEARANCE => Self::Appearance {
                body: BodyType::from_wire(small(u0)?).ok_or(Error::BadArgument)?,
                record: q0,
            },
            _ => return Err(Error::BadArgument),
        })
    }

    /// Checks the values the wire encoder would also check, so a bad message is refused
    /// at the call and not later in a queue.
    pub(crate) fn validate(&self) -> Result<(), Error> {
        let finite = |p: &[f32; 3]| p.iter().all(|c| c.is_finite() && c.abs() <= MAX_POSITION);
        let ok = match self {
            Self::Chat { text } => validate_chat(text).is_ok(),
            Self::Fire { origin, target, .. } => finite(origin) && finite(target),
            Self::Hit { target, damage, .. } => {
                (1..=MAX_PLAYERS).contains(target) && damage.is_finite() && *damage >= 0.0
            }
            Self::Health { percent, .. } => *percent <= 100,
            Self::Kick { target } => (1..=MAX_PLAYERS).contains(target),
            Self::Marker { pos, .. } => finite(pos),
            _ => true,
        };
        if ok {
            Ok(())
        } else {
            Err(Error::BadArgument)
        }
    }
}

impl Outgoing {
    /// The wire message for this request, sent as player `id` at sender clock `t_ms`.
    /// `Kick` is not a message the host sends to anyone; it closes a connection.
    pub(crate) fn to_message(&self, id: u8, t_ms: u32) -> Option<Message> {
        Some(match self {
            Self::Chat { text } => Message::Chat {
                from: id,
                text: text.clone(),
            },
            Self::Equip { slot, item } => Message::Equip {
                id,
                slot: *slot,
                item: *item,
            },
            Self::Fire {
                flags,
                weapon,
                origin,
                target,
            } => Message::Fire(Fire {
                id,
                weapon: *weapon,
                origin: *origin,
                target: *target,
                flags: *flags,
            }),
            Self::Hit {
                target,
                flags,
                damage,
            } => Message::Hit {
                from: id,
                target: *target,
                damage: *damage,
                flags: *flags,
            },
            Self::Health { percent, state } => Message::Health {
                id,
                percent: *percent,
                state: *state,
            },
            Self::VehicleEnter { seat, record } => Message::VehicleEnter {
                id,
                record: *record,
                seat: *seat,
            },
            Self::VehicleExit => Message::VehicleExit { id },
            Self::WorldTime {
                game_seconds,
                weather,
            } => Message::WorldTime(WorldTime {
                t_ms,
                game_seconds: *game_seconds,
                weather: *weather,
            }),
            Self::Kick { .. } => return None,
            Self::Settings { flags } => Message::Settings { flags: *flags },
            Self::Marker { kind, pos } => Message::Marker {
                from: id,
                kind: *kind,
                pos: *pos,
            },
            Self::Appearance { body, record } => Message::Appearance {
                id,
                body: *body,
                record: *record,
            },
        })
    }
}
