//! Handshake behaviour: success, wrong secrets, rejection, retransmission.
mod common;

use cc_net::{CloseReason, Endpoint, Error, Event, Path, Transmit};
use common::*;

#[test]
fn handshake_succeeds_and_carries_payloads() {
    let mut s = star(1, 1, Link::clean(20));
    let (hc, gc) = join(&mut s, 0);
    assert_ne!(hc, gc);
    assert_eq!(s.net.eps[s.host].connection_count(), 1);
    assert_eq!(s.net.eps[s.host].pending_handshakes(), 0);
    s.net.run_for(secs(2));
    let g = s.net.eps[s.guests[0]].stats(gc).unwrap();
    let h = s.net.eps[s.host].stats(hc).unwrap();
    assert_eq!(g.path, Some(host_path(s.host)));
    assert_eq!(h.path, Some(guest_addr(0)));
    assert!(g.rtt.is_some() && h.rtt.is_some());
}

#[test]
fn messages_flow_both_ways_after_the_handshake() {
    let mut s = star(2, 1, Link::clean(10));
    let (hc, gc) = join(&mut s, 0);
    let (h, g) = (s.host, s.guests[0]);
    s.net.eps[g]
        .send_reliable(s.net.now, gc, 0, b"to host")
        .unwrap();
    s.net.eps[g]
        .send_unreliable(s.net.now, gc, b"u to host")
        .unwrap();
    s.net.eps[h]
        .send_reliable(s.net.now, hc, 3, b"to guest")
        .unwrap();
    s.net.run_for(ms(500));
    let host_events = s.net.take_events(h);
    assert!(host_events.contains(&Event::Message {
        conn: hc,
        reliable: true,
        channel: 0,
        data: b"to host".to_vec()
    }));
    assert!(host_events.contains(&Event::Message {
        conn: hc,
        reliable: false,
        channel: 0,
        data: b"u to host".to_vec()
    }));
    let guest_events = s.net.take_events(g);
    assert!(guest_events.contains(&Event::Message {
        conn: gc,
        reliable: true,
        channel: 3,
        data: b"to guest".to_vec()
    }));
}

#[test]
fn wrong_psk_gets_no_answer_and_no_state() {
    let mut s = star(3, 1, Link::clean(10));
    let mut cfg = config();
    cfg.psk = [0x11; 32];
    cfg.listen = false;
    let bad = s.net.add_node(cfg);
    let l = s.net.link(
        bad,
        host_path(s.host),
        s.host,
        guest_addr(5),
        Link::clean(10),
    );
    let _ = l;
    s.net.eps[bad]
        .connect(s.net.now, HELLO, &[host_path(s.host)])
        .unwrap();
    s.net.run_for(secs(12));
    assert_eq!(s.net.node_sent[s.host], 0, "the host must stay silent");
    assert!(s.net.take_events(s.host).is_empty());
    assert_eq!(s.net.eps[s.host].pending_handshakes(), 0);
    assert_eq!(s.net.eps[s.host].connection_count(), 0);
    let events = s.net.take_events(bad);
    assert_eq!(events.len(), 1, "{events:?}");
    assert_eq!(
        closed_reason(&events[0]),
        Some((CloseReason::Timeout, false))
    );
}

#[test]
fn wrong_room_is_silent_too() {
    let mut s = star(4, 1, Link::clean(10));
    let mut cfg = config();
    cfg.room_id = ROOM + 1;
    cfg.listen = false;
    let bad = s.net.add_node(cfg);
    s.net.link(
        bad,
        host_path(s.host),
        s.host,
        guest_addr(5),
        Link::clean(10),
    );
    s.net.eps[bad]
        .connect(s.net.now, HELLO, &[host_path(s.host)])
        .unwrap();
    s.net.run_for(secs(3));
    assert_eq!(s.net.node_sent[s.host], 0);
}

