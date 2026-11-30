//! What the host forwards, to whom, and what it does with forged ids and over-eager guests.
mod common;

use cc_net::CloseReason;
use cc_session::{abi, Event, Outgoing};
use cc_wire::{
    BodyType, Fire, HealthState, HitFlags, Message, MoveState, PlayerFlags, PlayerState,
    SettingsFlags, VehicleState, WorldTime,
};
use common::*;

/// A host with two transport-only guests, A (id 2) and B (id 3), and a session guest S (id 4).
struct Rig {
    net: Net,
    a: usize,
    b: usize,
    s: usize,
}

fn rig(friendly_fire: bool) -> Rig {
    let mut cfg = host_config("Host");
    if friendly_fire {
        cfg.settings |= SettingsFlags::FRIENDLY_FIRE;
    }
    let mut net = Net::with_host(31, cfg);
    let a = net.add_raw_guest(&hello_bytes("A", 0xA1, PATCH, 1, 1), 1, Link::clean(10));
    net.run_for(ms(300));
    let b = net.add_raw_guest(&hello_bytes("B", 0xB1, PATCH, 1, 1), 1, Link::clean(10));
    net.run_for(ms(300));
    let s = net.add_guest(guest_config("S", 0xC1), Link::clean(10));
    net.run_for(secs(1));
    assert_eq!(net.raw(a).welcome.as_ref().map(|w| w.your_id), Some(2));
    assert_eq!(net.raw(b).welcome.as_ref().map(|w| w.your_id), Some(3));
    assert!(net.joined(s));
    net.raw(a).take_messages();
    net.raw(b).take_messages();
    net.take_events(0);
    net.take_events(s);
    Rig { net, a, b, s }
}

fn state(id: u8) -> PlayerState {
    PlayerState {
        id,
        t_ms: 1000,
        flags: PlayerFlags::EMPTY,
        pos: [1.0, 2.0, 3.0],
        vel: [0, 0, 0],
        yaw: 0,
        pitch: 0,
        health: 255,
        move_state: MoveState::Idle,
        seat: 255,
    }
}

/// Every message a guest can send, with a wrong id in each id field, and the same message
/// with the right one.
fn guest_messages(forged: u8, real: u8) -> Vec<(Message, Message)> {
    let pair = |f: &dyn Fn(u8) -> Message| (f(forged), f(real));
    vec![
        pair(&|id| Message::PlayerState(state(id))),
        pair(&|id| {
            Message::VehicleState(VehicleState {
                owner: id,
                t_ms: 5,
                record: 9,
                pos: [0.0; 3],
                rot: [0, 0, 0, 32767],
                vel: [0; 3],
                ang_vel: [0; 3],
                flags: 0,
                health: 255,
            })
        }),
        pair(&|id| {
            Message::Fire(Fire {
                id,
                weapon: 3,
                origin: [0.0; 3],
                target: [1.0; 3],
                flags: 1,
            })
        }),
        pair(&|id| Message::Chat {
            from: id,
            text: "hello".into(),
        }),
        pair(&|id| Message::Equip {
            id,
            slot: 1,
            item: 0x77,
        }),
        pair(&|id| Message::Health {
            id,
            percent: 50,
            state: HealthState::Downed,
        }),
        pair(&|id| Message::VehicleEnter {
            id,
            record: 0x99,
            seat: 2,
        }),
        pair(&|id| Message::VehicleExit { id }),
        pair(&|id| Message::Marker {
            from: id,
            kind: 3,
            pos: [4.0, 5.0, 6.0],
        }),
        pair(&|id| Message::Appearance {
            id,
            body: BodyType::Masculine,
            record: 0x55,
        }),
    ]
}

#[test]
fn guest_messages_are_forwarded_with_the_real_sender_to_everyone_else() {
    let Rig { mut net, a, b, s } = rig(false);
    for (forged, real) in guest_messages(7, 2) {
        net.raw_send_msg(a, &forged);
        net.run_for(ms(100));
        let kind = real.msg_type();
        assert_eq!(
            net.raw(b).take_messages(),
            vec![real.clone()],
            "B, type {kind:#x}"
        );
        assert!(
            net.raw(a).take_messages().is_empty(),
            "echo to the sender, type {kind:#x}"
        );
        let events = net.take_events(s);
        let host_events = net.take_events(0);
        // The session guest and the host both react (states go to the playback instead).
        let expect_events = !matches!(real, Message::PlayerState(_) | Message::VehicleState(_));
        assert_eq!(
            !events.is_empty(),
            expect_events,
            "S events, type {kind:#x}: {events:?}"
        );
        assert_eq!(
            !host_events.is_empty(),
            expect_events,
            "host events, type {kind:#x}"
        );
        for e in events.iter().chain(&host_events) {
            let who = match e {
                Event::Chat { from, .. } | Event::Marker { from, .. } => *from,
                Event::Equip { id, .. }
                | Event::Fire { id, .. }
                | Event::Health { id, .. }
                | Event::VehicleEnter { id, .. }
                | Event::VehicleExit { id }
                | Event::Appearance { id, .. } => *id,
                other => panic!("unexpected {other:?}"),
            };
            assert_eq!(who, 2, "event carries the real sender");
        }
    }
    // The states fed the playbacks under the real id.
    assert!(net.view(0, 2).unwrap().has_state);
    assert!(net.view(s, 2).unwrap().has_state);
    assert!(net.view(0, 7).is_none());
}

