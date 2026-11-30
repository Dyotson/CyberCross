//! The numbers and layouts the C interface promises, checked against the header itself so
//! the two cannot drift apart unnoticed.
use cc_session::abi::*;
use cc_session::{Error, Event, LocalState, Outgoing, PathKind, SessionState};
use cc_wire::{BodyType, CloseReason, HealthState, HitFlags, Platform, SettingsFlags};

macro_rules! table {
    ($($name:ident),* $(,)?) => {
        &[$((stringify!($name), $name as i64)),*]
    };
}

const CONSTANTS: &[(&str, i64)] = table![
    PLATFORM_WINDOWS,
    PLATFORM_LINUX,
    PLATFORM_MACOS,
    PLATFORM_HEADLESS,
    STATE_OFFLINE,
    STATE_CONNECTING,
    STATE_HOSTING,
    STATE_JOINED,
    OK,
    ERR_NOT_INIT,
    ERR_BAD_INVITE,
    ERR_BAD_NAME,
    ERR_BUSY,
    ERR_SOCKET,
    ERR_NO_HUB,
    ERR_HUB_UNREACHABLE,
    ERR_ROOM_NOT_FOUND,
    ERR_TIMEOUT,
    ERR_WIRE_VERSION,
    ERR_GAME_PATCH,
    ERR_FULL,
    ERR_KICKED,
    ERR_NAME_REJECTED,
    ERR_HOST_LEFT,
    ERR_CONNECTION_LOST,
    ERR_PROTOCOL,
    ERR_BAD_ARGUMENT,
    ERR_NOT_HOST,
    ERR_INTERNAL,
    F_POS_X,
    F_POS_Y,
    F_POS_Z,
    F_VEL_X,
    F_VEL_Y,
    F_VEL_Z,
    F_YAW,
    F_PITCH,
    F_SPEED,
    F_FLAGS,
    F_HEALTH,
    F_MOVE,
    F_SEAT,
    F_WEAPON,
    F_PLATFORM,
    F_PING_MS,
    F_BODY,
    F_AGE_MS,
    F_HAS_STATE,
    F_SNAP,
    F_HEALTH_STATE,
    F_RECORD,
    F_NAME,
    F_VEH_VALID,
    F_VEH_RECORD,
    F_VEH_POS_X,
    F_VEH_POS_Y,
    F_VEH_POS_Z,
    F_VEH_ROT_I,
    F_VEH_ROT_J,
    F_VEH_ROT_K,
    F_VEH_ROT_R,
    F_VEH_VEL_X,
    F_VEH_VEL_Y,
    F_VEH_VEL_Z,
    F_VEH_ANG_X,
    F_VEH_ANG_Y,
    F_VEH_ANG_Z,
    F_VEH_FLAGS,
    F_VEH_HEALTH,
    PF_IN_VEHICLE,
    PF_CROUCHING,
    PF_SPRINTING,
    PF_AIMING,
    PF_WEAPON_DRAWN,
    PF_IN_AIR,
    PF_SWIMMING,
    PF_DOWNED,
    PF_DEAD,
    PF_DRIVING,
    PF_IN_COMBAT,
    PF_IN_MENU,
    PF_IN_SCENE,
    PF_TELEPORTED,
    SLOT_WEAPON,
    MOVE_IDLE,
    MOVE_WALK,
    MOVE_JOG,
    MOVE_SPRINT,
    MOVE_CROUCH_WALK,
    MOVE_SLIDE,
    MOVE_CLIMB,
    MOVE_FALL,
    EV_NONE,
    EV_STATE,
    EV_PEER_JOINED,
    EV_PEER_LEFT,
    EV_CHAT,
    EV_EQUIP,
    EV_FIRE,
    EV_HIT,
    EV_HEALTH,
    EV_VEHICLE_ENTER,
    EV_VEHICLE_EXIT,
    EV_WORLD_TIME,
    EV_SETTINGS,
    EV_MARKER,
    EV_APPEARANCE,
    EV_PATH,
    OUT_CHAT,
    OUT_EQUIP,
    OUT_FIRE,
    OUT_HIT,
    OUT_HEALTH,
    OUT_VEHICLE_ENTER,
    OUT_VEHICLE_EXIT,
    OUT_WORLD_TIME,
    OUT_KICK,
    OUT_SETTINGS,
    OUT_MARKER,
    OUT_APPEARANCE,
    SET_FRIENDLY_FIRE,
    SET_HOST_CLOCK,
    STAT_PING_MS,
    STAT_PATH,
    STAT_PLAYERS,
    STAT_BYTES_IN,
    STAT_BYTES_OUT,
    STAT_HUB_OK,
    SLOTS_U32,
    SLOTS_U64,
    SLOTS_F32,
];

