use cc_wire::{BodyType, HealthState, Platform};

use crate::abi;

/// The vehicle a remote player drives, interpolated to the instant asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VehicleView {
    /// TweakDB id of the vehicle.
    pub record: u64,
    /// World position in metres.
    pub pos: [f32; 3],
    /// Unit quaternion (i, j, k, r).
    pub rot: [f32; 4],
    /// Velocity in metres per second.
    pub vel: [f32; 3],
    /// Angular velocity in radians per second.
    pub ang_vel: [f32; 3],
    /// Vehicle status bits.
    pub flags: u32,
    /// Health, 0 to 100.
    pub health: u32,
}

/// A remote player at one instant: the interpolated state plus what the roster knows about
/// them. The getters take the `CC_F_*` ids of the C interface.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteView {
    /// Player id.
    pub id: u8,
    /// Display name.
    pub name: String,
    /// Platform the player runs on.
    pub platform: Platform,
    /// Body type the player asked for.
    pub body: BodyType,
    /// Requested character record, 0 for the default.
    pub record: u64,
    /// TweakDB id of the weapon in hand, 0 for none.
    pub weapon: u64,
    /// Alive, downed or dead, from the last `Health` message.
    pub health_state: HealthState,
    /// Round-trip time to that player in milliseconds, 0 when unknown.
    pub ping_ms: u32,
    /// True once at least one state has arrived.
    pub has_state: bool,
    /// Milliseconds since the last state arrived.
    pub age_ms: u32,
    /// True for exactly the frames in which the position jumped and must not be smoothed.
    pub snap: bool,
    /// World position in metres.
    pub pos: [f32; 3],
    /// Velocity in metres per second.
    pub vel: [f32; 3],
    /// Heading in degrees, -180 to 180.
    pub yaw: f32,
    /// Pitch in degrees.
    pub pitch: f32,
    /// `CC_PF_*` bits; the teleported bit is never set here, `snap` carries it.
    pub flags: u32,
    /// Health, 0 to 100.
    pub health: u32,
    /// `CC_MOVE_*` value.
    pub move_state: u32,
    /// Seat index, 255 on foot.
    pub seat: u32,
    /// The driven vehicle while fresh vehicle state exists.
    pub vehicle: Option<VehicleView>,
}

impl RemoteView {
    /// A float field by its `CC_F_*` id; unknown ids and absent vehicles read as 0.
    pub fn f32_field(&self, field: u32) -> f32 {
        let veh = self.vehicle.unwrap_or(VehicleView {
            record: 0,
            pos: [0.0; 3],
            rot: [0.0; 4],
            vel: [0.0; 3],
            ang_vel: [0.0; 3],
            flags: 0,
            health: 0,
        });
        match field {
            abi::F_POS_X => self.pos[0],
            abi::F_POS_Y => self.pos[1],
            abi::F_POS_Z => self.pos[2],
            abi::F_VEL_X => self.vel[0],
            abi::F_VEL_Y => self.vel[1],
            abi::F_VEL_Z => self.vel[2],
            abi::F_YAW => self.yaw,
            abi::F_PITCH => self.pitch,
            abi::F_SPEED => self.vel[0].hypot(self.vel[1]),
            abi::F_VEH_POS_X => veh.pos[0],
            abi::F_VEH_POS_Y => veh.pos[1],
            abi::F_VEH_POS_Z => veh.pos[2],
            abi::F_VEH_ROT_I => veh.rot[0],
            abi::F_VEH_ROT_J => veh.rot[1],
            abi::F_VEH_ROT_K => veh.rot[2],
            abi::F_VEH_ROT_R => veh.rot[3],
            abi::F_VEH_VEL_X => veh.vel[0],
            abi::F_VEH_VEL_Y => veh.vel[1],
            abi::F_VEH_VEL_Z => veh.vel[2],
            abi::F_VEH_ANG_X => veh.ang_vel[0],
            abi::F_VEH_ANG_Y => veh.ang_vel[1],
            abi::F_VEH_ANG_Z => veh.ang_vel[2],
            _ => 0.0,
        }
    }

    /// An integer field by its `CC_F_*` id; unknown ids read as 0.
    pub fn u32_field(&self, field: u32) -> u32 {
        match field {
            abi::F_FLAGS => self.flags,
            abi::F_HEALTH => self.health,
            abi::F_MOVE => self.move_state,
            abi::F_SEAT => self.seat,
            abi::F_PLATFORM => u32::from(self.platform.to_wire()),
            abi::F_PING_MS => self.ping_ms,
            abi::F_BODY => u32::from(self.body.to_wire()),
            abi::F_AGE_MS => self.age_ms,
            abi::F_HAS_STATE => u32::from(self.has_state),
            abi::F_SNAP => u32::from(self.snap),
            abi::F_HEALTH_STATE => u32::from(self.health_state.to_wire()),
            abi::F_VEH_VALID => u32::from(self.vehicle.is_some()),
            abi::F_VEH_FLAGS => self.vehicle.map_or(0, |v| v.flags),
            abi::F_VEH_HEALTH => self.vehicle.map_or(0, |v| v.health),
            _ => 0,
        }
    }

    /// A 64-bit field by its `CC_F_*` id; unknown ids read as 0.
    pub fn u64_field(&self, field: u32) -> u64 {
        match field {
            abi::F_WEAPON => self.weapon,
            abi::F_RECORD => self.record,
            abi::F_VEH_RECORD => self.vehicle.map_or(0, |v| v.record),
            _ => 0,
        }
    }

    /// A string field by its `CC_F_*` id; unknown ids read as empty.
    pub fn str_field(&self, field: u32) -> &str {
        match field {
            abi::F_NAME => &self.name,
            _ => "",
        }
    }
}
