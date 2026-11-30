//! Whole sessions over real UDP on the loopback interface, with and without a real hub.

mod common;

use std::time::Duration;

use cc_runtime::{abi, NetOptions};
use common::{loopback_options, Peer, TestHub, World};

const LONG: Duration = Duration::from_secs(12);

fn joined(w: &World, i: usize) -> bool {
    w.peers[i].client.state() == abi::STATE_JOINED
}

/// Everyone sees everyone else, with a state that has arrived and keeps moving.
fn all_see_each_other_moving(w: &mut World) {
    let names: Vec<String> = w.peers.iter().map(|p| p.name.clone()).collect();
    let ok = w.run_until(LONG, |w| {
        (0..w.peers.len()).all(|i| {
            names.iter().enumerate().all(|(j, n)| {
                i == j
                    || w.peers[i].remote_pos(n).is_some() && {
                        let has = w.peers[i].remote(n, |c| c.remote_u32(abi::F_HAS_STATE));
                        has == Some(1)
                    }
            })
        })
    });
    assert!(ok, "not everyone saw everyone with a state");

    let before: Vec<Vec<[f32; 3]>> = (0..w.peers.len())
        .map(|i| {
            names
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, n)| w.peers[i].remote_pos(n).unwrap())
                .collect()
        })
        .collect();
    w.run_for(Duration::from_millis(700));
    for (i, seen_before) in before.iter().enumerate() {
        let mut k = 0;
        for (j, n) in names.iter().enumerate() {
            if i == j {
                continue;
            }
            let now = w.peers[i].remote_pos(n).unwrap();
            let moved = now[0] - seen_before[k][0];
            // 2 m/s for 0.7 s is 1.4 m; allow for the frame granularity and the delay.
            assert!(
                (0.7..2.2).contains(&moved),
                "{} saw {} move {moved} m in 0.7 s",
                w.peers[i].name,
                n
            );
            // The player is drawn a little behind where they are now.
            let truth = w.position(j, w.t());
            assert!(
                (now[0] - truth[0]).abs() < 2.0 && (now[1] - truth[1]).abs() < 0.01,
                "{} sees {} at {:?}, truth {:?}",
                w.peers[i].name,
                n,
                now,
                truth
            );
            k += 1;
        }
    }
}

#[test]
fn three_players_through_a_hub_see_each_other_move() {
    let hub = TestHub::start();
    let mut host = Peer::new("Host");
    host.use_hub(&hub);
    assert_eq!(host.client.host(), abi::OK);
    assert_eq!(host.client.state(), abi::STATE_CONNECTING);
    let invite = host.client.invite();
    assert!(invite.contains('@'), "{invite}");

    let mut a = Peer::new("Anna");
    let mut b = Peer::new("Bruno");
    assert_eq!(a.client.join(&invite), abi::OK);
    assert_eq!(b.client.join(&invite), abi::OK);
    assert_eq!(a.client.state(), abi::STATE_CONNECTING);

    let mut w = World::new(vec![host, a, b]);
    assert!(w.run_until(LONG, |w| (1..3).all(|i| joined(w, i))));
    assert_eq!(w.peers[0].client.state(), abi::STATE_HOSTING);
    all_see_each_other_moving(&mut w);

    assert_eq!(w.peers[0].client.local_id(), 1);
    let ids = [w.peers[1].client.local_id(), w.peers[2].client.local_id()];
    assert!(ids.iter().all(|i| (2..=8).contains(i)) && ids[0] != ids[1]);
    assert_eq!(w.peers[0].client.stat_u32(abi::STAT_PLAYERS), 3);
    assert_eq!(w.peers[1].client.stat_u32(abi::STAT_PLAYERS), 3);
    assert_eq!(w.peers[0].client.stat_u32(abi::STAT_HUB_OK), 1);
    assert!(w.peers[1].saw_state(abi::STATE_JOINED).is_some());
    assert!(w.peers[1].saw(abi::EV_PEER_JOINED).is_some());
}

#[test]
fn three_players_without_a_hub_use_the_direct_invite() {
    let mut host = Peer::new("Host");
    assert_eq!(host.client.host(), abi::OK);
    let invite = host.client.invite();
    assert!(invite.contains('#') && !invite.contains('@'), "{invite}");
    assert!(invite.contains("127.0.0.1:"), "{invite}");

    let mut a = Peer::new("Anna");
    let mut b = Peer::new("Bruno");
    assert_eq!(a.client.join(&invite), abi::OK);
    assert_eq!(b.client.join(&invite), abi::OK);
    let mut w = World::new(vec![host, a, b]);
    assert!(w.run_until(LONG, |w| (1..3).all(|i| joined(w, i))));
    all_see_each_other_moving(&mut w);
    assert_eq!(w.peers[1].client.stat_u32(abi::STAT_PATH), 1);
    assert_eq!(w.peers[0].client.stat_u32(abi::STAT_HUB_OK), 0);
}