fn header() -> std::collections::BTreeMap<String, i64> {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../cc-ffi/include/cybercross_core.h"
    ))
    .expect("header");
    let mut out = std::collections::BTreeMap::new();
    for line in text.lines() {
        let mut it = line.split_whitespace();
        if it.next() != Some("#define") {
            continue;
        }
        let (Some(name), Some(value)) = (it.next(), it.next()) else {
            continue;
        };
        let digits = value.trim_end_matches(['u', 'U']);
        let parsed = match digits.strip_prefix("0x") {
            Some(hex) => i64::from_str_radix(hex, 16).ok(),
            None => digits.parse().ok(),
        };
        if let (Some(short), Some(v)) = (name.strip_prefix("CC_"), parsed) {
            out.insert(short.to_owned(), v);
        }
    }
    out
}

#[test]
fn every_constant_matches_the_header() {
    let header = header();
    for (name, value) in CONSTANTS {
        // The header calls the slot limits CC_SLOTS_*, and the rest the same as here.
        assert_eq!(header.get(*name), Some(value), "CC_{name}");
    }
}

#[test]
fn every_header_constant_of_ours_is_mirrored() {
    let ours: std::collections::BTreeSet<&str> = CONSTANTS.iter().map(|(n, _)| *n).collect();
    let prefixes = [
        "PLATFORM_",
        "STATE_",
        "ERR_",
        "F_",
        "PF_",
        "SLOT_",
        "MOVE_",
        "EV_",
        "OUT_",
        "SET_",
        "STAT_",
        "SLOTS_",
    ];
    for name in header().keys() {
        if name == "OK" || prefixes.iter().any(|p| name.starts_with(p)) {
            assert!(
                ours.contains(name.as_str()),
                "CC_{name} is not in cc_session::abi"
            );
        }
    }
}

#[test]
fn errors_round_trip_through_their_codes() {
    let all = [
        Error::NotConnected,
        Error::BadName,
        Error::NoPaths,
        Error::Timeout,
        Error::WireVersion,
        Error::GamePatch,
        Error::Full,
        Error::Kicked,
        Error::NameRejected,
        Error::HostLeft,
        Error::ConnectionLost,
        Error::Protocol,
        Error::BadArgument,
        Error::NotHost,
        Error::Internal,
    ];
    for e in all {
        assert_eq!(Error::from_code(e.code()), Some(e));
        assert!(!e.to_string().is_empty());
    }
    assert_eq!(Error::from_code(OK), None);
    assert_eq!(Error::from_code(ERR_SOCKET), None);
    assert_eq!(Error::GamePatch.code(), 11);
    assert_eq!(Error::Full.code(), 12);
    assert_eq!(Error::Kicked.code(), 13);
}

