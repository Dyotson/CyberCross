//! Random valid and invalid input from every direction: nothing may panic and the tables a
//! peer can grow must stay bounded.
mod common;

use cc_net::Path;
use cc_session::{LocalState, Outgoing};
use cc_wire::{
    BodyType, CloseReason, Fire, HealthState, HitFlags, Message, MoveState, Platform, PlayerFlags,
    PlayerState, SettingsFlags, VehicleState, WorldTime,
};
use common::*;
use std::net::{Ipv4Addr, SocketAddr};

fn id(rng: &mut Rng) -> u8 {
    1 + rng.below(8) as u8
}

fn coord(rng: &mut Rng) -> f32 {
    if rng.chance(0.05) {
        (rng.unit() * 2.0 - 1.0) * 99_999.0
    } else {
        (rng.unit() * 2.0 - 1.0) * 500.0
    }
}

fn pos(rng: &mut Rng) -> [f32; 3] {
    [coord(rng), coord(rng), coord(rng)]
}

fn text(rng: &mut Rng) -> String {
    let len = 1 + rng.below(200) as usize;
    let mut s = String::from("a");
    while s.len() < len {
        s.push((b' ' + rng.below(94) as u8) as char);
    }
    s
}

fn random_message(rng: &mut Rng) -> Message {
    match rng.below(16) {
        0 => Message::PeerJoined {
            id: id(rng),
            platform: Platform::from_wire(1 + rng.below(4) as u8).unwrap(),
            name: text(rng).chars().take(24).collect(),
            body: BodyType::from_wire(rng.below(3) as u8).unwrap(),
            record: rng.next_u64(),
        },
        1 => Message::PeerLeft {
            id: id(rng),
            reason: CloseReason::from_wire(rng.below(6) as u8).unwrap(),
        },
        2 => Message::Chat {
            from: id(rng),
            text: text(rng),
        },
        3 => Message::Equip {
            id: id(rng),
            slot: rng.below(256) as u8,
            item: rng.next_u64(),
        },
        4 => Message::Hit {
            from: id(rng),
            target: id(rng),
            damage: rng.unit() * 100.0,
            flags: HitFlags::from_bits_truncate(rng.below(8) as u8),
        },
        5 => Message::Health {
            id: id(rng),
            percent: rng.below(101) as u8,
            state: HealthState::from_wire(rng.below(3) as u8).unwrap(),
        },
        6 => Message::VehicleEnter {
            id: id(rng),
            record: rng.next_u64(),
            seat: rng.below(256) as u8,
        },
        7 => Message::VehicleExit { id: id(rng) },
        8 => Message::Kick { target: id(rng) },
        9 => Message::Settings {
            flags: SettingsFlags::from_bits_truncate(rng.below(4) as u32),
        },
        10 => Message::Marker {
            from: id(rng),
            kind: rng.below(256) as u8,
            pos: pos(rng),
        },
        11 => Message::Appearance {
            id: id(rng),
            body: BodyType::from_wire(rng.below(3) as u8).unwrap(),
            record: rng.next_u64(),
        },
        12 => Message::PlayerState(PlayerState {
            id: id(rng),
            t_ms: rng.next_u64() as u32,
            flags: PlayerFlags::from_bits_truncate(rng.next_u64() as u16),
            pos: pos(rng),
            vel: [
                rng.next_u64() as i16,
                rng.next_u64() as i16,
                rng.next_u64() as i16,
            ],
            yaw: rng.next_u64() as i16,
            pitch: rng.next_u64() as i16,
            health: rng.below(256) as u8,
            move_state: MoveState::from_wire(rng.below(8) as u8).unwrap(),
            seat: rng.below(256) as u8,
        }),
        13 => Message::VehicleState(VehicleState {
            owner: id(rng),
            t_ms: rng.next_u64() as u32,
            record: rng.next_u64(),
            pos: pos(rng),
            rot: cc_wire::quant::quat_to_wire([
                rng.unit() - 0.5,
                rng.unit() - 0.5,
                rng.unit() - 0.5,
                rng.unit() + 0.1,
            ]),
            vel: [rng.next_u64() as i16; 3],
            ang_vel: [rng.next_u64() as i16; 3],
            flags: rng.below(256) as u8,
            health: rng.below(256) as u8,
        }),
        14 => Message::WorldTime(WorldTime {
            t_ms: rng.next_u64() as u32,
            game_seconds: rng.next_u64() as u32,
            weather: rng.next_u64(),
        }),
        _ => Message::Fire(Fire {
            id: id(rng),
            weapon: rng.next_u64(),
            origin: pos(rng),
            target: pos(rng),
            flags: rng.below(256) as u8,
        }),
    }
}