#[test]
fn handshake_gives_up_after_ten_seconds_with_backoff() {
    let mut s = star(5, 1, Link::clean(10));
    s.net.set_up(s.direct_links[0], false);
    let g = s.guests[0];
    let id = s.net.eps[g]
        .connect(s.net.now, HELLO, &[host_path(s.host)])
        .unwrap();
    s.net.run_until(secs(11));
    assert_eq!(
        s.net.node_sent[g], 12,
        "0, .25, .75, then once per second from 1.75 s until 10 s"
    );
    let events = s.net.take_events(g);
    assert_eq!(events.len(), 1);
    assert!(
        matches!(&events[0], Event::Closed { conn, reason: CloseReason::Timeout, by_peer: false } if *conn == id)
    );
    assert_eq!(
        s.net.eps[g]
            .connect(s.net.now, HELLO, &[host_path(s.host)])
            .map(|_| ()),
        Ok(())
    );
}

#[test]
fn rejection_reaches_the_guest_without_creating_a_connection() {
    let mut s = star(6, 1, Link::clean(10));
    let g = s.guests[0];
    let gc = s.net.eps[g]
        .connect(s.net.now, HELLO, &[host_path(s.host)])
        .unwrap();
    let Some(Event::Incoming { token, .. }) = s
        .net
        .wait_event(s.host, secs(5), |e| matches!(e, Event::Incoming { .. }))
    else {
        panic!("no incoming")
    };
    s.net.eps[s.host]
        .reject(s.net.now, token, b"\x03session full")
        .unwrap();
    let rejected = s
        .net
        .wait_event(g, secs(5), |e| matches!(e, Event::Rejected { .. }));
    assert_eq!(
        rejected,
        Some(Event::Rejected {
            payload: b"\x03session full".to_vec()
        })
    );
    assert_eq!(s.net.eps[s.host].connection_count(), 0);
    assert_eq!(s.net.eps[g].connection_count(), 0);
    assert_eq!(
        s.net.eps[g].send_reliable(s.net.now, gc, 0, b"x"),
        Err(Error::UnknownConnection)
    );
    assert!(s.net.eps[g].stats(gc).is_none());
    // The attempt is over, so a new one may start.
    assert!(s.net.eps[g]
        .connect(s.net.now, HELLO, &[host_path(s.host)])
        .is_ok());
}

#[test]
fn tokens_are_single_use() {
    let mut s = star(7, 1, Link::clean(10));
    let g = s.guests[0];
    s.net.eps[g]
        .connect(s.net.now, HELLO, &[host_path(s.host)])
        .unwrap();
    let Some(Event::Incoming { token, .. }) = s
        .net
        .wait_event(s.host, secs(5), |e| matches!(e, Event::Incoming { .. }))
    else {
        panic!()
    };
    s.net.eps[s.host].accept(s.net.now, token, WELCOME).unwrap();
    assert_eq!(
        s.net.eps[s.host].accept(s.net.now, token, WELCOME),
        Err(Error::UnknownToken)
    );
    assert_eq!(
        s.net.eps[s.host].reject(s.net.now, token, WELCOME),
        Err(Error::UnknownToken)
    );
}

#[test]
fn newer_wire_version_still_reaches_the_application() {
    // The version is authenticated through the prologue, so the host can answer a guest
    // from the future with a rejecting Welcome instead of staying silent.
    let mut s = star(8, 1, Link::clean(10));
    let mut cfg = config();
    cfg.wire_version = 2;
    cfg.listen = false;
    let newer = s.net.add_node(cfg);
    s.net.link(
        newer,
        host_path(s.host),
        s.host,
        guest_addr(6),
        Link::clean(10),
    );
    s.net.eps[newer]
        .connect(s.net.now, HELLO, &[host_path(s.host)])
        .unwrap();
    let Some(Event::Incoming {
        wire_version,
        token,
        ..
    }) = s
        .net
        .wait_event(s.host, secs(5), |e| matches!(e, Event::Incoming { .. }))
    else {
        panic!()
    };
    assert_eq!(wire_version, 2);
    s.net.eps[s.host].reject(s.net.now, token, b"\x01").unwrap();
    assert!(s
        .net
        .wait_event(newer, secs(5), |e| matches!(e, Event::Rejected { .. }))
        .is_some());
}

fn first_init(ep: &mut Endpoint, now: std::time::Duration, to: Path) -> Transmit {
    ep.connect(now, HELLO, &[to]).unwrap();
    ep.poll_transmit(now).expect("HS_INIT")
}