#[test]
fn event_slots_follow_the_header() {
    let s = Event::PeerJoined {
        id: 4,
        platform: Platform::MacOs,
        body: BodyType::Feminine,
        already_present: true,
        record: 0x1234,
        name: "Judy".into(),
    }
    .slots();
    assert_eq!(
        (s.code, s.u32s, s.u64s[0], s.text.as_str()),
        (EV_PEER_JOINED, [4, 3, 2, 1], 0x1234, "Judy")
    );

    let s = Event::PeerLeft {
        id: 3,
        reason: CloseReason::Kicked,
        name: "Kerry".into(),
    }
    .slots();
    assert_eq!(
        (s.code, s.u32s[0], s.u32s[1], s.text.as_str()),
        (EV_PEER_LEFT, 3, 3, "Kerry")
    );

    let s = Event::State {
        state: SessionState::Offline,
        error: Some(Error::Full),
    }
    .slots();
    assert_eq!((s.code, s.u32s[0], s.u32s[1]), (EV_STATE, 0, 12));
    let s = Event::State {
        state: SessionState::Joined,
        error: None,
    }
    .slots();
    assert_eq!((s.u32s[0], s.u32s[1]), (3, 0));

    let s = Event::Chat {
        from: 5,
        text: "hi".into(),
    }
    .slots();
    assert_eq!((s.code, s.u32s[0], s.text.as_str()), (EV_CHAT, 5, "hi"));

    let s = Event::Equip {
        id: 2,
        slot: 7,
        item: 99,
    }
    .slots();
    assert_eq!(
        (s.code, s.u32s[0], s.u32s[1], s.u64s[0]),
        (EV_EQUIP, 2, 7, 99)
    );

    let s = Event::Fire {
        id: 2,
        flags: 3,
        weapon: 8,
        origin: [1.0, 2.0, 3.0],
        target: [4.0, 5.0, 6.0],
    }
    .slots();
    assert_eq!(
        (s.code, s.u32s[0], s.u32s[1], s.u64s[0]),
        (EV_FIRE, 2, 3, 8)
    );
    assert_eq!(&s.f32s[..6], &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);

    let s = Event::Hit {
        from: 6,
        flags: HitFlags::HEADSHOT | HitFlags::EXPLOSIVE,
        damage: 12.5,
    }
    .slots();
    assert_eq!(
        (s.code, s.u32s[0], s.u32s[1], s.f32s[0]),
        (EV_HIT, 6, 5, 12.5)
    );

    let s = Event::Health {
        id: 3,
        percent: 40,
        state: HealthState::Downed,
    }
    .slots();
    assert_eq!(
        (s.code, s.u32s[0], s.u32s[1], s.u32s[2]),
        (EV_HEALTH, 3, 40, 1)
    );

    let s = Event::VehicleEnter {
        id: 3,
        seat: 2,
        record: 77,
    }
    .slots();
    assert_eq!(
        (s.code, s.u32s[0], s.u32s[1], s.u64s[0]),
        (EV_VEHICLE_ENTER, 3, 2, 77)
    );
    assert_eq!(Event::VehicleExit { id: 3 }.slots().u32s[0], 3);

    let s = Event::WorldTime {
        game_seconds: 3600,
        weather: 5,
    }
    .slots();
    assert_eq!((s.code, s.u32s[0], s.u64s[0]), (EV_WORLD_TIME, 3600, 5));

    let s = Event::Settings {
        flags: SettingsFlags::FRIENDLY_FIRE | SettingsFlags::HOST_CLOCK,
    }
    .slots();
    assert_eq!((s.code, s.u32s[0]), (EV_SETTINGS, 3));

    let s = Event::Marker {
        from: 2,
        kind: 4,
        pos: [7.0, 8.0, 9.0],
    }
    .slots();
    assert_eq!((s.code, s.u32s[0], s.u32s[1]), (EV_MARKER, 2, 4));
    assert_eq!(&s.f32s[..3], &[7.0, 8.0, 9.0]);

    let s = Event::Appearance {
        id: 2,
        body: BodyType::Masculine,
        record: 11,
    }
    .slots();
    assert_eq!(
        (s.code, s.u32s[0], s.u32s[1], s.u64s[0]),
        (EV_APPEARANCE, 2, 1, 11)
    );

    let s = Event::Path {
        peer: 1,
        kind: PathKind::Relayed,
    }
    .slots();
    assert_eq!((s.code, s.u32s[0], s.u32s[1]), (EV_PATH, 1, 2));
}

