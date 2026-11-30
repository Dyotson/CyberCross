//! State flowing between players, and the local-state send rates seen from the network.
mod common;

use cc_session::{LocalState, LocalVehicle};
use cc_wire::{Message, PlayerFlags};
use common::*;

fn walker(origin_x: f32, speed: f32, t: f64) -> LocalState {
    LocalState {
        pos: [origin_x + speed * t as f32, 0.0, 0.0],
        vel: [speed, 0.0, 0.0],
        yaw: 90.0,
        move_state: 2,
        ..LocalState::default()
    }
}

fn exchange(n: usize, latency_ms: u64, link: impl Fn(usize) -> Link) {
    let mut net = star(100 + n as u64, n, &link);
    let delay = 0.120;
    let start = net.now;
    let speeds: Vec<f32> = (0..=n).map(|i| 2.0 + i as f32).collect();
    let bases: Vec<f32> = (0..=n).map(|i| i as f32 * 100.0).collect();
    net.drive(secs(6), ms(10), |net, now| {
        let t = (now - start).as_secs_f64();
        for i in 0..=n {
            net.set_state(i, walker(bases[i], speeds[i], t));
        }
    });

    for viewer in 0..=n {
        for other in 0..=n {
            if viewer == other {
                continue;
            }
            let id = other as u8 + 1;
            let now = net.now;
            let v = net.view(viewer, id).expect("player known");
            assert!(v.has_state, "viewer {viewer} has no state for {other}");
            assert!(v.age_ms < 200, "age {}", v.age_ms);
            // The sample shown was taken `delay` plus the fastest one-way trip ago.
            let hops = if viewer == 0 || other == 0 { 1 } else { 2 };
            let shown =
                (now - start).as_secs_f64() - delay - hops as f64 * latency_ms as f64 / 1000.0;
            let want = bases[other] + speeds[other] * shown as f32;
            assert!(
                (v.pos[0] - want).abs() < 0.05 + speeds[other] * 0.02,
                "viewer {viewer} of {other}: {} vs {want}",
                v.pos[0]
            );
            assert!((v.yaw - 90.0).abs() < 0.1);
            assert!((v.vel[0] - speeds[other]).abs() < 0.02);
            assert_eq!(v.move_state, 2);
        }
    }
}

#[test]
fn one_guest_exchanges_state_with_the_host() {
    exchange(1, 20, |_| Link::clean(20));
}

#[test]
fn three_guests_exchange_state() {
    exchange(3, 25, |_| Link::clean(25));
}

#[test]
fn seven_guests_exchange_state() {
    exchange(7, 15, |_| Link::clean(15));
}

#[test]
fn state_survives_loss_and_jitter() {
    let mut net = star(77, 3, |i| Link::lossy(30, 20, 0.05 * (i as f64 + 1.0)));
    let start = net.now;
    net.drive(secs(8), ms(10), |net, now| {
        let t = (now - start).as_secs_f64();
        for i in 0..=3 {
            net.set_state(i, walker(i as f32 * 50.0, 4.0, t));
        }
    });
    for viewer in 0..=3usize {
        for other in 0..=3usize {
            if viewer == other {
                continue;
            }
            let v = net.view(viewer, other as u8 + 1).unwrap();
            assert!(v.has_state);
            // With jitter the shown instant moves by up to the jitter, so allow it.
            let now = (net.now - start).as_secs_f64();
            let expect_lo = other as f32 * 50.0 + 4.0 * (now as f32 - 0.120 - 0.150);
            let expect_hi = other as f32 * 50.0 + 4.0 * (now as f32 - 0.120 + 0.01);
            assert!(
                v.pos[0] >= expect_lo && v.pos[0] <= expect_hi,
                "viewer {viewer} of {other}: {} not in [{expect_lo}, {expect_hi}]",
                v.pos[0]
            );
        }
    }
}