#[test]
fn retransmitted_init_gets_the_identical_response() {
    let mut cfg = config();
    cfg.listen = false;
    let mut guest = Endpoint::new(cfg);
    let mut host = Endpoint::new(config());
    let (gp, hp) = (guest_addr(0), host_path(0));
    let init = first_init(&mut guest, ms(0), hp);
    host.handle_datagram(ms(1), gp, &init.data);
    let Some(Event::Incoming { token, .. }) = host.poll_event() else {
        panic!()
    };
    // A retransmission before the application decided changes nothing.
    host.handle_datagram(ms(260), gp, &init.data);
    assert!(host.poll_event().is_none());
    assert!(host.poll_transmit(ms(260)).is_none());
    host.accept(ms(300), token, WELCOME).unwrap();
    let first = host.poll_transmit(ms(300)).expect("HS_RESP");
    assert_eq!(first.path, gp);
    host.handle_datagram(ms(1000), gp, &init.data);
    host.handle_datagram(ms(2000), gp, &init.data);
    let again = host.poll_transmit(ms(2000)).expect("repeat");
    assert_eq!(again.data, first.data);
    assert_eq!(
        host.poll_transmit(ms(2000)).expect("repeat").data,
        first.data
    );
    assert!(host.poll_event().is_none(), "no second Incoming");
    assert_eq!(host.connection_count(), 1);
}

#[test]
fn a_changed_retransmission_is_not_answered() {
    let mut cfg = config();
    cfg.listen = false;
    let mut guest = Endpoint::new(cfg);
    let mut host = Endpoint::new(config());
    let (gp, hp) = (guest_addr(0), host_path(0));
    let init = first_init(&mut guest, ms(0), hp);
    host.handle_datagram(ms(1), gp, &init.data);
    let Some(Event::Incoming { token, .. }) = host.poll_event() else {
        panic!()
    };
    host.accept(ms(2), token, WELCOME).unwrap();
    while host.poll_transmit(ms(2)).is_some() {}
    // Same ephemeral key and connection id, different tail: not an answer to give.
    let mut forged = init.data.clone();
    let last = forged.len() - 1;
    forged[last] ^= 1;
    host.handle_datagram(ms(3), gp, &forged);
    assert!(host.poll_transmit(ms(3)).is_none());
}

#[test]
fn rejected_handshake_is_cached_like_an_accepted_one() {
    let mut cfg = config();
    cfg.listen = false;
    let mut guest = Endpoint::new(cfg);
    let mut host = Endpoint::new(config());
    let (gp, hp) = (guest_addr(0), host_path(0));
    let init = first_init(&mut guest, ms(0), hp);
    host.handle_datagram(ms(1), gp, &init.data);
    let Some(Event::Incoming { token, .. }) = host.poll_event() else {
        panic!()
    };
    host.reject(ms(2), token, b"\x04").unwrap();
    let first = host.poll_transmit(ms(2)).unwrap();
    host.handle_datagram(ms(500), gp, &init.data);
    assert_eq!(host.poll_transmit(ms(500)).unwrap().data, first.data);
    assert_eq!(host.connection_count(), 0);
}

#[test]
fn pending_handshakes_are_capped() {
    let mut host = Endpoint::new(config());
    let mut surfaced = 0;
    for i in 0..40u16 {
        let mut cfg = config();
        cfg.listen = false;
        let mut guest = Endpoint::new(cfg);
        let init = first_init(&mut guest, ms(0), host_path(0));
        // Different source addresses, so only the global cap applies.
        host.handle_datagram(ms(1), Path::Direct(addr(50, 1000 + i)), &init.data);
        while let Some(Event::Incoming { .. }) = host.poll_event() {
            surfaced += 1;
        }
    }
    assert_eq!(host.pending_handshakes(), 16);
    assert_eq!(surfaced, 16);
}

#[test]
fn pending_handshakes_are_capped_per_source() {
    let mut host = Endpoint::new(config());
    for _ in 0..10 {
        let mut cfg = config();
        cfg.listen = false;
        let mut guest = Endpoint::new(cfg);
        let init = first_init(&mut guest, ms(0), host_path(0));
        host.handle_datagram(ms(1), Path::Direct(addr(50, 1000)), &init.data);
    }
    assert_eq!(host.pending_handshakes(), 4);
}