#[test]
fn the_host_forwards_its_own_messages_to_every_guest() {
    let Rig { mut net, a, b, s } = rig(false);
    let sends = [
        Outgoing::Chat { text: "hi".into() },
        Outgoing::Equip { slot: 0, item: 5 },
        Outgoing::Fire {
            flags: 0,
            weapon: 1,
            origin: [0.0; 3],
            target: [1.0; 3],
        },
        Outgoing::Health {
            percent: 90,
            state: HealthState::Alive,
        },
        Outgoing::VehicleEnter { seat: 0, record: 6 },
        Outgoing::VehicleExit,
        Outgoing::WorldTime {
            game_seconds: 100,
            weather: 4,
        },
        Outgoing::Settings {
            flags: SettingsFlags::HOST_CLOCK,
        },
        Outgoing::Marker {
            kind: 1,
            pos: [1.0, 2.0, 3.0],
        },
        Outgoing::Appearance {
            body: BodyType::Feminine,
            record: 8,
        },
    ];
    for out in sends {
        net.send(0, out.clone()).unwrap();
        net.run_for(ms(100));
        let code = out.code();
        let ma = net.raw(a).take_messages();
        let mb = net.raw(b).take_messages();
        assert_eq!(ma.len(), 1, "A, code {code}: {ma:?}");
        assert_eq!(ma, mb, "code {code}");
        // The id fields name the host.
        if let Some(who) = ma[0].sender() {
            assert_eq!(who, 1, "code {code}");
        }
        assert!(!net.take_events(s).is_empty(), "S, code {code}");
        assert!(
            net.take_events(0).is_empty(),
            "the host does not echo its own messages"
        );
    }
}

#[test]
fn host_only_messages_are_not_forwarded_and_earn_strikes() {
    let Rig { mut net, a, b, .. } = rig(false);
    let host_only = [
        Message::PeerJoined {
            id: 5,
            platform: cc_wire::Platform::Windows,
            name: "Ghost".into(),
            body: BodyType::Unknown,
            record: 0,
        },
        Message::PeerLeft {
            id: 3,
            reason: cc_wire::CloseReason::Kicked,
        },
        Message::Kick { target: 3 },
        Message::Settings {
            flags: SettingsFlags::FRIENDLY_FIRE,
        },
        Message::WorldTime(WorldTime {
            t_ms: 0,
            game_seconds: 1,
            weather: 0,
        }),
    ];
    for m in &host_only {
        net.raw_send_msg(a, m);
    }
    net.run_for(ms(200));
    assert!(net.raw(b).take_messages().is_empty());
    assert!(net.raw(a).closed.is_none(), "five strikes are not enough");
    assert_eq!(net.session(0).settings(), SettingsFlags::HOST_CLOCK);
    // Three more and the connection is closed with a protocol error.
    for _ in 0..3 {
        net.raw_send_msg(a, &host_only[2]);
    }
    net.run_for(ms(300));
    assert_eq!(net.raw(a).closed, Some((CloseReason::ProtocolError, true)));
    let host_events = net.take_events(0);
    assert!(host_events.iter().any(|e| matches!(
        e,
        Event::PeerLeft {
            id: 2,
            reason: cc_wire::CloseReason::ProtocolError,
            ..
        }
    )));
    // B learns about it.
    assert!(net.raw(b).take_messages().iter().any(|m| matches!(
        m,
        Message::PeerLeft {
            id: 2,
            reason: cc_wire::CloseReason::ProtocolError
        }
    )));
}

