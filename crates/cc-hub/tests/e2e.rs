//! The hub loop on a real loopback UDP socket with one host and two guests driven by
//! the client state machines.

use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use cc_hub::client::{GuestConfig, GuestEvent, GuestJoin, HostConfig, HostEvent, HostRegistration};
use cc_hub::proto::{self, encode_relay, parse_relay};
use cc_hub::server::{Hub, HubConfig};
use cc_hub::udp::Runner;

const ROOM: u64 = 0x5EED_0000_1234_5678;

struct Peer {
    socket: UdpSocket,
    hub: SocketAddr,
    origin: Instant,
}

impl Peer {
    fn new(hub: SocketAddr, origin: Instant) -> Peer {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket
            .set_read_timeout(Some(Duration::from_millis(5)))
            .unwrap();
        Peer {
            socket,
            hub,
            origin,
        }
    }

    fn now(&self) -> Duration {
        self.origin.elapsed()
    }

    fn recv(&self) -> Option<Vec<u8>> {
        let mut buf = [0u8; 2048];
        match self.socket.recv_from(&mut buf) {
            Ok((n, from)) => {
                assert_eq!(from, self.hub, "only the hub talks to a client here");
                Some(buf[..n].to_vec())
            }
            Err(_) => None,
        }
    }

    fn send(&self, data: &[u8]) {
        self.socket.send_to(data, self.hub).unwrap();
    }
}

#[test]
fn host_and_two_guests_relay_through_a_real_socket() {
    let hub = Hub::new(HubConfig::default(), Duration::ZERO).unwrap();
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let hub_addr = socket.local_addr().unwrap();
    let mut runner = Runner::new(hub, vec![socket]).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let hub_thread = {
        let stop = stop.clone();
        thread::spawn(move || {
            runner.run(&stop, |_| {});
            runner.hub().stats()
        })
    };

    let origin = Instant::now();
    let host_io = Peer::new(hub_addr, origin);
    let guest_io = [Peer::new(hub_addr, origin), Peer::new(hub_addr, origin)];
    let mut host = HostRegistration::new(
        HostConfig {
            room_id: ROOM,
            host_token: 0xABCD,
            wire_version: proto::WIRE_VERSION,
            max_players: 3,
            candidates: vec![host_io.socket.local_addr().unwrap()],
        },
        origin.elapsed(),
    );
    let mut guests: Vec<GuestJoin> = guest_io
        .iter()
        .map(|io| {
            GuestJoin::new(
                GuestConfig {
                    room_id: ROOM,
                    wire_version: proto::WIRE_VERSION,
                    candidates: vec![io.socket.local_addr().unwrap()],
                },
                origin.elapsed(),
            )
        })
        .collect();

    let mut host_guest_links = Vec::new();
    let mut guest_links = [None, None];
    let deadline = Instant::now() + Duration::from_secs(10);
    while (host_guest_links.len() < 2 || guest_links.iter().any(Option::is_none))
        && Instant::now() < deadline
    {
        host.handle_timeout(host_io.now());
        while let Some(d) = host.poll_transmit() {
            host_io.send(&d);
        }
        if let Some(d) = host_io.recv() {
            host.handle_input(host_io.now(), &d);
            while let Some(d) = host.poll_transmit() {
                host_io.send(&d);
            }
        }
        while let Some(e) = host.poll_event() {
            if let HostEvent::Guest { link, .. } = e {
                host_guest_links.push(link);
            }
        }
        for (i, g) in guests.iter_mut().enumerate() {
            g.handle_timeout(guest_io[i].now());
            while let Some(d) = g.poll_transmit() {
                guest_io[i].send(&d);
            }
            if let Some(d) = guest_io[i].recv() {
                g.handle_input(guest_io[i].now(), &d);
                while let Some(d) = g.poll_transmit() {
                    guest_io[i].send(&d);
                }
            }
            while let Some(e) = g.poll_event() {
                if let GuestEvent::Joined {
                    link,
                    host_observed,
                    ..
                } = e
                {
                    assert_eq!(host_observed, host_io.socket.local_addr().unwrap());
                    guest_links[i] = Some(link);
                }
            }
        }
    }
    let guest_links = [
        guest_links[0].expect("guest 0 joined"),
        guest_links[1].expect("guest 1 joined"),
    ];
    assert_ne!(guest_links[0], guest_links[1]);
    host_guest_links.sort_unstable();
    let mut expected = guest_links.to_vec();
    expected.sort_unstable();
    assert_eq!(host_guest_links, expected);
    assert!(host.is_healthy() && guests.iter().all(GuestJoin::is_healthy));

    // Guests to host.
    for (i, io) in guest_io.iter().enumerate() {
        let mut wire = Vec::new();
        encode_relay(
            ROOM,
            guest_links[i],
            format!("from guest {i}").as_bytes(),
            &mut wire,
        )
        .unwrap();
        io.send(&wire);
    }
    let mut at_host = Vec::new();
    let end = Instant::now() + Duration::from_secs(3);
    while at_host.len() < 2 && Instant::now() < end {
        if let Some(d) = host_io.recv() {
            let r = parse_relay(&d).unwrap();
            assert_eq!(r.room_id, ROOM);
            at_host.push((r.link, r.inner.to_vec()));
        }
    }
    at_host.sort();
    for (i, link) in guest_links.iter().enumerate() {
        assert!(
            at_host.contains(&(*link, format!("from guest {i}").into_bytes())),
            "{at_host:?}"
        );
    }

    // Host to each guest: a datagram reaches only the guest it is addressed to.
    for (i, link) in guest_links.iter().enumerate() {
        let mut wire = Vec::new();
        encode_relay(ROOM, *link, format!("to guest {i}").as_bytes(), &mut wire).unwrap();
        host_io.send(&wire);
    }
    for (i, io) in guest_io.iter().enumerate() {
        let end = Instant::now() + Duration::from_secs(3);
        let got = loop {
            if let Some(d) = io.recv() {
                break d;
            }
            assert!(Instant::now() < end, "guest {i} got nothing");
        };
        let r = parse_relay(&got).unwrap();
        assert_eq!(
            (r.link, r.inner),
            (guest_links[i], format!("to guest {i}").as_bytes())
        );
        assert!(io.recv().is_none(), "guest {i} received something extra");
    }

    // A third address cannot inject into the room.
    let stranger = Peer::new(hub_addr, origin);
    let mut wire = Vec::new();
    encode_relay(ROOM, guest_links[0], b"forged", &mut wire).unwrap();
    stranger.send(&wire);
    thread::sleep(Duration::from_millis(100));
    assert!(host_io.recv().is_none());

    // Leaving through the client closes the room.
    host.close();
    while let Some(d) = host.poll_transmit() {
        host_io.send(&d);
    }
    thread::sleep(Duration::from_millis(200));

    stop.store(true, Ordering::Relaxed);
    let stats = hub_thread.join().unwrap();
    assert_eq!(stats.relayed_packets, 4);
    assert_eq!(stats.rooms, 0);
    assert_eq!(stats.rooms_created, 1);
}
