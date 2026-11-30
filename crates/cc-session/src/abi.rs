//! Numeric ids of the C interface (`cybercross_core.h`), so the layer that implements the
//! header does not have to repeat them. Names follow the header without the `CC_` prefix.

/// `CC_PLATFORM_WINDOWS`.
pub const PLATFORM_WINDOWS: u32 = 1;
/// `CC_PLATFORM_LINUX`.
pub const PLATFORM_LINUX: u32 = 2;
/// `CC_PLATFORM_MACOS`.
pub const PLATFORM_MACOS: u32 = 3;
/// `CC_PLATFORM_HEADLESS`.
pub const PLATFORM_HEADLESS: u32 = 4;

/// `CC_PF_IN_VEHICLE`.
pub const PF_IN_VEHICLE: u32 = 0x0001;
/// `CC_PF_CROUCHING`.
pub const PF_CROUCHING: u32 = 0x0002;
/// `CC_PF_SPRINTING`.
pub const PF_SPRINTING: u32 = 0x0004;
/// `CC_PF_AIMING`.
pub const PF_AIMING: u32 = 0x0008;
/// `CC_PF_WEAPON_DRAWN`.
pub const PF_WEAPON_DRAWN: u32 = 0x0010;
/// `CC_PF_IN_AIR`.
pub const PF_IN_AIR: u32 = 0x0020;
/// `CC_PF_SWIMMING`.
pub const PF_SWIMMING: u32 = 0x0040;
/// `CC_PF_DOWNED`.
pub const PF_DOWNED: u32 = 0x0080;
/// `CC_PF_DEAD`.
pub const PF_DEAD: u32 = 0x0100;
/// `CC_PF_DRIVING`.
pub const PF_DRIVING: u32 = 0x0200;
/// `CC_PF_IN_COMBAT`.
pub const PF_IN_COMBAT: u32 = 0x0400;
/// `CC_PF_IN_MENU`.
pub const PF_IN_MENU: u32 = 0x0800;
/// `CC_PF_IN_SCENE`.
pub const PF_IN_SCENE: u32 = 0x1000;
/// `CC_PF_TELEPORTED`.
pub const PF_TELEPORTED: u32 = 0x2000;

/// `CC_SLOT_WEAPON`: the equipment slot of the weapon in hand.
pub const SLOT_WEAPON: u32 = 0;

/// `CC_MOVE_IDLE`.
pub const MOVE_IDLE: u32 = 0;
/// `CC_MOVE_WALK`.
pub const MOVE_WALK: u32 = 1;
/// `CC_MOVE_JOG`.
pub const MOVE_JOG: u32 = 2;
/// `CC_MOVE_SPRINT`.
pub const MOVE_SPRINT: u32 = 3;
/// `CC_MOVE_CROUCH_WALK`.
pub const MOVE_CROUCH_WALK: u32 = 4;
/// `CC_MOVE_SLIDE`.
pub const MOVE_SLIDE: u32 = 5;
/// `CC_MOVE_CLIMB`.
pub const MOVE_CLIMB: u32 = 6;
/// `CC_MOVE_FALL`.
pub const MOVE_FALL: u32 = 7;

/// `CC_STATE_OFFLINE`.
pub const STATE_OFFLINE: i32 = 0;
/// `CC_STATE_CONNECTING`.
pub const STATE_CONNECTING: i32 = 1;
/// `CC_STATE_HOSTING`.
pub const STATE_HOSTING: i32 = 2;
/// `CC_STATE_JOINED`.
pub const STATE_JOINED: i32 = 3;

