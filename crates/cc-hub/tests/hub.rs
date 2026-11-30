//! Behaviour of the hub state machine, driven directly without sockets.

mod common;

use std::time::Duration;

use cc_hub::proto::{self, op, ErrorCode, Request, RequestBody, Response};
use cc_hub::server::HubConfig;
use common::{addr, join, register, Net};

const SEC: Duration = Duration::from_secs(1);

fn expect_error(replies: &[(std::net::SocketAddr, Response)], code: ErrorCode) {
    assert!(
        matches!(replies, [(_, Response::Error { code: c, .. })] if *c == code),
        "expected {code}, got {replies:?}"
    );
}

fn registered(net: &mut Net, host: std::net::SocketAddr, room: u64, token: u64, players: u8) {
    let r = net.call(host, register(room, token, players));
    assert!(matches!(r[..], [(_, Response::Registered { .. })]), "{r:?}");
}

fn joined_link(net: &mut Net, guest: std::net::SocketAddr, room: u64) -> u16 {
    let r = net.call(guest, join(room));
    match r.iter().find(|(d, _)| *d == guest) {
        Some((_, Response::Joined { link, .. })) => *link,
        _ => panic!("join failed: {r:?}"),
    }
}

fn relay(room: u64, link: u16, inner: &[u8]) -> Vec<u8> {
    let mut v = Vec::new();
    proto::encode_relay(room, link, inner, &mut v).unwrap();
    v
}

#[test]
fn hello_gives_cookie_and_observed_address() {
    let mut net = Net::new();
    let a = addr(1, 4000);
    let c1 = net.cookie(a);
    assert_eq!(c1, net.cookie(a));
    assert_ne!(c1, net.cookie(addr(1, 4001)));
    assert_ne!(c1, net.cookie(addr(2, 4000)));
}

#[test]
fn short_requests_are_dropped() {
    let mut net = Net::new();
    let mut hello = Vec::new();
    Request {
        cookie: [0; 8],
        body: RequestBody::Hello,
    }
    .encode(&mut hello);
    assert_eq!(hello.len(), proto::MIN_REQUEST_LEN);
    assert!(net.send(addr(1, 1), &hello[..31]).is_empty());
    assert_eq!(net.send(addr(1, 1), &hello).len(), 1);
}

#[test]
fn request_without_cookie_gets_only_a_cookie() {
    let mut net = Net::new();
    let a = addr(1, 4000);
    let r = net.call_with(a, [0xAA; 8], register(1, 1, 4));
    assert!(matches!(r[..], [(_, Response::Cookie { .. })]), "{r:?}");
    assert_eq!(net.hub.stats().rooms, 0);
}

#[test]
fn cookie_is_bound_to_the_source_address() {
    let mut net = Net::new();
    let real = addr(1, 4000);
    let spoofed_by = addr(66, 4000);
    let cookie = net.cookie(real);
    // An attacker who replays someone else's cookie from another address gets nothing
    // but a fresh cookie for its own address.
    let r = net.call_with(spoofed_by, cookie, register(1, 1, 4));
    assert!(
        matches!(r[..], [(d, Response::Cookie { .. })] if d == spoofed_by),
        "{r:?}"
    );
    assert_eq!(net.hub.stats().rooms, 0);
    let r = net.call_with(real, cookie, register(1, 1, 4));
    assert!(matches!(r[..], [(_, Response::Registered { .. })]));
}

#[test]
fn cookie_survives_one_rotation_and_not_two() {
    let mut net = Net::new();
    let a = addr(1, 4000);
    let cookie = net.cookie(a);

    net.advance(Duration::from_secs(59));
    let r = net.call_with(a, cookie, register(1, 1, 4));
    assert!(matches!(r[..], [(_, Response::Registered { .. })]), "{r:?}");

    // One rotation later the previous secret still verifies.
    net.advance(Duration::from_secs(5));
    let r = net.call_with(a, cookie, register(1, 1, 4));
    assert!(matches!(r[..], [(_, Response::Registered { .. })]), "{r:?}");

    // After a second rotation it no longer does.
    net.advance(Duration::from_secs(60));
    let r = net.call_with(a, cookie, register(1, 1, 4));
    assert!(matches!(r[..], [(_, Response::Cookie { .. })]), "{r:?}");

    // The cookie handed out in that answer works.
    let Response::Cookie { cookie: fresh, .. } = r[0].1.clone() else {
        unreachable!()
    };
    let r = net.call_with(a, fresh, register(1, 1, 4));
    assert!(matches!(r[..], [(_, Response::Registered { .. })]));
}

