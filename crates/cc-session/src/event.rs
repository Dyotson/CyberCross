use cc_wire::{BodyType, CloseReason, HealthState, HitFlags, Platform, SettingsFlags};

use crate::abi;
use crate::error::Error;

/// Lifecycle state, `CC_STATE_*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SessionState {
    /// No session.
    Offline,
    /// A join is in progress, or the host is starting.
    Connecting,
    /// Hosting a session.
    Hosting,
    /// Joined to a host.
    Joined,
}

impl SessionState {
    /// The `CC_STATE_*` number.
    pub fn code(self) -> i32 {
        match self {
            Self::Offline => abi::STATE_OFFLINE,
            Self::Connecting => abi::STATE_CONNECTING,
            Self::Hosting => abi::STATE_HOSTING,
            Self::Joined => abi::STATE_JOINED,
        }
    }
}

/// How the connection to a peer is carried, `CC_EV_PATH` and `CC_STAT_PATH`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PathKind {
    /// Straight to the peer's address.
    Direct,
    /// Through the hub relay.
    Relayed,
}

impl PathKind {
    /// 1 for direct, 2 for relayed.
    pub fn code(self) -> u32 {
        match self {
            Self::Direct => 1,
            Self::Relayed => 2,
        }
    }
}

/// Something the game layer has to react to. One variant per `CC_EV_*`.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The session state changed. Raised by a guest when the join succeeds
    /// (`Joined`) or when it ends (`Offline` with the reason). A host raises no state
    /// events; whoever created the session knows when it started and when it was left.
    State {
        /// The new state.
        state: SessionState,
        /// Why, when the session ended because of a failure.
        error: Option<Error>,
    },
    /// A player is in the session. Never raised for the local player.
    PeerJoined {
        /// Player id.
        id: u8,
        /// Platform of the player.
        platform: Platform,
        /// Body type the player asked for.
        body: BodyType,
        /// True when the player was already in the session when the local one joined.
        already_present: bool,
        /// Requested character record, 0 for the default.
        record: u64,
        /// Display name.
        name: String,
    },
    /// A player left the session.
    PeerLeft {
        /// Player id.
        id: u8,
        /// Why the connection ended.
        reason: CloseReason,
        /// Display name the player had.
        name: String,
    },
    /// Chat text.
    Chat {
        /// Author.
        from: u8,
        /// Text.
        text: String,
    },
    /// A player equipped an item; for the playback this is the weapon in hand.
    Equip {
        /// Player id.
        id: u8,
        /// Slot index.
        slot: u8,
        /// TweakDB id of the item.
        item: u64,
    },
    /// A player fired a shot.
    Fire {
        /// Shooter.
        id: u8,
        /// Fire mode bits.
        flags: u8,
        /// TweakDB id of the weapon.
        weapon: u64,
        /// Muzzle position.
        origin: [f32; 3],
        /// Aimed-at position.
        target: [f32; 3],
    },
    /// The local player was hit.
    Hit {
        /// Attacker.
        from: u8,
        /// How the hit landed.
        flags: HitFlags,
        /// Damage.
        damage: f32,
    },
    /// Health summary of a player.
    Health {
        /// Player id.
        id: u8,
        /// Percentage 0 to 100.
        percent: u8,
        /// Alive, downed or dead.
        state: HealthState,
    },
    /// A player got into a vehicle.
    VehicleEnter {
        /// Player id.
        id: u8,
        /// Seat index.
        seat: u8,
        /// TweakDB id of the vehicle.
        record: u64,
    },
    /// A player left their vehicle.
    VehicleExit {
        /// Player id.
        id: u8,
    },
    /// The host's game time.
    WorldTime {
        /// In-game seconds.
        game_seconds: u32,
        /// Weather record.
        weather: u64,
    },
    /// The session settings, raised on a guest when the host announces them.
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
        /// Player id.
        id: u8,
        /// Body type.
        body: BodyType,
        /// Character record, 0 for the default.
        record: u64,
    },
    /// The path to a peer changed.
    Path {
        /// The peer: the host's id on a guest, the guest's id on the host.
        peer: u8,
        /// Direct or relayed.
        kind: PathKind,
    },
}

/// An event laid out the way `cc_event_u32`, `cc_event_u64`, `cc_event_f32` and
/// `cc_event_str` read it. Slots a type does not define are zero.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EventSlots {
    /// The `CC_EV_*` type.
    pub code: i32,
    /// `cc_event_u32` slots.
    pub u32s: [u32; abi::SLOTS_U32],
    /// `cc_event_u64` slots.
    pub u64s: [u64; abi::SLOTS_U64],
    /// `cc_event_f32` slots.
    pub f32s: [f32; abi::SLOTS_F32],
    /// `cc_event_str`.
    pub text: String,
}

