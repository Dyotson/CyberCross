use cc_wire::PlayerFlags;

use crate::abi;

/// The vehicle the local player drives, as the game reports it. Units are metres, metres
/// per second and radians per second.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LocalVehicle {
    /// TweakDB id of the vehicle.
    pub record: u64,
    /// World position.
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

impl Default for LocalVehicle {
    fn default() -> Self {
        Self {
            record: 0,
            pos: [0.0; 3],
            rot: [0.0, 0.0, 0.0, 1.0],
            vel: [0.0; 3],
            ang_vel: [0.0; 3],
            flags: 0,
            health: 100,
        }
    }
}

/// The newest sample of the local player. Units are metres, metres per second and degrees,
/// the same as the `CC_F_*` fields they mirror.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LocalState {
    /// World position.
    pub pos: [f32; 3],
    /// Velocity in metres per second.
    pub vel: [f32; 3],
    /// Heading in degrees, -180 to 180.
    pub yaw: f32,
    /// Pitch in degrees, -90 to 90.
    pub pitch: f32,
    /// `CC_PF_*` bits. The teleported bit is latched until a state has gone out.
    pub flags: u32,
    /// Health, 0 to 100.
    pub health: u32,
    /// `CC_MOVE_*` value.
    pub move_state: u32,
    /// Seat index, 255 on foot.
    pub seat: u32,
    /// The driven vehicle; sent only while the driving flag is set.
    pub vehicle: LocalVehicle,
}

impl Default for LocalState {
    fn default() -> Self {
        Self {
            pos: [0.0; 3],
            vel: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            flags: 0,
            health: 100,
            move_state: 0,
            seat: 255,
            vehicle: LocalVehicle::default(),
        }
    }
}

impl LocalState {
    /// Clears the bits that last for one commit only (the teleported flag). The layer that
    /// holds a `LocalState` between frames calls this after each `set_local_state`; the
    /// session has already latched the flag by then.
    pub fn clear_one_shot(&mut self) {
        self.flags &= !u32::from(PlayerFlags::TELEPORTED.bits());
    }

    /// Sets a float field by its `CC_F_*` id, as `cc_local_f32` does. Returns false for an
    /// id that is not a settable float field.
    pub fn set_f32(&mut self, field: u32, value: f32) -> bool {
        let v = &mut self.vehicle;
        let slot = match field {
            abi::F_POS_X => &mut self.pos[0],
            abi::F_POS_Y => &mut self.pos[1],
            abi::F_POS_Z => &mut self.pos[2],
            abi::F_VEL_X => &mut self.vel[0],
            abi::F_VEL_Y => &mut self.vel[1],
            abi::F_VEL_Z => &mut self.vel[2],
            abi::F_YAW => &mut self.yaw,
            abi::F_PITCH => &mut self.pitch,
            abi::F_VEH_POS_X => &mut v.pos[0],
            abi::F_VEH_POS_Y => &mut v.pos[1],
            abi::F_VEH_POS_Z => &mut v.pos[2],
            abi::F_VEH_ROT_I => &mut v.rot[0],
            abi::F_VEH_ROT_J => &mut v.rot[1],
            abi::F_VEH_ROT_K => &mut v.rot[2],
            abi::F_VEH_ROT_R => &mut v.rot[3],
            abi::F_VEH_VEL_X => &mut v.vel[0],
            abi::F_VEH_VEL_Y => &mut v.vel[1],
            abi::F_VEH_VEL_Z => &mut v.vel[2],
            abi::F_VEH_ANG_X => &mut v.ang_vel[0],
            abi::F_VEH_ANG_Y => &mut v.ang_vel[1],
            abi::F_VEH_ANG_Z => &mut v.ang_vel[2],
            _ => return false,
        };
        *slot = value;
        true
    }

    /// Sets an integer field by its `CC_F_*` id, as `cc_local_u32` does. Returns false for
    /// an id that is not a settable integer field.
    pub fn set_u32(&mut self, field: u32, value: u32) -> bool {
        match field {
            abi::F_FLAGS => {
                let bits = u16::try_from(value & 0xFFFF).unwrap_or(0);
                self.flags = u32::from(PlayerFlags::from_bits_truncate(bits).bits());
            }
            abi::F_HEALTH => self.health = value.min(100),
            abi::F_MOVE => self.move_state = value,
            abi::F_SEAT => self.seat = value,
            abi::F_VEH_FLAGS => self.vehicle.flags = value,
            abi::F_VEH_HEALTH => self.vehicle.health = value.min(100),
            _ => return false,
        }
        true
    }

    /// Sets a 64-bit field by its `CC_F_*` id, as `cc_local_u64` does. Returns false for
    /// an id that is not a settable 64-bit field.
    pub fn set_u64(&mut self, field: u32, value: u64) -> bool {
        match field {
            abi::F_VEH_RECORD => self.vehicle.record = value,
            _ => return false,
        }
        true
    }
}