#[test]
fn a_guest_with_only_the_relay_stays_connected_through_it() {
    let hub = TestHub::start();
    let mut host = Peer::new("Host");
    host.use_hub(&hub);
    assert_eq!(host.client.host(), abi::OK);
    let invite = host.client.invite();

    let relay_only = NetOptions {
        use_direct: false,
        ..loopback_options()
    };
    let mut guest = Peer::with("Anna", relay_only, 0);
    assert_eq!(guest.client.join(&invite), abi::OK);
    let mut w = World::new(vec![host, guest]);
    assert!(w.run_until(LONG, |w| joined(w, 1)));
    assert!(w.run_until(Duration::from_secs(3), |w| w.peers[1]
        .client
        .stat_u32(abi::STAT_PATH)
        == 2));
    // Longer than the time a direct path would have needed to appear and longer than the
    // path validity, so a silently dead relay would show.
    w.run_for(Duration::from_secs(6));
    assert!(joined(&w, 1));
    assert_eq!(w.peers[1].client.stat_u32(abi::STAT_PATH), 2);
    assert!(w.peers[1].saw(abi::EV_PATH).is_some_and(|e| e.u32s[1] == 2));
    assert!(w.peers[0].remote_pos("Anna").is_some());
    let before = w.peers[0].remote_pos("Anna").unwrap();
    w.run_for(Duration::from_millis(600));
    let after = w.peers[0].remote_pos("Anna").unwrap();
    assert!(after[0] > before[0] + 0.3, "{before:?} {after:?}");
    assert_eq!(w.peers[1].saw(abi::EV_STATE).map(|e| e.u32s[1]), Some(0));
}

#[test]
fn the_direct_path_takes_over_from_the_relay() {
    let hub = TestHub::start();
    let mut host = Peer::new("Host");
    host.use_hub(&hub);
    assert_eq!(host.client.host(), abi::OK);
    let invite = host.client.invite();

    let delayed = NetOptions {
        direct_delay: Duration::from_millis(2500),
        ..loopback_options()
    };
    let mut guest = Peer::with("Anna", delayed, 0);

    assert_eq!(guest.client.join(&invite), abi::OK);
    let mut w = World::new(vec![host, guest]);
    assert!(w.run_until(LONG, |w| joined(w, 1)));
    assert_eq!(w.peers[1].client.stat_u32(abi::STAT_PATH), 2);
    assert!(w.run_until(LONG, |w| {
        w.peers[1].client.stat_u32(abi::STAT_PATH) == 1
            && w.peers[1]
                .events
                .iter()
                .any(|e| e.code == abi::EV_PATH && e.u32s[1] == 1)
    }));
    let paths: Vec<u32> = w.peers[1]
        .events
        .iter()
        .filter(|e| e.code == abi::EV_PATH)
        .map(|e| e.u32s[1])
        .collect();
    assert_eq!(paths.first(), Some(&2), "{paths:?}");
    assert_eq!(paths.last(), Some(&1), "{paths:?}");
    w.run_for(Duration::from_millis(500));
    assert!(joined(&w, 1));
}

#[test]
fn chat_and_markers_travel_both_ways() {
    let mut host = Peer::new("Host");
    assert_eq!(host.client.host(), abi::OK);
    let invite = host.client.invite();
    let mut guest = Peer::new("Anna");
    assert_eq!(guest.client.join(&invite), abi::OK);
    let mut w = World::new(vec![host, guest]);
    assert!(w.run_until(LONG, |w| joined(w, 1)));

    assert_eq!(w.peers[1].chat("hello host"), abi::OK);
    assert_eq!(w.peers[0].chat("hello guest"), abi::OK);
    assert!(w.run_until(LONG, |w| {
        w.peers[0].saw_chat("hello host") && w.peers[1].saw_chat("hello guest")
    }));
    let from_guest = w.peers[0]
        .events
        .iter()
        .find(|e| e.text == "hello host")
        .unwrap();
    assert_eq!(from_guest.u32s[0], w.peers[1].client.local_id());

    let c = &mut w.peers[0].client;
    c.send_begin(abi::OUT_MARKER);
    c.send_u32(0, 3);
    c.send_f32(0, 10.0);
    c.send_f32(1, 20.0);
    c.send_f32(2, 30.0);
    assert_eq!(c.send_commit(), abi::OK);
    assert!(w.run_until(LONG, |w| w.peers[1].saw(abi::EV_MARKER).is_some()));
    let m = w.peers[1].saw(abi::EV_MARKER).unwrap();
    assert_eq!((m.u32s[0], m.u32s[1]), (1, 3));
    assert_eq!(m.f32s, [10.0, 20.0, 30.0]);

    // What the call refuses is refused at the call.
    assert_eq!(w.peers[1].chat(""), abi::ERR_BAD_ARGUMENT);
    let g = &mut w.peers[1].client;
    g.send_begin(abi::OUT_KICK);
    g.send_u32(0, 1);
    assert_eq!(g.send_commit(), abi::ERR_NOT_HOST);
    g.send_begin(9999);
    assert_eq!(g.send_commit(), abi::ERR_BAD_ARGUMENT);
    assert_eq!(g.send_commit(), abi::ERR_BAD_ARGUMENT);
}