/// A valid encoding, a damaged one or noise.
fn random_payload(rng: &mut Rng) -> (bool, Vec<u8>) {
    let m = random_message(rng);
    let reliable = m.is_reliable();
    let Ok(mut bytes) = m.encode() else {
        return (true, vec![0x03]);
    };
    match rng.below(10) {
        0..=5 => (reliable, bytes),
        6 => {
            let cut = rng.below(bytes.len() as u64 + 1) as usize;
            bytes.truncate(cut);
            (reliable, bytes)
        }
        7 => {
            for _ in 0..1 + rng.below(4) {
                let at = rng.below(bytes.len() as u64) as usize;
                bytes[at] ^= 1 << rng.below(8);
            }
            (reliable, bytes)
        }
        8 => {
            bytes.extend((0..rng.below(8)).map(|_| rng.next_u64() as u8));
            (reliable, bytes)
        }
        _ => {
            let len = rng.below(120) as usize;
            let junk: Vec<u8> = (0..len).map(|_| rng.next_u64() as u8).collect();
            (rng.chance(0.5), junk)
        }
    }
}

fn random_state(rng: &mut Rng) -> LocalState {
    let mut s = LocalState {
        pos: pos(rng),
        vel: [coord(rng), coord(rng), coord(rng)],
        yaw: coord(rng),
        pitch: coord(rng),
        flags: rng.next_u64() as u32,
        health: rng.next_u64() as u32,
        move_state: rng.next_u64() as u32,
        seat: rng.next_u64() as u32,
        ..LocalState::default()
    };
    s.vehicle.pos = pos(rng);
    s.vehicle.rot = [coord(rng), coord(rng), coord(rng), coord(rng)];
    if rng.chance(0.05) {
        s.pos[0] = f32::NAN;
    }
    if rng.chance(0.05) {
        s.vehicle.pos[2] = f32::INFINITY;
    }
    if rng.chance(0.05) {
        s.vel[1] = f32::NAN;
    }
    s
}

fn random_outgoing(rng: &mut Rng) -> Outgoing {
    match rng.below(12) {
        0 => Outgoing::Chat {
            text: if rng.chance(0.2) {
                String::new()
            } else {
                text(rng)
            },
        },
        1 => Outgoing::Equip {
            slot: rng.below(256) as u8,
            item: rng.next_u64(),
        },
        2 => Outgoing::Fire {
            flags: rng.below(256) as u8,
            weapon: rng.next_u64(),
            origin: pos(rng),
            target: pos(rng),
        },
        3 => Outgoing::Hit {
            target: rng.below(12) as u8,
            flags: HitFlags::from_bits_truncate(rng.below(8) as u8),
            damage: if rng.chance(0.1) {
                -1.0
            } else {
                rng.unit() * 50.0
            },
        },
        4 => Outgoing::Health {
            percent: rng.below(130) as u8,
            state: HealthState::Downed,
        },
        5 => Outgoing::VehicleEnter {
            seat: rng.below(256) as u8,
            record: rng.next_u64(),
        },
        6 => Outgoing::VehicleExit,
        7 => Outgoing::WorldTime {
            game_seconds: rng.next_u64() as u32,
            weather: rng.next_u64(),
        },
        8 => Outgoing::Kick {
            target: rng.below(12) as u8,
        },
        9 => Outgoing::Settings {
            flags: SettingsFlags::from_bits_truncate(rng.below(4) as u32),
        },
        10 => Outgoing::Marker {
            kind: rng.below(256) as u8,
            pos: pos(rng),
        },
        _ => Outgoing::Appearance {
            body: BodyType::from_wire(rng.below(3) as u8).unwrap(),
            record: rng.next_u64(),
        },
    }
}