#[test]
fn long_silence_invalidates_both_generations() {
    let mut net = Net::new();
    let a = addr(1, 4000);
    let cookie = net.cookie(a);
    net.advance(Duration::from_secs(600));
    let r = net.call_with(a, cookie, register(1, 1, 4));
    assert!(matches!(r[..], [(_, Response::Cookie { .. })]), "{r:?}");
}

#[test]
fn ipv4_mapped_sources_match_ipv4() {
    let mut net = Net::new();
    let plain = addr(1, 4000);
    let mapped: std::net::SocketAddr = "[::ffff:198.51.100.1]:4000".parse().unwrap();
    let c = net.cookie(plain);
    let out = net.request(mapped, c, register(1, 1, 4));
    let rsp = Response::decode(&out[0].data).unwrap();
    assert!(matches!(rsp, Response::Registered { observed, .. } if observed == plain));
}

#[test]
fn register_refresh_and_takeover() {
    let mut net = Net::new();
    let host = addr(1, 4000);
    let other = addr(2, 4000);

    let r = net.call(host, register(42, 1111, 4));
    assert_eq!(
        r,
        vec![(
            host,
            Response::Registered {
                room_id: 42,
                ttl_s: 30,
                observed: host
            }
        )]
    );
    // Refresh from the same address.
    registered(&mut net, host, 42, 1111, 4);
    assert_eq!(net.hub.stats().rooms, 1);

    // Another address without the token cannot take the room, and neither can the
    // owner's address with a wrong token.
    expect_error(
        &net.call(other, register(42, 2222, 4)),
        ErrorCode::ROOM_TAKEN,
    );
    expect_error(
        &net.call(host, register(42, 2222, 4)),
        ErrorCode::ROOM_TAKEN,
    );

    // With the token it moves, and relays now go to the new address.
    registered(&mut net, other, 42, 1111, 4);
    let guest = addr(3, 5000);
    let link = joined_link(&mut net, guest, 42);
    let out = net.send(guest, &relay(42, link, b"x"));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].dest, other);
}

#[test]
fn register_validates_fields() {
    let mut net = Net::new();
    let host = addr(1, 1);
    let bad_version = RequestBody::Register {
        room_id: 1,
        host_token: 1,
        wire_version: 0,
        max_players: 4,
        candidates: vec![],
    };
    expect_error(
        &net.call(host, bad_version),
        ErrorCode::VERSION_NOT_SUPPORTED,
    );
    let newer = RequestBody::Register {
        room_id: 1,
        host_token: 1,
        wire_version: 2,
        max_players: 4,
        candidates: vec![],
    };
    expect_error(&net.call(host, newer), ErrorCode::VERSION_NOT_SUPPORTED);
    expect_error(&net.call(host, register(1, 1, 0)), ErrorCode::BAD_REQUEST);
    expect_error(&net.call(host, register(1, 1, 9)), ErrorCode::BAD_REQUEST);
    assert_eq!(net.hub.stats().rooms, 0);
}

#[test]
fn malformed_body_with_valid_cookie_is_a_bad_request() {
    let mut net = Net::new();
    let a = addr(1, 1);
    let cookie = net.cookie(a);
    let mut raw = vec![proto::KIND_HUB_REQ, op::JOIN];
    raw.extend_from_slice(&cookie);
    raw.resize(proto::MIN_REQUEST_LEN, 0xFF);
    let out = net.send(a, &raw);
    let rsp = Response::decode(&out[0].data).unwrap();
    assert!(matches!(
        rsp,
        Response::Error {
            req_op: op::JOIN,
            code: ErrorCode::BAD_REQUEST
        }
    ));
}

