/*
 * CyberCross core - C interface.
 *
 * The core is a dynamic library (cybercross_core.dll / libcybercross_core.dylib /
 * libcybercross_core.so) that owns everything network related: sockets, encryption,
 * the session, and the playback of remote players. It knows nothing about the game.
 * The game plugin loads it and forwards these calls from the game's scripts.
 *
 * Rules:
 *  - Call every function from the same thread (the game thread). The core runs its own
 *    network thread internally and never calls back into the caller.
 *  - Strings are UTF-8. Inputs are NUL terminated. Outputs are written to a caller
 *    buffer: the function always returns the full length in bytes (without the NUL) and
 *    writes at most cap - 1 bytes plus a NUL. A NULL buffer or cap of 0 only measures.
 *  - No function waits for the network. cc_host and cc_join may wait up to 0.6 seconds,
 *    and cc_shutdown up to 2 seconds, for a session that was just left to release its
 *    port. No function panics or throws across this boundary; on an internal fault it
 *    returns its failure value (CC_ERR_INTERNAL where the return value is a status) and
 *    records CC_ERR_INTERNAL.
 *  - Before cc_init succeeds, every other function is a harmless no-op returning 0 and
 *    writing an empty string. cc_abi_version, cc_version and cc_error_text need no state
 *    and always work.
 */
#ifndef CYBERCROSS_CORE_H
#define CYBERCROSS_CORE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define CC_ABI_VERSION 1u

/* ---- Enumerations ------------------------------------------------------------- */

/* Platform passed to cc_init. */
#define CC_PLATFORM_WINDOWS 1u
#define CC_PLATFORM_LINUX 2u /* the Windows build under Wine or Proton */
#define CC_PLATFORM_MACOS 3u
#define CC_PLATFORM_HEADLESS 4u

/* Session state, from cc_state. */
#define CC_STATE_OFFLINE 0
#define CC_STATE_CONNECTING 1
#define CC_STATE_HOSTING 2
#define CC_STATE_JOINED 3

/* Result and error codes. */
#define CC_OK 0
#define CC_ERR_NOT_INIT 1     /* the core is not started, or there is no session to act on */
#define CC_ERR_BAD_INVITE 2
#define CC_ERR_BAD_NAME 3
#define CC_ERR_BUSY 4         /* already hosting, joining or joined */
#define CC_ERR_SOCKET 5       /* could not open or bind a UDP socket */
#define CC_ERR_NO_HUB 6       /* the invite or the configuration names no hub or address */
#define CC_ERR_HUB_UNREACHABLE 7 /* the hub, or a host address in the invite, does not resolve or answer */
#define CC_ERR_ROOM_NOT_FOUND 8
#define CC_ERR_TIMEOUT 9      /* the host did not answer */
#define CC_ERR_WIRE_VERSION 10
#define CC_ERR_GAME_PATCH 11  /* host and guest run different game patches */
#define CC_ERR_FULL 12
#define CC_ERR_KICKED 13
#define CC_ERR_NAME_REJECTED 14
#define CC_ERR_HOST_LEFT 15
#define CC_ERR_CONNECTION_LOST 16
#define CC_ERR_PROTOCOL 17    /* the other side broke the protocol */
#define CC_ERR_BAD_ARGUMENT 18
#define CC_ERR_NOT_HOST 19
#define CC_ERR_INTERNAL 20

/* Fields of a player. Set for the local player with cc_local_*, read for a remote
 * player with cc_remote_*. Units: metres, metres per second, degrees. */
