//! Leaving, being removed, timing out, ids coming back, and the guest's view of a bad host.
mod common;

use cc_net::CloseReason;
use cc_session::{Error, Event, Outgoing, SessionState};
use cc_wire::{Message, SettingsFlags, Welcome, WelcomeStatus};
use common::*;

fn offline(error: Option<Error>) -> Event {
    Event::State {
        state: SessionState::Offline,
        error,
    }
}

fn left(events: &[Event]) -> Vec<(u8, cc_wire::CloseReason)> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::PeerLeft { id, reason, .. } => Some((*id, *reason)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_guest_that_leaves_is_announced_and_its_id_is_reused() {
    let mut net = star(50, 3, |_| Link::clean(10));
    net.take_events(0);
    net.take_events(1);
    net.take_events(3);
    net.leave(2); // id 3
    net.run_for(secs(1));
    assert!(net.session(2).is_finished());
    assert_eq!(
        left(&net.take_events(0)),
        vec![(3, cc_wire::CloseReason::Normal)]
    );
    assert_eq!(
        left(&net.take_events(1)),
        vec![(3, cc_wire::CloseReason::Normal)]
    );
    assert_eq!(
        left(&net.take_events(3)),
        vec![(3, cc_wire::CloseReason::Normal)]
    );
    assert_eq!(net.session(0).stats().players, 3);
    assert!(net.session(1).playback().lock().unwrap().info(3).is_none());

    // The next player gets the freed id, not a new one.
    let newcomer = net.add_guest(guest_config("Again", 0x80), Link::clean(10));
    assert!(net.run_until_true(secs(5), |n| n.joined(newcomer)));
    assert_eq!(net.session(newcomer).local_id(), 3);
    net.run_for(ms(500));
    assert!(net.take_events(1).iter().any(|e| matches!(
        e,
        Event::PeerJoined {
            id: 3,
            already_present: false,
            ..
        }
    )));
    assert_eq!(net.session(0).footprint().guests, 3);
}

#[test]
fn ids_are_assigned_lowest_first_and_all_come_back() {
    let mut net = star(51, 7, |_| Link::clean(5));
    for g in [3usize, 1, 5] {
        net.leave(g);
    }
    net.run_for(secs(1));
    let mut got = Vec::new();
    for i in 0..3 {
        let n = net.add_guest(guest_config("N", 0x90 + i), Link::clean(5));
        assert!(net.run_until_true(secs(5), |n2| n2.joined(n)));
        got.push(net.session(n).local_id());
    }
    // Guest k holds id k+1: ids 2, 4 and 6 were freed, taken in ascending order.
    assert_eq!(got, vec![2, 4, 6]);
}

#[test]
fn a_kicked_guest_is_removed_and_cannot_come_back() {
    let mut net = star(52, 2, |_| Link::clean(10));
    net.take_events(0);
    net.take_events(1);
    net.take_events(2);
    net.send(0, Outgoing::Kick { target: 2 }).unwrap();
    net.run_for(secs(1));

    assert!(net.session(1).is_finished());
    assert!(net.take_events(1).contains(&offline(Some(Error::Kicked))));
    assert_eq!(
        left(&net.take_events(0)),
        vec![(2, cc_wire::CloseReason::Kicked)]
    );
    assert_eq!(
        left(&net.take_events(2)),
        vec![(2, cc_wire::CloseReason::Kicked)]
    );
    assert_eq!(net.session(0).footprint().guests, 1);

    // The same install id is refused, whatever the name.
    let mut again = guest_config("Renamed", 0x10);
    again.name = "Someone Else".into();
    let g = net.add_guest(again, Link::clean(10));
    assert!(net.run_until_true(secs(5), |n| n.session(g).is_finished()));
    assert!(net.take_events(g).contains(&offline(Some(Error::Kicked))));

    // A different install gets the freed place.
    let ok = net.add_guest(guest_config("Fresh", 0x99), Link::clean(10));
    assert!(net.run_until_true(secs(5), |n| n.joined(ok)));
    assert_eq!(net.session(ok).local_id(), 2);
}

#[test]
fn kick_needs_a_present_guest() {
    let mut net = star(53, 1, |_| Link::clean(10));
    for target in [0u8, 1, 3, 9] {
        assert_eq!(
            net.send(0, Outgoing::Kick { target }),
            Err(Error::BadArgument),
            "target {target}"
        );
    }
    net.send(0, Outgoing::Kick { target: 2 }).unwrap();
    // A second kick of the same guest is moot.
    assert_eq!(
        net.send(0, Outgoing::Kick { target: 2 }),
        Err(Error::BadArgument)
    );
}

#[test]
fn the_remembered_install_ids_stay_bounded() {
    let mut net = Net::with_host(54, host_config("Host"));
    let mut first_ids = Vec::new();
    for i in 0..300u32 {
        let id = [
            (i & 0xFF) as u8,
            (i >> 8) as u8,
            0xAB,
            0xCD,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ];
        let mut cfg = guest_config("Churn", 1);
        cfg.install_id = id;
        let g = net.add_guest(cfg, Link::clean(2));
        assert!(net.run_until_true(secs(3), |n| n.joined(g)), "join {i}");
        net.run_for(ms(30));
        net.send(0, Outgoing::Kick { target: 2 }).unwrap();
        net.run_for(ms(30));
        if i < 3 {
            first_ids.push(id);
        }
    }
    let fp = net.session(0).footprint();
    assert_eq!(fp.guests, 0);
    assert!(fp.kicked <= 256, "{}", fp.kicked);
    assert_eq!(fp.connections, 0);
    // The oldest entries were forgotten, the newest are still refused.
    let mut cfg = guest_config("Old", 1);
    cfg.install_id = first_ids[0];
    let g = net.add_guest(cfg, Link::clean(2));
    assert!(net.run_until_true(secs(3), |n| n.joined(g)));
    let mut cfg = guest_config("New", 1);
    cfg.install_id = [
        (299u32 & 0xFF) as u8,
        (299u32 >> 8) as u8,
        0xAB,
        0xCD,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
    ];
    let g = net.add_guest(cfg, Link::clean(2));
    assert!(net.run_until_true(secs(3), |n| n.session(g).is_finished()));
    assert!(net.take_events(g).contains(&offline(Some(Error::Kicked))));
}

#[test]
fn a_guest_that_goes_silent_times_out() {
    let mut net = star(55, 2, |_| Link::clean(10));
    net.take_events(0);
    net.take_events(2);
    net.links[1].up = false;
    net.run_for(secs(20));
    // The host dropped it after the idle timeout and told the others.
    assert_eq!(
        left(&net.take_events(0)),
        vec![(2, cc_wire::CloseReason::Timeout)]
    );
    assert_eq!(
        left(&net.take_events(2)),
        vec![(2, cc_wire::CloseReason::Timeout)]
    );
    // The guest gave up too, and says it lost the connection.
    assert!(net
        .take_events(1)
        .contains(&offline(Some(Error::ConnectionLost))));
    assert_eq!(net.session(0).stats().players, 2);
}

#[test]
fn a_host_that_goes_silent_is_a_lost_connection() {
    let mut net = star(56, 1, |_| Link::clean(10));
    net.take_events(1);
    net.links[1].up = false;
    net.run_for(secs(20));
    assert!(net
        .take_events(1)
        .contains(&offline(Some(Error::ConnectionLost))));
}

#[test]
fn a_host_that_leaves_ends_the_session_for_everyone() {
    let mut net = star(57, 3, |_| Link::clean(10));
    for g in 1..=3 {
        net.take_events(g);
    }
    net.leave(0);
    net.run_for(secs(1));
    assert!(net.session(0).is_finished());
    assert_eq!(net.session(0).local_id(), 0);
    for g in 1..=3 {
        let ev = net.take_events(g);
        assert!(
            ev.contains(&offline(Some(Error::HostLeft))),
            "guest {g}: {ev:?}"
        );
        assert!(net.session(g).playback().lock().unwrap().is_empty());
    }
    assert_eq!(
        net.send(0, Outgoing::Chat { text: "x".into() }),
        Err(Error::NotConnected)
    );
}

#[test]
fn nobody_answers_a_join_attempt_with_a_wrong_invite() {
    let mut net = Net::with_host(58, host_config("Host"));
    let other = cc_wire::Invite::generate([9; 13]);
    let mut cfg =
        cc_session::SessionConfig::new(&other, "Intruder", cc_wire::Platform::Windows, PATCH);
    cfg.install_id = [1; 16];
    let g = net.add_guest(cfg, Link::clean(10));
    net.run_for(secs(15));
    assert!(net.take_events(g).contains(&offline(Some(Error::Timeout))));
    assert_eq!(net.sent[0], 0, "the host stays silent");
    assert_eq!(net.session(0).footprint().connections, 0);
}

#[test]
fn a_guest_without_a_host_times_out() {
    let mut net = Net::with_host(59, host_config("Host"));
    let g = net.add_guest(guest_config("Lonely", 3), Link::clean(10));
    net.links[g].up = false;
    net.run_for(secs(15));
    assert_eq!(net.take_events(g), vec![offline(Some(Error::Timeout))]);
    assert!(net.session(g).is_finished());
    assert_eq!(net.session(g).state(), SessionState::Offline);
}

#[test]
fn leaving_before_the_join_finishes_is_quiet() {
    let mut net = Net::with_host(60, host_config("Host"));
    let g = net.add_guest(guest_config("Quick", 4), Link::clean(50));
    net.run_for(ms(20));
    net.leave(g);
    net.run_for(secs(2));
    assert!(net.take_events(g).is_empty());
    assert!(net.take_events(0).is_empty());
}

#[test]
fn settings_changes_are_broadcast_and_kept_for_later_guests() {
    let mut net = star(61, 1, |_| Link::clean(10));
    net.take_events(1);
    net.send(
        0,
        Outgoing::Settings {
            flags: SettingsFlags::FRIENDLY_FIRE,
        },
    )
    .unwrap();
    net.run_for(ms(200));
    assert!(net.take_events(1).contains(&Event::Settings {
        flags: SettingsFlags::FRIENDLY_FIRE
    }));
    assert_eq!(net.session(1).settings(), SettingsFlags::FRIENDLY_FIRE);
    let late = net.add_guest(guest_config("Late", 0x71), Link::clean(10));
    assert!(net.run_until_true(secs(3), |n| n.joined(late)));
    net.run_for(ms(200));
    assert_eq!(net.session(late).settings(), SettingsFlags::FRIENDLY_FIRE);
    assert!(net.session(1).playback().lock().unwrap().contains(1));
}

#[test]
fn world_time_and_path_events_reach_guests() {
    let mut net = star(62, 2, |_| Link::clean(10));
    net.take_events(1);
    net.send(
        0,
        Outgoing::WorldTime {
            game_seconds: 43_200,
            weather: 0xABC,
        },
    )
    .unwrap();
    net.run_for(ms(200));
    let ev = net.take_events(1);
    assert!(ev.contains(&Event::WorldTime {
        game_seconds: 43_200,
        weather: 0xABC
    }));
    // A guest joining later is sent the last time right away.
    let late = net.add_guest(guest_config("Late", 0x72), Link::clean(10));
    assert!(net.run_until_true(secs(3), |n| n.joined(late)));
    net.run_for(ms(300));
    assert!(net.take_events(late).contains(&Event::WorldTime {
        game_seconds: 43_200,
        weather: 0xABC
    }));
    assert_eq!(
        net.session(1).stats().path,
        Some(cc_session::PathKind::Direct)
    );
}

// ---- the guest's side of a misbehaving host ---------------------------------------------

fn session_with_raw_host() -> (Net, usize) {
    let mut net = Net::with_raw_host(70, &welcome_ok());
    let g = net.add_guest(guest_config("Guest", 0x20), Link::clean(10));
    assert!(net.run_until_true(secs(5), |n| n.joined(g)));
    net.run_for(ms(200));
    net.take_events(g);
    (net, g)
}

#[test]
fn a_host_that_breaks_the_protocol_is_left_after_eight_strikes() {
    let (mut net, g) = session_with_raw_host();
    let bad: [&[u8]; 4] = [
        &[0x03],
        &[0x07, 2, 200, 0],
        &[0x20, 1, 2],
        &[0x0B, 0xFF, 0xFF, 0, 0],
    ];
    for i in 0..7 {
        net.raw_send(0, i % 2 == 0, bad[i % 4]);
    }
    // The reliability flag above deliberately mixes frames; every one is a strike.
    net.run_for(ms(300));
    assert!(net.joined(g), "seven strikes are tolerated");
    net.raw_send(0, true, bad[0]);
    net.run_for(ms(300));
    assert!(net.session(g).is_finished());
    assert!(net.take_events(g).contains(&offline(Some(Error::Protocol))));
    assert_eq!(net.raw(0).closed, Some((CloseReason::ProtocolError, true)));
}

#[test]
fn unknown_messages_from_the_host_are_ignored() {
    let (mut net, g) = session_with_raw_host();
    for i in 0..50u8 {
        net.raw_send(0, true, &[0x1F, i]);
        net.raw_send(0, false, &[0x70, i]);
    }
    net.run_for(ms(300));
    assert!(net.joined(g));
    assert!(net.take_events(g).is_empty());
}

#[test]
fn guest_roster_follows_peer_joined_and_left() {
    let (mut net, g) = session_with_raw_host();
    let joined = |id: u8, name: &str| Message::PeerJoined {
        id,
        platform: cc_wire::Platform::MacOs,
        name: name.into(),
        body: cc_wire::BodyType::Masculine,
        record: 0x42,
    };
    // Before the host's Settings, arrivals count as already present.
    net.raw_send_msg(0, &joined(1, "Host"));
    net.raw_send_msg(0, &joined(3, "Third"));
    net.raw_send_msg(
        0,
        &Message::Settings {
            flags: SettingsFlags::EMPTY,
        },
    );
    net.raw_send_msg(0, &joined(4, "Fourth"));
    // Its own id is never announced to it, nor is an id twice.
    net.raw_send_msg(0, &joined(2, "Myself"));
    net.raw_send_msg(0, &joined(4, "Fourth again"));
    net.raw_send_msg(
        0,
        &Message::PeerLeft {
            id: 3,
            reason: cc_wire::CloseReason::Normal,
        },
    );
    net.raw_send_msg(
        0,
        &Message::PeerLeft {
            id: 7,
            reason: cc_wire::CloseReason::Normal,
        },
    );
    net.run_for(ms(300));
    let ev = net.take_events(g);
    let seen: Vec<_> = ev
        .iter()
        .filter_map(|e| match e {
            Event::PeerJoined {
                id,
                already_present,
                name,
                ..
            } => Some((*id, *already_present, name.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        seen,
        vec![
            (1, true, "Host".to_string()),
            (3, true, "Third".to_string()),
            (4, false, "Fourth".to_string())
        ]
    );
    assert_eq!(left(&ev), vec![(3, cc_wire::CloseReason::Normal)]);
    assert_eq!(net.session(g).stats().players, 3);
    assert_eq!(net.session(g).playback().lock().unwrap().ids(), vec![1, 4]);
    // A message from a player the roster does not know is dropped.
    net.raw_send_msg(
        0,
        &Message::Chat {
            from: 6,
            text: "who".into(),
        },
    );
    net.raw_send_msg(
        0,
        &Message::Chat {
            from: 4,
            text: "me".into(),
        },
    );
    net.run_for(ms(200));
    let chats: Vec<_> = net.take_events(g);
    assert_eq!(
        chats,
        vec![Event::Chat {
            from: 4,
            text: "me".into()
        }]
    );
}

#[test]
fn a_kick_message_for_the_local_player_ends_the_session() {
    let (mut net, g) = session_with_raw_host();
    net.raw_send_msg(0, &Message::Kick { target: 5 });
    net.run_for(ms(100));
    assert!(net.joined(g));
    net.raw_send_msg(0, &Message::Kick { target: 2 });
    net.run_for(ms(200));
    assert!(net.take_events(g).contains(&offline(Some(Error::Kicked))));
}

#[test]
fn every_refusal_status_maps_to_its_error() {
    let cases = [
        (WelcomeStatus::WireVersion, Error::WireVersion),
        (WelcomeStatus::GamePatch, Error::GamePatch),
        (WelcomeStatus::Full, Error::Full),
        (WelcomeStatus::Kicked, Error::Kicked),
        (WelcomeStatus::NameRejected, Error::NameRejected),
    ];
    for (status, error) in cases {
        let welcome = Welcome {
            status,
            wire_version: 1,
            game_patch: PATCH,
            your_id: 0,
            max_players: 0,
            settings: SettingsFlags::EMPTY,
            host_name: String::new(),
        };
        let mut net = Net::with_refusing_host(71, &welcome);
        let g = net.add_guest(guest_config("G", 5), Link::clean(10));
        net.run_for(secs(2));
        assert_eq!(net.take_events(g), vec![offline(Some(error))], "{status:?}");
        assert!(net.session(g).is_finished());
    }
}

#[test]
fn an_accepting_host_that_sends_a_refusal_is_a_protocol_error() {
    let welcome = Welcome {
        status: WelcomeStatus::Full,
        wire_version: 1,
        game_patch: PATCH,
        your_id: 0,
        max_players: 0,
        settings: SettingsFlags::EMPTY,
        host_name: String::new(),
    };
    let mut net = Net::with_raw_host(73, &welcome);
    let g = net.add_guest(guest_config("G", 5), Link::clean(10));
    net.run_for(secs(2));
    assert_eq!(net.take_events(g), vec![offline(Some(Error::Protocol))]);
}

#[test]
fn a_host_on_an_unsupported_wire_version_is_refused_by_the_guest() {
    let welcome = Welcome {
        wire_version: 9,
        ..welcome_ok()
    };
    let mut net = Net::with_raw_host(72, &welcome);
    let g = net.add_guest(guest_config("G", 6), Link::clean(10));
    net.run_for(secs(2));
    assert!(net
        .take_events(g)
        .contains(&offline(Some(Error::WireVersion))));
}