#[test]
fn join_introduces_both_sides() {
    let mut net = Net::new();
    let host = addr(1, 4000);
    let guest = addr(2, 5000);
    registered(&mut net, host, 7, 1, 4);

    let r = net.call(guest, join(7));
    assert_eq!(r.len(), 2);
    let (dest0, joined) = &r[0];
    assert_eq!(*dest0, guest);
    let Response::Joined {
        room_id,
        link,
        host_observed,
        candidates,
    } = joined
    else {
        panic!("{joined:?}")
    };
    assert_eq!((*room_id, *host_observed), (7, host));
    assert_ne!(*link, 0);
    assert_eq!(candidates.len(), 1);

    let (dest1, peer) = &r[1];
    assert_eq!(*dest1, host);
    let Response::Peer {
        room_id,
        link: peer_link,
        guest_observed,
        candidates,
    } = peer
    else {
        panic!("{peer:?}")
    };
    assert_eq!((*room_id, *peer_link, *guest_observed), (7, *link, guest));
    assert_eq!(candidates.len(), 1);
}

#[test]
fn join_reuses_link_for_the_same_address_and_separates_guests() {
    let mut net = Net::new();
    registered(&mut net, addr(1, 1), 7, 1, 8);
    let a = addr(2, 1);
    let b = addr(3, 1);
    let la = joined_link(&mut net, a, 7);
    let lb = joined_link(&mut net, b, 7);
    assert_ne!(la, lb);
    assert_eq!(la, joined_link(&mut net, a, 7));
    assert_eq!(net.hub.stats().links, 2);
}

#[test]
fn join_errors() {
    let mut net = Net::new();
    let host = addr(1, 1);
    expect_error(&net.call(addr(2, 1), join(7)), ErrorCode::ROOM_NOT_FOUND);

    registered(&mut net, host, 7, 1, 3);
    joined_link(&mut net, addr(2, 1), 7);
    joined_link(&mut net, addr(3, 1), 7);
    expect_error(&net.call(addr(4, 1), join(7)), ErrorCode::ROOM_FULL);
    // A repeat from an existing guest is not a new link.
    joined_link(&mut net, addr(2, 1), 7);

    expect_error(&net.call(host, join(7)), ErrorCode::BAD_REQUEST);
    let old = RequestBody::Join {
        room_id: 7,
        wire_version: 0,
        candidates: vec![],
    };
    expect_error(&net.call(addr(5, 1), old), ErrorCode::VERSION_NOT_SUPPORTED);
}

#[test]
fn link_cap_applies_even_with_many_players() {
    let cfg = HubConfig {
        max_links_per_room: 2,
        ..HubConfig::default()
    };
    let mut net = Net::with(cfg);
    registered(&mut net, addr(1, 1), 7, 1, 8);
    joined_link(&mut net, addr(2, 1), 7);
    joined_link(&mut net, addr(3, 1), 7);
    expect_error(&net.call(addr(4, 1), join(7)), ErrorCode::ROOM_FULL);
}

#[test]
fn relay_runs_in_both_directions() {
    let mut net = Net::new();
    let host = addr(1, 4000);
    let a = addr(2, 5000);
    let b = addr(3, 5000);
    registered(&mut net, host, 9, 1, 4);
    let la = joined_link(&mut net, a, 9);
    let lb = joined_link(&mut net, b, 9);

    let up = relay(9, la, &[0x12, 1, 2, 3]);
    let out = net.send(a, &up);
    assert_eq!((out.len(), out[0].dest), (1, host));
    assert_eq!(out[0].data, up, "forwarded unchanged");

    let down = relay(9, lb, &[0x12, 9, 9]);
    let out = net.send(host, &down);
    assert_eq!((out.len(), out[0].dest), (1, b));
    assert_eq!(out[0].data, down);

    let stats = net.hub.stats();
    assert_eq!(stats.relayed_packets, 2);
    assert_eq!(stats.relayed_bytes, (up.len() + down.len()) as u64);
}