#[test]
fn when_the_host_leaves_the_guests_get_the_host_left_error() {
    let hub = TestHub::start();
    let mut host = Peer::new("Host");
    host.use_hub(&hub);
    assert_eq!(host.client.host(), abi::OK);
    let invite = host.client.invite();
    let mut a = Peer::new("Anna");
    let mut b = Peer::new("Bruno");
    assert_eq!(a.client.join(&invite), abi::OK);
    assert_eq!(b.client.join(&invite), abi::OK);
    let mut w = World::new(vec![host, a, b]);
    assert!(w.run_until(LONG, |w| (1..3).all(|i| joined(w, i))));

    w.peers[0].client.leave();
    assert_eq!(w.peers[0].client.state(), abi::STATE_OFFLINE);
    assert!(w.run_until(LONG, |w| {
        (1..3).all(|i| w.peers[i].saw_state(abi::STATE_OFFLINE).is_some())
    }));
    assert!((1..3).all(|i| w.peers[i].client.state() == abi::STATE_OFFLINE));
    for i in 1..3 {
        let e = w.peers[i]
            .saw_state(abi::STATE_OFFLINE)
            .expect("offline event");
        assert_eq!(e.u32s[1], abi::ERR_HOST_LEFT as u32);
        assert_eq!(w.peers[i].client.last_error(), abi::ERR_HOST_LEFT);
    }
}

#[test]
fn when_a_guest_leaves_the_others_get_peer_left() {
    let hub = TestHub::start();
    let mut host = Peer::new("Host");
    host.use_hub(&hub);
    assert_eq!(host.client.host(), abi::OK);
    let invite = host.client.invite();
    let mut a = Peer::new("Anna");
    let mut b = Peer::new("Bruno");
    assert_eq!(a.client.join(&invite), abi::OK);
    assert_eq!(b.client.join(&invite), abi::OK);
    let mut w = World::new(vec![host, a, b]);
    assert!(w.run_until(LONG, |w| (1..3).all(|i| joined(w, i))));
    assert!(w.run_until(LONG, |w| w.peers[2].client.remote_count() == 2));
    let anna = w.peers[1].client.local_id();

    w.peers[1].client.leave();
    assert!(w.run_until(LONG, |w| {
        w.peers[0].saw(abi::EV_PEER_LEFT).is_some() && w.peers[2].saw(abi::EV_PEER_LEFT).is_some()
    }));
    for i in [0, 2] {
        let e = w.peers[i].saw(abi::EV_PEER_LEFT).unwrap();
        assert_eq!(e.u32s[0], anna);
        assert_eq!(e.text, "Anna");
    }
    assert!(joined(&w, 2));
    assert_eq!(w.peers[0].client.stat_u32(abi::STAT_PLAYERS), 2);
}

#[test]
fn a_wrong_invite_secret_times_out() {
    let mut host = Peer::new("Host");
    assert_eq!(host.client.host(), abi::OK);
    let invite = host.client.invite();
    let (_, address) = invite.split_once('#').unwrap();
    let mut guest = Peer::new("Anna");
    // A valid code that is not the host's.
    assert_eq!(
        guest
            .client
            .join(&format!("AAAAA-BBBBB-CCCCC-DDDDD#{address}")),
        abi::OK
    );
    let mut w = World::new(vec![host, guest]);
    assert!(w.run_until(Duration::from_secs(20), |w| {
        w.peers[1].saw_state(abi::STATE_OFFLINE).is_some()
    }));
    let e = w.peers[1].saw_state(abi::STATE_OFFLINE).unwrap();
    assert_eq!(e.u32s[1], abi::ERR_TIMEOUT as u32);
    assert_eq!(w.peers[1].client.last_error(), abi::ERR_TIMEOUT);
    // The host never noticed.
    assert_eq!(w.peers[0].client.stat_u32(abi::STAT_PLAYERS), 1);
}