#[test]
fn vehicle_state_reaches_the_other_players() {
    let mut net = star(5, 2, |_| Link::clean(10));
    let start = net.now;
    net.drive(secs(3), ms(10), |net, now| {
        let t = (now - start).as_secs_f64() as f32;
        let driving = LocalState {
            pos: [10.0 * t, 0.0, 0.0],
            vel: [10.0, 0.0, 0.0],
            flags: u32::from(PlayerFlags::DRIVING.bits() | PlayerFlags::IN_VEHICLE.bits()),
            vehicle: LocalVehicle {
                record: 0xCAFE,
                pos: [10.0 * t, 0.0, 0.0],
                vel: [10.0, 0.0, 0.0],
                health: 100,
                ..LocalVehicle::default()
            },
            ..LocalState::default()
        };
        net.set_state(1, driving);
    });
    for viewer in [0usize, 2] {
        let v = net.view(viewer, 2).unwrap();
        let car = v.vehicle.expect("vehicle valid");
        assert_eq!(car.record, 0xCAFE);
        assert!((car.vel[0] - 10.0).abs() < 0.05);
        assert!((car.pos[0] - v.pos[0]).abs() < 0.3);
        assert_eq!(v.f32_field(cc_session::abi::F_VEH_VEL_X).round(), 10.0);
        assert_eq!(v.u32_field(cc_session::abi::F_VEH_VALID), 1);
        assert_eq!(v.u64_field(cc_session::abi::F_VEH_RECORD), 0xCAFE);
    }
    // Once the player stops driving the vehicle is no longer valid.
    net.drive(secs(1), ms(10), |net, _| {
        net.set_state(1, LocalState::default());
    });
    assert!(net.view(0, 2).unwrap().vehicle.is_none());
}

fn count_states(net: &mut Net, raw: usize) -> (usize, usize) {
    let msgs = net.raw(raw).take_messages();
    let players = msgs
        .iter()
        .filter(|m| matches!(m, Message::PlayerState(_)))
        .count();
    let vehicles = msgs
        .iter()
        .filter(|m| matches!(m, Message::VehicleState(_)))
        .count();
    (players, vehicles)
}

#[test]
fn local_state_goes_out_at_the_specified_rates() {
    let mut net = Net::with_host(21, host_config("Host"));
    let raw = net.add_raw_guest(&hello_bytes("Obs", 0x70, PATCH, 1, 1), 1, Link::clean(5));
    net.run_for(secs(1));
    net.raw(raw).take_messages();
    let start = net.now;

    // Moving: 20 a second.
    net.drive(secs(10), ms(4), |net, now| {
        let t = (now - start).as_secs_f64();
        net.set_state(0, walker(0.0, 3.0, t));
    });
    net.run_for(ms(100));
    let (moving, vehicles) = count_states(&mut net, raw);
    assert!((199..=203).contains(&moving), "moving: {moving}");
    assert_eq!(vehicles, 0);

    // Still: 5 a second.
    let rest = walker(0.0, 3.0, 10.0);
    net.drive(secs(1), ms(4), |net, _| net.set_state(0, rest));
    net.raw(raw).take_messages();
    net.drive(secs(10), ms(4), |net, _| net.set_state(0, rest));
    net.run_for(ms(100));
    let (still, _) = count_states(&mut net, raw);
    assert!((49..=52).contains(&still), "still: {still}");

    // Driving: the vehicle at 20 a second too.
    let t0 = net.now;
    net.drive(secs(5), ms(4), |net, now| {
        let t = (now - t0).as_secs_f32();
        net.set_state(
            0,
            LocalState {
                pos: [t * 8.0, 0.0, 0.0],
                flags: u32::from(PlayerFlags::DRIVING.bits()),
                vehicle: LocalVehicle {
                    record: 1,
                    pos: [t * 8.0, 0.0, 0.0],
                    ..LocalVehicle::default()
                },
                ..LocalState::default()
            },
        );
    });
    net.run_for(ms(100));
    let (players, vehicles) = count_states(&mut net, raw);
    assert!((98..=102).contains(&players), "driver: {players}");
    assert!((98..=102).contains(&vehicles), "vehicle: {vehicles}");
}