#[test]
fn relay_refuses_third_parties_and_wrong_links() {
    let mut net = Net::new();
    let host = addr(1, 4000);
    let a = addr(2, 5000);
    let b = addr(3, 5000);
    registered(&mut net, host, 9, 1, 4);
    let la = joined_link(&mut net, a, 9);
    let _lb = joined_link(&mut net, b, 9);

    let stranger = addr(66, 1);
    assert!(net.send(stranger, &relay(9, la, b"x")).is_empty());
    // Same IP as a guest but another port.
    assert!(net.send(addr(2, 5001), &relay(9, la, b"x")).is_empty());
    // A guest cannot speak on another guest's link.
    assert!(net.send(b, &relay(9, la, b"x")).is_empty());
    // Unknown link, unknown room, empty payload, oversize payload.
    assert!(net.send(a, &relay(9, 99, b"x")).is_empty());
    assert!(net.send(a, &relay(10, la, b"x")).is_empty());
    let mut oversize = relay(9, la, &[0u8; 1189]);
    oversize.push(0);
    assert!(net.send(a, &oversize).is_empty());
    assert!(net.send(a, &relay(9, la, b"x")[..11]).is_empty());
    assert_eq!(net.hub.stats().relayed_packets, 0);
    assert_eq!(net.hub.stats().relay_dropped, 7);
}

#[test]
fn relay_is_metered_per_link() {
    let cfg = HubConfig {
        relay_kbps: 80,
        ..HubConfig::default()
    };
    let mut net = Net::with(cfg);
    let host = addr(1, 4000);
    let a = addr(2, 5000);
    let b = addr(3, 5000);
    registered(&mut net, host, 9, 1, 4);
    let la = joined_link(&mut net, a, 9);
    let lb = joined_link(&mut net, b, 9);

    // 80 kbit/s is 10 000 B/s; the burst is half a second of it, 5 000 bytes.
    let big = relay(9, la, &[0x12; 1100]);
    let sent = (0..10).filter(|_| !net.send(a, &big).is_empty()).count();
    assert_eq!(sent, 4);
    // The host's traffic on that link draws from the same budget...
    assert!(net.send(host, &big).is_empty());
    // ...but the other link is untouched.
    assert_eq!(net.send(b, &relay(9, lb, &[0x12; 1100])).len(), 1);

    net.advance(SEC);
    assert_eq!(net.send(a, &big).len(), 1);
}

#[test]
fn zero_relay_budget_turns_the_relay_off() {
    let cfg = HubConfig {
        relay_kbps: 0,
        ..HubConfig::default()
    };
    let mut net = Net::with(cfg);
    registered(&mut net, addr(1, 1), 9, 1, 4);
    let l = joined_link(&mut net, addr(2, 1), 9);
    assert!(net.send(addr(2, 1), &relay(9, l, b"x")).is_empty());
}

#[test]
fn rooms_and_links_expire() {
    let mut net = Net::new();
    let host = addr(1, 1);
    let a = addr(2, 1);
    let b = addr(3, 1);
    registered(&mut net, host, 9, 1, 4);
    let la = joined_link(&mut net, a, 9);
    net.advance(Duration::from_secs(20));
    registered(&mut net, host, 9, 1, 4);
    let lb = joined_link(&mut net, b, 9);
    assert_eq!(net.hub.stats().links, 2);

    // Past a's 30 seconds but within b's.
    net.advance(Duration::from_secs(11));
    assert_eq!(net.hub.stats().links, 1);
    assert!(net.send(a, &relay(9, la, b"x")).is_empty());
    assert_eq!(net.send(b, &relay(9, lb, b"x")).len(), 1);

    // A refresh from b keeps it, and the host refresh keeps the room.
    registered(&mut net, host, 9, 1, 4);
    joined_link(&mut net, b, 9);
    net.advance(Duration::from_secs(29));
    assert_eq!((net.hub.stats().rooms, net.hub.stats().links), (1, 1));

    net.advance(Duration::from_secs(2));
    assert_eq!((net.hub.stats().rooms, net.hub.stats().links), (0, 0));
    expect_error(&net.call(addr(4, 1), join(9)), ErrorCode::ROOM_NOT_FOUND);
    assert!(net.send(b, &relay(9, lb, b"x")).is_empty());
}