#[test]
fn hit_reaches_only_its_target_and_only_with_friendly_fire() {
    for ff in [false, true] {
        let Rig { mut net, a, b, s } = rig(ff);
        let hit = |target| Message::Hit {
            from: 6,
            target,
            damage: 12.5,
            flags: HitFlags::HEADSHOT,
        };
        let stamped = |target| Message::Hit {
            from: 2,
            target,
            damage: 12.5,
            flags: HitFlags::HEADSHOT,
        };
        // At another raw guest.
        net.raw_send_msg(a, &hit(3));
        net.run_for(ms(100));
        let got_b = net.raw(b).take_messages();
        assert_eq!(got_b, if ff { vec![stamped(3)] } else { vec![] }, "ff={ff}");
        // At the session guest: only it sees it.
        net.raw_send_msg(a, &hit(4));
        net.run_for(ms(100));
        let events = net.take_events(s);
        let hits: Vec<_> = events
            .iter()
            .filter(|e| matches!(e, Event::Hit { .. }))
            .collect();
        assert_eq!(hits.len(), usize::from(ff));
        if ff {
            assert_eq!(
                hits[0],
                &Event::Hit {
                    from: 2,
                    flags: HitFlags::HEADSHOT,
                    damage: 12.5
                }
            );
        }
        assert!(net.raw(b).take_messages().is_empty());
        // At the host.
        net.raw_send_msg(a, &hit(1));
        net.run_for(ms(100));
        let host_hits = net
            .take_events(0)
            .into_iter()
            .filter(|e| matches!(e, Event::Hit { .. }))
            .count();
        assert_eq!(host_hits, usize::from(ff));
        assert!(net.raw(b).take_messages().is_empty());
        assert!(!net
            .take_events(s)
            .iter()
            .any(|e| matches!(e, Event::Hit { .. })));
        // At itself, at nobody, and at an id that is no player: nothing, and no strikes.
        for target in [2, 7, 8] {
            net.raw_send_msg(a, &hit(target));
        }
        net.run_for(ms(100));
        assert!(net.raw(b).take_messages().is_empty());
        assert!(net.raw(a).take_messages().is_empty());
        for _ in 0..20 {
            net.raw_send_msg(a, &hit(7));
        }
        net.run_for(ms(300));
        assert!(net.raw(a).closed.is_none(), "dropped hits are not strikes");

        // The host's own hits follow the same rule.
        net.raw(b).take_messages();
        net.send(
            0,
            Outgoing::Hit {
                target: 3,
                flags: HitFlags::EMPTY,
                damage: 3.0,
            },
        )
        .unwrap();
        net.run_for(ms(100));
        let got = net.raw(b).take_messages();
        assert_eq!(got.len(), usize::from(ff), "host hit, ff={ff}");
        assert!(net.raw(a).take_messages().is_empty());
        assert_eq!(
            net.send(
                0,
                Outgoing::Hit {
                    target: 1,
                    flags: HitFlags::EMPTY,
                    damage: 3.0
                }
            ),
            Err(cc_session::Error::BadArgument)
        );
        assert_eq!(
            net.send(
                0,
                Outgoing::Hit {
                    target: 6,
                    flags: HitFlags::EMPTY,
                    damage: 3.0
                }
            ),
            Err(cc_session::Error::BadArgument)
        );
    }
}

#[test]
fn session_guests_send_through_the_host_to_the_others() {
    let Rig { mut net, a, b, s } = rig(true);
    net.send(
        s,
        Outgoing::Chat {
            text: "from S".into(),
        },
    )
    .unwrap();
    net.send(
        s,
        Outgoing::Equip {
            slot: 0,
            item: 0x42,
        },
    )
    .unwrap();
    // A slot other than the weapon in hand is forwarded, but is not the weapon.
    net.send(
        s,
        Outgoing::Equip {
            slot: 2,
            item: 0x99,
        },
    )
    .unwrap();
    net.send(
        s,
        Outgoing::Marker {
            kind: 2,
            pos: [9.0, 8.0, 7.0],
        },
    )
    .unwrap();
    net.send(
        s,
        Outgoing::Hit {
            target: 3,
            flags: HitFlags::MELEE,
            damage: 1.0,
        },
    )
    .unwrap();
    net.run_for(ms(300));
    for raw in [a, b] {
        let m = net.raw(raw).take_messages();
        assert!(m.contains(&Message::Chat {
            from: 4,
            text: "from S".into()
        }));
        assert!(m.contains(&Message::Equip {
            id: 4,
            slot: 0,
            item: 0x42
        }));
        assert!(m.contains(&Message::Equip {
            id: 4,
            slot: 2,
            item: 0x99
        }));
        assert!(m.contains(&Message::Marker {
            from: 4,
            kind: 2,
            pos: [9.0, 8.0, 7.0]
        }));
        let hit = m.iter().any(|m| {
            matches!(
                m,
                Message::Hit {
                    from: 4,
                    target: 3,
                    ..
                }
            )
        });
        assert_eq!(hit, raw == b);
    }
    // And the weapon in hand is part of the roster facts.
    assert_eq!(net.view(0, 4).unwrap().weapon, 0x42);
    assert_eq!(net.view(0, 4).unwrap().u64_field(abi::F_WEAPON), 0x42);
}