/// `CC_OK`.
pub const OK: i32 = 0;
/// `CC_ERR_NOT_INIT`.
pub const ERR_NOT_INIT: i32 = 1;
/// `CC_ERR_BAD_INVITE`.
pub const ERR_BAD_INVITE: i32 = 2;
/// `CC_ERR_BAD_NAME`.
pub const ERR_BAD_NAME: i32 = 3;
/// `CC_ERR_BUSY`.
pub const ERR_BUSY: i32 = 4;
/// `CC_ERR_SOCKET`.
pub const ERR_SOCKET: i32 = 5;
/// `CC_ERR_NO_HUB`.
pub const ERR_NO_HUB: i32 = 6;
/// `CC_ERR_HUB_UNREACHABLE`.
pub const ERR_HUB_UNREACHABLE: i32 = 7;
/// `CC_ERR_ROOM_NOT_FOUND`.
pub const ERR_ROOM_NOT_FOUND: i32 = 8;
/// `CC_ERR_TIMEOUT`.
pub const ERR_TIMEOUT: i32 = 9;
/// `CC_ERR_WIRE_VERSION`.
pub const ERR_WIRE_VERSION: i32 = 10;
/// `CC_ERR_GAME_PATCH`.
pub const ERR_GAME_PATCH: i32 = 11;
/// `CC_ERR_FULL`.
pub const ERR_FULL: i32 = 12;
/// `CC_ERR_KICKED`.
pub const ERR_KICKED: i32 = 13;
/// `CC_ERR_NAME_REJECTED`.
pub const ERR_NAME_REJECTED: i32 = 14;
/// `CC_ERR_HOST_LEFT`.
pub const ERR_HOST_LEFT: i32 = 15;
/// `CC_ERR_CONNECTION_LOST`.
pub const ERR_CONNECTION_LOST: i32 = 16;
/// `CC_ERR_PROTOCOL`.
pub const ERR_PROTOCOL: i32 = 17;
/// `CC_ERR_BAD_ARGUMENT`.
pub const ERR_BAD_ARGUMENT: i32 = 18;
/// `CC_ERR_NOT_HOST`.
pub const ERR_NOT_HOST: i32 = 19;
/// `CC_ERR_INTERNAL`.
pub const ERR_INTERNAL: i32 = 20;

/// `CC_F_POS_X`.
pub const F_POS_X: u32 = 1;
/// `CC_F_POS_Y`.
pub const F_POS_Y: u32 = 2;
/// `CC_F_POS_Z`.
pub const F_POS_Z: u32 = 3;
/// `CC_F_VEL_X`.
pub const F_VEL_X: u32 = 4;
/// `CC_F_VEL_Y`.
pub const F_VEL_Y: u32 = 5;
/// `CC_F_VEL_Z`.
pub const F_VEL_Z: u32 = 6;
/// `CC_F_YAW`.
pub const F_YAW: u32 = 7;
/// `CC_F_PITCH`.
pub const F_PITCH: u32 = 8;
/// `CC_F_SPEED`.
pub const F_SPEED: u32 = 9;
/// `CC_F_FLAGS`.
pub const F_FLAGS: u32 = 16;
/// `CC_F_HEALTH`.
pub const F_HEALTH: u32 = 17;
/// `CC_F_MOVE`.
pub const F_MOVE: u32 = 18;
/// `CC_F_SEAT`.
pub const F_SEAT: u32 = 19;
/// `CC_F_WEAPON`.
pub const F_WEAPON: u32 = 32;
/// `CC_F_PLATFORM`.
pub const F_PLATFORM: u32 = 48;
/// `CC_F_PING_MS`.
pub const F_PING_MS: u32 = 49;
/// `CC_F_BODY`.
pub const F_BODY: u32 = 50;
/// `CC_F_AGE_MS`.
pub const F_AGE_MS: u32 = 51;
/// `CC_F_HAS_STATE`.
pub const F_HAS_STATE: u32 = 52;
/// `CC_F_SNAP`.
pub const F_SNAP: u32 = 53;
/// `CC_F_HEALTH_STATE`.
pub const F_HEALTH_STATE: u32 = 54;
/// `CC_F_RECORD`.
pub const F_RECORD: u32 = 56;
/// `CC_F_NAME`.
pub const F_NAME: u32 = 64;
/// `CC_F_VEH_VALID`.
pub const F_VEH_VALID: u32 = 80;
/// `CC_F_VEH_RECORD`.
pub const F_VEH_RECORD: u32 = 81;
/// `CC_F_VEH_POS_X`.
pub const F_VEH_POS_X: u32 = 82;
/// `CC_F_VEH_POS_Y`.
pub const F_VEH_POS_Y: u32 = 83;
/// `CC_F_VEH_POS_Z`.
pub const F_VEH_POS_Z: u32 = 84;
/// `CC_F_VEH_ROT_I`.
pub const F_VEH_ROT_I: u32 = 85;
/// `CC_F_VEH_ROT_J`.
pub const F_VEH_ROT_J: u32 = 86;
/// `CC_F_VEH_ROT_K`.
pub const F_VEH_ROT_K: u32 = 87;
/// `CC_F_VEH_ROT_R`.
pub const F_VEH_ROT_R: u32 = 88;
/// `CC_F_VEH_VEL_X`.
pub const F_VEH_VEL_X: u32 = 89;
/// `CC_F_VEH_VEL_Y`.
pub const F_VEH_VEL_Y: u32 = 90;
/// `CC_F_VEH_VEL_Z`.
pub const F_VEH_VEL_Z: u32 = 91;
/// `CC_F_VEH_ANG_X`.
pub const F_VEH_ANG_X: u32 = 92;
/// `CC_F_VEH_ANG_Y`.
pub const F_VEH_ANG_Y: u32 = 93;
/// `CC_F_VEH_ANG_Z`.
pub const F_VEH_ANG_Z: u32 = 94;
/// `CC_F_VEH_FLAGS`.
pub const F_VEH_FLAGS: u32 = 95;
/// `CC_F_VEH_HEALTH`.
pub const F_VEH_HEALTH: u32 = 96;

