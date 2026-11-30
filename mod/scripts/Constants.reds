// Values shared with the core library. Names and numbers mirror
// crates/cc-ffi/include/cybercross_core.h; keep the two in step. Redscript has no
// module-level constants, so each one is a function with the header's name.
module CyberCross

// Platforms (cc_init).
public func CC_PLATFORM_WINDOWS() -> Uint32 { return 1u; }
public func CC_PLATFORM_LINUX() -> Uint32 { return 2u; }
public func CC_PLATFORM_MACOS() -> Uint32 { return 3u; }

// Session states (cc_state).
public func CC_STATE_OFFLINE() -> Int32 { return 0; }
public func CC_STATE_CONNECTING() -> Int32 { return 1; }
public func CC_STATE_HOSTING() -> Int32 { return 2; }
public func CC_STATE_JOINED() -> Int32 { return 3; }

// Result codes.
public func CC_OK() -> Int32 { return 0; }
public func CC_ERR_BUSY() -> Int32 { return 4; }

// Player fields.
public func CC_F_POS_X() -> Uint32 { return 1u; }
public func CC_F_POS_Y() -> Uint32 { return 2u; }
public func CC_F_POS_Z() -> Uint32 { return 3u; }
public func CC_F_VEL_X() -> Uint32 { return 4u; }
public func CC_F_VEL_Y() -> Uint32 { return 5u; }
public func CC_F_VEL_Z() -> Uint32 { return 6u; }
public func CC_F_YAW() -> Uint32 { return 7u; }
public func CC_F_PITCH() -> Uint32 { return 8u; }
public func CC_F_SPEED() -> Uint32 { return 9u; }
public func CC_F_FLAGS() -> Uint32 { return 16u; }
public func CC_F_HEALTH() -> Uint32 { return 17u; }
public func CC_F_MOVE() -> Uint32 { return 18u; }
public func CC_F_SEAT() -> Uint32 { return 19u; }
public func CC_F_WEAPON() -> Uint32 { return 32u; }
public func CC_F_PLATFORM() -> Uint32 { return 48u; }
public func CC_F_PING_MS() -> Uint32 { return 49u; }
public func CC_F_BODY() -> Uint32 { return 50u; }
public func CC_F_AGE_MS() -> Uint32 { return 51u; }
public func CC_F_HAS_STATE() -> Uint32 { return 52u; }
public func CC_F_SNAP() -> Uint32 { return 53u; }
public func CC_F_HEALTH_STATE() -> Uint32 { return 54u; }
public func CC_F_RECORD() -> Uint32 { return 56u; }
public func CC_F_NAME() -> Uint32 { return 64u; }

// The vehicle a player is driving.
public func CC_F_VEH_VALID() -> Uint32 { return 80u; }
public func CC_F_VEH_RECORD() -> Uint32 { return 81u; }
public func CC_F_VEH_POS_X() -> Uint32 { return 82u; }
public func CC_F_VEH_POS_Y() -> Uint32 { return 83u; }
public func CC_F_VEH_POS_Z() -> Uint32 { return 84u; }
public func CC_F_VEH_ROT_I() -> Uint32 { return 85u; }
public func CC_F_VEH_ROT_J() -> Uint32 { return 86u; }
public func CC_F_VEH_ROT_K() -> Uint32 { return 87u; }
public func CC_F_VEH_ROT_R() -> Uint32 { return 88u; }
public func CC_F_VEH_VEL_X() -> Uint32 { return 89u; }
public func CC_F_VEH_VEL_Y() -> Uint32 { return 90u; }
public func CC_F_VEH_VEL_Z() -> Uint32 { return 91u; }
public func CC_F_VEH_ANG_X() -> Uint32 { return 92u; }
public func CC_F_VEH_ANG_Y() -> Uint32 { return 93u; }
public func CC_F_VEH_ANG_Z() -> Uint32 { return 94u; }
public func CC_F_VEH_FLAGS() -> Uint32 { return 95u; }
public func CC_F_VEH_HEALTH() -> Uint32 { return 96u; }

// CC_F_FLAGS bits.
public func CC_PF_IN_VEHICLE() -> Uint32 { return 1u; }
public func CC_PF_CROUCHING() -> Uint32 { return 2u; }
public func CC_PF_SPRINTING() -> Uint32 { return 4u; }
public func CC_PF_AIMING() -> Uint32 { return 8u; }
public func CC_PF_WEAPON_DRAWN() -> Uint32 { return 16u; }
public func CC_PF_IN_AIR() -> Uint32 { return 32u; }
public func CC_PF_SWIMMING() -> Uint32 { return 64u; }
public func CC_PF_DOWNED() -> Uint32 { return 128u; }
public func CC_PF_DEAD() -> Uint32 { return 256u; }
public func CC_PF_DRIVING() -> Uint32 { return 512u; }
public func CC_PF_IN_COMBAT() -> Uint32 { return 1024u; }
public func CC_PF_IN_MENU() -> Uint32 { return 2048u; }
public func CC_PF_IN_SCENE() -> Uint32 { return 4096u; }
public func CC_PF_TELEPORTED() -> Uint32 { return 8192u; }