#[test]
fn an_unknown_room_at_the_hub_is_reported_quickly() {
    let hub = TestHub::start();
    let mut guest = Peer::new("Anna");
    assert_eq!(
        guest
            .client
            .join(&format!("AAAAA-BBBBB-CCCCC-DDDDD@{}", hub.name())),
        abi::OK
    );
    let mut w = World::new(vec![guest]);
    assert!(w.run_until(Duration::from_secs(10), |w| {
        w.peers[0].saw_state(abi::STATE_OFFLINE).is_some()
    }));
    let e = w.peers[0].saw_state(abi::STATE_OFFLINE).unwrap();
    assert_eq!(e.u32s[1], abi::ERR_ROOM_NOT_FOUND as u32);
}

#[test]
fn a_guest_that_joins_before_the_hub_knows_the_room_keeps_asking() {
    use std::net::UdpSocket;
    use std::time::Instant;

    use cc_hub::client::{HostConfig, HostRegistration};

    let hub = TestHub::start();
    let invite = format!(
        "{}@{}",
        cc_wire::Invite::generate([7; 13]).code(),
        hub.name()
    );
    let room_id = cc_wire::Invite::parse(&invite).unwrap().room_id();
    let mut guest = Peer::new("Anna");
    assert_eq!(guest.client.join(&invite), abi::OK);
    let mut w = World::new(vec![guest]);

    // The hub answers "no such room" for a while; a hand-made host registers late.
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket.set_nonblocking(true).unwrap();
    let mut reg = HostRegistration::new(
        HostConfig {
            room_id,
            host_token: 1,
            wire_version: 1,
            max_players: 8,
            candidates: vec![socket.local_addr().unwrap()],
        },
        Duration::ZERO,
    );
    let start = Instant::now();
    let mut buf = [0u8; 1500];
    while start.elapsed() < Duration::from_millis(3500) {
        w.step();
        if start.elapsed() > Duration::from_millis(1200) {
            let now = start.elapsed();
            reg.handle_timeout(now);
            while let Some(d) = reg.poll_transmit() {
                socket.send_to(&d, hub.addr).unwrap();
            }
            while let Ok((n, _)) = socket.recv_from(&mut buf) {
                reg.handle_input(now, &buf[..n]);
            }
        }
    }
    assert!(
        w.peers[0].saw_state(abi::STATE_OFFLINE).is_none(),
        "gave up too early"
    );
    assert!(
        w.peers[0].log_text().contains("joining"),
        "{}",
        w.peers[0].log_text()
    );
}

#[test]
fn an_unreachable_hub_is_reported() {
    // Nothing listens on this port: the socket is bound and dropped.
    let port = {
        let s = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        s.local_addr().unwrap().port()
    };
    let mut guest = Peer::new("Anna");
    assert_eq!(
        guest
            .client
            .join(&format!("AAAAA-BBBBB-CCCCC-DDDDD@127.0.0.1:{port}")),
        abi::OK
    );
    let mut w = World::new(vec![guest]);
    assert!(w.run_until(Duration::from_secs(20), |w| {
        w.peers[0].saw_state(abi::STATE_OFFLINE).is_some()
    }));
    let e = w.peers[0].saw_state(abi::STATE_OFFLINE).unwrap();
    assert_eq!(e.u32s[1], abi::ERR_HUB_UNREACHABLE as u32);
}

#[test]
fn a_name_that_does_not_resolve_is_reported() {
    let mut guest = Peer::new("Anna");
    assert_eq!(
        guest
            .client
            .join("AAAAA-BBBBB-CCCCC-DDDDD#no-such-host.invalid:27078"),
        abi::OK
    );
    let mut w = World::new(vec![guest]);
    assert!(w.run_until(Duration::from_secs(25), |w| {
        w.peers[0].saw_state(abi::STATE_OFFLINE).is_some()
    }));
    let e = w.peers[0].saw_state(abi::STATE_OFFLINE).unwrap();
    assert_eq!(e.u32s[1], abi::ERR_HUB_UNREACHABLE as u32);
}

