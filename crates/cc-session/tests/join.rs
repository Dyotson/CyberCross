//! Joining: ids, refusals, the picture a new guest receives.
mod common;

use cc_session::{Error, Event, SessionState};
use cc_wire::{BodyType, HealthState, Message, Platform, SettingsFlags, WelcomeStatus};
use common::*;

fn joined_ids(events: &[Event]) -> Vec<(u8, bool)> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::PeerJoined {
                id,
                already_present,
                ..
            } => Some((*id, *already_present)),
            _ => None,
        })
        .collect()
}

#[test]
fn one_guest_joins() {
    let mut net = Net::with_host(1, host_config("Host"));
    let g = net.add_guest(guest_config("Alice", 0x11), Link::clean(20));
    assert!(net.run_until_true(secs(5), |n| n.joined(g)));
    net.run_for(ms(300));

    assert_eq!(net.session(0).local_id(), 1);
    assert_eq!(net.session(g).local_id(), 2);
    assert_eq!(net.session(0).stats().players, 2);
    assert_eq!(net.session(g).stats().players, 2);

    let host_events = net.take_events(0);
    assert_eq!(joined_ids(&host_events), vec![(2, false)]);
    let Some(Event::PeerJoined {
        platform,
        body,
        record,
        name,
        ..
    }) = host_events
        .iter()
        .find(|e| matches!(e, Event::PeerJoined { .. }))
    else {
        panic!("no PeerJoined")
    };
    assert_eq!(
        (*platform, *body, *record, name.as_str()),
        (Platform::Windows, BodyType::Feminine, 0x1011, "Alice")
    );

    let guest_events = net.take_events(g);
    assert!(matches!(
        guest_events.first(),
        Some(Event::State {
            state: SessionState::Joined,
            error: None
        })
    ));
    assert_eq!(joined_ids(&guest_events), vec![(1, true)]);
    assert!(guest_events.iter().any(
        |e| matches!(e, Event::Settings { flags } if flags.contains(SettingsFlags::HOST_CLOCK))
    ));
}

#[test]
fn three_and_seven_guests_see_each_other() {
    for n in [3usize, 7] {
        let mut net = star(2, n, |_| Link::clean(15));
        assert_eq!(net.session(0).stats().players as usize, n + 1);
        let host_events = net.take_events(0);
        let ids: Vec<u8> = joined_ids(&host_events).iter().map(|(i, _)| *i).collect();
        assert_eq!(ids, (2..=n as u8 + 1).collect::<Vec<_>>());
        for g in 1..=n {
            let ev = net.take_events(g);
            let me = g as u8 + 1;
            let seen = joined_ids(&ev);
            assert!(!seen.iter().any(|(id, _)| *id == me), "joined for itself");
            // Everyone who was there before is flagged, everyone after is not.
            for (id, present) in &seen {
                assert_eq!(*present, *id < me, "guest {me} saw {id}");
            }
            let mut all: Vec<u8> = seen.iter().map(|(i, _)| *i).collect();
            all.sort_unstable();
            let expect: Vec<u8> = (1..=n as u8 + 1).filter(|i| *i != me).collect();
            assert_eq!(all, expect);
            assert_eq!(net.session(g).playback().lock().unwrap().len(), n);
        }
    }
}

#[test]
fn eighth_guest_is_refused_as_full() {
    let mut net = star(3, 7, |_| Link::clean(10));
    let late = net.add_guest(guest_config("Late", 0x40), Link::clean(10));
    assert!(net.run_until_true(secs(5), |n| n.session(late).is_finished()));
    let ev = net.take_events(late);
    assert_eq!(
        ev,
        vec![Event::State {
            state: SessionState::Offline,
            error: Some(Error::Full)
        }]
    );
    assert_eq!(net.session(0).stats().players, 8);
    assert_eq!(net.session(0).footprint().guests, 7);
}