#[test]
fn guests_cannot_send_host_messages_or_bad_values() {
    let Rig { mut net, s, .. } = rig(false);
    for out in [
        Outgoing::Kick { target: 2 },
        Outgoing::Settings {
            flags: SettingsFlags::EMPTY,
        },
        Outgoing::WorldTime {
            game_seconds: 1,
            weather: 0,
        },
    ] {
        assert_eq!(net.send(s, out), Err(cc_session::Error::NotHost));
    }
    let bad = [
        Outgoing::Chat {
            text: String::new(),
        },
        Outgoing::Chat {
            text: "x".repeat(201),
        },
        Outgoing::Chat {
            text: "tab\there".into(),
        },
        Outgoing::Health {
            percent: 101,
            state: HealthState::Alive,
        },
        Outgoing::Hit {
            target: 0,
            flags: HitFlags::EMPTY,
            damage: 1.0,
        },
        Outgoing::Hit {
            target: 3,
            flags: HitFlags::EMPTY,
            damage: -1.0,
        },
        Outgoing::Hit {
            target: 3,
            flags: HitFlags::EMPTY,
            damage: f32::NAN,
        },
        Outgoing::Marker {
            kind: 0,
            pos: [f32::INFINITY, 0.0, 0.0],
        },
        Outgoing::Marker {
            kind: 0,
            pos: [200_000.0, 0.0, 0.0],
        },
        Outgoing::Fire {
            flags: 0,
            weapon: 0,
            origin: [f32::NAN; 3],
            target: [0.0; 3],
        },
    ];
    for out in bad {
        assert_eq!(
            net.send(s, out.clone()),
            Err(cc_session::Error::BadArgument),
            "{out:?}"
        );
        assert_eq!(
            net.send(0, out.clone()),
            Err(cc_session::Error::BadArgument),
            "{out:?}"
        );
    }
}

fn count_inbox(net: &mut Net, raw: usize, f: impl Fn(&Message) -> bool) -> usize {
    net.raw(raw).take_messages().iter().filter(|m| f(m)).count()
}

#[test]
fn each_rate_limit_drops_the_excess_without_a_strike() {
    let Rig { mut net, a, b, .. } = rig(true);
    let flood = |net: &mut Net, make: &dyn Fn(u32) -> Message, n: u32| {
        for i in 0..n {
            net.raw_send_msg(a, &make(i));
        }
        net.run_for(ms(200));
    };

    // 30 player states a second.
    let ps = |i: u32| {
        Message::PlayerState(PlayerState {
            t_ms: 1000 + i * 50,
            ..state(2)
        })
    };
    flood(&mut net, &ps, 100);
    assert_eq!(
        count_inbox(&mut net, b, |m| matches!(m, Message::PlayerState(_))),
        30
    );
    net.run_for(secs(2));
    flood(&mut net, &ps, 100);
    assert_eq!(
        count_inbox(&mut net, b, |m| matches!(m, Message::PlayerState(_))),
        30
    );

    // 30 vehicle states.
    let vs = |i: u32| {
        Message::VehicleState(VehicleState {
            owner: 2,
            t_ms: i,
            record: 1,
            pos: [0.0; 3],
            rot: [0, 0, 0, 32767],
            vel: [0; 3],
            ang_vel: [0; 3],
            flags: 0,
            health: 1,
        })
    };
    net.run_for(secs(2));
    flood(&mut net, &vs, 100);
    assert_eq!(
        count_inbox(&mut net, b, |m| matches!(m, Message::VehicleState(_))),
        30
    );

    // 30 shots.
    let fire = |_| {
        Message::Fire(Fire {
            id: 2,
            weapon: 1,
            origin: [0.0; 3],
            target: [0.0; 3],
            flags: 0,
        })
    };
    net.run_for(secs(2));
    flood(&mut net, &fire, 100);
    assert_eq!(
        count_inbox(&mut net, b, |m| matches!(m, Message::Fire(_))),
        30
    );

    // 60 reliable messages a second, all kinds together.
    let eq = |i: u32| Message::Equip {
        id: 2,
        slot: 0,
        item: u64::from(i) + 1,
    };
    net.run_for(secs(2));
    net.raw(b).take_messages();
    flood(&mut net, &eq, 100);
    assert_eq!(
        count_inbox(&mut net, b, |m| matches!(m, Message::Equip { .. })),
        60
    );
    // The bucket refills at 60 a second: 700 ms passed since the first burst arrived.
    net.run_for(ms(500));
    flood(&mut net, &eq, 100);
    let refilled = count_inbox(&mut net, b, |m| matches!(m, Message::Equip { .. }));
    assert!((41..=43).contains(&refilled), "{refilled}");

    // 4 chat lines a second, and chat counts as reliable too.
    let chat = |i: u32| Message::Chat {
        from: 2,
        text: format!("line {i}"),
    };
    net.run_for(secs(2));
    flood(&mut net, &chat, 20);
    assert_eq!(
        count_inbox(&mut net, b, |m| matches!(m, Message::Chat { .. })),
        4
    );
    net.run_for(secs(2));
    for i in 0..100 {
        net.raw_send_msg(a, &eq(i));
    }
    for i in 0..3 {
        net.raw_send_msg(a, &chat(i));
    }
    net.run_for(ms(200));
    assert_eq!(
        count_inbox(&mut net, b, |m| matches!(m, Message::Chat { .. })),
        0
    );

    assert!(
        net.raw(a).closed.is_none(),
        "limits drop, they do not punish"
    );
}