#[test]
fn unanswered_handshakes_expire() {
    let mut host = Endpoint::new(config());
    let mut cfg = config();
    cfg.listen = false;
    let mut guest = Endpoint::new(cfg);
    let init = first_init(&mut guest, ms(0), host_path(0));
    host.handle_datagram(ms(1), guest_addr(0), &init.data);
    let Some(Event::Incoming { token, .. }) = host.poll_event() else {
        panic!()
    };
    host.handle_timeout(secs(11));
    assert_eq!(host.pending_handshakes(), 0);
    assert_eq!(
        host.accept(secs(11), token, WELCOME),
        Err(Error::UnknownToken)
    );
}

#[test]
fn connection_limit_applies_to_accept_not_to_reject() {
    let mut s = star(9, 17, Link::clean(5));
    for i in 0..16 {
        join(&mut s, i);
    }
    assert_eq!(s.net.eps[s.host].connection_count(), 16);
    let g = s.guests[16];
    s.net.eps[g]
        .connect(s.net.now, HELLO, &[host_path(s.host)])
        .unwrap();
    let Some(Event::Incoming { token, .. }) = s
        .net
        .wait_event(s.host, secs(5), |e| matches!(e, Event::Incoming { .. }))
    else {
        panic!()
    };
    assert_eq!(
        s.net.eps[s.host].accept(s.net.now, token, WELCOME),
        Err(Error::ConnectionLimit)
    );
    s.net.eps[s.host].reject(s.net.now, token, b"\x03").unwrap();
    assert!(s
        .net
        .wait_event(g, secs(5), |e| matches!(e, Event::Rejected { .. }))
        .is_some());
}

#[test]
fn guest_ignores_forged_replies_and_still_completes() {
    let mut s = star(10, 1, Link::clean(20));
    let g = s.guests[0];
    s.net.eps[g]
        .connect(s.net.now, HELLO, &[host_path(s.host)])
        .unwrap();
    // Find the connection id the guest chose from its own HS_INIT.
    let init = s.net.eps[g].poll_transmit(s.net.now).unwrap();
    let id = [init.data[3], init.data[4], init.data[5], init.data[6]];
    for round in 0..200u8 {
        let mut forged = vec![0x11, id[0], id[1], id[2], id[3]];
        forged.extend((0..60).map(|k| k ^ round));
        s.net.inject(g, host_path(s.host), &forged);
    }
    s.net.eps[s.host].handle_datagram(s.net.now, guest_addr(0), &init.data);
    let Some(Event::Incoming { token, .. }) = s.net.eps[s.host].poll_event() else {
        panic!()
    };
    s.net.eps[s.host].accept(s.net.now, token, WELCOME).unwrap();
    s.net.run_for(secs(3));
    assert!(
        s.net.eps[g].connection_count() == 1,
        "the handshake must survive forged replies"
    );
}

#[test]
fn a_guest_has_one_outbound_connection() {
    let mut s = star(11, 1, Link::clean(5));
    let g = s.guests[0];
    s.net.eps[g]
        .connect(s.net.now, HELLO, &[host_path(s.host)])
        .unwrap();
    assert_eq!(
        s.net.eps[g]
            .connect(s.net.now, HELLO, &[host_path(s.host)])
            .map(|_| ()),
        Err(Error::Busy)
    );
    assert_eq!(
        s.net.eps[g].connect(s.net.now, HELLO, &[]).map(|_| ()),
        Err(Error::Busy)
    );
    let mut s2 = star(12, 1, Link::clean(5));
    let g2 = s2.guests[0];
    assert_eq!(
        s2.net.eps[g2].connect(ms(0), HELLO, &[]).map(|_| ()),
        Err(Error::NoPaths)
    );
    let huge = vec![0u8; 2000];
    assert_eq!(
        s2.net.eps[g2]
            .connect(ms(0), &huge, &[host_path(0)])
            .map(|_| ()),
        Err(Error::PayloadTooLarge)
    );
}