#[test]
fn smaller_sessions_can_be_configured() {
    let mut cfg = host_config("Host");
    cfg.max_players = 3;
    let mut net = Net::with_host(4, cfg);
    for i in 0..3 {
        net.add_guest(guest_config("G", 0x20 + i), Link::clean(5));
    }
    net.run_for(secs(3));
    assert!(net.joined(1) && net.joined(2));
    assert!(net.session(3).is_finished());
    assert_eq!(net.session(0).max_players(), 3);
    assert_eq!(net.session(1).max_players(), 3);
}

#[test]
fn wrong_game_patch_is_refused_but_zero_is_a_wildcard() {
    let mut net = Net::with_host(5, host_config("Host"));
    let mut bad = guest_config("Old", 0x31);
    bad.game_patch = 2400;
    let g = net.add_guest(bad, Link::clean(10));
    assert!(net.run_until_true(secs(5), |n| n.session(g).is_finished()));
    assert!(net.take_events(g).contains(&Event::State {
        state: SessionState::Offline,
        error: Some(Error::GamePatch)
    }));

    let mut tool = guest_config("Bot", 0x32);
    tool.game_patch = 0;
    tool.platform = Platform::Headless;
    let t = net.add_guest(tool, Link::clean(10));
    assert!(net.run_until_true(secs(5), |n| n.joined(t)));

    // The host can be the headless side too.
    let mut host_cfg = host_config("Tool");
    host_cfg.game_patch = 0;
    let mut net = Net::with_host(6, host_cfg);
    let g = net.add_guest(guest_config("Player", 0x33), Link::clean(10));
    assert!(net.run_until_true(secs(5), |n| n.joined(g)));
}

#[test]
fn incompatible_wire_versions_are_refused() {
    let mut net = Net::with_host(7, host_config("Host"));
    let mut future = guest_config("Future", 0x34);
    future.wire_version = 2;
    future.min_wire = 2;
    let g = net.add_guest(future, Link::clean(10));
    assert!(net.run_until_true(secs(5), |n| n.session(g).is_finished()));
    assert!(net.take_events(g).contains(&Event::State {
        state: SessionState::Offline,
        error: Some(Error::WireVersion)
    }));

    // A newer build that still speaks version 1 settles on it.
    let mut compat = guest_config("Compat", 0x35);
    compat.wire_version = 2;
    compat.min_wire = 1;
    let c = net.add_guest(compat, Link::clean(10));
    assert!(net.run_until_true(secs(5), |n| n.joined(c)));

    // And an old build against a host that has moved on.
    let mut host = host_config("NewHost");
    host.wire_version = 3;
    host.min_wire = 2;
    let mut net = Net::with_host(8, host);
    let old = net.add_guest(guest_config("Old", 0x36), Link::clean(10));
    assert!(net.run_until_true(secs(5), |n| n.session(old).is_finished()));
    assert!(net.take_events(old).contains(&Event::State {
        state: SessionState::Offline,
        error: Some(Error::WireVersion)
    }));
}

#[test]
fn refusal_statuses_carry_the_host_versions() {
    let mut net = Net::with_host(9, host_config("Host"));
    let g = net.add_raw_guest(&hello_bytes("Raw", 0x50, 2400, 1, 1), 1, Link::clean(10));
    net.run_for(secs(1));
    let w = net.raw(g).rejected.clone().expect("a refusal");
    assert_eq!(w.status, WelcomeStatus::GamePatch);
    assert_eq!((w.wire_version, w.game_patch, w.your_id), (1, PATCH, 0));
    assert_eq!(net.session(0).footprint().guests, 0);
    assert_eq!(net.session(0).footprint().connections, 0);
}

#[test]
fn bad_names_are_refused() {
    let mut net = Net::with_host(10, host_config("Host"));
    // A name with a control character never decodes, so the host cannot read the rest of
    // the Hello and answers NameRejected.
    let mut hello = hello_bytes("Okay", 0x51, PATCH, 1, 1);
    let at = hello.iter().position(|&b| b == b'O').unwrap();
    hello[at + 1] = 0x07;
    let g = net.add_raw_guest(&hello, 1, Link::clean(10));
    net.run_for(secs(1));
    assert_eq!(
        net.raw(g).rejected.clone().map(|w| w.status),
        Some(WelcomeStatus::NameRejected)
    );
    let bad = guest_config("   ", 0x52);
    assert!(cc_session::Session::join(bad, net.now, &[cc_net::Path::Relay(1)]).is_err());
}