fn check_bounds(net: &mut Net) {
    let fp = net.session(0).footprint();
    assert!(fp.guests <= 7, "{fp:?}");
    assert!(fp.connections <= 16, "{fp:?}");
    assert!(fp.kicked <= 256, "{fp:?}");
    assert!(fp.queued_events <= 4096, "{fp:?}");
    assert!(fp.tracked_players <= 8, "{fp:?}");
    let ids = net.session(0).playback().lock().unwrap().ids();
    assert!(ids.iter().all(|i| (2..=8).contains(i)), "{ids:?}");
    assert!(net.session(0).stats().players <= 8);
}

fn storm(seed: u64) {
    let mut rng = Rng(seed);
    let mut net = Net::with_host(seed, host_config("Host"));
    let sessions = [
        net.add_guest(guest_config("S1", 0xF1), Link::lossy(15, 10, 0.05)),
        net.add_guest(guest_config("S2", 0xF2), Link::clean(30)),
    ];
    let mut raws: Vec<usize> = Vec::new();
    let mut install = 0u8;
    let mut spawned = 0;
    let mut seen = [0usize; 3];
    net.run_for(secs(1));

    for round in 0..2000u32 {
        // Keep a few hostile guests around; replace the ones the host closed.
        raws.retain(|&r| {
            let node = net.raw(r);
            node.closed.is_none() && node.rejected.is_none()
        });
        while raws.len() < 4 && spawned < 150 {
            install = install.wrapping_add(1);
            let link = if rng.chance(0.3) {
                Link::lossy(10, 20, 0.1)
            } else {
                Link::clean(10)
            };
            let name = ["Mallory", "Eve", "Trent", "Oscar"][rng.below(4) as usize];
            raws.push(net.add_raw_guest(&hello_bytes(name, install, PATCH, 1, 1), 1, link));
            spawned += 1;
        }
        net.run_for(ms(1 + rng.below(40)));

        for _ in 0..1 + rng.below(3) {
            if raws.is_empty() {
                break;
            }
            let r = raws[rng.below(raws.len() as u64) as usize];
            if net.raw(r).conn.is_none() || !net.raw(r).connected {
                continue;
            }
            let (reliable, bytes) = random_payload(&mut rng);
            net.raw_send(r, reliable, &bytes);
            if rng.chance(0.3) {
                net.raw(r).inbox.clear();
            }
        }

        match rng.below(8) {
            0 => {
                let now = net.now;
                let st = random_state(&mut rng);
                let _ = net.session(0).set_local_state(now, st);
            }
            1 => {
                let now = net.now;
                let st = random_state(&mut rng);
                let s = sessions[rng.below(2) as usize];
                let _ = net.session(s).set_local_state(now, st);
            }
            2 => {
                let out = random_outgoing(&mut rng);
                let _ = net.send(0, out);
            }
            3 => {
                let out = random_outgoing(&mut rng);
                let s = sessions[rng.below(2) as usize];
                let _ = net.send(s, out);
            }
            4 => {
                // Garbage straight into the host's socket, from addresses it knows and not.
                let len = rng.below(1300) as usize;
                let mut junk: Vec<u8> = (0..len).map(|_| rng.next_u64() as u8).collect();
                if let Some(first) = junk.first_mut() {
                    *first = [0x10, 0x11, 0x12, 0x13, 0x01, 0x03, 0xFF][rng.below(7) as usize];
                }
                let from = SocketAddr::from((Ipv4Addr::new(10, 0, 9, rng.below(4) as u8), 1000));
                let now = net.now;
                net.session(0)
                    .handle_datagram(now, Path::Direct(from), &junk);
            }
            5 => {
                // Every view, as the game thread would ask each frame.
                let now = net.now;
                for who in [0, sessions[0], sessions[1]] {
                    let pb = net.playback(who);
                    let mut pb = pb.lock().unwrap();
                    for pid in 1..=8u8 {
                        let _ = pb.view(pid, now);
                    }
                }
            }
            _ => {}
        }
        for (k, who) in [0, sessions[0], sessions[1]].into_iter().enumerate() {
            seen[k] += net.take_events(who).len();
        }
        if round % 100 == 0 {
            check_bounds(&mut net);
        }
    }
    check_bounds(&mut net);
    // The storm must have exercised the receive paths, not just been thrown away. The
    // honest guests can be kicked by the host's random messages at any point, and the
    // handshakes use fresh random keys, so their counts vary from run to run.
    assert!(seen[0] > 100, "{seen:?}");
    assert!(seen[1..].iter().all(|&n| n > 20), "{seen:?}");

    // Quiet again: everyone hostile leaves, and an honest guest joins and sees the others.
    let now = net.now;
    for &r in &raws {
        let raw = net.raw(r);
        if let Some(c) = raw.conn {
            let _ = raw.ep.close(now, c, cc_net::CloseReason::Normal);
        }
    }
    net.run_for(secs(20));
    check_bounds(&mut net);
    let fresh = net.add_guest(guest_config("Honest", 0xEE), Link::clean(10));
    assert!(
        net.run_until_true(secs(10), |n| n.joined(fresh)),
        "seed {seed}: host unusable after the storm"
    );
    let start = net.now;
    net.drive(secs(2), ms(10), |net, now| {
        let t = (now - start).as_secs_f32();
        net.set_state(
            0,
            LocalState {
                pos: [t * 3.0, 0.0, 0.0],
                vel: [3.0, 0.0, 0.0],
                ..LocalState::default()
            },
        );
    });
    let v = net.view(fresh, 1).expect("host is in the roster");
    assert!(v.has_state, "seed {seed}");
    assert!((v.vel[0] - 3.0).abs() < 0.05);
}