fn reject_incoming(host: &mut Endpoint, now: std::time::Duration) -> bool {
    let Some(Event::Incoming { token, .. }) = host.poll_event() else {
        return false;
    };
    host.reject(now, token, b"\x04").unwrap();
    while host.poll_transmit(now).is_some() {}
    true
}

#[test]
fn replayed_init_after_cache_expiry_is_silent() {
    let mut cfg = config();
    cfg.listen = false;
    let mut guest = Endpoint::new(cfg);
    let mut host = Endpoint::new(config());
    let (gp, hp) = (guest_addr(0), host_path(0));
    let init = first_init(&mut guest, ms(0), hp);
    host.handle_datagram(ms(1), gp, &init.data);
    let Some(Event::Incoming { token, .. }) = host.poll_event() else {
        panic!()
    };
    host.accept(ms(2), token, WELCOME).unwrap();
    while host.poll_transmit(ms(2)).is_some() {}

    // Past the 60 s retransmission cache, the sweep has dropped the entry.
    let later = secs(75);
    host.handle_timeout(later);
    // The guest never sent data, so the connection timed out meanwhile.
    while host.poll_event().is_some() {}
    while host.poll_transmit(later).is_some() {}
    host.handle_datagram(later, gp, &init.data);
    host.handle_datagram(later, Path::Direct(addr(77, 9)), &init.data);
    assert!(host.poll_event().is_none(), "no second Incoming");
    assert!(host.poll_transmit(later).is_none(), "no reply");
    assert_eq!(host.pending_handshakes(), 0, "no key exchange");
}

#[test]
fn replayed_init_after_an_unanswered_expiry_is_silent() {
    let mut cfg = config();
    cfg.listen = false;
    let mut guest = Endpoint::new(cfg);
    let mut host = Endpoint::new(config());
    let init = first_init(&mut guest, ms(0), host_path(0));
    host.handle_datagram(ms(1), guest_addr(0), &init.data);
    assert!(matches!(host.poll_event(), Some(Event::Incoming { .. })));
    host.handle_timeout(secs(11));
    host.handle_datagram(secs(12), guest_addr(0), &init.data);
    assert!(host.poll_event().is_none());
    assert_eq!(host.pending_handshakes(), 0);
}

#[test]
fn a_fresh_handshake_from_the_same_guest_still_works() {
    let mut host = Endpoint::new(config());
    let (gp, hp) = (guest_addr(0), host_path(0));
    let mut cfg = config();
    cfg.listen = false;
    let mut first = Endpoint::new(cfg.clone());
    let init = first_init(&mut first, ms(0), hp);
    host.handle_datagram(ms(1), gp, &init.data);
    assert!(reject_incoming(&mut host, ms(1)));
    host.handle_timeout(secs(75));
    host.handle_datagram(secs(75), gp, &init.data);
    assert!(host.poll_event().is_none());

    // The same address reconnecting picks a new ephemeral key.
    let mut second = Endpoint::new(cfg);
    let again = first_init(&mut second, secs(76), hp);
    assert_ne!(again.data, init.data);
    host.handle_datagram(secs(76), gp, &again.data);
    let Some(Event::Incoming { token, .. }) = host.poll_event() else {
        panic!("fresh handshake must be surfaced")
    };
    host.accept(secs(76), token, WELCOME).unwrap();
    let resp = host.poll_transmit(secs(76)).expect("HS_RESP");
    second.handle_datagram(secs(76), resp.path, &resp.data);
    assert!(matches!(second.poll_event(), Some(Event::Connected { .. })));
    assert_eq!(host.connection_count(), 1);
}

/// Accepts the guest's first `HS_INIT` on the host and returns the response.
fn answered_pair(guest: &mut Endpoint, host: &mut Endpoint) -> (Transmit, Transmit) {
    let (gp, hp) = (guest_addr(0), host_path(0));
    let init = first_init(guest, ms(0), hp);
    host.handle_datagram(ms(1), gp, &init.data);
    let Some(Event::Incoming { token, .. }) = host.poll_event() else {
        panic!()
    };
    host.accept(ms(2), token, WELCOME).unwrap();
    let resp = host.poll_transmit(ms(2)).expect("HS_RESP");
    (init, resp)
}