#[test]
fn a_different_game_patch_is_refused() {
    let mut host = Peer::with("Host", loopback_options(), 2500);
    assert_eq!(host.client.host(), abi::OK);
    let invite = host.client.invite();
    let mut guest = Peer::with("Anna", loopback_options(), 2400);
    assert_eq!(guest.client.join(&invite), abi::OK);
    let mut w = World::new(vec![host, guest]);
    assert!(w.run_until(LONG, |w| w.peers[1].saw_state(abi::STATE_OFFLINE).is_some()));
    let e = w.peers[1].saw_state(abi::STATE_OFFLINE).unwrap();
    assert_eq!(e.u32s[1], abi::ERR_GAME_PATCH as u32);
}

#[test]
fn a_paused_game_thread_does_not_stop_the_session_or_grow_memory() {
    let mut host = Peer::new("Host");
    assert_eq!(host.client.host(), abi::OK);
    let invite = host.client.invite();
    let mut guest = Peer::new("Anna");
    assert_eq!(guest.client.join(&invite), abi::OK);
    let mut bystander = Peer::new("Bruno");
    assert_eq!(bystander.client.join(&invite), abi::OK);
    let mut w = World::new(vec![host, guest, bystander]);
    assert!(w.run_until(LONG, |w| (1..3).all(|i| joined(w, i))));
    assert!(w.run_until(LONG, |w| w.peers[1].client.remote_count() == 2));

    // The guest's game thread goes away: no frame, no commit.
    let mut frozen = w.peers.remove(1);
    let mut max_queued = 0;
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_secs(6) {
        let mut text = String::from("spam ");
        text.push_str(&start.elapsed().as_millis().to_string());
        let _ = w.peers[0].chat(&text);
        w.step();
        let d = frozen.client.diagnostics();
        max_queued = max_queued.max(d.queued_events);
        assert!(d.net_thread_alive);
    }
    assert!(max_queued < cc_runtime::MAX_EVENTS, "{max_queued}");
    let d = frozen.client.diagnostics();
    assert!(
        d.tracked_players <= 8 && d.connections <= 2 && d.queued_outgoing == 0,
        "{d:?}"
    );
    // The session carried on without the game thread: the others still see the frozen
    // player's last state refreshed.
    assert!(w.peers[0].client.stat_u32(abi::STAT_PLAYERS) == 3);
    let age = w.peers[0]
        .remote("Anna", |c| c.remote_u32(abi::F_AGE_MS))
        .unwrap();
    assert!(age < 1500, "age {age}");

    // When the game thread comes back everything is still there.
    frozen.frame();
    assert_eq!(frozen.client.state(), abi::STATE_JOINED);
    assert_eq!(frozen.client.remote_count(), 2);
    assert!(frozen.saw_chat(
        &frozen
            .events
            .iter()
            .rev()
            .find(|e| e.code == abi::EV_CHAT)
            .unwrap()
            .text
            .clone()
    ));
}

#[test]
fn the_state_stays_connecting_until_the_first_frame_and_old_events_are_dropped() {
    let mut host = Peer::new("Host");
    assert_eq!(host.client.host(), abi::OK);
    assert_eq!(host.client.host(), abi::ERR_BUSY);
    assert_eq!(host.client.state(), abi::STATE_CONNECTING);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(host.client.state(), abi::STATE_CONNECTING);
    // Events are invisible until a frame.
    assert_eq!(host.client.event_next(), abi::EV_NONE);
    let n = host.client.frame(0.016);
    assert!(n >= 1);
    assert_eq!(host.client.state(), abi::STATE_HOSTING);
    host.client.leave();
    assert_eq!(host.client.state(), abi::STATE_OFFLINE);
    assert_eq!(host.client.invite(), "");

    // The unread events of the first session do not leak into the second.
    assert_eq!(host.client.host(), abi::OK);
    std::thread::sleep(Duration::from_millis(50));
    host.client.frame(0.016);
    let mut states = 0;
    while host.client.event_next() != abi::EV_NONE {
        states += 1;
    }
    assert_eq!(states, 1);
    host.client.leave();
}

#[test]
fn bad_invites_and_missing_hubs_fail_at_the_call() {
    let mut p = Peer::new("Anna");
    assert_eq!(p.client.join("not an invite"), abi::ERR_BAD_INVITE);
    assert_eq!(p.client.last_error(), abi::ERR_BAD_INVITE);
    // A code alone needs a default hub from the configuration.
    assert_eq!(p.client.join("AAAAA-BBBBB-CCCCC-DDDDD"), abi::ERR_NO_HUB);
    assert_eq!(p.client.state(), abi::STATE_OFFLINE);
    assert_eq!(
        p.client.config_set("name", "bad\u{7}name"),
        abi::ERR_BAD_NAME
    );
}