impl Event {
    /// The `CC_EV_*` number.
    pub fn code(&self) -> i32 {
        match self {
            Self::State { .. } => abi::EV_STATE,
            Self::PeerJoined { .. } => abi::EV_PEER_JOINED,
            Self::PeerLeft { .. } => abi::EV_PEER_LEFT,
            Self::Chat { .. } => abi::EV_CHAT,
            Self::Equip { .. } => abi::EV_EQUIP,
            Self::Fire { .. } => abi::EV_FIRE,
            Self::Hit { .. } => abi::EV_HIT,
            Self::Health { .. } => abi::EV_HEALTH,
            Self::VehicleEnter { .. } => abi::EV_VEHICLE_ENTER,
            Self::VehicleExit { .. } => abi::EV_VEHICLE_EXIT,
            Self::WorldTime { .. } => abi::EV_WORLD_TIME,
            Self::Settings { .. } => abi::EV_SETTINGS,
            Self::Marker { .. } => abi::EV_MARKER,
            Self::Appearance { .. } => abi::EV_APPEARANCE,
            Self::Path { .. } => abi::EV_PATH,
        }
    }

    /// The slot layout the header documents for this event.
    pub fn slots(&self) -> EventSlots {
        let mut s = EventSlots {
            code: self.code(),
            ..EventSlots::default()
        };
        match self {
            Self::State { state, error } => {
                s.u32s = [
                    state.code() as u32,
                    error.map_or(0, |e| e.code() as u32),
                    0,
                    0,
                ];
            }
            Self::PeerJoined {
                id,
                platform,
                body,
                already_present,
                record,
                name,
            } => {
                s.u32s = [
                    u32::from(*id),
                    u32::from(platform.to_wire()),
                    u32::from(body.to_wire()),
                    u32::from(*already_present),
                ];
                s.u64s[0] = *record;
                s.text = name.clone();
            }
            Self::PeerLeft { id, reason, name } => {
                s.u32s = [u32::from(*id), u32::from(reason.to_wire()), 0, 0];
                s.text = name.clone();
            }
            Self::Chat { from, text } => {
                s.u32s[0] = u32::from(*from);
                s.text = text.clone();
            }
            Self::Equip { id, slot, item } => {
                s.u32s = [u32::from(*id), u32::from(*slot), 0, 0];
                s.u64s[0] = *item;
            }
            Self::Fire {
                id,
                flags,
                weapon,
                origin,
                target,
            } => {
                s.u32s = [u32::from(*id), u32::from(*flags), 0, 0];
                s.u64s[0] = *weapon;
                s.f32s = [
                    origin[0], origin[1], origin[2], target[0], target[1], target[2], 0.0, 0.0,
                ];
            }
            Self::Hit {
                from,
                flags,
                damage,
            } => {
                s.u32s = [u32::from(*from), u32::from(flags.bits()), 0, 0];
                s.f32s[0] = *damage;
            }
            Self::Health { id, percent, state } => {
                s.u32s = [
                    u32::from(*id),
                    u32::from(*percent),
                    u32::from(state.to_wire()),
                    0,
                ];
            }
            Self::VehicleEnter { id, seat, record } => {
                s.u32s = [u32::from(*id), u32::from(*seat), 0, 0];
                s.u64s[0] = *record;
            }
            Self::VehicleExit { id } => s.u32s[0] = u32::from(*id),
            Self::WorldTime {
                game_seconds,
                weather,
            } => {
                s.u32s[0] = *game_seconds;
                s.u64s[0] = *weather;
            }
            Self::Settings { flags } => s.u32s[0] = flags.bits(),
            Self::Marker { from, kind, pos } => {
                s.u32s = [u32::from(*from), u32::from(*kind), 0, 0];
                s.f32s = [pos[0], pos[1], pos[2], 0.0, 0.0, 0.0, 0.0, 0.0];
            }
            Self::Appearance { id, body, record } => {
                s.u32s = [u32::from(*id), u32::from(body.to_wire()), 0, 0];
                s.u64s[0] = *record;
            }
            Self::Path { peer, kind } => {
                s.u32s = [u32::from(*peer), kind.code(), 0, 0];
            }
        }
        s
    }
}