#[test]
fn teleport_flag_reaches_the_wire_once() {
    let mut net = Net::with_host(22, host_config("Host"));
    let raw = net.add_raw_guest(&hello_bytes("Obs", 0x70, PATCH, 1, 1), 1, Link::clean(5));
    net.run_for(secs(1));
    let start = net.now;
    net.drive(secs(1), ms(5), |net, now| {
        net.set_state(0, walker(0.0, 3.0, (now - start).as_secs_f64()));
    });
    net.raw(raw).take_messages();

    // The flag is set in a single frame, between two sends.
    let jump = LocalState {
        pos: [500.0, 0.0, 0.0],
        flags: u32::from(PlayerFlags::TELEPORTED.bits()),
        ..LocalState::default()
    };
    let t = net.now;
    net.run_until(t + ms(1));
    net.set_state(0, jump);
    net.drive(secs(1), ms(5), |net, _| {
        net.set_state(
            0,
            LocalState {
                pos: [500.0, 0.0, 0.0],
                ..LocalState::default()
            },
        );
    });
    net.run_for(ms(50));
    let flagged: Vec<_> = net
        .raw(raw)
        .take_messages()
        .into_iter()
        .filter_map(|m| match m {
            Message::PlayerState(s) => Some(s),
            _ => None,
        })
        .map(|s| s.flags.contains(PlayerFlags::TELEPORTED))
        .collect();
    assert_eq!(flagged.iter().filter(|f| **f).count(), 1, "{flagged:?}");
    assert!(
        flagged[..3].contains(&true),
        "flag must be on an early state"
    );
}

#[test]
fn t_ms_comes_from_the_callers_clock_and_wraps() {
    let mut cfg = host_config("Host");
    cfg.clock_origin = u32::MAX - 2500;
    let mut net = Net::with_host(23, cfg);
    let raw = net.add_raw_guest(&hello_bytes("Obs", 0x70, PATCH, 1, 1), 1, Link::clean(5));
    net.run_for(secs(1));
    net.raw(raw).take_messages();
    let start = net.now;
    net.drive(secs(3), ms(10), |net, now| {
        net.set_state(0, walker(0.0, 3.0, (now - start).as_secs_f64()));
    });
    net.run_for(ms(50));
    let times: Vec<u32> = net
        .raw(raw)
        .take_messages()
        .into_iter()
        .filter_map(|m| match m {
            Message::PlayerState(s) => Some(s.t_ms),
            _ => None,
        })
        .collect();
    assert!(times.len() > 50);
    assert!(times.iter().any(|&t| t > u32::MAX - 1000));
    assert!(times.iter().any(|&t| t < 5000));
    for w in times.windows(2) {
        let d = w[1].wrapping_sub(w[0]);
        assert!((1..=200).contains(&d), "{w:?}");
    }
}

#[test]
fn ping_and_traffic_statistics_are_reported() {
    let mut net = star(24, 2, |i| Link::clean(20 + 30 * i as u64));
    let start = net.now;
    net.drive(secs(5), ms(10), |net, now| {
        let t = (now - start).as_secs_f64();
        for i in 0..=2 {
            net.set_state(i, walker(i as f32 * 10.0, 3.0, t));
        }
    });
    let g1 = net.session(1).stats();
    let g2 = net.session(2).stats();
    assert!((38..=60).contains(&g1.ping_ms), "{g1:?}");
    assert!((98..=130).contains(&g2.ping_ms), "{g2:?}");
    assert_eq!(g1.path, Some(cc_session::PathKind::Direct));
    assert_eq!(g1.players, 3);
    // Roughly 20 states of 50 bytes plus overhead a second, each way, and more from the host.
    assert!(g1.bytes_in > 1000 && g1.bytes_out > 500, "{g1:?}");
    assert!(net.session(0).stats().bytes_in > g1.bytes_out);
    // A guest sees its host's ping as part of the roster; the host sees each guest's.
    assert_eq!(net.view(1, 1).unwrap().ping_ms, g1.ping_ms);
    let host_view = net.view(0, 3).unwrap();
    assert!(
        (98..=130).contains(&host_view.ping_ms),
        "{}",
        host_view.ping_ms
    );
}
