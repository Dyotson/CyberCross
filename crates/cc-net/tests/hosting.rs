//! A host with many guests at once.
mod common;

use cc_net::{CloseReason, Event, Path};
use common::*;
use std::collections::HashMap;

#[test]
fn a_host_serves_many_simultaneous_guests() {
    const GUESTS: usize = 15;
    let link = {
        let mut l = Link::hostile(25);
        l.loss = 0.12;
        l.dup = 0.05;
        l
    };
    let mut s = star(21, GUESTS, link);
    let h = s.host;
    for i in 0..GUESTS {
        s.net.eps[s.guests[i]]
            .connect(s.net.now, &[i as u8; 8], &[host_path(h)])
            .unwrap();
    }
    // Every join arrives; the host answers each in turn.
    let mut accepted: HashMap<usize, cc_net::ConnId> = HashMap::new();
    let mut guest_of_conn = HashMap::new();
    let deadline = s.net.now + secs(20);
    while accepted.len() < GUESTS && s.net.now < deadline {
        s.net.run_for(ms(50));
        for e in s.net.take_events(h) {
            if let Event::Incoming { token, hello, .. } = e {
                let who = hello[0] as usize;
                let hc = s.net.eps[h]
                    .accept(s.net.now, token, &[0, who as u8])
                    .unwrap();
                accepted.insert(who, hc);
                guest_of_conn.insert(hc, who);
            }
        }
    }
    assert_eq!(accepted.len(), GUESTS);
    let mut gconn = HashMap::new();
    let mut connected = 0;
    let deadline = s.net.now + secs(20);
    while connected < GUESTS && s.net.now < deadline {
        s.net.run_for(ms(50));
        for i in 0..GUESTS {
            for e in s.net.take_events(s.guests[i]) {
                if let Event::Connected { conn, payload } = e {
                    assert_eq!(payload, vec![0, i as u8], "each guest got its own welcome");
                    gconn.insert(i, conn);
                    connected += 1;
                }
            }
        }
    }
    assert_eq!(connected, GUESTS);
    assert_eq!(s.net.eps[h].connection_count(), GUESTS);

    // Everybody talks on their own channel while the host talks to everybody.
    const PER: u32 = 150;
    let mut from_guest: Vec<Vec<u32>> = vec![Vec::new(); GUESTS];
    let mut at_guest: Vec<Vec<u32>> = vec![Vec::new(); GUESTS];
    for n in 0..PER {
        for i in 0..GUESTS {
            let ch = (i % 4) as u8;
            let mut m = n.to_le_bytes().to_vec();
            m.extend_from_slice(&[i as u8; 60]);
            s.net.eps[s.guests[i]]
                .send_reliable(s.net.now, gconn[&i], ch, &m)
                .unwrap();
            s.net.eps[h]
                .send_reliable(s.net.now, accepted[&i], ch, &m)
                .unwrap();
        }
        s.net.run_for(ms(10));
        drain(&mut s, &guest_of_conn, &mut from_guest, &mut at_guest);
    }
    let deadline = s.net.now + secs(120);
    while s.net.now < deadline
        && (from_guest.iter().any(|v| v.len() < PER as usize)
            || at_guest.iter().any(|v| v.len() < PER as usize))
    {
        s.net.run_for(ms(100));
        drain(&mut s, &guest_of_conn, &mut from_guest, &mut at_guest);
    }
    for i in 0..GUESTS {
        assert_eq!(
            from_guest[i],
            (0..PER).collect::<Vec<_>>(),
            "host inbox from guest {i}"
        );
        assert_eq!(at_guest[i], (0..PER).collect::<Vec<_>>(), "guest {i} inbox");
    }

    // Removing one guest leaves the others alone.
    let victim = 3;
    s.net.eps[h]
        .close(s.net.now, accepted[&victim], CloseReason::Kicked)
        .unwrap();
    s.net.run_for(secs(2));
    assert_eq!(s.net.eps[h].connection_count(), GUESTS - 1);
    assert_eq!(s.net.eps[s.guests[victim]].connection_count(), 0);
    for i in (0..GUESTS).filter(|&i| i != victim) {
        assert_eq!(s.net.eps[s.guests[i]].connection_count(), 1);
    }
}

fn drain(
    s: &mut Session,
    guest_of_conn: &HashMap<cc_net::ConnId, usize>,
    from_guest: &mut [Vec<u32>],
    at_guest: &mut [Vec<u32>],
) {
    for e in s.net.take_events(s.host) {
        if let Event::Message {
            conn,
            reliable: true,
            data,
            ..
        } = e
        {
            let who = guest_of_conn[&conn];
            assert_eq!(data[4], who as u8, "message routed to the right connection");
            from_guest[who].push(u32::from_le_bytes(data[..4].try_into().unwrap()));
        }
    }
    for (i, inbox) in at_guest.iter_mut().enumerate() {
        for e in s.net.take_events(s.guests[i]) {
            if let Event::Message {
                reliable: true,
                data,
                ..
            } = e
            {
                assert_eq!(data[4], i as u8);
                inbox.push(u32::from_le_bytes(data[..4].try_into().unwrap()));
            }
        }
    }
}

#[test]
fn guests_arriving_over_relay_links_are_kept_apart() {
    // Two guests behind different relay links reach one host; the host tells them apart by
    // link number and by connection id.
    let mut net = Net::new(5);
    let host = net.add_node(config());
    let mut guests = Vec::new();
    for i in 0..2u16 {
        let mut cfg = config();
        cfg.listen = false;
        let g = net.add_node(cfg);
        net.link(
            g,
            Path::Relay(1),
            host,
            Path::Relay(10 + i),
            Link::clean(30),
        );
        guests.push(g);
    }
    let mut conns = Vec::new();
    for (i, g) in guests.iter().enumerate() {
        net.eps[*g]
            .connect(net.now, &[i as u8], &[Path::Relay(1)])
            .unwrap();
    }
    for _ in 0..2 {
        let Some(Event::Incoming {
            token, hello, path, ..
        }) = net.wait_event(host, secs(5), |e| matches!(e, Event::Incoming { .. }))
        else {
            panic!()
        };
        assert_eq!(path, Path::Relay(10 + hello[0] as u16));
        conns.push((
            hello[0] as usize,
            net.eps[host].accept(net.now, token, b"ok").unwrap(),
        ));
    }
    for g in &guests {
        net.wait_event(*g, secs(5), |e| matches!(e, Event::Connected { .. }))
            .unwrap();
    }
    for (who, hc) in &conns {
        net.eps[host]
            .send_reliable(net.now, *hc, 0, &[*who as u8])
            .unwrap();
    }
    net.run_for(secs(1));
    for (i, g) in guests.iter().enumerate() {
        let msgs: Vec<_> = net
            .take_events(*g)
            .into_iter()
            .filter_map(|e| match e {
                Event::Message { data, .. } => Some(data),
                _ => None,
            })
            .collect();
        assert_eq!(msgs, vec![vec![i as u8]]);
    }
}
