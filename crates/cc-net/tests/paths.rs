//! Path selection, migration between relay and direct, fallback, size budget.
mod common;

use cc_net::{CloseReason, Event, Path, MAX_DATAGRAM, MAX_MESSAGE, RELAY_OVERHEAD};
use common::*;

struct Dual {
    net: Net,
    host: usize,
    guest: usize,
    relay: usize,
    direct: usize,
}

const RELAY: Path = Path::Relay(1);

fn dual(seed: u64, relay: Link, direct: Link) -> Dual {
    let mut net = Net::new(seed);
    let host = net.add_node(config());
    let mut cfg = config();
    cfg.listen = false;
    let guest = net.add_node(cfg);
    let relay = net.link(guest, RELAY, host, RELAY, relay);
    let direct = net.link(guest, host_path(host), host, guest_addr(0), direct);
    Dual {
        net,
        host,
        guest,
        relay,
        direct,
    }
}

fn establish(d: &mut Dual, candidates: &[Path]) -> (cc_net::ConnId, cc_net::ConnId) {
    let gc = d.net.eps[d.guest]
        .connect(d.net.now, HELLO, candidates)
        .unwrap();
    let Some(Event::Incoming { token, .. }) = d
        .net
        .wait_event(d.host, secs(10), |e| matches!(e, Event::Incoming { .. }))
    else {
        panic!("no incoming")
    };
    let hc = d.net.eps[d.host].accept(d.net.now, token, WELCOME).unwrap();
    d.net
        .wait_event(d.guest, secs(10), |e| matches!(e, Event::Connected { .. }))
        .unwrap();
    d.net
        .wait_event(d.host, secs(10), |e| matches!(e, Event::Connected { .. }))
        .unwrap();
    (hc, gc)
}

fn path_changes(events: &[Event]) -> Vec<Path> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::PathChanged { path, .. } => Some(*path),
            _ => None,
        })
        .collect()
}

#[test]
fn migrates_from_relay_to_direct_and_keeps_the_session() {
    let mut d = dual(1, Link::clean(40), Link::clean(8));
    // The direct address is only learned after the session started.
    let (hc, gc) = establish(&mut d, &[RELAY]);
    assert_eq!(d.net.eps[d.guest].stats(gc).unwrap().path, Some(RELAY));
    assert_eq!(d.net.eps[d.host].stats(hc).unwrap().path, Some(RELAY));
    d.net.eps[d.guest]
        .add_path(d.net.now, gc, host_path(d.host))
        .unwrap();

    // Keep reliable traffic running through the switch.
    let mut sent = 0u32;
    let mut received = Vec::new();
    let mut guest_events = Vec::new();
    let mut host_events = Vec::new();
    for _ in 0..400 {
        d.net.eps[d.guest]
            .send_reliable(d.net.now, gc, 0, &sent.to_le_bytes())
            .unwrap();
        sent += 1;
        d.net.run_for(ms(20));
        for e in d.net.take_events(d.host) {
            if let Event::Message {
                data,
                reliable: true,
                ..
            } = &e
            {
                received.push(u32::from_le_bytes(data[..4].try_into().unwrap()));
            }
            host_events.push(e);
        }
        guest_events.extend(d.net.take_events(d.guest));
    }
    assert_eq!(path_changes(&guest_events), vec![RELAY, host_path(d.host)]);
    assert_eq!(path_changes(&host_events), vec![RELAY, guest_addr(0)]);
    assert_eq!(
        received,
        (0..sent).collect::<Vec<_>>(),
        "no message lost across the move"
    );
    assert_eq!(d.net.eps[d.guest].connection_count(), 1);
    assert_eq!(
        d.net.eps[d.guest].stats(gc).unwrap().path,
        Some(host_path(d.host))
    );

    // After the move the relay carries only its occasional probe.
    let relay_before = d.net.link_sent[d.relay];
    let direct_before = d.net.link_sent[d.direct];
    d.net.run_for(secs(20));
    let relay_used = d.net.link_sent[d.relay] - relay_before;
    let direct_used = d.net.link_sent[d.direct] - direct_before;
    assert!(
        relay_used <= 20,
        "relay still carried {relay_used} datagrams"
    );
    assert!(
        direct_used > relay_used,
        "direct {direct_used} vs relay {relay_used}"
    );
}

#[test]
fn prefers_direct_when_both_candidates_exist_from_the_start() {
    let mut d = dual(2, Link::clean(40), Link::clean(8));
    let (hc, gc) = {
        let hp = host_path(d.host);
        establish(&mut d, &[RELAY, hp])
    };
    d.net.run_for(secs(3));
    assert_eq!(
        d.net.eps[d.guest].stats(gc).unwrap().path,
        Some(host_path(d.host))
    );
    assert_eq!(
        d.net.eps[d.host].stats(hc).unwrap().path,
        Some(guest_addr(0))
    );
}

