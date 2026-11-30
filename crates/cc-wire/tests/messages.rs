//! Message, handshake and text rules.
mod common;

use cc_wire::*;
use common::*;

fn decoded(buf: &[u8]) -> Message {
    match Message::decode(buf) {
        Decoded::Message(m) => m,
        other => panic!("expected a message, got {other:?}"),
    }
}

fn malformed(buf: &[u8]) -> WireError {
    match Message::decode(buf) {
        Decoded::Malformed(e) => e,
        other => panic!("expected malformed, got {other:?} for {buf:02x?}"),
    }
}

#[test]
fn every_message_round_trips() {
    for m in samples() {
        let bytes = m.encode().unwrap();
        assert_eq!(bytes[0], m.msg_type());
        assert_eq!(decoded(&bytes), m, "{m:?}");
    }
}

#[test]
fn every_message_rejects_truncation_at_every_length() {
    for m in samples() {
        let bytes = m.encode().unwrap();
        for n in 0..bytes.len() {
            assert!(
                matches!(Message::decode(&bytes[..n]), Decoded::Malformed(_)),
                "{m:?} cut to {n}"
            );
        }
    }
}

#[test]
fn every_message_rejects_trailing_bytes() {
    for m in samples() {
        let mut bytes = m.encode().unwrap();
        bytes.push(0);
        assert_eq!(malformed(&bytes), WireError::Trailing, "{m:?}");
    }
}

#[test]
fn unknown_types_are_reported_not_rejected() {
    for t in [0x00, 0x05, 0x0E, 0x1F, 0x24, 0x7F, 0xFF] {
        assert_eq!(Message::decode(&[t, 1, 2, 3]), Decoded::Unknown(t));
    }
}

#[test]
fn empty_and_oversize_buffers_are_malformed() {
    assert_eq!(malformed(&[]), WireError::Truncated);
    assert_eq!(malformed(&vec![0x20; MAX_MESSAGE + 1]), WireError::TooLarge);
}

#[test]
fn reliability_and_host_only() {
    for m in samples() {
        assert_eq!(m.is_reliable(), m.msg_type() < 0x20);
        assert_eq!(is_reliable(m.msg_type()), m.is_reliable());
        let host_only = matches!(
            m,
            Message::PeerJoined { .. }
                | Message::PeerLeft { .. }
                | Message::Kick { .. }
                | Message::Settings { .. }
                | Message::WorldTime(_)
        );
        assert_eq!(m.is_host_only(), host_only, "{m:?}");
        assert_eq!(is_host_only(m.msg_type()), host_only);
    }
}

#[test]
fn set_sender_overwrites_exactly_the_sender_field() {
    for m in samples() {
        let mut stamped = m.clone();
        let changed = stamped.set_sender(5);
        assert_eq!(changed, m.sender().is_some(), "{m:?}");
        if changed {
            assert_eq!(stamped.sender(), Some(5));
            let mut back = stamped.clone();
            back.set_sender(m.sender().unwrap());
            assert_eq!(back, m);
        } else {
            assert_eq!(stamped, m);
        }
    }
    let mut hit = Message::Hit {
        from: 2,
        target: 3,
        damage: 1.0,
        flags: HitFlags::EMPTY,
    };
    hit.set_sender(4);
    assert_eq!(
        hit,
        Message::Hit {
            from: 4,
            target: 3,
            damage: 1.0,
            flags: HitFlags::EMPTY
        }
    );
}

#[test]
fn ids_must_be_player_slots() {
    for bad in [0u8, 9, 255] {
        assert_eq!(malformed(&[0x09, bad]), WireError::BadId(bad));
        assert_eq!(malformed(&[0x0A, bad]), WireError::BadId(bad));
        assert!(Message::VehicleExit { id: bad }.encode().is_err());
    }
}

#[test]
fn non_finite_floats_are_rejected() {
    for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut b = vec![0x06, 2, 3];
        b.extend(v.to_le_bytes());
        b.push(0);
        assert_eq!(malformed(&b), WireError::NotFinite);

        let mut b = vec![0x0C, 2, 0];
        b.extend(v.to_le_bytes());
        b.extend(0f32.to_le_bytes());
        b.extend(0f32.to_le_bytes());
        assert_eq!(malformed(&b), WireError::NotFinite);

        let mut s = player_state();
        s.pos[1] = v;
        assert!(Message::PlayerState(s).encode().is_err());
    }
}

