//! Reliable ordered delivery, unreliable delivery, acknowledgement timing, overflow.
mod common;

use cc_net::{CloseReason, Error, Event, CHANNELS, MAX_MESSAGE};
use common::*;
use std::collections::HashSet;

/// `[channel][index:4][filler...]`, with a filler length derived from the index so sizes
/// vary between 6 and 1024 bytes.
fn message(channel: u8, index: u32, rng: &mut Rng) -> Vec<u8> {
    let extra = if rng.chance(0.03) {
        MAX_MESSAGE - 5
    } else {
        rng.below(120) as usize
    };
    let mut m = vec![channel];
    m.extend_from_slice(&index.to_le_bytes());
    m.extend((0..extra).map(|i| (i as u32 ^ index) as u8));
    m
}

struct Inbox {
    next: [u32; CHANNELS],
    unreliable: HashSet<u32>,
    duplicates: u32,
}

impl Inbox {
    fn new() -> Self {
        Inbox {
            next: [0; CHANNELS],
            unreliable: HashSet::new(),
            duplicates: 0,
        }
    }

    fn absorb(&mut self, events: Vec<Event>) {
        for e in events {
            let Event::Message {
                reliable,
                channel,
                data,
                ..
            } = e
            else {
                continue;
            };
            if reliable {
                assert_eq!(data[0], channel, "channel tag");
                let index = u32::from_le_bytes(data[1..5].try_into().unwrap());
                let expected = &mut self.next[channel as usize];
                assert_eq!(
                    index, *expected,
                    "channel {channel} out of order or duplicated"
                );
                *expected += 1;
            } else {
                let id = u32::from_le_bytes(data[..4].try_into().unwrap());
                if !self.unreliable.insert(id) {
                    self.duplicates += 1;
                }
            }
        }
    }
}

fn hostile_session(seed: u64, per_channel: u32) {
    let mut s = star(seed, 1, Link::hostile(20));
    let (hc, gc) = join(&mut s, 0);
    let (h, g) = (s.host, s.guests[0]);
    let mut at_host = Inbox::new();
    let mut at_guest = Inbox::new();
    let mut rng = Rng(seed ^ 0xABCD);
    let mut sent = [0u32; CHANNELS];
    let total = per_channel * CHANNELS as u32;
    let mut sent_total = 0;
    while sent_total < total {
        let ch = (sent_total % CHANNELS as u32) as u8;
        let idx = sent[ch as usize];
        sent[ch as usize] += 1;
        let m = message(ch, idx, &mut rng);
        s.net.eps[g].send_reliable(s.net.now, gc, ch, &m).unwrap();
        let m = message(ch, idx, &mut rng);
        s.net.eps[h].send_reliable(s.net.now, hc, ch, &m).unwrap();
        sent_total += 1;
        s.net.run_for(ms(4));
        at_host.absorb(s.net.take_events(h));
        at_guest.absorb(s.net.take_events(g));
    }
    let deadline = s.net.now + secs(600);
    while s.net.now < deadline
        && (at_host.next.iter().any(|&n| n < per_channel)
            || at_guest.next.iter().any(|&n| n < per_channel))
    {
        s.net.run_for(ms(100));
        at_host.absorb(s.net.take_events(h));
        at_guest.absorb(s.net.take_events(g));
    }
    assert_eq!(
        at_host.next, [per_channel; CHANNELS],
        "seed {seed}: host inbox"
    );
    assert_eq!(
        at_guest.next, [per_channel; CHANNELS],
        "seed {seed}: guest inbox"
    );
    let g_stats = s.net.eps[g].stats(gc).unwrap();
    assert!(
        g_stats.loss > 0.0,
        "the simulated loss must show up in the estimate"
    );
}

#[test]
fn reliable_delivery_in_order_under_loss_reordering_and_duplication() {
    for seed in [11, 22, 33] {
        hostile_session(seed, 750);
    }
}

