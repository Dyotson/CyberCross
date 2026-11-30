#![allow(dead_code)]

use cc_wire::*;

pub fn player_state() -> PlayerState {
    PlayerState {
        id: 2,
        t_ms: 0x0102_0304,
        flags: PlayerFlags::CROUCHING | PlayerFlags::AIMING,
        pos: [1.5, -2.25, 100.0],
        vel: [300, -300, 0],
        yaw: 16384,
        pitch: -8192,
        health: 200,
        move_state: MoveState::Jog,
        seat: 0xFF,
    }
}

pub fn hello() -> Hello {
    Hello {
        wire_version: 1,
        min_wire: 1,
        mod_version: [0, 1, 0],
        platform: Platform::Linux,
        game_patch: 2500,
        game_build: "2.50".into(),
        caps: 0x0102_0304_0506_0708,
        install_id: [
            0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7, 0xA8, 0xA9, 0xAA, 0xAB, 0xAC, 0xAD,
            0xAE, 0xAF,
        ],
        name: "V".into(),
        body: BodyType::Feminine,
        record: 0x1122_3344_5566_7788,
    }
}

pub fn welcome() -> Welcome {
    Welcome {
        status: WelcomeStatus::Accepted,
        wire_version: 1,
        game_patch: 2500,
        your_id: 2,
        max_players: 8,
        settings: SettingsFlags::FRIENDLY_FIRE | SettingsFlags::HOST_CLOCK,
        host_name: "Johnny".into(),
    }
}

/// One or more messages of every type, including boundary values.
pub fn samples() -> Vec<Message> {
    let name24 = "n".repeat(NAME_MAX);
    let chat200 = "c".repeat(CHAT_MAX);
    let far = MAX_POSITION;
    vec![
        Message::PeerJoined {
            id: 1,
            platform: Platform::Windows,
            name: "V".into(),
            body: BodyType::Unknown,
            record: 0,
        },
        Message::PeerJoined {
            id: 8,
            platform: Platform::Headless,
            name: name24,
            body: BodyType::Feminine,
            record: u64::MAX,
        },
        Message::PeerLeft {
            id: 3,
            reason: CloseReason::Normal,
        },
        Message::PeerLeft {
            id: 8,
            reason: CloseReason::Overflow,
        },
        Message::Chat {
            from: 2,
            text: "x".into(),
        },
        Message::Chat {
            from: 8,
            text: chat200,
        },
        Message::Chat {
            from: 2,
            text: "héllo \u{1F600} wörld".into(),
        },
        Message::Equip {
            id: 2,
            slot: 0,
            item: 0,
        },
        Message::Equip {
            id: 8,
            slot: 255,
            item: u64::MAX,
        },
        Message::Hit {
            from: 2,
            target: 3,
            damage: 0.0,
            flags: HitFlags::EMPTY,
        },
        Message::Hit {
            from: 8,
            target: 1,
            damage: f32::MAX,
            flags: HitFlags::ALL,
        },
        Message::Health {
            id: 2,
            percent: 0,
            state: HealthState::Dead,
        },
        Message::Health {
            id: 2,
            percent: 100,
            state: HealthState::Alive,
        },
        Message::Health {
            id: 2,
            percent: 50,
            state: HealthState::Downed,
        },
        Message::VehicleEnter {
            id: 2,
            record: u64::MAX,
            seat: 255,
        },
        Message::VehicleExit { id: 8 },
        Message::Kick { target: 2 },
        Message::Settings {
            flags: SettingsFlags::EMPTY,
        },
        Message::Settings {
            flags: SettingsFlags::ALL,
        },
        Message::Marker {
            from: 2,
            kind: 255,
            pos: [far, -far, 0.0],
        },
        Message::Appearance {
            id: 2,
            body: BodyType::Masculine,
            record: 7,
        },
        Message::PlayerState(player_state()),
        Message::PlayerState(PlayerState {
            id: 8,
            t_ms: u32::MAX,
            flags: PlayerFlags::ALL,
            pos: [far, -far, far],
            vel: [i16::MIN, i16::MAX, 0],
            yaw: i16::MIN,
            pitch: i16::MAX,
            health: 255,
            move_state: MoveState::Fall,
            seat: 0,
        }),
        Message::VehicleState(VehicleState {
            owner: 2,
            t_ms: 1,
            record: u64::MAX,
            pos: [0.0, 0.0, 0.0],
            rot: [0, 0, 0, 32767],
            vel: [i16::MIN, 0, i16::MAX],
            ang_vel: [1, -1, 0],
            flags: 255,
            health: 255,
        }),
        Message::WorldTime(WorldTime {
            t_ms: u32::MAX,
            game_seconds: 86_399,
            weather: u64::MAX,
        }),
        Message::Fire(Fire {
            id: 3,
            weapon: 9,
            origin: [-far, far, 1.0],
            target: [0.5, 0.5, 0.5],
            flags: 255,
        }),
    ]
}