#[test]
fn falls_back_to_relay_when_the_direct_path_dies_and_returns_when_it_heals() {
    let mut d = dual(3, Link::clean(40), Link::clean(8));
    let (hc, gc) = {
        let hp = host_path(d.host);
        establish(&mut d, &[RELAY, hp])
    };
    d.net.run_for(secs(3));
    assert_eq!(
        d.net.eps[d.guest].stats(gc).unwrap().path,
        Some(host_path(d.host))
    );
    d.net.take_events(d.guest);
    d.net.take_events(d.host);

    d.net.set_up(d.direct, false);
    let cut = d.net.now;
    let mut sent = 0u32;
    let mut received = Vec::new();
    let mut g_events = Vec::new();
    let mut h_events = Vec::new();
    let mut fell_back_at = None;
    while d.net.now < cut + secs(10) {
        d.net.eps[d.guest]
            .send_reliable(d.net.now, gc, 1, &sent.to_le_bytes())
            .unwrap();
        d.net.eps[d.host]
            .send_reliable(d.net.now, hc, 1, &sent.to_le_bytes())
            .unwrap();
        sent += 1;
        d.net.run_for(ms(100));
        for e in d.net.take_events(d.host) {
            if let Event::Message {
                data,
                reliable: true,
                ..
            } = &e
            {
                received.push(u32::from_le_bytes(data[..4].try_into().unwrap()));
            }
            h_events.push(e);
        }
        let ge = d.net.take_events(d.guest);
        if fell_back_at.is_none() && path_changes(&ge).contains(&RELAY) {
            fell_back_at = Some(d.net.now - cut);
        }
        g_events.extend(ge);
    }
    let t = fell_back_at.expect("the guest moves to the relay");
    // Three silent seconds are counted from the last packet heard, which can predate the cut
    // by up to a keepalive interval.
    assert!(t >= ms(1900) && t <= secs(5), "fell back after {t:?}");
    assert!(path_changes(&h_events).contains(&RELAY));
    assert_eq!(d.net.eps[d.guest].connection_count(), 1);
    assert_eq!(d.net.eps[d.host].connection_count(), 1);
    // Whatever the dead path swallowed was resent over the relay.
    d.net.run_for(secs(2));
    for e in d.net.take_events(d.host) {
        if let Event::Message {
            data,
            reliable: true,
            ..
        } = &e
        {
            received.push(u32::from_le_bytes(data[..4].try_into().unwrap()));
        }
    }
    assert_eq!(received, (0..sent).collect::<Vec<_>>());

    // The direct path comes back while it is still being probed.
    d.net.set_up(d.direct, true);
    d.net.run_for(secs(8));
    assert_eq!(
        d.net.eps[d.guest].stats(gc).unwrap().path,
        Some(host_path(d.host))
    );
    assert_eq!(
        d.net.eps[d.host].stats(hc).unwrap().path,
        Some(guest_addr(0))
    );
}

#[test]
fn sends_on_all_known_paths_when_none_is_trusted() {
    let mut d = dual(4, Link::clean(40), Link::clean(8));
    let (_hc, gc) = {
        let hp = host_path(d.host);
        establish(&mut d, &[RELAY, hp])
    };
    d.net.run_for(secs(2));
    // Both directions go dark: nothing arrives, so no path stays valid.
    d.net.set_up(d.direct, false);
    d.net.set_up(d.relay, false);
    d.net.run_for(secs(7));
    assert_eq!(d.net.eps[d.guest].stats(gc).unwrap().path, None);
    let (r0, d0) = (d.net.link_sent[d.relay], d.net.link_sent[d.direct]);
    d.net.eps[d.guest]
        .send_reliable(d.net.now, gc, 0, b"anyone there")
        .unwrap();
    d.net.run_for(ms(10));
    assert!(d.net.link_sent[d.relay] > r0 && d.net.link_sent[d.direct] > d0);
    // One of them heals and the session carries on.
    d.net.set_up(d.relay, true);
    let got = d
        .net
        .wait_event(d.host, secs(5), |e| matches!(e, Event::Message { .. }));
    assert!(got.is_some());
}