#[test]
fn unreliable_messages_are_never_duplicated() {
    let mut s = star(5, 1, {
        let mut l = Link::hostile(10);
        l.dup = 0.5;
        l.loss = 0.1;
        l
    });
    let (hc, gc) = join(&mut s, 0);
    let (h, g) = (s.host, s.guests[0]);
    let mut at_guest = Inbox::new();
    let mut at_host = Inbox::new();
    for id in 0..4000u32 {
        let mut m = id.to_le_bytes().to_vec();
        m.extend_from_slice(&[7; 40]);
        s.net.eps[h].send_unreliable(s.net.now, hc, &m).unwrap();
        s.net.eps[g].send_unreliable(s.net.now, gc, &m).unwrap();
        s.net.run_for(ms(2));
        at_guest.absorb(s.net.take_events(g));
        at_host.absorb(s.net.take_events(h));
    }
    s.net.run_for(secs(2));
    at_guest.absorb(s.net.take_events(g));
    at_host.absorb(s.net.take_events(h));
    assert_eq!(at_guest.duplicates, 0);
    assert_eq!(at_host.duplicates, 0);
    assert!(
        at_guest.unreliable.len() > 3000,
        "got {}",
        at_guest.unreliable.len()
    );
    assert!(
        at_host.unreliable.len() > 3000,
        "got {}",
        at_host.unreliable.len()
    );
}

#[test]
fn a_burst_larger_than_the_window_is_delivered_in_order() {
    let mut s = star(6, 1, Link::clean(15));
    let (hc, gc) = join(&mut s, 0);
    let (h, g) = (s.host, s.guests[0]);
    let mut rng = Rng(9);
    for i in 0..3000u32 {
        let mut m = message(0, i, &mut rng);
        m.truncate(40);
        s.net.eps[g].send_reliable(s.net.now, gc, 0, &m).unwrap();
    }
    let mut inbox = Inbox::new();
    let mut waited = 0;
    while inbox.next[0] < 3000 && waited < 600 {
        s.net.run_for(ms(100));
        inbox.absorb(s.net.take_events(h));
        waited += 1;
    }
    assert_eq!(inbox.next[0], 3000);
    let _ = (hc, h);
}

#[test]
fn acknowledgement_follows_within_twenty_milliseconds() {
    let mut s = star(7, 1, Link::clean(1));
    let (_hc, gc) = join(&mut s, 0);
    let (h, g) = (s.host, s.guests[0]);
    s.net.run_for(ms(2500));
    s.net.log = Some(Vec::new());
    let sent_at = s.net.now;
    s.net.eps[g]
        .send_reliable(s.net.now, gc, 0, b"needs an ack")
        .unwrap();
    s.net.run_for(ms(200));
    let log = s.net.log.take().unwrap();
    let arrived = log
        .iter()
        .find(|l| l.from == g && l.at >= sent_at)
        .unwrap()
        .at
        + ms(1);
    let reply = log
        .iter()
        .find(|l| l.from == h && l.at >= arrived)
        .expect("host answers");
    assert!(
        reply.at - arrived <= ms(20),
        "ack took {:?}",
        reply.at - arrived
    );
}

#[test]
fn idle_connections_stay_alive_with_keepalives() {
    let mut s = star(8, 1, Link::clean(20));
    let (hc, gc) = join(&mut s, 0);
    let (h, g) = (s.host, s.guests[0]);
    s.net.run_for(secs(2));
    let (a0, b0) = (s.net.node_sent[h], s.net.node_sent[g]);
    s.net.run_for(secs(60));
    let (a1, b1) = (s.net.node_sent[h] - a0, s.net.node_sent[g] - b0);
    assert!((50..=400).contains(&a1), "host sent {a1}");
    assert!((50..=400).contains(&b1), "guest sent {b1}");
    assert!(s.net.eps[h].stats(hc).is_some() && s.net.eps[g].stats(gc).is_some());
    assert!(s
        .net
        .take_events(h)
        .iter()
        .all(|e| !matches!(e, Event::Closed { .. })));
}