// CC_F_MOVE values.
public func CC_MOVE_IDLE() -> Uint32 { return 0u; }
public func CC_MOVE_WALK() -> Uint32 { return 1u; }
public func CC_MOVE_JOG() -> Uint32 { return 2u; }
public func CC_MOVE_SPRINT() -> Uint32 { return 3u; }
public func CC_MOVE_CROUCH_WALK() -> Uint32 { return 4u; }
public func CC_MOVE_SLIDE() -> Uint32 { return 5u; }
public func CC_MOVE_CLIMB() -> Uint32 { return 6u; }
public func CC_MOVE_FALL() -> Uint32 { return 7u; }

// Seat value for a player on foot.
public func CC_SEAT_NONE() -> Uint32 { return 255u; }

// Events (cc_event_next).
public func CC_EV_NONE() -> Int32 { return 0; }
public func CC_EV_STATE() -> Int32 { return 1; }
public func CC_EV_PEER_JOINED() -> Int32 { return 2; }
public func CC_EV_PEER_LEFT() -> Int32 { return 3; }
public func CC_EV_CHAT() -> Int32 { return 4; }
public func CC_EV_EQUIP() -> Int32 { return 5; }
public func CC_EV_FIRE() -> Int32 { return 6; }
public func CC_EV_HIT() -> Int32 { return 7; }
public func CC_EV_HEALTH() -> Int32 { return 8; }
public func CC_EV_VEHICLE_ENTER() -> Int32 { return 9; }
public func CC_EV_VEHICLE_EXIT() -> Int32 { return 10; }
public func CC_EV_WORLD_TIME() -> Int32 { return 11; }
public func CC_EV_SETTINGS() -> Int32 { return 12; }
public func CC_EV_MARKER() -> Int32 { return 13; }
public func CC_EV_APPEARANCE() -> Int32 { return 14; }
public func CC_EV_PATH() -> Int32 { return 15; }

// Outgoing messages (cc_send_begin).
public func CC_OUT_CHAT() -> Int32 { return 1; }
public func CC_OUT_EQUIP() -> Int32 { return 2; }
public func CC_OUT_FIRE() -> Int32 { return 3; }
public func CC_OUT_HIT() -> Int32 { return 4; }
public func CC_OUT_HEALTH() -> Int32 { return 5; }
public func CC_OUT_VEHICLE_ENTER() -> Int32 { return 6; }
public func CC_OUT_VEHICLE_EXIT() -> Int32 { return 7; }
public func CC_OUT_WORLD_TIME() -> Int32 { return 8; }
public func CC_OUT_KICK() -> Int32 { return 9; }
public func CC_OUT_SETTINGS() -> Int32 { return 10; }
public func CC_OUT_MARKER() -> Int32 { return 11; }
public func CC_OUT_APPEARANCE() -> Int32 { return 12; }

// Equipment slot numbers of CC_OUT_EQUIP and CC_EV_EQUIP. The protocol carries the slot as
// an opaque byte; the scripts only use the weapon in the right hand, which is slot 0.
public func CC_EQUIP_SLOT_WEAPON() -> Uint32 { return 0u; }

// Bits of the flags of CC_OUT_HIT.
public func CC_HIT_HEADSHOT() -> Uint32 { return 1u; }
public func CC_HIT_MELEE() -> Uint32 { return 2u; }
public func CC_HIT_EXPLOSIVE() -> Uint32 { return 4u; }

// States of CC_OUT_HEALTH and CC_F_HEALTH_STATE.
public func CC_HEALTH_ALIVE() -> Uint32 { return 0u; }
public func CC_HEALTH_DOWNED() -> Uint32 { return 1u; }
public func CC_HEALTH_DEAD() -> Uint32 { return 2u; }

// Session settings flags.
public func CC_SET_FRIENDLY_FIRE() -> Uint32 { return 1u; }
public func CC_SET_HOST_CLOCK() -> Uint32 { return 2u; }

// cc_stat_u32 selectors.
public func CC_STAT_PING_MS() -> Uint32 { return 1u; }
public func CC_STAT_PATH() -> Uint32 { return 2u; }
public func CC_STAT_PLAYERS() -> Uint32 { return 3u; }

// Log levels (cc_log).
public func CC_LOG_ERROR() -> Uint32 { return 0u; }
public func CC_LOG_WARN() -> Uint32 { return 1u; }
public func CC_LOG_INFO() -> Uint32 { return 2u; }
public func CC_LOG_DEBUG() -> Uint32 { return 3u; }