#[test]
fn repeated_inits_do_not_keep_the_cached_answer_alive() {
    let mut cfg = config();
    cfg.listen = false;
    let mut guest = Endpoint::new(cfg);
    let mut host = Endpoint::new(config());
    let (init, _) = answered_pair(&mut guest, &mut host);
    let gp = guest_addr(0);
    host.handle_datagram(secs(50), gp, &init.data);
    assert!(host.poll_transmit(secs(50)).is_some(), "still within 60 s");
    host.handle_datagram(secs(100), gp, &init.data);
    host.handle_timeout(secs(100));
    assert!(
        host.poll_transmit(secs(100)).is_none(),
        "the cache expires 60 s after the answer, however often it was asked"
    );
}

#[test]
fn a_replayed_init_from_another_address_is_answered_but_never_becomes_a_path() {
    let mut cfg = config();
    cfg.listen = false;
    let mut guest = Endpoint::new(cfg);
    let mut host = Endpoint::new(config());
    let (init, _) = answered_pair(&mut guest, &mut host);
    let victim = Path::Direct(addr(99, 9));
    host.handle_datagram(ms(3), victim, &init.data);
    let mut to_victim = Vec::new();
    for t in (3..12_000).step_by(100) {
        let now = ms(t);
        host.handle_timeout(now);
        while let Some(tx) = host.poll_transmit(now) {
            if tx.path == victim {
                to_victim.push(tx.data[0]);
            }
        }
    }
    assert_eq!(to_victim, vec![0x11], "only the cached HS_RESP, once");
}

#[test]
fn a_copied_response_from_a_foreign_address_does_not_pick_the_guest_path() {
    let mut cfg = config();
    cfg.listen = false;
    let mut guest = Endpoint::new(cfg);
    let mut host = Endpoint::new(config());
    let (_, resp) = answered_pair(&mut guest, &mut host);
    let victim = Path::Direct(addr(99, 9));
    guest.handle_datagram(ms(20), victim, &resp.data);
    let mut conn = None;
    while let Some(e) = guest.poll_event() {
        if let Event::Connected { conn: c, .. } = e {
            conn = Some(c);
        }
    }
    let conn = conn.expect("the reply is genuine, so the guest connects");
    assert_eq!(guest.stats(conn).unwrap().path, None);
}

fn guest_endpoint() -> Endpoint {
    let mut cfg = config();
    cfg.listen = false;
    Endpoint::new(cfg)
}

#[test]
fn an_init_with_an_altered_connection_id_is_dropped_without_a_trace() {
    let mut guest = guest_endpoint();
    let mut host = Endpoint::new(config());
    let (gp, hp) = (guest_addr(0), host_path(0));
    let init = first_init(&mut guest, ms(0), hp);

    // Header bytes 3..7 are init_conn: every single-bit change must fail to open.
    for byte in 3..7 {
        for bit in 0..8 {
            let mut forged = init.data.clone();
            forged[byte] ^= 1 << bit;
            host.handle_datagram(ms(1), Path::Direct(addr(66, 6)), &forged);
            assert!(
                host.poll_event().is_none(),
                "no event, byte {byte} bit {bit}"
            );
            assert!(host.poll_transmit(ms(1)).is_none(), "no reply");
            assert_eq!(host.pending_handshakes(), 0);
        }
    }

    // Nothing was recorded as seen, so the genuine packet is not taken for a replay.
    host.handle_datagram(ms(2), gp, &init.data);
    let Some(Event::Incoming { token, hello, .. }) = host.poll_event() else {
        panic!("the genuine HS_INIT must be accepted")
    };
    assert_eq!(hello, HELLO);
    host.accept(ms(3), token, WELCOME).unwrap();
    let resp = host.poll_transmit(ms(3)).expect("HS_RESP");
    assert_eq!(resp.path, gp);
    guest.handle_datagram(ms(4), resp.path, &resp.data);
    assert!(matches!(guest.poll_event(), Some(Event::Connected { .. })));
}