#[test]
fn relayed_datagrams_never_exceed_the_size_budget() {
    let mut d = dual(5, Link::hostile(20), Link::clean(8));
    d.net.set_up(d.direct, false);
    let (hc, gc) = establish(&mut d, &[RELAY]);
    let mut rng = Rng(77);
    for round in 0..600u32 {
        // Messages of every size so packets fill up in every possible way.
        for _ in 0..3 {
            let len = match rng.below(4) {
                0 => MAX_MESSAGE,
                1 => 1 + rng.below(40) as usize,
                _ => rng.below(MAX_MESSAGE as u64 + 1) as usize,
            };
            let m = vec![round as u8; len];
            d.net.eps[d.guest]
                .send_reliable(d.net.now, gc, (round % 4) as u8, &m)
                .unwrap();
            d.net.eps[d.host]
                .send_reliable(d.net.now, hc, (round % 4) as u8, &m)
                .unwrap();
            d.net.eps[d.guest]
                .send_unreliable(d.net.now, gc, &m)
                .unwrap();
        }
        d.net.run_for(ms(15));
        d.net.take_events(d.host);
        d.net.take_events(d.guest);
    }
    assert!(
        d.net.largest_relay_wrapped <= MAX_DATAGRAM,
        "{}",
        d.net.largest_relay_wrapped
    );
    assert!(
        d.net.largest_relay_wrapped > MAX_DATAGRAM - 120,
        "packets should be coalesced close to the limit, largest was {}",
        d.net.largest_relay_wrapped
    );
    assert_eq!(
        d.net.largest_direct, 0,
        "nothing may be sent on a path that is down and unknown"
    );
    let _ = RELAY_OVERHEAD;
}

#[test]
fn direct_datagrams_use_the_full_size() {
    let mut s = star(6, 1, Link::clean(5));
    let (hc, gc) = join(&mut s, 0);
    for round in 0..50u32 {
        for _ in 0..4 {
            let m = vec![round as u8; 380];
            s.net.eps[s.host]
                .send_reliable(s.net.now, hc, (round % 4) as u8, &m)
                .unwrap();
        }
        s.net.run_for(ms(10));
        s.net.take_events(s.guests[0]);
    }
    assert!(s.net.largest_direct <= MAX_DATAGRAM);
    assert!(
        s.net.largest_direct > MAX_DATAGRAM - 10,
        "largest {}",
        s.net.largest_direct
    );
    let _ = gc;
}

#[test]
fn connection_survives_a_peer_address_change() {
    // The guest's source address changes (a NAT rebinding): the connection is found by
    // its id, the new address is learned from an authenticated packet and used.
    let mut s = star(7, 1, Link::clean(10));
    let (hc, gc) = join(&mut s, 0);
    let (h, g) = (s.host, s.guests[0]);
    s.net.run_for(secs(2));
    let new_addr = Path::Direct(addr(99, 5555));
    s.net.link(g, host_path(h), h, new_addr, Link::clean(10));
    // The old mapping is gone: its link is down.
    s.net.set_up(s.direct_links[0], false);
    // The route for the guest's sends is now the new link, because the same Path key was
    // re-registered by the second link call.
    s.net.eps[h]
        .send_reliable(s.net.now, hc, 0, b"anyone")
        .unwrap();
    s.net.eps[g]
        .send_reliable(s.net.now, gc, 0, b"i moved")
        .unwrap();
    let got = s.net.wait_event(h, secs(8), |e| {
        matches!(e, Event::Message { reliable: true, .. })
    });
    assert!(got.is_some(), "host hears the guest from its new address");
    assert!(s
        .net
        .wait_event(
            h,
            secs(8),
            |e| matches!(e, Event::PathChanged { path, .. } if *path == new_addr)
        )
        .is_some());
    assert!(
        s.net
            .wait_event(g, secs(8), |e| matches!(
                e,
                Event::Message { reliable: true, .. }
            ))
            .is_some(),
        "and the answer finds its way back"
    );
    assert_eq!(s.net.eps[h].connection_count(), 1);
    let _ = CloseReason::Normal;
}

#[test]
fn keepalives_keep_flowing_on_the_active_path_while_another_path_is_probed() {
    let mut net = Net::new(8);
    let host = net.add_node(config());
    let mut cfg = config();
    cfg.listen = false;
    let guest = net.add_node(cfg);
    let a = Path::Direct(addr(1, 27078));
    let b = Path::Direct(addr(2, 27078));
    let link_a = net.link(guest, a, host, guest_addr(0), Link::clean(5));
    let link_b = net.link(guest, b, host, guest_addr(1), Link::clean(30));
    let mut d = Dual {
        net,
        host,
        guest,
        relay: link_b,
        direct: link_a,
    };
    let (_hc, gc) = establish(&mut d, &[a, b]);
    d.net.run_for(secs(3));
    assert_eq!(d.net.eps[d.guest].stats(gc).unwrap().path, Some(a));
    let (a0, b0) = (d.net.link_sent[link_a], d.net.link_sent[link_b]);
    d.net.run_for(secs(10));
    let on_active = d.net.link_sent[link_a] - a0;
    let on_other = d.net.link_sent[link_b] - b0;
    assert!(
        on_active >= 12,
        "only {on_active} datagrams on the active path"
    );
    assert!(
        on_other >= 12,
        "the other path should be probed, saw {on_other}"
    );
    assert_eq!(d.net.eps[d.guest].stats(gc).unwrap().path, Some(a));
}
