//! Replay, tampering, spoofed paths, timeouts and closing.
mod common;

use cc_net::{CloseReason, Event, Path};
use common::*;

/// Datagrams the sender of `from` produced that carry DATA, in order.
fn data_from(log: &[Logged], from: usize) -> Vec<Logged> {
    log.iter()
        .filter(|l| l.from == from && l.data.first() == Some(&0x12))
        .cloned()
        .collect()
}

fn messages(events: &[Event]) -> usize {
    events
        .iter()
        .filter(|e| matches!(e, Event::Message { .. }))
        .count()
}

#[test]
fn replayed_data_packets_are_dropped() {
    let mut s = star(1, 1, Link::clean(10));
    let (hc, gc) = join(&mut s, 0);
    let (h, g) = (s.host, s.guests[0]);
    s.net.run_for(secs(1));
    s.net.log = Some(Vec::new());
    s.net.eps[h]
        .send_reliable(s.net.now, hc, 0, &[0xCD; 60])
        .unwrap();
    s.net.eps[h]
        .send_unreliable(s.net.now, hc, &[0xCE; 60])
        .unwrap();
    s.net.run_for(ms(100));
    assert_eq!(messages(&s.net.take_events(g)), 2);
    let log = s.net.log.take().unwrap();
    let carried: Vec<_> = data_from(&log, h)
        .into_iter()
        .filter(|l| l.data.len() > 80)
        .collect();
    assert!(!carried.is_empty());
    let before = s.net.eps[g].stats(gc).unwrap();
    for l in &carried {
        s.net.inject(g, l.path_seen_by_peer(&s), &l.data);
        s.net.inject(g, l.path_seen_by_peer(&s), &l.data);
    }
    s.net.run_for(ms(100));
    assert_eq!(
        messages(&s.net.take_events(g)),
        0,
        "a replay must not deliver anything"
    );
    let after = s.net.eps[g].stats(gc).unwrap();
    assert_eq!(
        after.dropped_replay - before.dropped_replay,
        2 * carried.len() as u64
    );
}

impl Logged {
    /// The path on which the receiver sees a datagram that was logged on the sender side.
    fn path_seen_by_peer(&self, s: &Session) -> Path {
        match self.path {
            Path::Direct(a)
                if a == match host_path(s.host) {
                    Path::Direct(a) => a,
                    _ => unreachable!(),
                } =>
            {
                guest_addr(0)
            }
            _ => host_path(s.host),
        }
    }
}

#[test]
fn packets_older_than_the_window_are_dropped() {
    let mut s = star(2, 1, Link::clean(2));
    let (hc, gc) = join(&mut s, 0);
    let (h, g) = (s.host, s.guests[0]);
    s.net.log = Some(Vec::new());
    s.net.eps[h]
        .send_reliable(s.net.now, hc, 0, &[0xCD; 60])
        .unwrap();
    s.net.run_for(ms(50));
    let first = data_from(s.net.log.as_ref().unwrap(), h)
        .into_iter()
        .find(|l| l.data.len() > 80)
        .expect("first data packet");
    s.net.log = None;
    for i in 0..2300u32 {
        s.net.eps[h]
            .send_unreliable(s.net.now, hc, &i.to_le_bytes())
            .unwrap();
        s.net.run_for(ms(1));
        s.net.take_events(g);
    }
    let before = s.net.eps[g].stats(gc).unwrap().dropped_replay;
    s.net.inject(g, first.path_seen_by_peer(&s), &first.data);
    assert_eq!(s.net.eps[g].stats(gc).unwrap().dropped_replay, before + 1);
    assert_eq!(messages(&s.net.take_events(g)), 0);
}

