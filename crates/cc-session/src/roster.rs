use cc_wire::{BodyType, HealthState, Message, Platform};

/// How a player is announced: the facts `PeerJoined` carries.
#[derive(Debug, Clone)]
pub(crate) struct PeerRecord {
    pub(crate) platform: Platform,
    pub(crate) name: String,
    pub(crate) body: BodyType,
    pub(crate) record: u64,
}

impl PeerRecord {
    pub(crate) fn joined(&self, id: u8) -> Message {
        Message::PeerJoined {
            id,
            platform: self.platform,
            name: self.name.clone(),
            body: self.body,
            record: self.record,
        }
    }
}

/// Whether an `Equip` slot is the weapon in hand, the only slot that is held for late
/// joiners and reported as a player's weapon.
pub(crate) fn is_weapon_slot(slot: u8) -> bool {
    u32::from(slot) == crate::abi::SLOT_WEAPON
}

/// The last reliable state a player announced, kept to bring late joiners up to date.
#[derive(Debug, Clone, Default)]
pub(crate) struct Held {
    pub(crate) equip: Option<(u8, u64)>,
    pub(crate) health: Option<(u8, HealthState)>,
    pub(crate) vehicle: Option<(u64, u8)>,
    pub(crate) appearance: Option<(BodyType, u64)>,
}

impl Held {
    /// The messages that restate what is held for player `id`: `Equip`, `Health`,
    /// `VehicleEnter`, `Appearance`, in that order.
    pub(crate) fn messages(&self, id: u8) -> Vec<Message> {
        let mut out = Vec::new();
        if let Some((slot, item)) = self.equip {
            out.push(Message::Equip { id, slot, item });
        }
        if let Some((percent, state)) = self.health {
            out.push(Message::Health { id, percent, state });
        }
        if let Some((record, seat)) = self.vehicle {
            out.push(Message::VehicleEnter { id, record, seat });
        }
        if let Some((body, record)) = self.appearance {
            out.push(Message::Appearance { id, body, record });
        }
        out
    }
}