#[test]
fn malformed_known_messages_earn_strikes_and_unknown_ones_do_not() {
    let Rig { mut net, a, b, .. } = rig(false);
    // Unknown types, reliable and unreliable, any number of them.
    for i in 0..60u8 {
        net.raw_send(a, true, &[0x1E, i, 1, 2, 3]);
        net.raw_send(a, false, &[0x7F, i]);
        net.run_for(ms(20));
    }
    assert!(net.raw(a).closed.is_none());
    assert!(net.raw(b).take_messages().is_empty());

    let malformed: Vec<Vec<u8>> = vec![
        vec![],                                   // empty
        vec![0x03, 2],                            // chat without text
        vec![0x03, 2, 3, b'a', b'b', b'c', 0x07], // chat with trailing byte
        vec![0x03, 2, 2, 0x07, b'a'],             // chat with a control character
        vec![0x04, 2, 0, 1, 2],                   // truncated equip
        vec![0x07, 2, 101, 0],                    // health over 100
        vec![0x07, 2, 50, 9],                     // undefined health state
        vec![0x06, 2, 3, 0, 0, 0xC0, 0x7F, 0],    // hit with NaN damage
    ];
    for (i, bytes) in malformed.iter().enumerate() {
        net.raw_send(a, true, bytes);
        net.run_for(ms(50));
        if i < 7 {
            assert!(
                net.raw(a).closed.is_none(),
                "closed after {} strikes",
                i + 1
            );
        }
    }
    net.run_for(ms(200));
    assert_eq!(net.raw(a).closed, Some((CloseReason::ProtocolError, true)));
    assert!(net
        .raw(b)
        .take_messages()
        .iter()
        .any(|m| matches!(m, Message::PeerLeft { id: 2, .. })));
}

#[test]
fn a_known_message_on_the_wrong_kind_of_frame_is_a_strike() {
    let Rig { mut net, a, .. } = rig(false);
    let chat = Message::Chat {
        from: 2,
        text: "x".into(),
    }
    .encode()
    .unwrap();
    let ps = Message::PlayerState(state(2)).encode().unwrap();
    for _ in 0..4 {
        net.raw_send(a, false, &chat);
        net.raw_send(a, true, &ps);
        net.run_for(ms(30));
    }
    net.run_for(ms(200));
    assert_eq!(net.raw(a).closed, Some((CloseReason::ProtocolError, true)));
}

#[test]
fn nothing_is_forwarded_to_a_guest_that_is_not_yet_present() {
    // A guest that handshook but whose first packet is lost gets nothing and is not told
    // about anyone.
    let mut net = Net::with_host(40, host_config("Host"));
    let a = net.add_raw_guest(&hello_bytes("A", 0xA1, PATCH, 1, 1), 1, Link::clean(10));
    net.run_for(ms(300));
    let late = net.add_raw_guest(&hello_bytes("L", 0xA2, PATCH, 1, 1), 1, Link::clean(10));
    net.run_for(ms(15));
    net.links[late].block_to_host = true;
    net.run_for(ms(200));
    net.raw(a).take_messages();
    net.raw_send_msg(
        a,
        &Message::Chat {
            from: 2,
            text: "psst".into(),
        },
    );
    net.run_for(ms(200));
    assert!(net.raw(late).take_messages().is_empty());
}