#[test]
fn tampered_packets_are_dropped_and_the_connection_continues() {
    let mut s = star(3, 1, Link::clean(10));
    let (hc, gc) = join(&mut s, 0);
    let (h, g) = (s.host, s.guests[0]);
    s.net.run_for(secs(1));
    s.net.log = Some(Vec::new());
    s.net.eps[h]
        .send_reliable(s.net.now, hc, 2, &[0xAB; 100])
        .unwrap();
    // Hold the genuine packet back by cutting the link while it is produced.
    s.net.set_up(s.direct_links[0], false);
    s.net.run_for(ms(30));
    let log = s.net.log.take().unwrap();
    s.net.set_up(s.direct_links[0], true);
    let genuine = data_from(&log, h)
        .into_iter()
        .find(|l| l.data.len() > 100)
        .expect("data packet");
    let path = genuine.path_seen_by_peer(&s);
    let before = s.net.eps[g].stats(gc).unwrap();
    let mut injected = 0u64;
    for i in 0..genuine.data.len() {
        for bit in [0x01u8, 0x80] {
            let mut bad = genuine.data.clone();
            bad[i] ^= bit;
            s.net.inject(g, path, &bad);
            injected += 1;
        }
    }
    // Truncations and extensions.
    for cut in 0..genuine.data.len() {
        s.net.inject(g, path, &genuine.data[..cut]);
        injected += 1;
    }
    let mut longer = genuine.data.clone();
    longer.push(0);
    s.net.inject(g, path, &longer);
    injected += 1;
    assert_eq!(
        messages(&s.net.take_events(g)),
        0,
        "no tampered packet may deliver data"
    );
    let after = s.net.eps[g].stats(gc).unwrap();
    assert_eq!(
        after.packets_in, before.packets_in,
        "none may count as received"
    );
    assert!(after.dropped_auth > before.dropped_auth);
    assert!(
        after.dropped_auth + after.dropped_replay - before.dropped_auth - before.dropped_replay
            <= injected
    );
    // The untouched original still goes through afterwards.
    s.net.inject(g, path, &genuine.data);
    s.net.run_for(ms(100));
    let events = s.net.take_events(g);
    assert_eq!(messages(&events), 1);
    assert_eq!(s.net.eps[g].connection_count(), 1);
}

#[test]
fn a_replayed_packet_from_another_address_does_not_validate_that_path() {
    let mut s = star(4, 1, Link::clean(10));
    let (hc, gc) = join(&mut s, 0);
    let (h, g) = (s.host, s.guests[0]);
    s.net.run_for(secs(2));
    s.net.log = Some(Vec::new());
    s.net.eps[h]
        .send_reliable(s.net.now, hc, 0, &[0xCD; 60])
        .unwrap();
    s.net.run_for(ms(100));
    let log = s.net.log.take().unwrap();
    let genuine = data_from(&log, h)
        .into_iter()
        .find(|l| l.data.len() > 80)
        .unwrap();
    s.net.take_events(g);

    let attacker = Path::Direct(addr(66, 6666));
    s.net.log = Some(Vec::new());
    s.net.inject(g, attacker, &genuine.data);
    s.net.run_for(secs(10));
    let log = s.net.log.take().unwrap();
    assert!(
        log.iter().all(|l| l.path != attacker),
        "nothing may be sent to an address that only replayed a packet"
    );
    assert_eq!(s.net.eps[g].stats(gc).unwrap().path, Some(host_path(h)));
    let events = s.net.take_events(g);
    assert!(!events
        .iter()
        .any(|e| matches!(e, Event::PathChanged { .. })));
}

#[test]
fn a_raced_copy_teaches_a_path_but_never_takes_over_without_an_answered_probe() {
    let mut s = star(5, 1, Link::clean(10));
    let (hc, gc) = join(&mut s, 0);
    let (h, g) = (s.host, s.guests[0]);
    s.net.run_for(secs(2));
    s.net.log = Some(Vec::new());
    // The genuine packet is lost on its way, a copy arrives from elsewhere first.
    s.net.set_up(s.direct_links[0], false);
    s.net.eps[h]
        .send_reliable(s.net.now, hc, 0, &[0xCD; 60])
        .unwrap();
    s.net.run_for(ms(30));
    let log = s.net.log.take().unwrap();
    s.net.set_up(s.direct_links[0], true);
    let genuine = data_from(&log, h)
        .into_iter()
        .find(|l| l.data.len() > 80)
        .unwrap();
    let attacker = Path::Direct(addr(66, 6666));
    s.net.log = Some(Vec::new());
    s.net.inject(g, attacker, &genuine.data);
    s.net.run_for(secs(15));
    let log = s.net.log.take().unwrap();
    let to_attacker: Vec<_> = log.iter().filter(|l| l.path == attacker).collect();
    assert!(!to_attacker.is_empty(), "the new path is probed");
    assert!(
        to_attacker.iter().all(|l| l.data.len() <= 50),
        "only tiny probes go there"
    );
    assert_eq!(s.net.eps[g].stats(gc).unwrap().path, Some(host_path(h)));
    assert!(!s
        .net
        .take_events(g)
        .iter()
        .any(|e| matches!(e, Event::PathChanged { path, .. } if *path == attacker)));
    assert_eq!(s.net.eps[g].connection_count(), 1);
}

