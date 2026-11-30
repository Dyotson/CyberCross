//! Random and mutated input against both roles.
mod common;

use cc_net::{Endpoint, Event, Path};
use common::*;

fn random_datagram(rng: &mut Rng) -> Vec<u8> {
    let len = match rng.below(4) {
        0 => rng.below(16) as usize,
        1 => rng.below(120) as usize,
        2 => rng.below(1300) as usize,
        _ => 40 + rng.below(80) as usize,
    };
    let mut d = vec![0u8; len];
    rng.fill(&mut d);
    if let Some(first) = d.first_mut() {
        if rng.below(10) != 0 {
            *first = 0x10 + rng.below(5) as u8;
        }
    }
    d
}

fn random_path(rng: &mut Rng) -> Path {
    if rng.below(4) == 0 {
        Path::Relay(rng.below(4) as u16)
    } else {
        Path::Direct(addr(rng.below(5) as u8 + 1, 1000 + rng.below(8) as u16))
    }
}

fn mutate(rng: &mut Rng, original: &[u8]) -> Vec<u8> {
    let mut d = original.to_vec();
    match rng.below(6) {
        0 => {
            let i = rng.below(d.len() as u64 + 1) as usize;
            d.truncate(i);
        }
        1 => {
            for _ in 0..1 + rng.below(4) {
                if !d.is_empty() {
                    let i = rng.below(d.len() as u64) as usize;
                    d[i] ^= 1 << rng.below(8);
                }
            }
        }
        2 => {
            for _ in 0..1 + rng.below(8) {
                d.push(rng.next_u64() as u8);
            }
        }
        3 => {
            if !d.is_empty() {
                let i = rng.below(d.len() as u64) as usize;
                d[i] = rng.next_u64() as u8;
            }
        }
        4 => {
            // Keep the routing header, scramble the rest.
            for b in d.iter_mut().skip(13) {
                *b = rng.next_u64() as u8;
            }
        }
        _ => {
            let i = rng.below(d.len() as u64 + 1) as usize;
            d.drain(..i.min(d.len()));
        }
    }
    d
}

#[test]
fn random_datagrams_against_a_host_and_a_guest() {
    let mut rng = Rng(0xDEAD_BEEF);
    let mut host = Endpoint::new(config());
    let mut cfg = config();
    cfg.listen = false;
    let mut guest = Endpoint::new(cfg);
    guest
        .connect(ms(0), HELLO, &[host_path(0), Path::Relay(1)])
        .unwrap();
    let mut now = ms(0);
    for _ in 0..150_000 {
        now += ms(rng.below(3));
        let d = random_datagram(&mut rng);
        let p = random_path(&mut rng);
        host.handle_datagram(now, p, &d);
        guest.handle_datagram(now, p, &d);
        if rng.below(50) == 0 {
            host.handle_timeout(now);
            guest.handle_timeout(now);
        }
        if let Some(t) = host.poll_transmit(now) {
            panic!(
                "a host answered garbage: {} bytes to {:?}",
                t.data.len(),
                t.path
            );
        }
        while guest.poll_transmit(now).is_some() {}
        if let Some(e) = host.poll_event() {
            panic!("garbage produced an event: {e:?}");
        }
        while let Some(e) = guest.poll_event() {
            assert!(matches!(e, Event::Closed { .. }), "unexpected {e:?}");
        }
    }
    assert_eq!(host.connection_count(), 0);
    assert_eq!(host.pending_handshakes(), 0);
}

#[test]
fn mutated_captures_against_live_endpoints() {
    let mut rng = Rng(0xA11CE);
    let mut s = star(1, 1, Link::hostile(10));
    s.net.log = Some(Vec::new());
    let (hc, gc) = join(&mut s, 0);
    let (h, g) = (s.host, s.guests[0]);
    for i in 0..300u32 {
        s.net.eps[h]
            .send_reliable(s.net.now, hc, (i % 4) as u8, &[i as u8; 90])
            .unwrap();
        s.net.eps[g]
            .send_reliable(s.net.now, gc, (i % 4) as u8, &[i as u8; 90])
            .unwrap();
        s.net.eps[g]
            .send_unreliable(s.net.now, gc, &[i as u8; 30])
            .unwrap();
        s.net.run_for(ms(10));
    }
    let log = s.net.log.take().unwrap();
    assert!(log.len() > 500);
    s.net.take_events(h);
    s.net.take_events(g);
    let mut injected = 0u32;
    for l in &log {
        // Also first datagrams: handshakes are mutated too.
        for _ in 0..30 {
            let m = mutate(&mut rng, &l.data);
            let (target, path) = if l.from == h {
                (g, host_path(h))
            } else {
                (h, guest_addr(0))
            };
            s.net.eps[target].handle_datagram(s.net.now, path, &m);
            injected += 1;
        }
    }
    assert!(injected > 15_000);
    // Nothing mutated is acceptable, so the session is untouched and still works.
    for e in s.net.take_events(h).into_iter().chain(s.net.take_events(g)) {
        assert!(
            !matches!(e, Event::Message { .. } | Event::Closed { .. }),
            "{e:?}"
        );
    }
    s.net.eps[g]
        .send_reliable(s.net.now, gc, 0, b"still here")
        .unwrap();
    let got = s.net.wait_event(h, secs(10), |e| {
        matches!(e, Event::Message { reliable: true, .. })
    });
    assert!(got.is_some());
}

#[test]
fn garbage_injected_into_a_running_session_changes_nothing() {
    let mut s = star(2, 1, Link::hostile(15));
    let (hc, gc) = join(&mut s, 0);
    let (h, g) = (s.host, s.guests[0]);
    let mut rng = Rng(42);
    let mut next = 0u32;
    let mut got = Vec::new();
    for _ in 0..1500 {
        s.net.eps[g]
            .send_reliable(s.net.now, gc, 1, &next.to_le_bytes())
            .unwrap();
        next += 1;
        for _ in 0..3 {
            let d = random_datagram(&mut rng);
            let target = if rng.below(2) == 0 { h } else { g };
            s.net.eps[target].handle_datagram(s.net.now, random_path(&mut rng), &d);
        }
        s.net.run_for(ms(5));
        for e in s.net.take_events(h) {
            if let Event::Message {
                data,
                reliable: true,
                ..
            } = e
            {
                got.push(u32::from_le_bytes(data[..4].try_into().unwrap()));
            }
        }
        s.net.take_events(g);
    }
    s.net.run_for(secs(30));
    for e in s.net.take_events(h) {
        if let Event::Message {
            data,
            reliable: true,
            ..
        } = e
        {
            got.push(u32::from_le_bytes(data[..4].try_into().unwrap()));
        }
    }
    assert_eq!(got, (0..next).collect::<Vec<_>>());
    let _ = hc;
}

#[test]
fn handshake_garbage_with_valid_framing() {
    // Right sizes and kinds, wrong bytes: the host must neither answer nor keep state.
    let mut rng = Rng(7);
    let mut host = Endpoint::new(config());
    for i in 0..20_000u32 {
        let mut d = vec![0u8; 55 + rng.below(400) as usize];
        rng.fill(&mut d);
        d[0] = 0x10;
        d[1] = 1;
        d[2] = 0;
        d[3] = 1 + (i % 200) as u8;
        host.handle_datagram(
            ms(i as u64),
            Path::Direct(addr(9, 1000 + (i % 100) as u16)),
            &d,
        );
        assert!(host.poll_transmit(ms(i as u64)).is_none());
    }
    assert!(host.poll_event().is_none());
    assert_eq!(host.pending_handshakes(), 0);
}