/// `CC_EV_NONE`.
pub const EV_NONE: i32 = 0;
/// `CC_EV_STATE`.
pub const EV_STATE: i32 = 1;
/// `CC_EV_PEER_JOINED`.
pub const EV_PEER_JOINED: i32 = 2;
/// `CC_EV_PEER_LEFT`.
pub const EV_PEER_LEFT: i32 = 3;
/// `CC_EV_CHAT`.
pub const EV_CHAT: i32 = 4;
/// `CC_EV_EQUIP`.
pub const EV_EQUIP: i32 = 5;
/// `CC_EV_FIRE`.
pub const EV_FIRE: i32 = 6;
/// `CC_EV_HIT`.
pub const EV_HIT: i32 = 7;
/// `CC_EV_HEALTH`.
pub const EV_HEALTH: i32 = 8;
/// `CC_EV_VEHICLE_ENTER`.
pub const EV_VEHICLE_ENTER: i32 = 9;
/// `CC_EV_VEHICLE_EXIT`.
pub const EV_VEHICLE_EXIT: i32 = 10;
/// `CC_EV_WORLD_TIME`.
pub const EV_WORLD_TIME: i32 = 11;
/// `CC_EV_SETTINGS`.
pub const EV_SETTINGS: i32 = 12;
/// `CC_EV_MARKER`.
pub const EV_MARKER: i32 = 13;
/// `CC_EV_APPEARANCE`.
pub const EV_APPEARANCE: i32 = 14;
/// `CC_EV_PATH`.
pub const EV_PATH: i32 = 15;

/// `CC_OUT_CHAT`.
pub const OUT_CHAT: i32 = 1;
/// `CC_OUT_EQUIP`.
pub const OUT_EQUIP: i32 = 2;
/// `CC_OUT_FIRE`.
pub const OUT_FIRE: i32 = 3;
/// `CC_OUT_HIT`.
pub const OUT_HIT: i32 = 4;
/// `CC_OUT_HEALTH`.
pub const OUT_HEALTH: i32 = 5;
/// `CC_OUT_VEHICLE_ENTER`.
pub const OUT_VEHICLE_ENTER: i32 = 6;
/// `CC_OUT_VEHICLE_EXIT`.
pub const OUT_VEHICLE_EXIT: i32 = 7;
/// `CC_OUT_WORLD_TIME`.
pub const OUT_WORLD_TIME: i32 = 8;
/// `CC_OUT_KICK`.
pub const OUT_KICK: i32 = 9;
/// `CC_OUT_SETTINGS`.
pub const OUT_SETTINGS: i32 = 10;
/// `CC_OUT_MARKER`.
pub const OUT_MARKER: i32 = 11;
/// `CC_OUT_APPEARANCE`.
pub const OUT_APPEARANCE: i32 = 12;

/// `CC_SET_FRIENDLY_FIRE`.
pub const SET_FRIENDLY_FIRE: u32 = 0x1;
/// `CC_SET_HOST_CLOCK`.
pub const SET_HOST_CLOCK: u32 = 0x2;

/// `CC_STAT_PING_MS`.
pub const STAT_PING_MS: u32 = 1;
/// `CC_STAT_PATH`.
pub const STAT_PATH: u32 = 2;
/// `CC_STAT_PLAYERS`.
pub const STAT_PLAYERS: u32 = 3;
/// `CC_STAT_BYTES_IN`.
pub const STAT_BYTES_IN: u32 = 4;
/// `CC_STAT_BYTES_OUT`.
pub const STAT_BYTES_OUT: u32 = 5;
/// `CC_STAT_HUB_OK`.
pub const STAT_HUB_OK: u32 = 6;

/// `CC_SLOTS_U32`.
pub const SLOTS_U32: usize = 4;
/// `CC_SLOTS_U64`.
pub const SLOTS_U64: usize = 2;
/// `CC_SLOTS_F32`.
pub const SLOTS_F32: usize = 8;