#[test]
fn name_faults_are_answered_with_status_five_and_other_faults_with_one() {
    let mut net = Net::with_host(12, host_config("Host"));
    // Offsets in a Hello for "Okay" with the build "raw": the build text starts at 15.
    let base = hello_bytes("Okay", 0x53, PATCH, 1, 1);
    let name_at = 15 + 3 + 8 + 16;
    assert_eq!(base[name_at], 4);
    let status = |net: &mut Net, hello: &[u8]| {
        let g = net.add_raw_guest(hello, 1, Link::clean(10));
        net.run_for(secs(1));
        net.raw(g).rejected.clone().map(|w| w.status)
    };

    let mut bad_utf8 = base.clone();
    bad_utf8[name_at + 1] = 0xFF;
    assert_eq!(
        status(&mut net, &bad_utf8),
        Some(WelcomeStatus::NameRejected)
    );

    let long = hello_bytes(&"n".repeat(24), 0x54, PATCH, 1, 1);
    let mut too_long = long[..name_at].to_vec();
    too_long.push(30);
    too_long.extend_from_slice(&[b'n'; 30]);
    too_long.extend_from_slice(&long[name_at + 1 + 24..]);
    assert_eq!(
        status(&mut net, &too_long),
        Some(WelcomeStatus::NameRejected)
    );

    // A control character in the game build is not the name's fault.
    let mut bad_build = base.clone();
    bad_build[15] = 0x07;
    assert_eq!(
        status(&mut net, &bad_build),
        Some(WelcomeStatus::WireVersion)
    );

    // A truncated Hello is not the name's fault either.
    assert_eq!(
        status(&mut net, &base[..name_at + 2]),
        Some(WelcomeStatus::WireVersion)
    );
}

#[test]
fn a_guest_still_pending_cannot_be_kicked() {
    let mut net = Net::with_host(13, host_config("Host"));
    net.take_events(0);
    let g = net.add_raw_guest(&hello_bytes("Late", 0x61, PATCH, 1, 1), 1, Link::clean(10));
    // The slot exists as soon as the Hello is accepted, before the join is announced.
    assert!(net.run_until_true(secs(2), |n| n.session(0).footprint().guests == 1));
    assert_eq!(
        net.send(0, cc_session::Outgoing::Kick { target: 2 }),
        Err(Error::BadArgument)
    );
    net.run_for(secs(2));
    assert_eq!(net.raw(g).welcome.as_ref().map(|w| w.your_id), Some(2));
    assert!(net.session(0).footprint().guests == 1);
}

#[test]
fn local_configuration_errors() {
    let mut cfg = guest_config("V", 1);
    cfg.name = String::new();
    assert_eq!(
        cc_session::Session::join(cfg, ms(0), &[cc_net::Path::Relay(1)]).err(),
        Some(Error::BadName)
    );
    assert_eq!(
        cc_session::Session::join(guest_config("V", 1), ms(0), &[]).err(),
        Some(Error::NoPaths)
    );
    let mut cfg = host_config("");
    cfg.name = "x\u{202e}y".into();
    assert_eq!(cc_session::Session::host(cfg).err(), Some(Error::BadName));
}