#[test]
fn hostile_guests_cannot_break_the_host() {
    for seed in [1u64, 2, 3, 4] {
        storm(seed);
    }
}

#[test]
fn a_hostile_host_cannot_break_a_guest() {
    for seed in 0..40u64 {
        let mut rng = Rng(seed + 1000);
        let mut net = Net::with_raw_host(seed, &welcome_ok());
        let g = net.add_guest(guest_config("Guest", 0x30), Link::clean(5));
        assert!(net.run_until_true(secs(5), |n| n.joined(g)));
        for _ in 0..400 {
            let (reliable, bytes) = if rng.chance(0.2) {
                let len = rng.below(60) as usize;
                (
                    rng.chance(0.5),
                    (0..len).map(|_| rng.next_u64() as u8).collect(),
                )
            } else {
                random_payload(&mut rng)
            };
            net.raw_send(0, reliable, &bytes);
            net.run_for(ms(1 + rng.below(8)));
            let now = net.now;
            let _ = net.session(g).set_local_state(now, random_state(&mut rng));
            let _ = net.send(g, random_outgoing(&mut rng));
            let pb = net.playback(g);
            for pid in 1..=8u8 {
                let _ = pb.lock().unwrap().view(pid, now);
            }
            let fp = net.session(g).footprint();
            assert!(
                fp.tracked_players <= 8 && fp.queued_events <= 4096,
                "{fp:?}"
            );
            net.take_events(g);
        }
        // Either it is still in a consistent state or it left with a protocol error.
        if net.session(g).is_finished() {
            assert!(net.session(g).playback().lock().unwrap().is_empty());
        }
    }
}

#[test]
fn an_event_queue_nobody_drains_stays_bounded() {
    let mut net = Net::with_host(9, host_config("Host"));
    net.nodes[0].drain = false;
    let raw = net.add_raw_guest(&hello_bytes("Spam", 0x77, PATCH, 1, 1), 1, Link::clean(1));
    net.run_for(ms(300));
    // About 60 reliable messages a second get through; run long enough to pass the cap.
    for round in 0..5200u32 {
        let m = Message::Equip {
            id: 2,
            slot: 0,
            item: u64::from(round),
        };
        net.raw_send_msg(raw, &m);
        net.run_for(ms(16));
        net.raw(raw).inbox.clear();
    }
    let fp = net.session(0).footprint();
    assert_eq!(fp.queued_events, 4096, "{fp:?}");
    assert!(net.session(0).stats().events_dropped > 0);
    // What is left is the newest, in order, and the session carries on.
    let mut last = 0;
    let mut n = 0;
    while let Some(e) = net.session(0).poll_event() {
        if let cc_session::Event::Equip { item, .. } = e {
            assert!(item >= last);
            last = item;
        }
        n += 1;
    }
    assert_eq!(n, 4096);
    assert!(last > 4500, "{last}");
    assert!(net.raw(raw).closed.is_none());
}
