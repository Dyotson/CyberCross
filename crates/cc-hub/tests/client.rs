//! The client state machines against the hub state machine, without sockets.

mod common;

use std::net::SocketAddr;
use std::time::Duration;

use cc_hub::client::*;
use cc_hub::proto::{self, ErrorCode};
use common::{addr, Net};

const SEC: Duration = Duration::from_secs(1);

struct World {
    net: Net,
    host: Option<(SocketAddr, HostRegistration, Vec<HostEvent>)>,
    guests: Vec<(SocketAddr, GuestJoin, Vec<GuestEvent>)>,
    /// When false the hub is unreachable in both directions.
    up: bool,
    sent_by_host: usize,
}

impl World {
    fn new() -> World {
        World {
            net: Net::new(),
            host: None,
            guests: Vec::new(),
            up: true,
            sent_by_host: 0,
        }
    }

    fn add_host(&mut self, room: u64, token: u64) {
        let cfg = HostConfig {
            room_id: room,
            host_token: token,
            wire_version: 1,
            max_players: 4,
            candidates: vec![addr(100, 27078)],
        };
        self.host = Some((
            addr(1, 4000),
            HostRegistration::new(cfg, self.net.now),
            vec![],
        ));
    }

    fn add_guest(&mut self, n: u8, room: u64) -> usize {
        let cfg = GuestConfig {
            room_id: room,
            wire_version: 1,
            candidates: vec![addr(100 + n, 27078)],
        };
        self.guests
            .push((addr(n + 1, 5000), GuestJoin::new(cfg, self.net.now), vec![]));
        self.guests.len() - 1
    }

    /// Runs every client's timers and delivers datagrams until nothing is left to send.
    fn pump(&mut self) {
        for _ in 0..64 {
            let mut inflight: Vec<(SocketAddr, Vec<u8>)> = Vec::new();
            let now = self.net.now;
            if let Some((a, h, ev)) = &mut self.host {
                h.handle_timeout(now);
                while let Some(d) = h.poll_transmit() {
                    self.sent_by_host += 1;
                    inflight.push((*a, d));
                }
                while let Some(e) = h.poll_event() {
                    ev.push(e);
                }
            }
            for (a, g, ev) in &mut self.guests {
                g.handle_timeout(now);
                while let Some(d) = g.poll_transmit() {
                    inflight.push((*a, d));
                }
                while let Some(e) = g.poll_event() {
                    ev.push(e);
                }
            }
            if inflight.is_empty() {
                return;
            }
            if !self.up {
                continue;
            }
            for (src, data) in inflight {
                for o in self.net.send(src, &data) {
                    if let Some((a, h, _)) = &mut self.host {
                        if *a == o.dest {
                            h.handle_input(now, &o.data);
                        }
                    }
                    for (a, g, _) in &mut self.guests {
                        if *a == o.dest {
                            g.handle_input(now, &o.data);
                        }
                    }
                }
            }
        }
        panic!("clients and hub never settled");
    }

    fn step(&mut self, d: Duration) {
        self.net.advance(d);
        self.pump();
    }

    fn host_events(&mut self) -> Vec<HostEvent> {
        std::mem::take(&mut self.host.as_mut().unwrap().2)
    }

    fn guest_events(&mut self, i: usize) -> Vec<GuestEvent> {
        std::mem::take(&mut self.guests[i].2)
    }

    fn host(&mut self) -> &mut HostRegistration {
        &mut self.host.as_mut().unwrap().1
    }
}

#[test]
fn host_registers_and_reports_health() {
    let mut w = World::new();
    w.add_host(5, 99);
    assert!(!w.host().is_healthy());
    w.pump();
    assert!(w.host().is_healthy());
    assert_eq!(w.net.hub.stats().rooms, 1);
    assert_eq!(
        w.host_events(),
        vec![
            HostEvent::HealthChanged(true),
            HostEvent::Registered {
                observed: addr(1, 4000),
                ttl: 30 * SEC
            }
        ]
    );
    assert_eq!(w.host().observed(), Some(addr(1, 4000)));
}

#[test]
fn host_refreshes_every_ten_seconds_and_nothing_else() {
    let mut w = World::new();
    w.add_host(5, 99);
    w.pump();
    w.host_events();
    let base = w.sent_by_host;
    for _ in 0..9 {
        w.step(SEC);
        assert_eq!(w.sent_by_host, base, "idle between refreshes");
    }
    w.step(SEC);
    assert_eq!(w.sent_by_host, base + 1);
    assert_eq!(w.host().poll_timeout(), Some(w.net.now + 10 * SEC));
    assert!(w.host_events().is_empty(), "a plain refresh is silent");

    // The room outlives many refresh periods.
    for _ in 0..120 {
        w.step(SEC);
    }
    assert_eq!(w.net.hub.stats().rooms, 1);
}