#[test]
fn expired_room_can_be_taken_by_anyone() {
    let mut net = Net::new();
    registered(&mut net, addr(1, 1), 9, 1, 4);
    net.advance(Duration::from_secs(31));
    registered(&mut net, addr(2, 1), 9, 2, 4);
}

#[test]
fn leave_closes_room_or_link() {
    let mut net = Net::new();
    let host = addr(1, 1);
    let a = addr(2, 1);
    let b = addr(3, 1);
    registered(&mut net, host, 9, 55, 4);
    let la = joined_link(&mut net, a, 9);
    let lb = joined_link(&mut net, b, 9);

    let leave = |room, link, token| RequestBody::Leave {
        room_id: room,
        link,
        host_token: token,
    };
    // Wrong token or wrong sender change nothing and get no answer.
    assert!(net.call(host, leave(9, 0, 54)).is_empty());
    assert!(net.call(b, leave(9, la, 0)).is_empty());
    assert_eq!(net.hub.stats().links, 2);

    assert!(net.call(a, leave(9, la, 0)).is_empty());
    assert_eq!(net.hub.stats().links, 1);
    assert!(net.send(a, &relay(9, la, b"x")).is_empty());

    assert!(net.call(host, leave(9, 0, 55)).is_empty());
    assert_eq!(net.hub.stats().rooms, 0);
    assert!(net.send(b, &relay(9, lb, b"x")).is_empty());
}

#[test]
fn request_rate_limit_applies_per_source() {
    let mut net = Net::new();
    let a = addr(1, 1);
    let cookie = net.cookie(a);
    let mut limited = 0;
    for _ in 0..30 {
        let r = net.call_with(a, cookie, join(1));
        if matches!(
            r[..],
            [(
                _,
                Response::Error {
                    code: ErrorCode::RATE_LIMITED,
                    ..
                }
            )]
        ) {
            limited += 1;
        }
    }
    assert_eq!(limited, 10);
    // Another source is unaffected, and the first recovers after a second.
    let other = addr(2, 1);
    let c = net.cookie(other);
    expect_error(&net.call_with(other, c, join(1)), ErrorCode::ROOM_NOT_FOUND);
    net.advance(SEC);
    expect_error(
        &net.call_with(a, cookie, join(1)),
        ErrorCode::ROOM_NOT_FOUND,
    );
}

#[test]
fn a_whole_ipv6_prefix_shares_one_budget() {
    let mut net = Net::new();
    let one: std::net::SocketAddr = "[2001:db8:1:2::1]:4000".parse().unwrap();
    let two: std::net::SocketAddr = "[2001:db8:1:2:ffff::7]:4000".parse().unwrap();
    let (c1, c2) = (net.cookie(one), net.cookie(two));
    for _ in 0..10 {
        net.call_with(one, c1, join(1));
        net.call_with(two, c2, join(1));
    }
    let r = net.call_with(one, c1, join(1));
    assert!(matches!(
        r[..],
        [(
            _,
            Response::Error {
                code: ErrorCode::RATE_LIMITED,
                ..
            }
        )]
    ));
}

#[test]
fn new_room_rate_limit() {
    let mut net = Net::new();
    let host = addr(1, 1);
    for room in 0..4 {
        registered(&mut net, host, room, 1, 4);
    }
    expect_error(
        &net.call(host, register(100, 1, 4)),
        ErrorCode::RATE_LIMITED,
    );
    // Refreshing an existing room is not a new room.
    registered(&mut net, host, 0, 1, 4);
    // One more room per 15 seconds.
    net.advance(Duration::from_secs(16));
    registered(&mut net, host, 100, 1, 4);
}