#[test]
fn no_single_bit_flip_of_a_response_changes_its_meaning() {
    for refuse in [false, true] {
        let mut cfg = config();
        cfg.listen = false;
        // Forged replies are rationed, so the flips below are spread over time.
        cfg.handshake_timeout = secs(3600);
        let mut guest = Endpoint::new(cfg);
        let mut host = Endpoint::new(config());
        let (gp, hp) = (guest_addr(0), host_path(0));
        let init = first_init(&mut guest, ms(0), hp);
        host.handle_datagram(ms(1), gp, &init.data);
        let Some(Event::Incoming { token, .. }) = host.poll_event() else {
            panic!()
        };
        if refuse {
            host.reject(ms(2), token, b"\x04").unwrap();
        } else {
            host.accept(ms(2), token, WELCOME).unwrap();
        }
        let resp = host.poll_transmit(ms(2)).expect("HS_RESP");
        let mut now = ms(3);
        for byte in 0..resp.data.len() {
            for bit in 0..8 {
                let mut forged = resp.data.clone();
                forged[byte] ^= 1 << bit;
                now += ms(30);
                guest.handle_datagram(now, resp.path, &forged);
                assert!(
                    guest.poll_event().is_none(),
                    "refuse {refuse}: byte {byte} bit {bit} changed the outcome"
                );
            }
        }
        // The genuine reply still completes the handshake.
        now += ms(30);
        guest.handle_datagram(now, resp.path, &resp.data);
        match guest.poll_event() {
            Some(Event::Rejected { payload }) if refuse => assert_eq!(payload, b"\x04"),
            Some(Event::Connected { payload, .. }) if !refuse => assert_eq!(payload, WELCOME),
            other => panic!("unexpected {other:?}"),
        }
    }
}

#[test]
fn welcome_payloads_round_trip_for_acceptance_and_refusal() {
    let max = cc_net::MAX_HANDSHAKE_PAYLOAD - 4;
    for payload in [Vec::new(), b"x".to_vec(), vec![0xa5; max]] {
        for refuse in [false, true] {
            let mut guest = guest_endpoint();
            let mut host = Endpoint::new(config());
            let init = first_init(&mut guest, ms(0), host_path(0));
            host.handle_datagram(ms(1), guest_addr(0), &init.data);
            let Some(Event::Incoming { token, .. }) = host.poll_event() else {
                panic!()
            };
            if refuse {
                host.reject(ms(2), token, &payload).unwrap();
            } else {
                host.accept(ms(2), token, &payload).unwrap();
            }
            let resp = host.poll_transmit(ms(2)).expect("HS_RESP");
            assert!(resp.data.len() <= cc_net::MAX_DATAGRAM);
            guest.handle_datagram(ms(3), resp.path, &resp.data);
            match guest.poll_event() {
                Some(Event::Rejected { payload: got }) if refuse => assert_eq!(got, payload),
                Some(Event::Connected { payload: got, .. }) if !refuse => {
                    assert_eq!(got, payload)
                }
                other => panic!("refuse {refuse}, len {}: {other:?}", payload.len()),
            }
        }
    }
}

#[test]
fn a_welcome_over_the_limit_is_refused_and_keeps_the_handshake_pending() {
    let mut guest = guest_endpoint();
    let mut host = Endpoint::new(config());
    let init = first_init(&mut guest, ms(0), host_path(0));
    host.handle_datagram(ms(1), guest_addr(0), &init.data);
    let Some(Event::Incoming { token, .. }) = host.poll_event() else {
        panic!()
    };
    let too_long = vec![0u8; cc_net::MAX_HANDSHAKE_PAYLOAD - 3];
    assert_eq!(
        host.accept(ms(2), token, &too_long).map(|_| ()),
        Err(Error::PayloadTooLarge)
    );
    assert_eq!(
        host.reject(ms(2), token, &too_long),
        Err(Error::PayloadTooLarge)
    );
    assert!(host.poll_transmit(ms(2)).is_none());
    host.accept(ms(3), token, WELCOME).unwrap();
}