#[test]
fn packets_for_unknown_connections_are_ignored_silently() {
    let mut s = star(6, 1, Link::clean(10));
    let (_hc, _gc) = join(&mut s, 0);
    let (h, g) = (s.host, s.guests[0]);
    let before = (s.net.node_sent[h], s.net.node_sent[g]);
    let mut pkt = vec![0x12u8, 1, 2, 3, 4];
    pkt.extend_from_slice(&[0u8; 8 + 9 + 16]);
    s.net.inject(h, guest_addr(0), &pkt);
    s.net.inject(g, host_path(h), &pkt);
    assert_eq!((s.net.node_sent[h], s.net.node_sent[g]), before);
}

#[test]
fn silence_closes_the_connection_after_fifteen_seconds() {
    let mut s = star(7, 1, Link::clean(10));
    let (hc, gc) = join(&mut s, 0);
    let (h, g) = (s.host, s.guests[0]);
    s.net.run_for(secs(3));
    s.net.take_events(h);
    s.net.take_events(g);
    s.net.set_up(s.direct_links[0], false);
    let cut = s.net.now;
    let ev = s
        .net
        .wait_event(g, secs(30), |e| matches!(e, Event::Closed { .. }))
        .unwrap();
    let took = s.net.now - cut;
    assert_eq!(closed_reason(&ev), Some((CloseReason::Timeout, false)));
    // Counted from the last packet received, which was at most a keepalive before the cut.
    assert!(
        took >= secs(13) && took <= secs(15) + ms(100),
        "closed after {took:?}"
    );
    let ev = s
        .net
        .wait_event(h, secs(5), |e| matches!(e, Event::Closed { .. }))
        .unwrap();
    assert_eq!(closed_reason(&ev), Some((CloseReason::Timeout, false)));
    assert!(s.net.eps[g].stats(gc).is_none() && s.net.eps[h].stats(hc).is_none());
    assert_eq!(s.net.eps[g].connection_count(), 0);
}

#[test]
fn close_reaches_the_peer_with_its_reason() {
    for reason in [
        CloseReason::Normal,
        CloseReason::Kicked,
        CloseReason::SessionEnded,
        CloseReason::ProtocolError,
        CloseReason::Overflow,
    ] {
        let mut s = star(8, 1, Link::clean(10));
        let (hc, gc) = join(&mut s, 0);
        let (h, g) = (s.host, s.guests[0]);
        s.net.take_events(h);
        s.net.take_events(g);
        s.net.eps[h].close(s.net.now, hc, reason).unwrap();
        let local = s.net.eps[h].poll_event().unwrap();
        assert_eq!(closed_reason(&local), Some((reason, false)));
        let remote = s
            .net
            .wait_event(g, secs(2), |e| matches!(e, Event::Closed { .. }))
            .unwrap();
        assert_eq!(closed_reason(&remote), Some((reason, true)));
        assert_eq!(s.net.eps[g].connection_count(), 0);
        assert_eq!(s.net.eps[h].connection_count(), 0);
        assert!(s.net.eps[g].send_reliable(s.net.now, gc, 0, b"x").is_err());
        // Nothing keeps flowing afterwards.
        let sent = s.net.node_sent[h] + s.net.node_sent[g];
        s.net.run_for(secs(5));
        assert_eq!(s.net.node_sent[h] + s.net.node_sent[g], sent);
    }
}

#[test]
fn an_accepted_guest_that_never_shows_up_times_out() {
    let mut s = star(9, 1, Link::clean(10));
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
    // The guest vanishes right after sending its INIT.
    s.net.set_up(s.direct_links[0], false);
    let hc = s.net.eps[s.host].accept(s.net.now, token, WELCOME).unwrap();
    let ev = s
        .net
        .wait_event(s.host, secs(20), |e| matches!(e, Event::Closed { .. }))
        .unwrap();
    assert_eq!(
        ev,
        Event::Closed {
            conn: hc,
            reason: CloseReason::Timeout,
            by_peer: false
        }
    );
    assert_eq!(s.net.eps[s.host].connection_count(), 0);
}

#[test]
fn host_does_not_reply_to_stray_datagrams() {
    let mut s = star(10, 0, Link::clean(10));
    let h = s.host;
    let mut rng = Rng(5);
    for _ in 0..2000 {
        let len = rng.below(1300) as usize;
        let mut d = vec![0u8; len];
        rng.fill(&mut d);
        if let Some(first) = d.first_mut() {
            *first = [0x10, 0x11, 0x12, 0x13, 0x01, 0x03][rng.below(6) as usize];
        }
        s.net
            .inject(h, Path::Direct(addr(77, 1000 + rng.below(50) as u16)), &d);
    }
    assert_eq!(s.net.node_sent[h], 0);
    assert!(s.net.take_events(h).is_empty());
    assert_eq!(s.net.eps[h].pending_handshakes(), 0);
}