#[test]
fn negative_damage_is_rejected() {
    let mut b = vec![0x06, 2, 3];
    b.extend((-1.0f32).to_le_bytes());
    b.push(0);
    assert_eq!(malformed(&b), WireError::OutOfRange("damage"));
}

#[test]
fn positions_are_bounded_in_every_message_that_has_one() {
    let too_far = MAX_POSITION + 1.0;
    let at_limit = MAX_POSITION;
    for axis in 0..3 {
        for sign in [1.0f32, -1.0] {
            let mut p = [0.0f32; 3];
            p[axis] = too_far * sign;
            assert!(Message::Marker {
                from: 2,
                kind: 0,
                pos: p
            }
            .encode()
            .is_err());
            let mut s = player_state();
            s.pos = p;
            assert!(Message::PlayerState(s).encode().is_err());
            // The wire form of an out-of-range position must be rejected by the decoder too.
            let mut good = Message::PlayerState(player_state()).encode().unwrap();
            let off = 1 + 1 + 4 + 2 + 4 * axis;
            good[off..off + 4].copy_from_slice(&p[axis].to_le_bytes());
            assert_eq!(malformed(&good), WireError::OutOfRange("position"));
        }
    }
    let mut p = [at_limit; 3];
    assert!(Message::Marker {
        from: 2,
        kind: 0,
        pos: p
    }
    .encode()
    .is_ok());
    p[2] = -at_limit;
    let f = Fire {
        id: 2,
        weapon: 1,
        origin: p,
        target: p,
        flags: 0,
    };
    assert!(Message::Fire(f).encode().is_ok());
    let mut f2 = f;
    f2.target[0] = too_far;
    assert!(Message::Fire(f2).encode().is_err());
    let mut v = match samples().into_iter().find_map(|m| match m {
        Message::VehicleState(v) => Some(v),
        _ => None,
    }) {
        Some(v) => v,
        None => unreachable!(),
    };
    v.pos[1] = too_far;
    assert!(Message::VehicleState(v).encode().is_err());
}

#[test]
fn enum_and_flag_ranges_are_checked() {
    // PeerJoined with platform 0 and 5.
    for p in [0u8, 5, 255] {
        let mut b = Message::PeerJoined {
            id: 2,
            platform: Platform::Linux,
            name: "V".into(),
            body: BodyType::Unknown,
            record: 0,
        }
        .encode()
        .unwrap();
        b[2] = p;
        assert_eq!(malformed(&b), WireError::BadEnum("platform"));
    }
    // PeerLeft reason 6.
    assert_eq!(malformed(&[0x02, 2, 6]), WireError::BadEnum("reason"));
    // Health state 3 and percent 101.
    assert_eq!(malformed(&[0x07, 2, 50, 3]), WireError::BadEnum("state"));
    assert_eq!(
        malformed(&[0x07, 2, 101, 0]),
        WireError::OutOfRange("percent")
    );
    // Hit flags bit 3.
    let mut b = vec![0x06, 2, 3];
    b.extend(1.0f32.to_le_bytes());
    b.push(0x08);
    assert_eq!(malformed(&b), WireError::BadEnum("hit flags"));
    // Settings bit 2.
    assert_eq!(
        malformed(&[0x0B, 4, 0, 0, 0]),
        WireError::BadEnum("settings flags")
    );
    // Appearance body 3.
    let mut b = vec![0x0D, 2, 3];
    b.extend(0u64.to_le_bytes());
    assert_eq!(malformed(&b), WireError::BadEnum("body"));
    // PlayerState flags bit 14 and move 8.
    let good = Message::PlayerState(player_state()).encode().unwrap();
    let mut b = good.clone();
    b[6..8].copy_from_slice(&0x4000u16.to_le_bytes());
    assert_eq!(malformed(&b), WireError::BadEnum("player flags"));
    let mut b = good;
    let move_off = b.len() - 3;
    b[move_off] = 8;
    assert_eq!(malformed(&b), WireError::BadEnum("move"));
}