#define CC_F_POS_X 1u   /* f32 */
#define CC_F_POS_Y 2u
#define CC_F_POS_Z 3u
#define CC_F_VEL_X 4u   /* f32 */
#define CC_F_VEL_Y 5u
#define CC_F_VEL_Z 6u
#define CC_F_YAW 7u     /* f32, -180..180 */
#define CC_F_PITCH 8u   /* f32, -90..90 */
#define CC_F_SPEED 9u   /* f32, read only: horizontal speed */
#define CC_F_FLAGS 16u  /* u32, CC_PF_* */
#define CC_F_HEALTH 17u /* u32, 0..100 */
#define CC_F_MOVE 18u   /* u32, CC_MOVE_* */
#define CC_F_SEAT 19u   /* u32, 255 on foot */
#define CC_F_WEAPON 32u /* u64, TweakDB id of the weapon in hand, 0 for none (read only; set with CC_OUT_EQUIP) */
/* Read only, remote players. */
#define CC_F_PLATFORM 48u /* u32, CC_PLATFORM_* */
#define CC_F_PING_MS 49u  /* u32 */
#define CC_F_BODY 50u     /* u32, 0 unknown, 1 masculine, 2 feminine */
#define CC_F_AGE_MS 51u   /* u32, milliseconds since the last state arrived */
#define CC_F_HAS_STATE 52u /* u32, 1 once at least one state has arrived */
#define CC_F_SNAP 53u     /* u32, 1 if the player or the vehicle jumped this frame, or this is the first frame with state: place it, do not smooth */
#define CC_F_HEALTH_STATE 54u /* u32, 0 alive, 1 downed, 2 dead */
#define CC_F_RECORD 56u   /* u64, requested character record, 0 for default */
#define CC_F_NAME 64u     /* string */
/* The vehicle a player is driving. */
#define CC_F_VEH_VALID 80u /* u32, read only: 1 while fresh vehicle state exists */
#define CC_F_VEH_RECORD 81u /* u64 */
#define CC_F_VEH_POS_X 82u /* f32 */
#define CC_F_VEH_POS_Y 83u
#define CC_F_VEH_POS_Z 84u
#define CC_F_VEH_ROT_I 85u /* f32, unit quaternion */
#define CC_F_VEH_ROT_J 86u
#define CC_F_VEH_ROT_K 87u
#define CC_F_VEH_ROT_R 88u
#define CC_F_VEH_VEL_X 89u /* f32 */
#define CC_F_VEH_VEL_Y 90u
#define CC_F_VEH_VEL_Z 91u
#define CC_F_VEH_ANG_X 92u /* f32, radians per second */
#define CC_F_VEH_ANG_Y 93u
#define CC_F_VEH_ANG_Z 94u
#define CC_F_VEH_FLAGS 95u /* u32 */
#define CC_F_VEH_HEALTH 96u /* u32, 0..100 */

/* CC_F_FLAGS bits. */
#define CC_PF_IN_VEHICLE 0x0001u
#define CC_PF_CROUCHING 0x0002u
#define CC_PF_SPRINTING 0x0004u
#define CC_PF_AIMING 0x0008u
#define CC_PF_WEAPON_DRAWN 0x0010u
#define CC_PF_IN_AIR 0x0020u
#define CC_PF_SWIMMING 0x0040u
#define CC_PF_DOWNED 0x0080u
#define CC_PF_DEAD 0x0100u
#define CC_PF_DRIVING 0x0200u
#define CC_PF_IN_COMBAT 0x0400u
#define CC_PF_IN_MENU 0x0800u
#define CC_PF_IN_SCENE 0x1000u
#define CC_PF_TELEPORTED 0x2000u /* set it in one committed frame; the core carries it in the next state it sends */

/* Equipment slots, for CC_OUT_EQUIP and CC_EV_EQUIP. Other values are reserved. */
#define CC_SLOT_WEAPON 0u /* the weapon in hand; item 0 means holstered */

/* CC_F_MOVE values. */
#define CC_MOVE_IDLE 0u
#define CC_MOVE_WALK 1u
#define CC_MOVE_JOG 2u
#define CC_MOVE_SPRINT 3u
#define CC_MOVE_CROUCH_WALK 4u
#define CC_MOVE_SLIDE 5u
#define CC_MOVE_CLIMB 6u
#define CC_MOVE_FALL 7u