#[test]
fn outgoing_messages_are_built_from_slots() {
    let none32 = [0u32; SLOTS_U32];
    let none64 = [0u64; SLOTS_U64];
    let none_f = [0f32; SLOTS_F32];
    let build = |code: i32, u: [u32; 4], q: [u64; 2], f: [f32; 8], text: &str| {
        Outgoing::from_slots(code, &u, &q, &f, text)
    };
    assert_eq!(
        build(OUT_CHAT, none32, none64, none_f, "yo"),
        Ok(Outgoing::Chat { text: "yo".into() })
    );
    assert_eq!(
        build(OUT_EQUIP, [3, 0, 0, 0], [77, 0], none_f, ""),
        Ok(Outgoing::Equip { slot: 3, item: 77 })
    );
    assert_eq!(
        build(
            OUT_FIRE,
            [1, 0, 0, 0],
            [5, 0],
            [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 0.0, 0.0],
            ""
        ),
        Ok(Outgoing::Fire {
            flags: 1,
            weapon: 5,
            origin: [1.0, 2.0, 3.0],
            target: [4.0, 5.0, 6.0]
        })
    );
    assert_eq!(
        build(
            OUT_HIT,
            [3, 1, 0, 0],
            none64,
            [9.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            ""
        ),
        Ok(Outgoing::Hit {
            target: 3,
            flags: HitFlags::HEADSHOT,
            damage: 9.5
        })
    );
    assert_eq!(
        build(OUT_HEALTH, [50, 2, 0, 0], none64, none_f, ""),
        Ok(Outgoing::Health {
            percent: 50,
            state: HealthState::Dead
        })
    );
    assert_eq!(
        build(OUT_VEHICLE_ENTER, [1, 0, 0, 0], [8, 0], none_f, ""),
        Ok(Outgoing::VehicleEnter { seat: 1, record: 8 })
    );
    assert_eq!(
        build(OUT_VEHICLE_EXIT, none32, none64, none_f, ""),
        Ok(Outgoing::VehicleExit)
    );
    assert_eq!(
        build(OUT_WORLD_TIME, [100, 0, 0, 0], [4, 0], none_f, ""),
        Ok(Outgoing::WorldTime {
            game_seconds: 100,
            weather: 4
        })
    );
    assert_eq!(
        build(OUT_KICK, [4, 0, 0, 0], none64, none_f, ""),
        Ok(Outgoing::Kick { target: 4 })
    );
    assert_eq!(
        build(OUT_SETTINGS, [3, 0, 0, 0], none64, none_f, ""),
        Ok(Outgoing::Settings {
            flags: SettingsFlags::FRIENDLY_FIRE | SettingsFlags::HOST_CLOCK
        })
    );
    assert_eq!(
        build(
            OUT_MARKER,
            [2, 0, 0, 0],
            none64,
            [1.0, 2.0, 3.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            ""
        ),
        Ok(Outgoing::Marker {
            kind: 2,
            pos: [1.0, 2.0, 3.0]
        })
    );
    assert_eq!(
        build(OUT_APPEARANCE, [2, 0, 0, 0], [6, 0], none_f, ""),
        Ok(Outgoing::Appearance {
            body: BodyType::Feminine,
            record: 6
        })
    );

    // Values that do not fit, undefined enums, undefined bits and unknown types.
    for bad in [
        build(OUT_EQUIP, [300, 0, 0, 0], none64, none_f, ""),
        build(OUT_HEALTH, [50, 3, 0, 0], none64, none_f, ""),
        build(OUT_HIT, [3, 8, 0, 0], none64, none_f, ""),
        build(OUT_SETTINGS, [4, 0, 0, 0], none64, none_f, ""),
        build(OUT_APPEARANCE, [3, 0, 0, 0], none64, none_f, ""),
        build(0, none32, none64, none_f, ""),
        build(99, none32, none64, none_f, ""),
    ] {
        assert_eq!(bad, Err(Error::BadArgument));
    }
    for code in [OUT_WORLD_TIME, OUT_KICK, OUT_SETTINGS] {
        assert!(build(code, none32, none64, none_f, "")
            .unwrap()
            .is_host_only());
    }
    assert_eq!(Outgoing::VehicleExit.code(), OUT_VEHICLE_EXIT);
}

#[test]
fn local_fields_are_set_by_id() {
    let mut s = LocalState::default();
    for (f, v) in [
        (F_POS_X, 1.0),
        (F_POS_Y, 2.0),
        (F_POS_Z, 3.0),
        (F_VEL_X, 4.0),
        (F_YAW, 90.0),
        (F_PITCH, -10.0),
        (F_VEH_POS_Z, 5.0),
        (F_VEH_ROT_R, 0.5),
        (F_VEH_ANG_Y, 0.25),
    ] {
        assert!(s.set_f32(f, v));
    }
    assert_eq!(
        (s.pos, s.vel[0], s.yaw, s.pitch),
        ([1.0, 2.0, 3.0], 4.0, 90.0, -10.0)
    );
    assert_eq!(
        (s.vehicle.pos[2], s.vehicle.rot[3], s.vehicle.ang_vel[1]),
        (5.0, 0.5, 0.25)
    );
    assert!(s.set_u32(F_FLAGS, PF_CROUCHING | PF_TELEPORTED | 0x8000_0000));
    assert_eq!(s.flags, PF_CROUCHING | PF_TELEPORTED);
    s.clear_one_shot();
    assert_eq!(s.flags, PF_CROUCHING);
    assert!(s.set_u32(F_HEALTH, 500));
    assert_eq!(s.health, 100);
    assert!(s.set_u32(F_MOVE, MOVE_SPRINT) && s.set_u32(F_SEAT, 2) && s.set_u32(F_VEH_FLAGS, 6));
    assert!(s.set_u64(F_VEH_RECORD, 0xABC));
    assert_eq!(
        (s.move_state, s.seat, s.vehicle.flags, s.vehicle.record),
        (3, 2, 6, 0xABC)
    );
    // Read-only and unknown fields are refused.
    assert!(!s.set_f32(F_SPEED, 1.0));
    assert!(!s.set_u32(F_PING_MS, 1));
    assert!(!s.set_u64(F_WEAPON, 1));
    assert!(!s.set_f32(1000, 1.0));
}

#[test]
fn stats_selectors() {
    let stats = cc_session::SessionStats {
        ping_ms: 33,
        path: Some(PathKind::Relayed),
        players: 4,
        bytes_in: 1000,
        bytes_out: 2000,
        events_dropped: 0,
    };
    assert_eq!(stats.get(STAT_PING_MS), 33);
    assert_eq!(stats.get(STAT_PATH), 2);
    assert_eq!(stats.get(STAT_PLAYERS), 4);
    assert_eq!(stats.get(STAT_BYTES_IN), 1000);
    assert_eq!(stats.get(STAT_BYTES_OUT), 2000);
    assert_eq!(stats.get(STAT_HUB_OK), 0);
    assert_eq!(cc_session::SessionStats::default().get(STAT_PATH), 0);
}