#[test]
fn degenerate_rotations_are_rejected() {
    let mut v = VehicleState {
        owner: 2,
        t_ms: 0,
        record: 0,
        pos: [0.0; 3],
        rot: [0, 0, 0, 0],
        vel: [0; 3],
        ang_vel: [0; 3],
        flags: 0,
        health: 0,
    };
    assert!(Message::VehicleState(v).encode().is_err());
    v.rot = [32767, 32767, 32767, 32767];
    assert!(Message::VehicleState(v).encode().is_err());
    v.rot = [0, 0, 32767, 0];
    assert!(Message::VehicleState(v).encode().is_ok());
}

fn chat_with(text: &[u8]) -> Vec<u8> {
    let mut b = vec![0x03, 2, text.len() as u8];
    b.extend(text);
    b
}

#[test]
fn bad_chat_text_is_rejected() {
    assert_eq!(
        malformed(&chat_with(b"")),
        WireError::Text(TextError::Empty)
    );
    assert_eq!(
        malformed(&chat_with(b" \t ")),
        WireError::Text(TextError::ControlChar)
    );
    assert_eq!(
        malformed(&chat_with(b"   ")),
        WireError::Text(TextError::Empty)
    );
    assert_eq!(
        malformed(&chat_with("\u{3000}\u{a0}".as_bytes())),
        WireError::Text(TextError::Empty)
    );
    assert_eq!(
        malformed(&chat_with(b"a\nb")),
        WireError::Text(TextError::ControlChar)
    );
    assert_eq!(
        malformed(&chat_with(b"a\x7fb")),
        WireError::Text(TextError::ControlChar)
    );
    assert_eq!(
        malformed(&chat_with(b"a\0")),
        WireError::Text(TextError::ControlChar)
    );
    for c in ['\u{202A}', '\u{202E}', '\u{2066}', '\u{2069}'] {
        let s = format!("a{c}b");
        assert_eq!(
            malformed(&chat_with(s.as_bytes())),
            WireError::Text(TextError::BidiOverride)
        );
    }
    assert_eq!(malformed(&chat_with(&[0xFF, 0xFE])), WireError::InvalidUtf8);
    assert_eq!(malformed(&chat_with(&[b'a', 0xC3])), WireError::InvalidUtf8);
    // Longer than 200 bytes, declared and encoded.
    let mut b = vec![0x03, 2, 201];
    b.extend(vec![b'a'; 201]);
    assert_eq!(malformed(&b), WireError::TooLong);
    assert!(Message::Chat {
        from: 2,
        text: "a".repeat(201)
    }
    .encode()
    .is_err());
    assert!(Message::Chat {
        from: 2,
        text: "\u{202E}".into()
    }
    .encode()
    .is_err());
}

#[test]
fn bad_names_are_rejected() {
    let join = |name: &[u8]| {
        let mut b = vec![0x01, 2, 1, name.len() as u8];
        b.extend(name);
        b.push(0);
        b.extend(0u64.to_le_bytes());
        b
    };
    assert!(matches!(Message::decode(&join(b"V")), Decoded::Message(_)));
    assert_eq!(malformed(&join(b"")), WireError::Text(TextError::Empty));
    assert_eq!(malformed(&join(b"  ")), WireError::Text(TextError::Empty));
    assert_eq!(malformed(&join(&[b'a'; 25])), WireError::TooLong);
    assert_eq!(
        malformed(&join(b"a\tb")),
        WireError::Text(TextError::ControlChar)
    );
    assert_eq!(
        malformed(&join("a\u{202D}".as_bytes())),
        WireError::Text(TextError::BidiOverride)
    );
    assert_eq!(malformed(&join(&[0x80])), WireError::InvalidUtf8);
}