/* Events returned by cc_event_next. Slots are read with cc_event_u32/u64/f32/str. */
#define CC_EV_NONE 0
#define CC_EV_STATE 1         /* u32[0] new CC_STATE_*, u32[1] error code */
#define CC_EV_PEER_JOINED 2   /* u32[0] id, u32[1] platform, u32[2] body, u32[3] 1 if already present when the local player joined, u64[0] record, str name. Never raised for the local player. */
#define CC_EV_PEER_LEFT 3     /* u32[0] id, u32[1] reason, str name */
#define CC_EV_CHAT 4          /* u32[0] from, str text */
#define CC_EV_EQUIP 5         /* u32[0] id, u32[1] slot, u64[0] item */
#define CC_EV_FIRE 6          /* u32[0] id, u32[1] flags (none defined, 0), u64[0] weapon, f32[0..2] origin, f32[3..5] target */
#define CC_EV_HIT 7           /* the local player was hit: u32[0] from, u32[1] flags, f32[0] damage */
#define CC_EV_HEALTH 8        /* u32[0] id, u32[1] percent, u32[2] state */
#define CC_EV_VEHICLE_ENTER 9 /* u32[0] id, u32[1] seat, u64[0] record */
#define CC_EV_VEHICLE_EXIT 10 /* u32[0] id */
#define CC_EV_WORLD_TIME 11   /* u32[0] the host's game time in seconds; u64[0] weather */
#define CC_EV_SETTINGS 12     /* u32[0] flags */
#define CC_EV_MARKER 13       /* u32[0] from, u32[1] kind, f32[0..2] position */
#define CC_EV_APPEARANCE 14   /* u32[0] id, u32[1] body, u64[0] record */
#define CC_EV_PATH 15         /* u32[0] peer id, u32[1] 1 direct, 2 relayed */

/* Messages built with cc_send_begin .. cc_send_commit. */
#define CC_OUT_CHAT 1           /* str text */
#define CC_OUT_EQUIP 2          /* u32[0] slot, u64[0] item */
#define CC_OUT_FIRE 3           /* u32[0] flags (none defined, send 0), u64[0] weapon, f32[0..2] origin, f32[3..5] target */
#define CC_OUT_HIT 4            /* u32[0] target id, u32[1] flags, f32[0] damage */
#define CC_OUT_HEALTH 5         /* u32[0] percent, u32[1] state */
#define CC_OUT_VEHICLE_ENTER 6  /* u32[0] seat, u64[0] record */
#define CC_OUT_VEHICLE_EXIT 7
#define CC_OUT_WORLD_TIME 8     /* host only: u32[0] game seconds, u64[0] weather */
#define CC_OUT_KICK 9           /* host only: u32[0] target id */
#define CC_OUT_SETTINGS 10      /* host only: u32[0] flags */
#define CC_OUT_MARKER 11        /* u32[0] kind, f32[0..2] position */
#define CC_OUT_APPEARANCE 12    /* u32[0] body, u64[0] record */

/* Session settings flags. */
#define CC_SET_FRIENDLY_FIRE 0x1u
#define CC_SET_HOST_CLOCK 0x2u

/* cc_stat_u32 selectors. */
#define CC_STAT_PING_MS 1u      /* guest: round trip to the host */
#define CC_STAT_PATH 2u         /* guest: 0 none, 1 direct, 2 relayed */
#define CC_STAT_PLAYERS 3u      /* players in the session including the local one */
#define CC_STAT_BYTES_IN 4u     /* bytes per second, averaged */
#define CC_STAT_BYTES_OUT 5u
#define CC_STAT_HUB_OK 6u       /* 1 while the link to the hub is alive (host: the registration; guest: the join) */

/* Limits on the slot indexes above. */
#define CC_SLOTS_U32 4u
#define CC_SLOTS_U64 2u
#define CC_SLOTS_F32 8u

/* ---- Lifecycle ---------------------------------------------------------------- */

/* Returns CC_ABI_VERSION of the library. Check it before calling anything else. */
uint32_t cc_abi_version(void);

/* Writes the library version string, for example "0.1.0". */
uint32_t cc_version(char* buf, uint32_t cap);

/* Starts the core. data_dir is a writable directory for cybercross.cfg and
 * cybercross.log. game_patch is the content patch times 1000 (2500 for 2.5).
 * game_build is the platform's own build string. Returns CC_OK or an error code. */
int32_t cc_init(const char* data_dir, uint32_t platform, uint32_t game_patch, const char* game_build);

/* Leaves any session, stops the network thread and releases everything. */
void cc_shutdown(void);

/* ---- Configuration ------------------------------------------------------------ */

/* Keys: "name" (player name), "hub" (default hub as host[:port], may be empty),
 * "port" (UDP port to listen on, 0 for any), "body" (0, 1 or 2), "record" (decimal
 * TweakDB id, 0 for default), "settings" (decimal CC_SET_* flags a hosted session starts
 * with, default 2), "log_level" (error, warn, info or debug). Values persist in
 * cybercross.cfg, a text file of "key = value" lines that can also be edited by hand
 * while the game is closed. */