#[test]
fn hub_full() {
    let cfg = HubConfig {
        max_rooms: 2,
        ..HubConfig::default()
    };
    let mut net = Net::with(cfg);
    registered(&mut net, addr(1, 1), 1, 1, 4);
    registered(&mut net, addr(2, 1), 2, 1, 4);
    expect_error(
        &net.call(addr(3, 1), register(3, 1, 4)),
        ErrorCode::HUB_FULL,
    );
    // Existing rooms still refresh at capacity.
    registered(&mut net, addr(1, 1), 1, 1, 4);
    // Once one lapses, space is free again even before the next maintenance pass.
    net.now += Duration::from_secs(31);
    registered(&mut net, addr(1, 1), 1, 1, 4);
    registered(&mut net, addr(3, 1), 3, 1, 4);
    assert_eq!(net.hub.stats().rooms, 2);
}

#[test]
fn tracked_sources_are_bounded_and_expire() {
    let cfg = HubConfig {
        max_sources: 8,
        ..HubConfig::default()
    };
    let mut net = Net::with(cfg);
    for i in 0..50u8 {
        let a = addr(i, 1);
        let c = net.cookie(a);
        net.call_with(a, c, join(1));
        assert!(net.hub.stats().sources <= 8);
    }
    assert_eq!(net.hub.stats().sources, 8);
    net.advance(Duration::from_secs(200));
    assert_eq!(net.hub.stats().sources, 0);
}

#[test]
fn unverified_sources_get_at_most_what_they_sent() {
    let mut net = Net::new();
    let a = addr(1, 1);
    let mut inputs: Vec<Vec<u8>> = Vec::new();
    for len in 32..80 {
        let mut hello = vec![proto::KIND_HUB_REQ, op::HELLO];
        hello.resize(len, 0);
        inputs.push(hello);
        for o in [op::REGISTER, op::JOIN, op::LEAVE, op::PEER, op::ERROR, 0x77] {
            let mut d = vec![proto::KIND_HUB_REQ, o, 1, 2, 3, 4, 5, 6, 7, 8];
            d.resize(len, 0x41);
            inputs.push(d);
        }
    }
    for input in &inputs {
        let out = net.send(a, input);
        let total: usize = out.iter().map(|o| o.data.len()).sum();
        assert!(
            total <= input.len(),
            "{} bytes in, {} bytes out",
            input.len(),
            total
        );
        assert!(out.iter().all(|o| o.dest == a));
    }
    // Shorter than the minimum: no answer at all.
    for len in 0..32 {
        assert!(net.send(a, &vec![proto::KIND_HUB_REQ; len]).is_empty());
    }
}

#[test]
fn unverified_answers_are_capped_globally() {
    let cfg = HubConfig {
        unverified_per_sec: 10,
        ..HubConfig::default()
    };
    let mut net = Net::with(cfg);
    let answered = (0..100u8)
        .filter(|i| {
            let mut hello = Vec::new();
            Request {
                cookie: [0; 8],
                body: RequestBody::Hello,
            }
            .encode(&mut hello);
            !net.send(addr(*i, 1), &hello).is_empty()
        })
        .count();
    assert_eq!(answered, 10);
}

#[test]
fn punch_and_unknown_kinds_are_ignored() {
    let mut net = Net::new();
    assert!(net.send(addr(1, 1), &proto::encode_punch(1)).is_empty());
    assert!(net.send(addr(1, 1), &[0x42; 40]).is_empty());
    assert!(net.send(addr(1, 1), &[]).is_empty());
    assert!(net
        .send(addr(1, 1), &vec![proto::KIND_HUB_REQ; 1201])
        .is_empty());
}

#[test]
fn one_source_cannot_use_up_the_cookie_budget_of_others() {
    let mut net = Net::new();
    let mut hello = Vec::new();
    Request {
        cookie: [0; 8],
        body: RequestBody::Hello,
    }
    .encode(&mut hello);
    let attacker = addr(1, 4000);
    let answered = (0..5000)
        .filter(|_| !net.send(attacker, &hello).is_empty())
        .count();
    assert!(answered <= 100, "{answered} answers to one source");
    // Other addresses still get a cookie while the flood goes on.
    for i in 2..20u8 {
        assert_eq!(net.send(addr(i, 4000), &hello).len(), 1, "source {i}");
    }
    assert!(net.hub.stats().rate_limited >= 4900);
}