#[test]
fn join_picture_arrives_in_the_specified_order() {
    let mut net = star(11, 2, |_| Link::clean(10));
    // Give the host and guest 2 something held.
    net.send(
        0,
        cc_session::Outgoing::Equip {
            slot: 0,
            item: 0xAA,
        },
    )
    .unwrap();
    net.send(
        0,
        cc_session::Outgoing::Health {
            percent: 80,
            state: HealthState::Alive,
        },
    )
    .unwrap();
    net.send(
        0,
        cc_session::Outgoing::Appearance {
            body: BodyType::Masculine,
            record: 0x77,
        },
    )
    .unwrap();
    net.send(
        0,
        cc_session::Outgoing::Settings {
            flags: SettingsFlags::FRIENDLY_FIRE | SettingsFlags::HOST_CLOCK,
        },
    )
    .unwrap();
    net.send(
        0,
        cc_session::Outgoing::WorldTime {
            game_seconds: 3600,
            weather: 9,
        },
    )
    .unwrap();
    net.send(
        1,
        cc_session::Outgoing::VehicleEnter {
            seat: 0,
            record: 0xCA4,
        },
    )
    .unwrap();
    net.send(
        2,
        cc_session::Outgoing::Equip {
            slot: 0,
            item: 0xBB,
        },
    )
    .unwrap();
    // Only the weapon in hand is held for late joiners; other slots are not restated.
    net.send(
        2,
        cc_session::Outgoing::Equip {
            slot: 1,
            item: 0xCC,
        },
    )
    .unwrap();
    net.send(
        2,
        cc_session::Outgoing::Health {
            percent: 10,
            state: HealthState::Downed,
        },
    )
    .unwrap();
    net.send(
        2,
        cc_session::Outgoing::Appearance {
            body: BodyType::Feminine,
            record: 0x78,
        },
    )
    .unwrap();
    net.send(
        2,
        cc_session::Outgoing::VehicleEnter {
            seat: 1,
            record: 0xCA5,
        },
    )
    .unwrap();
    net.send(2, cc_session::Outgoing::VehicleExit).unwrap();
    net.send(
        2,
        cc_session::Outgoing::VehicleEnter {
            seat: 3,
            record: 0xCA6,
        },
    )
    .unwrap();
    net.run_for(secs(1));

    let raw = net.add_raw_guest(&hello_bytes("Late", 0x60, PATCH, 1, 1), 1, Link::clean(10));
    net.run_for(secs(2));
    assert_eq!(net.raw(raw).welcome.as_ref().map(|w| w.your_id), Some(4));
    let picture = net.raw(raw).take_messages();
    let kinds: Vec<String> = picture
        .iter()
        .map(|m| match m {
            Message::PeerJoined { id, .. } => format!("joined {id}"),
            Message::Equip { id, item, .. } => format!("equip {id} {item:x}"),
            Message::Health { id, percent, .. } => format!("health {id} {percent}"),
            Message::VehicleEnter { id, record, .. } => format!("vehicle {id} {record:x}"),
            Message::Appearance { id, record, .. } => format!("look {id} {record:x}"),
            Message::Settings { flags } => format!("settings {}", flags.bits()),
            Message::WorldTime(t) => format!("time {}", t.game_seconds),
            other => format!("other {}", other.msg_type()),
        })
        .collect();
    assert_eq!(
        kinds,
        vec![
            "joined 1",
            "joined 2",
            "joined 3",
            "joined 4",
            "equip 1 aa",
            "health 1 80",
            "look 1 77",
            "vehicle 2 ca4",
            "equip 3 bb",
            "health 3 10",
            "vehicle 3 ca6",
            "look 3 78",
            "settings 3",
            "time 3600",
        ]
    );
    // The existing guests are told about the newcomer.
    for g in 1..=2 {
        let ev = net.take_events(g);
        assert!(joined_ids(&ev).contains(&(4, false)), "guest {g}: {ev:?}");
    }
}

#[test]
fn a_guest_is_present_only_once_the_transport_says_connected() {
    let mut net = Net::with_host(12, host_config("Host"));
    let g = net.add_guest(guest_config("Quiet", 0x61), Link::clean(10));
    // The handshake reaches the host (10 ms), its answer is on the way back; everything
    // the guest sends after that is lost.
    net.run_for(ms(15));
    net.links[g].block_to_host = true;
    net.run_for(ms(300));
    // The guest got its Welcome, the host never heard from it.
    assert!(net.joined(g));
    assert_eq!(net.session(0).stats().players, 1);
    assert!(joined_ids(&net.take_events(0)).is_empty());
    assert_eq!(net.session(0).footprint().guests, 1);

    net.links[g].block_to_host = false;
    net.run_for(secs(2));
    assert_eq!(net.session(0).stats().players, 2);
    assert_eq!(joined_ids(&net.take_events(0)), vec![(2, false)]);
}