uint32_t cc_config_get(const char* key, char* buf, uint32_t cap);
int32_t cc_config_set(const char* key, const char* value);

/* ---- Session ------------------------------------------------------------------ */

/* Starts hosting with the current configuration. On CC_OK the state is
 * CC_STATE_CONNECTING at once and the invite is available from cc_invite. The state
 * moves to CC_STATE_HOSTING, with a CC_EV_STATE event, in the first cc_frame after the
 * socket is up. */
int32_t cc_host(void);

/* Starts joining the session named by an invite. On CC_OK the state is
 * CC_STATE_CONNECTING at once. Progress and failure arrive as CC_EV_STATE events. */
int32_t cc_join(const char* invite);

/* Leaves or closes the current session. */
void cc_leave(void);

int32_t cc_state(void);
int32_t cc_last_error(void);

/* The invite for the hosted session, empty when not hosting. */
uint32_t cc_invite(char* buf, uint32_t cap);

/* The local player's id in the session, 0 when offline. The host is always 1. */
uint32_t cc_local_id(void);

uint32_t cc_stat_u32(uint32_t which);

/* ---- Per frame ---------------------------------------------------------------- */

/* Call once per rendered frame while a session is active. Takes the latest network
 * results, advances the playback of remote players to this frame, and returns the
 * number of events waiting in cc_event_next. dt is the frame time in seconds; it is
 * informational, because playback follows real time and remote players keep moving
 * while the local game is paused.
 * Events only become visible through this call, and cc_host / cc_join discard the
 * events of an earlier session. */
uint32_t cc_frame(float dt);

/* ---- Local player ------------------------------------------------------------- */

/* Set the fields that changed, then commit once per frame. The core decides when a
 * state is actually sent. Fields not set keep their previous value. */
void cc_local_f32(uint32_t field, float value);
void cc_local_u32(uint32_t field, uint32_t value);
void cc_local_u64(uint32_t field, uint64_t value);
void cc_local_commit(void);

/* ---- Remote players ----------------------------------------------------------- */

/* Number of other players currently in the session. */
uint32_t cc_remote_count(void);

/* Id of the remote player at index 0 .. count-1, or 0. The order is stable between
 * two cc_frame calls. */
uint32_t cc_remote_id_at(uint32_t index);

/* Selects the player the cc_remote_* getters read. Returns 1 if the id exists. */
int32_t cc_remote_select(uint32_t id);

float cc_remote_f32(uint32_t field);
uint32_t cc_remote_u32(uint32_t field);
uint64_t cc_remote_u64(uint32_t field);
uint32_t cc_remote_str(uint32_t field, char* buf, uint32_t cap);

/* ---- Events ------------------------------------------------------------------- */

/* Takes the next event and returns its CC_EV_* type, or CC_EV_NONE. The getters read
 * the event taken last. */
int32_t cc_event_next(void);
uint32_t cc_event_u32(uint32_t slot);
uint64_t cc_event_u64(uint32_t slot);
float cc_event_f32(uint32_t slot);
uint32_t cc_event_str(char* buf, uint32_t cap);

/* ---- Sending ------------------------------------------------------------------ */

void cc_send_begin(int32_t type);
void cc_send_u32(uint32_t slot, uint32_t value);
void cc_send_u64(uint32_t slot, uint64_t value);
void cc_send_f32(uint32_t slot, float value);
void cc_send_str(const char* text);
/* Returns CC_OK, or an error if the message is invalid or cannot be sent now. */
int32_t cc_send_commit(void);

/* ---- Utilities ---------------------------------------------------------------- */

/* System clipboard text. Used for "copy invite" and "join from clipboard". Returns 0
 * and an empty string where no clipboard is available. */
uint32_t cc_clipboard_get(char* buf, uint32_t cap);
int32_t cc_clipboard_set(const char* text);

/* Appends a line to cybercross.log. level: 0 error, 1 warning, 2 info, 3 debug. */
void cc_log(uint32_t level, const char* text);

/* Human readable text for an error code, in English. */
uint32_t cc_error_text(int32_t code, char* buf, uint32_t cap);

#ifdef __cplusplus
}
#endif

#endif /* CYBERCROSS_CORE_H */