#[test]
fn an_init_replayed_from_a_spoofed_address_is_answered_once_and_never_gets_data() {
    let mut s = star(20, 1, Link::clean(10));
    let g = s.guests[0];
    let h = s.host;
    let spoof = Path::Direct(addr(98, 9));
    let gc = s.net.eps[g]
        .connect(s.net.now, HELLO, &[host_path(h)])
        .unwrap();
    let init = s.net.eps[g].poll_transmit(s.net.now).expect("HS_INIT");
    // The host sees the genuine HS_INIT, then a copy from a spoofed source, both before
    // the session answers.
    s.net.eps[h].handle_datagram(s.net.now, guest_addr(0), &init.data);
    s.net.eps[h].handle_datagram(s.net.now, spoof, &init.data);
    let Some(Event::Incoming { token, .. }) = s.net.eps[h].poll_event() else {
        panic!()
    };
    let hc = s.net.eps[h].accept(s.net.now, token, WELCOME).unwrap();
    // Queue application traffic before any path is known.
    s.net.eps[h]
        .send_reliable(s.net.now, hc, 1, b"early")
        .unwrap();
    s.net.eps[h]
        .send_unreliable(s.net.now, hc, b"early u")
        .unwrap();

    // Drive the host by hand so everything sent to the spoofed address is seen.
    let mut to_spoof = Vec::new();
    let mut to_guest = Vec::new();
    let mut now = s.net.now;
    for _ in 0..40 {
        s.net.eps[h].handle_timeout(now);
        while let Some(t) = s.net.eps[h].poll_transmit(now) {
            if t.path == spoof {
                to_spoof.push(t.data[0]);
            } else {
                to_guest.push(t);
            }
        }
        now += ms(100);
        // Nothing reaches the guest yet: it has not answered, so the host is silent.
        if now > s.net.now + ms(300) {
            break;
        }
    }
    assert_eq!(
        to_spoof,
        vec![0x11],
        "exactly one HS_RESP, no DATA, no PING"
    );
    let resp: Vec<_> = to_guest.iter().filter(|t| t.data[0] == 0x11).collect();
    assert_eq!(resp.len(), 1, "one HS_RESP to each of the two addresses");
    assert!(to_guest.iter().all(|t| t.data[0] == 0x11), "no DATA yet");
    assert!(
        s.net.eps[h].next_timeout().is_none_or(|t| t > now),
        "a path-less connection must not spin the driver"
    );

    // The real guest still connects and traffic flows both ways.
    for t in &resp[..1] {
        s.net.eps[g].handle_datagram(now, t.path, &t.data);
    }
    let guest_events: Vec<Event> = std::iter::from_fn(|| s.net.eps[g].poll_event()).collect();
    assert!(guest_events
        .iter()
        .any(|e| matches!(e, Event::Connected { conn, .. } if *conn == gc)));
    s.net.eps[g].send_reliable(now, gc, 0, b"to host").unwrap();
    s.net.eps[g].send_unreliable(now, gc, b"u to host").unwrap();
    // Hand the guest's packets to the host and the host's back, by hand.
    let mut got_host = Vec::new();
    let mut got_guest = Vec::new();
    for _ in 0..60 {
        s.net.eps[g].handle_timeout(now);
        s.net.eps[h].handle_timeout(now);
        while let Some(t) = s.net.eps[g].poll_transmit(now) {
            s.net.eps[h].handle_datagram(now, guest_addr(0), &t.data);
        }
        while let Some(t) = s.net.eps[h].poll_transmit(now) {
            assert_ne!(t.path, spoof, "nothing more goes to the spoofed address");
            s.net.eps[g].handle_datagram(now, t.path, &t.data);
        }
        while let Some(e) = s.net.eps[h].poll_event() {
            got_host.push(e);
        }
        while let Some(e) = s.net.eps[g].poll_event() {
            got_guest.push(e);
        }
        now += ms(20);
    }
    let msg = |conn, reliable, channel, data: &[u8]| Event::Message {
        conn,
        reliable,
        channel,
        data: data.to_vec(),
    };
    assert!(got_host.contains(&msg(hc, true, 0, b"to host")));
    assert!(got_host.contains(&msg(hc, false, 0, b"u to host")));
    assert!(got_guest.contains(&msg(gc, true, 1, b"early")));
    assert!(got_guest.contains(&msg(gc, false, 0, b"early u")));
    assert_eq!(s.net.eps[h].stats(hc).unwrap().path, Some(guest_addr(0)));
}