#[test]
fn text_validators() {
    assert_eq!(validate_name("V"), Ok(()));
    assert_eq!(validate_name(&"n".repeat(24)), Ok(()));
    assert_eq!(validate_name(&"n".repeat(25)), Err(TextError::TooLong));
    // 12 two-byte characters fit, 13 do not: the limit is in bytes.
    assert_eq!(validate_name(&"é".repeat(12)), Ok(()));
    assert_eq!(validate_name(&"é".repeat(13)), Err(TextError::TooLong));
    assert_eq!(validate_name(""), Err(TextError::Empty));
    assert_eq!(validate_name(" "), Err(TextError::Empty));
    assert_eq!(validate_chat(&"c".repeat(200)), Ok(()));
    assert_eq!(validate_chat(&"c".repeat(201)), Err(TextError::TooLong));
    assert_eq!(validate_chat("a\u{85}b"), Ok(()));
    assert_eq!(validate_chat("a\rb"), Err(TextError::ControlChar));
}

#[test]
fn hello_and_welcome_round_trip() {
    let h = hello();
    assert_eq!(Hello::decode(&h.encode().unwrap()).unwrap(), h);
    let mut h2 = h.clone();
    h2.game_build = "b".repeat(GAME_BUILD_MAX);
    h2.name = "n".repeat(NAME_MAX);
    h2.game_patch = 0;
    h2.min_wire = 0;
    h2.caps = u64::MAX;
    assert_eq!(Hello::decode(&h2.encode().unwrap()).unwrap(), h2);
    h2.game_build = String::new();
    assert_eq!(Hello::decode(&h2.encode().unwrap()).unwrap(), h2);

    let w = welcome();
    assert_eq!(Welcome::decode(&w.encode().unwrap()).unwrap(), w);
    let refused = Welcome {
        status: WelcomeStatus::GamePatch,
        wire_version: 1,
        game_patch: 2500,
        your_id: 0,
        max_players: 0,
        settings: SettingsFlags::EMPTY,
        host_name: String::new(),
    };
    assert_eq!(
        Welcome::decode(&refused.encode().unwrap()).unwrap(),
        refused
    );
}

#[test]
fn hello_and_welcome_reject_truncation_and_trailing() {
    for bytes in [hello().encode().unwrap(), welcome().encode().unwrap()] {
        for n in 0..bytes.len() {
            assert!(Hello::decode(&bytes[..n]).is_err());
            assert!(Welcome::decode(&bytes[..n]).is_err());
        }
        let mut t = bytes.clone();
        t.push(0);
        assert!(Hello::decode(&t).is_err() || Welcome::decode(&t).is_err());
    }
    let mut t = hello().encode().unwrap();
    t.push(0);
    assert_eq!(Hello::decode(&t), Err(WireError::Trailing));
    let mut t = welcome().encode().unwrap();
    t.push(0);
    assert_eq!(Welcome::decode(&t), Err(WireError::Trailing));
}

#[test]
fn hello_validation() {
    let good = hello().encode().unwrap();
    let mut b = good.clone();
    b[0] = b'X';
    assert_eq!(Hello::decode(&b), Err(WireError::BadMagic));
    let mut b = good.clone();
    b[4] = 0; // wire_version 0 < min_wire 1
    b[5] = 0;
    assert_eq!(Hello::decode(&b), Err(WireError::OutOfRange("min_wire")));
    for p in [0u8, 5] {
        let mut b = good.clone();
        b[11] = p;
        assert_eq!(Hello::decode(&b), Err(WireError::BadEnum("platform")));
    }
    let mut bad_name = hello();
    bad_name.name = "a\nb".into();
    assert!(bad_name.encode().is_err());
    let mut bad_build = hello();
    bad_build.game_build = "x".repeat(33);
    assert!(bad_build.encode().is_err());
    let mut bad_range = hello();
    bad_range.min_wire = 2;
    assert!(bad_range.encode().is_err());
}

#[test]
fn welcome_validation() {
    let good = welcome().encode().unwrap();
    for s in [6u8, 255] {
        let mut b = good.clone();
        b[0] = s;
        assert_eq!(Welcome::decode(&b), Err(WireError::BadEnum("status")));
    }
    // settings bit 2
    let mut b = good.clone();
    b[7..11].copy_from_slice(&4u32.to_le_bytes());
    assert_eq!(Welcome::decode(&b), Err(WireError::BadEnum("settings")));
    for id in [0u8, 1, 9] {
        let mut w = welcome();
        w.your_id = id;
        assert!(w.encode().is_err());
    }
    let mut w = welcome();
    w.max_players = 9;
    assert!(w.encode().is_err());
    let mut w = welcome();
    w.host_name = String::new();
    assert!(w.encode().is_err());
}