#[test]
fn round_trip_time_is_estimated() {
    let mut s = star(9, 1, Link::clean(30));
    let (hc, gc) = join(&mut s, 0);
    s.net.run_for(secs(6));
    for (node, conn) in [(s.guests[0], gc), (s.host, hc)] {
        let rtt = s.net.eps[node].stats(conn).unwrap().rtt.unwrap();
        assert!(rtt >= ms(58) && rtt <= ms(90), "rtt {rtt:?}");
    }
}

#[test]
fn three_later_rule_recovers_before_the_timeout() {
    let cfg_for = |node_cfg: &mut cc_net::Config| {
        node_cfg.rto_min = secs(2);
        node_cfg.rto_max = secs(2);
        node_cfg.rto_initial = secs(2);
    };
    let mut net = Net::new(3);
    let mut hc_cfg = config();
    cfg_for(&mut hc_cfg);
    let host = net.add_node(hc_cfg);
    let mut gc_cfg = config();
    cfg_for(&mut gc_cfg);
    gc_cfg.listen = false;
    let guest = net.add_node(gc_cfg);
    let link = net.link(
        guest,
        host_path(host),
        host,
        guest_addr(0),
        Link::clean(100),
    );
    let mut s = Session {
        net,
        host,
        guests: vec![guest],
        host_conns: vec![],
        guest_conns: vec![],
        direct_links: vec![link],
    };
    let (_hc, gc) = join(&mut s, 0);
    s.net.run_for(secs(3));
    let t0 = s.net.now;
    for i in 0..10u8 {
        if i == 1 {
            s.net.links[link].loss = 1.0;
        }
        s.net.eps[guest]
            .send_reliable(s.net.now, gc, 0, &[i])
            .unwrap();
        s.net.run_for(ms(1));
        s.net.links[link].loss = 0.0;
    }
    let mut got = Vec::new();
    let mut arrival_of_1 = None;
    while s.net.now < t0 + secs(1) {
        s.net.run_for(ms(10));
        for e in s.net.take_events(host) {
            if let Event::Message {
                data,
                reliable: true,
                ..
            } = e
            {
                if data == [1] {
                    arrival_of_1 = Some(s.net.now - t0);
                }
                got.push(data[0]);
            }
        }
    }
    assert_eq!(got, (0..10u8).collect::<Vec<_>>());
    let t = arrival_of_1.expect("message 1 arrives");
    assert!(t < ms(700), "needed {t:?}; a timeout would take 2 s");
}

#[test]
fn a_lone_loss_is_recovered_by_the_timeout() {
    let mut s = star(4, 1, Link::clean(20));
    let (_hc, gc) = join(&mut s, 0);
    let (h, g) = (s.host, s.guests[0]);
    s.net.run_for(secs(3));
    let t0 = s.net.now;
    s.net.links[s.direct_links[0]].loss = 1.0;
    s.net.eps[g]
        .send_reliable(s.net.now, gc, 1, b"lonely")
        .unwrap();
    s.net.run_for(ms(5));
    s.net.links[s.direct_links[0]].loss = 0.0;
    let got = s
        .net
        .wait_event(h, secs(5), |e| matches!(e, Event::Message { .. }));
    assert!(got.is_some());
    let took = s.net.now - t0;
    assert!(took >= ms(100) && took < secs(2), "took {took:?}");
}

#[test]
fn queue_overflow_by_count_closes_with_the_overflow_reason() {
    let mut s = star(12, 1, Link::clean(10));
    let (_hc, gc) = join(&mut s, 0);
    let (h, g) = (s.host, s.guests[0]);
    for i in 0..4096u32 {
        s.net.eps[g]
            .send_reliable(s.net.now, gc, (i % 4) as u8, &[1])
            .unwrap();
    }
    assert_eq!(
        s.net.eps[g].send_reliable(s.net.now, gc, 0, &[1]),
        Err(Error::Overflow)
    );
    assert_eq!(
        s.net.eps[g].send_reliable(s.net.now, gc, 0, &[1]),
        Err(Error::UnknownConnection)
    );
    s.net.run_for(ms(200));
    let local = s.net.take_events(g);
    assert!(
        local
            .iter()
            .any(|e| closed_reason(e) == Some((CloseReason::Overflow, false))),
        "{local:?}"
    );
    let remote = s
        .net
        .wait_event(h, secs(2), |e| matches!(e, Event::Closed { .. }))
        .unwrap();
    assert_eq!(closed_reason(&remote), Some((CloseReason::Overflow, true)));
    assert_eq!(s.net.eps[g].connection_count(), 0);
    assert_eq!(s.net.eps[h].connection_count(), 0);
}