#[test]
fn host_renews_a_stale_cookie() {
    let mut w = World::new();
    w.add_host(5, 99);
    w.pump();
    w.host_events();
    // Jump so far that the cookie is two rotations old; the next refresh gets COOKIE and
    // must be repeated with the new one without any visible failure.
    w.net.now += Duration::from_secs(10);
    for _ in 0..200 {
        w.step(SEC);
    }
    assert!(w.host().is_healthy());
    assert_eq!(w.net.hub.stats().rooms, 1);
    assert!(w.host_events().is_empty());
}

#[test]
fn guest_join_surfaces_link_and_addresses() {
    let mut w = World::new();
    w.add_host(5, 99);
    w.pump();
    w.host_events();
    let g = w.add_guest(1, 5);
    w.pump();

    let ev = w.guest_events(g);
    assert_eq!(
        ev,
        vec![
            GuestEvent::HealthChanged(true),
            GuestEvent::Joined {
                link: 1,
                host_observed: addr(1, 4000),
                host_candidates: vec![addr(100, 27078)],
            }
        ]
    );
    assert_eq!(w.guests[g].1.link(), Some(1));
    assert_eq!(
        w.host_events(),
        vec![HostEvent::Guest {
            link: 1,
            observed: addr(2, 5000),
            candidates: vec![addr(101, 27078)],
        }]
    );

    // Refreshes keep the link and do not repeat the events.
    for _ in 0..60 {
        w.step(SEC);
    }
    assert_eq!(w.guests[g].1.link(), Some(1));
    assert!(w.guest_events(g).is_empty());
    assert!(w.host_events().is_empty());
    assert_eq!(w.net.hub.stats().links, 1);
}

#[test]
fn guest_waits_for_a_room_that_appears_later() {
    let mut w = World::new();
    let g = w.add_guest(1, 5);
    w.pump();
    assert_eq!(
        w.guest_events(g),
        vec![GuestEvent::Error(ErrorCode::ROOM_NOT_FOUND)]
    );
    w.step(SEC);
    assert!(w.guest_events(g).is_empty(), "retries are not immediate");
    w.step(SEC);
    assert_eq!(
        w.guest_events(g),
        vec![GuestEvent::Error(ErrorCode::ROOM_NOT_FOUND)]
    );
    w.add_host(5, 1);
    w.guest_events(g);
    w.step(2 * SEC);
    w.step(2 * SEC);
    let ev = w.guest_events(g);
    assert!(
        ev.iter().any(|e| matches!(e, GuestEvent::Joined { .. })),
        "{ev:?}"
    );
}

#[test]
fn host_reports_a_taken_room() {
    let mut w = World::new();
    w.add_host(5, 99);
    w.pump();
    // Someone else registered it first.
    let other = addr(77, 1);
    w.net.call(other, common::register(6, 1, 4));
    w.host = None;
    w.add_host(6, 2);
    w.pump();
    assert_eq!(
        w.host_events(),
        vec![HostEvent::Error(ErrorCode::ROOM_TAKEN)]
    );
    assert!(!w.host().is_healthy());
}

#[test]
fn health_drops_when_the_hub_goes_silent_and_recovers() {
    let mut w = World::new();
    w.add_host(5, 99);
    let g = w.add_guest(1, 5);
    w.pump();
    w.host_events();
    w.guest_events(g);

    w.up = false;
    let sent = w.sent_by_host;
    for _ in 0..24 {
        w.step(SEC);
    }
    assert!(w.host().is_healthy());
    w.step(SEC);
    assert!(!w.host().is_healthy());
    assert!(!w.guests[g].1.is_healthy());
    assert_eq!(w.host_events(), vec![HostEvent::HealthChanged(false)]);
    assert_eq!(w.guest_events(g), vec![GuestEvent::HealthChanged(false)]);
    // Unanswered requests are retried every second, not hammered.
    assert!(w.sent_by_host - sent <= 26, "{}", w.sent_by_host - sent);

    w.up = true;
    w.step(SEC);
    w.step(SEC);
    assert!(w.host().is_healthy());
    assert!(w.guests[g].1.is_healthy());
    let ev = w.host_events();
    assert!(ev.contains(&HostEvent::HealthChanged(true)), "{ev:?}");
}

#[test]
fn close_sends_leave() {
    let mut w = World::new();
    w.add_host(5, 99);
    let g = w.add_guest(1, 5);
    let g2 = w.add_guest(2, 5);
    w.pump();
    assert_eq!(w.net.hub.stats().links, 2);

    w.guests[g].1.close();
    let mut leaves = 0;
    while let Some(d) = w.guests[g].1.poll_transmit() {
        leaves += 1;
        w.net.send(w.guests[g].0, &d);
    }
    assert_eq!(leaves, 2);
    assert_eq!(w.net.hub.stats().links, 1);
    assert_eq!(w.guests[g].1.poll_timeout(), None);
    assert_eq!(w.guests[g2].1.link(), Some(2));

    w.host().close();
    let host_addr = w.host.as_ref().unwrap().0;
    while let Some(d) = w.host().poll_transmit() {
        w.net.send(host_addr, &d);
    }
    assert_eq!(w.net.hub.stats().rooms, 0);
    assert_eq!(w.host().poll_timeout(), None);
    let later = w.net.now + 100 * SEC;
    w.host().handle_timeout(later);
    assert!(w.host().poll_transmit().is_none());
}