#[test]
fn quantisation_helpers() {
    use quant::*;
    assert_eq!(angle_to_wire(0.0), 0);
    assert_eq!(angle_to_wire(90.0), 16384);
    assert_eq!(angle_to_wire(-90.0), -16384);
    assert_eq!(angle_to_wire(-180.0), i16::MIN);
    assert_eq!(angle_to_wire(180.0), i16::MIN);
    assert_eq!(angle_to_wire(270.0), -16384);
    assert_eq!(angle_to_wire(f32::NAN), 0);
    assert_eq!(angle_to_wire(f32::INFINITY), 0);
    assert!((angle_from_wire(16384) - 90.0).abs() < 1e-4);
    for d in [-179.9f32, -45.5, 0.01, 33.3, 179.9] {
        assert!((angle_from_wire(angle_to_wire(d)) - d).abs() < 0.0035);
    }
    assert_eq!(velocity_to_wire(1e9), i16::MAX);
    assert_eq!(velocity_to_wire(-1e9), i16::MIN);
    assert_eq!(velocity_to_wire(f32::NAN), 0);
    assert_eq!(velocity_to_wire(f32::INFINITY), i16::MAX);
    assert_eq!(velocity_to_wire(123.4), 123);
    assert_eq!(velocity_from_wire(-5), -5.0);
    assert_eq!(health_to_wire(0.0), 0);
    assert_eq!(health_to_wire(100.0), 255);
    assert_eq!(health_to_wire(150.0), 255);
    assert_eq!(health_to_wire(-5.0), 0);
    assert_eq!(health_to_wire(f32::NAN), 0);
    assert!((health_from_wire(255) - 100.0).abs() < 1e-3);
    assert_eq!(quat_to_wire([0.0, 0.0, 0.0, 1.0]), [0, 0, 0, 32767]);
    assert_eq!(quat_to_wire([0.0; 4]), [0, 0, 0, 32767]);
    assert_eq!(quat_to_wire([f32::NAN, 0.0, 0.0, 1.0]), [0, 0, 0, 32767]);
    let q = quat_to_wire([1.0, 2.0, 3.0, 4.0]);
    let f = quat_from_wire(q);
    let n: f32 = f.iter().map(|c| c * c).sum();
    assert!((n - 1.0).abs() < 1e-3);
    assert!((f[3] - 4.0 / 30f32.sqrt()).abs() < 1e-3);
    assert_eq!(quat_from_wire([0; 4]), [0.0, 0.0, 0.0, 1.0]);
    // A quantised rotation always passes the decoder's check.
    let v = VehicleState {
        owner: 2,
        t_ms: 0,
        record: 0,
        pos: [0.0; 3],
        rot: q,
        vel: [0; 3],
        ang_vel: [0; 3],
        flags: 0,
        health: 0,
    };
    assert!(Message::VehicleState(v).encode().is_ok());
}

#[test]
fn reader_and_writer_limits() {
    let mut r = Reader::new(&[1, 2, 3]);
    assert_eq!(r.u16(), Ok(0x0201));
    assert_eq!(r.u16(), Err(WireError::Truncated));
    assert_eq!(r.remaining(), 1);
    assert_eq!(r.clone().finish(), Err(WireError::Trailing));
    assert_eq!(r.u8(), Ok(3));
    assert_eq!(r.finish(), Ok(()));
    assert_eq!(Reader::new(&[3, b'a']).str8(8), Err(WireError::Truncated));
    assert_eq!(
        Reader::new(&[3, b'a', b'b', b'c']).str8(2),
        Err(WireError::TooLong)
    );
    assert_eq!(Reader::new(&[3, b'a', b'b', b'c']).str8(3), Ok("abc"));
    let mut w = Writer::with_limit(3);
    assert!(w.u16(1).is_ok());
    assert_eq!(w.u16(1), Err(WireError::TooLarge));
    assert_eq!(w.len(), 2);
    assert_eq!(
        Writer::new().str8(&"a".repeat(256), 1000),
        Err(WireError::TooLong)
    );
}