#[test]
fn queue_overflow_by_bytes_closes_too() {
    let mut s = star(13, 1, Link::clean(10));
    let (_hc, gc) = join(&mut s, 0);
    let g = s.guests[0];
    let big = vec![9u8; MAX_MESSAGE];
    for _ in 0..1024 {
        s.net.eps[g].send_reliable(s.net.now, gc, 0, &big).unwrap();
    }
    assert_eq!(
        s.net.eps[g].send_reliable(s.net.now, gc, 0, &[1]),
        Err(Error::Overflow)
    );
    s.net.run_for(ms(100));
    let events = s.net.take_events(g);
    assert!(events
        .iter()
        .any(|e| closed_reason(e) == Some((CloseReason::Overflow, false))));
}

#[test]
fn oversize_messages_and_bad_channels_are_refused_without_harm() {
    let mut s = star(14, 1, Link::clean(10));
    let (_hc, gc) = join(&mut s, 0);
    let g = s.guests[0];
    let too_big = vec![0u8; MAX_MESSAGE + 1];
    assert_eq!(
        s.net.eps[g].send_reliable(s.net.now, gc, 0, &too_big),
        Err(Error::MessageTooLarge)
    );
    assert_eq!(
        s.net.eps[g].send_unreliable(s.net.now, gc, &too_big),
        Err(Error::MessageTooLarge)
    );
    assert_eq!(
        s.net.eps[g].send_reliable(s.net.now, gc, 4, b"x"),
        Err(Error::InvalidChannel)
    );
    assert!(s.net.eps[g]
        .send_reliable(s.net.now, gc, 3, &vec![0u8; MAX_MESSAGE])
        .is_ok());
    assert!(s.net.eps[g]
        .send_unreliable(s.net.now, gc, &vec![0u8; MAX_MESSAGE])
        .is_ok());
    assert!(s.net.eps[g].stats(gc).is_some());
}

#[test]
fn unreliable_queue_keeps_the_newest_messages() {
    let mut s = star(15, 1, Link::clean(10));
    let (hc, gc) = join(&mut s, 0);
    let (h, g) = (s.host, s.guests[0]);
    let _ = hc;
    for i in 0..1000u32 {
        s.net.eps[g]
            .send_unreliable(s.net.now, gc, &i.to_le_bytes())
            .unwrap();
    }
    s.net.run_for(ms(300));
    let ids: Vec<u32> = s
        .net
        .take_events(h)
        .into_iter()
        .filter_map(|e| match e {
            Event::Message {
                reliable: false,
                data,
                ..
            } => Some(u32::from_le_bytes(data[..4].try_into().unwrap())),
            _ => None,
        })
        .collect();
    assert_eq!(ids.len(), 256);
    assert_eq!(*ids.last().unwrap(), 999);
    assert_eq!(s.net.eps[g].stats(gc).unwrap().dropped_messages, 744);
}

#[test]
fn closing_while_sending_does_not_lose_the_close() {
    let mut s = star(16, 1, Link::hostile(10));
    let (hc, gc) = join(&mut s, 0);
    let (h, g) = (s.host, s.guests[0]);
    s.net.eps[h]
        .close(s.net.now, hc, CloseReason::Kicked)
        .unwrap();
    let ev = s
        .net
        .wait_event(g, secs(20), |e| matches!(e, Event::Closed { .. }));
    // Both copies of CLOSE can be lost; the timeout is the backstop.
    let ev = ev.expect("guest learns that the connection ended");
    let (reason, by_peer) = closed_reason(&ev).unwrap();
    assert!(
        (reason == CloseReason::Kicked && by_peer) || (reason == CloseReason::Timeout && !by_peer),
        "{reason:?} {by_peer}"
    );
    let _ = gc;
}