#[test]
fn clients_ignore_junk_and_other_rooms() {
    let mut w = World::new();
    w.add_host(5, 99);
    w.pump();
    w.host_events();
    let mut rsp = Vec::new();
    proto::Response::Peer {
        room_id: 6,
        link: 1,
        guest_observed: addr(9, 9),
        candidates: vec![],
    }
    .encode(&mut rsp);
    let now = w.net.now;
    w.host().handle_input(now, &rsp);
    w.host().handle_input(now, &[0x02, 0x04, 1]);
    w.host().handle_input(now, &[]);
    w.host().handle_input(now, &[0xFF; 64]);
    assert!(w.host_events().is_empty());
}

#[test]
fn a_hub_that_keeps_replying_cookie_is_not_hammered() {
    let cfg = HostConfig {
        room_id: 1,
        host_token: 1,
        wire_version: 1,
        max_players: 4,
        candidates: vec![],
    };
    let mut h = HostRegistration::new(cfg, Duration::ZERO);
    let mut now = Duration::ZERO;
    let mut cookie_rsp = Vec::new();
    proto::Response::Cookie {
        cookie: [3; 8],
        observed: addr(1, 1),
    }
    .encode(&mut cookie_rsp);
    let mut sent = 0;
    h.handle_timeout(now);
    for _ in 0..1000 {
        while h.poll_transmit().is_some() {
            sent += 1;
            h.handle_input(now, &cookie_rsp);
        }
        now += Duration::from_millis(10);
        h.handle_timeout(now);
    }
    // 10 seconds of a hub that answers every request with a cookie: at most 4 a second.
    assert!(sent <= 45, "{sent}");
}

#[test]
fn punch_schedule_sends_ten_rounds_a_second_for_five_seconds() {
    let t = vec![addr(1, 1), addr(2, 2), addr(3, 3)];
    let mut p = PunchSchedule::new(0xABCD, t.clone(), Duration::from_secs(7));
    let mut out = Vec::new();
    let mut now = Duration::from_secs(7);
    let mut rounds = 0;
    let mut last_round_at = None;
    while now < Duration::from_secs(20) {
        let before = out.len();
        p.poll(now, &mut out);
        if out.len() > before {
            rounds += 1;
            assert_eq!(out.len() - before, 3);
            if let Some(prev) = last_round_at {
                assert_eq!(now - prev, PUNCH_INTERVAL);
            }
            last_round_at = Some(now);
        }
        now += Duration::from_millis(5);
    }
    assert_eq!(rounds, 50);
    assert!(p.is_done());
    assert_eq!(p.next_deadline(), None);
    assert!(last_round_at.unwrap() < Duration::from_secs(7) + 5 * SEC);
    assert!(out
        .iter()
        .all(|(a, d)| t.contains(a) && proto::parse_punch(d) == Ok(0xABCD)));
}

#[test]
fn punch_schedule_skips_missed_rounds() {
    let mut p = PunchSchedule::new(1, vec![addr(1, 1)], Duration::ZERO);
    let mut out = Vec::new();
    p.poll(Duration::ZERO, &mut out);
    assert_eq!(out.len(), 1);
    // A caller that sleeps for a second sends one round, not ten.
    p.poll(SEC, &mut out);
    assert_eq!(out.len(), 2);
    p.poll(SEC, &mut out);
    assert_eq!(out.len(), 2);
    assert_eq!(p.next_deadline(), Some(SEC + PUNCH_INTERVAL));
}

#[test]
fn punch_targets_list_observed_first_without_duplicates() {
    let o = addr(1, 1);
    let t = punch_targets(o, &[addr(2, 2), o, addr(2, 2), addr(3, 3)]);
    assert_eq!(t, vec![o, addr(2, 2), addr(3, 3)]);
}

#[test]
fn requests_from_clients_are_padded_for_the_hub() {
    let cfg = GuestConfig {
        room_id: 1,
        wire_version: 1,
        candidates: vec![],
    };
    let mut g = GuestJoin::new(cfg, Duration::ZERO);
    g.handle_timeout(Duration::ZERO);
    let hello = g.poll_transmit().unwrap();
    assert!(hello.len() >= proto::MIN_REQUEST_LEN);
    assert!(g.poll_transmit().is_none());
    assert_eq!(g.poll_timeout(), Some(SEC));
}
