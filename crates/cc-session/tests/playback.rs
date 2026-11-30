//! Section 8 against synthetic arrivals: no sockets, only samples, arrival times and views.
mod common;

use std::time::Duration;

use cc_session::{abi, PeerInfo, Playback};
use cc_wire::{
    quant, BodyType, HealthState, MoveState, Platform, PlayerFlags, PlayerState, VehicleState,
};
use common::{ms, Rng};

fn playback() -> Playback {
    let mut p = Playback::new(ms(120));
    p.add(
        2,
        PeerInfo::new("V", Platform::MacOs, BodyType::Feminine, 0x5),
    );
    p
}

fn state(t_ms: u32, pos: [f32; 3], vel_ms: [f32; 3], yaw: f32, flags: PlayerFlags) -> PlayerState {
    PlayerState {
        id: 2,
        t_ms,
        flags,
        pos,
        vel: vel_ms.map(|v| quant::velocity_to_wire(v * 100.0)),
        yaw: quant::angle_to_wire(yaw),
        pitch: 0,
        health: 255,
        move_state: MoveState::Jog,
        seat: 255,
    }
}

/// A circle of radius 20 m walked at 5 m/s.
fn circle(t: f64) -> ([f32; 3], [f32; 3], f32) {
    let (r, w) = (20.0f64, 5.0 / 20.0);
    let a = w * t;
    (
        [(r * a.cos()) as f32, (r * a.sin()) as f32, 0.0],
        [(-5.0 * a.sin()) as f32, (5.0 * a.cos()) as f32, 0.0],
        (a.to_degrees() + 90.0).rem_euclid(360.0) as f32
            - if (a.to_degrees() + 90.0).rem_euclid(360.0) >= 180.0 {
                360.0
            } else {
                0.0
            },
    )
}

struct Run {
    latency: f64,
    jitter: f64,
    loss: f64,
    origin: u32,
    seconds: f64,
}

/// Feeds 20 samples a second through a lossy, jittery link and checks 60 views a second
/// against the true path at the instant the view shows.
fn steady_motion(run: Run, seed: u64) {
    let mut rng = Rng(seed);
    let mut arrivals: Vec<(f64, PlayerState)> = Vec::new();
    let n = (run.seconds * 20.0) as u32;
    for i in 0..n {
        if rng.chance(run.loss) {
            continue;
        }
        let t = f64::from(i) * 0.05;
        let (pos, vel, yaw) = circle(t);
        let t_ms = run.origin.wrapping_add((t * 1000.0) as u32);
        let jitter = f64::from(rng.unit()) * run.jitter;
        arrivals.push((
            t + run.latency + jitter,
            state(t_ms, pos, vel, yaw, PlayerFlags::EMPTY),
        ));
    }
    arrivals.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());

    let mut p = playback();
    let mut next = 0;
    let mut worst = 0.0f32;
    let mut worst_yaw = 0.0f32;
    let mut frames = 0;
    let mut t = 0.0f64;
    while t < run.seconds {
        while next < arrivals.len() && arrivals[next].0 <= t {
            let (at, s) = arrivals[next];
            p.push(2, s, Duration::from_secs_f64(at));
            next += 1;
        }
        // Skip the start-up while the buffer fills and the offset is still being found.
        if t > 2.0 {
            let v = p.view(2, Duration::from_secs_f64(t)).unwrap();
            let shown = t - 0.120 - run.latency;
            let (pos, _, yaw) = circle(shown);
            let err = ((v.pos[0] - pos[0]).powi(2) + (v.pos[1] - pos[1]).powi(2)).sqrt();
            worst = worst.max(err);
            let mut dy = (v.yaw - yaw).abs();
            if dy > 180.0 {
                dy = 360.0 - dy;
            }
            worst_yaw = worst_yaw.max(dy);
            frames += 1;
            assert!(v.has_state);
        }
        t += 1.0 / 60.0;
    }
    assert!(frames > 100);
    assert!(
        worst < 0.15,
        "latency {} jitter {} loss {}: worst position error {worst} m",
        run.latency,
        run.jitter,
        run.loss
    );
    // The heading is held, not extrapolated, when a run of lost samples outlasts the delay.
    let yaw_limit = if run.loss > 0.15 { 5.0 } else { 1.5 };
    assert!(worst_yaw < yaw_limit, "worst yaw error {worst_yaw} degrees");
}

#[test]
fn steady_motion_is_reproduced_at_several_latencies() {
    for (i, &latency) in [0.0, 0.020, 0.080, 0.250, 1.200].iter().enumerate() {
        steady_motion(
            Run {
                latency,
                jitter: 0.0,
                loss: 0.0,
                origin: 12345,
                seconds: 12.0,
            },
            10 + i as u64,
        );
    }
}

#[test]
fn steady_motion_survives_jitter_and_loss() {
    for (i, &(latency, jitter, loss)) in [
        (0.030, 0.030, 0.0),
        (0.060, 0.050, 0.10),
        (0.100, 0.040, 0.20),
        (0.020, 0.010, 0.30),
    ]
    .iter()
    .enumerate()
    {
        steady_motion(
            Run {
                latency,
                jitter,
                loss,
                origin: 777,
                seconds: 15.0,
            },
            50 + i as u64,
        );
    }
}

#[test]
fn the_clock_offset_survives_the_u32_wrap() {
    for origin in [
        u32::MAX - 4000,
        u32::MAX - 1,
        0,
        0x8000_0000 - 3000,
        3_000_000_000,
    ] {
        steady_motion(
            Run {
                latency: 0.040,
                jitter: 0.020,
                loss: 0.05,
                origin,
                seconds: 12.0,
            },
            u64::from(origin),
        );
    }
}

#[test]
fn the_offset_follows_a_link_that_gets_slower_after_ten_seconds() {
    let mut p = playback();
    let mut worst_after = 0.0f32;
    let mut t = 0.0f64;
    let mut i = 0u32;
    while t < 30.0 {
        let latency = if t < 12.0 { 0.020 } else { 0.140 };
        // Sample i is sent at 50 ms spacing and arrives `latency` later.
        let sent = f64::from(i) * 0.05;
        let (pos, vel, yaw) = circle(sent);
        // The simulation steps arrival by arrival.
        let at = sent + latency;
        let s = state((sent * 1000.0) as u32, pos, vel, yaw, PlayerFlags::EMPTY);
        p.push(2, s, Duration::from_secs_f64(at));
        t = at;
        // A view just after arrival, shown at the instant the current offset implies.
        if t > 25.0 {
            let v = p.view(2, Duration::from_secs_f64(t)).unwrap();
            let (want, _, _) = circle(t - 0.120 - 0.140);
            worst_after = worst_after
                .max(((v.pos[0] - want[0]).powi(2) + (v.pos[1] - want[1]).powi(2)).sqrt());
        }
        i += 1;
    }
    assert!(worst_after < 0.1, "{worst_after}");
}

#[test]
fn late_and_duplicate_samples_are_placed_by_sender_time() {
    let line = |ms_t: u32| {
        let t = ms_t as f32 / 1000.0;
        state(
            ms_t,
            [t * 10.0, 0.0, 0.0],
            [10.0, 0.0, 0.0],
            0.0,
            PlayerFlags::EMPTY,
        )
    };
    // Every sample takes 20 ms; some take 70 ms longer and so arrive after later ones.
    let times: Vec<u32> = (0..14).map(|i| i * 50).collect();
    let is_late = |t: u32| t % 150 == 50;
    let mut in_order: Vec<(u64, u32)> = times.iter().map(|&t| (u64::from(t) + 20, t)).collect();
    let mut shuffled: Vec<(u64, u32)> = times
        .iter()
        .map(|&t| (u64::from(t) + 20 + if is_late(t) { 70 } else { 0 }, t))
        .collect();
    in_order.sort_unstable();
    shuffled.sort_unstable();
    assert_ne!(
        in_order.iter().map(|x| x.1).collect::<Vec<_>>(),
        shuffled.iter().map(|x| x.1).collect::<Vec<_>>(),
        "the arrival order must differ"
    );
    let (mut a, mut b) = (playback(), playback());
    for &(at, t) in &in_order {
        assert!(a.push(2, line(t), ms(at)));
    }
    for &(at, t) in &shuffled {
        assert!(b.push(2, line(t), ms(at)));
    }
    // A duplicate of any of them is dropped.
    assert!(!b.push(2, line(100), ms(900)));
    assert!(!b.push(2, line(0), ms(900)));
    for step in 0..30u64 {
        let now = ms(300 + step * 11);
        let (va, vb) = (a.view(2, now).unwrap(), b.view(2, now).unwrap());
        assert!(
            (va.pos[0] - vb.pos[0]).abs() < 0.02,
            "at {now:?}: {} vs {}",
            va.pos[0],
            vb.pos[0]
        );
        // Straight on the line: position follows the shown instant.
        let want = (now.as_millis() as f32 - 120.0 - 20.0) / 100.0;
        assert!((va.pos[0] - want).abs() < 0.03, "{} vs {want}", va.pos[0]);
    }

    // A sample older than everything a full buffer holds is dropped, not stored.
    let mut full = playback();
    for i in 0..60u32 {
        full.push(2, line(1000 + i * 50), ms(1020 + u64::from(i) * 50));
    }
    // It holds the newest 32, from 2400 ms on.
    assert!(
        !full.push(2, line(2375), ms(5000)),
        "older than all of them"
    );
    assert!(full.push(2, line(3025), ms(5000)), "between two of them");
    assert!(!full.push(2, line(3025), ms(5000)), "and now a duplicate");
}

#[test]
fn extrapolation_stops_after_250_ms() {
    let mut p = playback();
    for i in 0..=10u32 {
        let t = i as f32 * 0.05;
        p.push(
            2,
            state(
                i * 50,
                [t * 10.0, 0.0, 0.0],
                [10.0, 0.0, 0.0],
                0.0,
                PlayerFlags::EMPTY,
            ),
            ms(u64::from(i) * 50),
        );
    }
    // The newest sample is at 500 ms (x = 5) and, with no network delay, its local time is
    // 500 ms; a view at `now` shows the instant `now - 120 ms`.
    let shown = |p: &mut Playback, after_newest_ms: u64| {
        p.view(2, ms(500 + 120 + after_newest_ms)).unwrap()
    };
    let v = shown(&mut p, 0);
    assert!((v.pos[0] - 5.0).abs() < 0.02);
    let v = shown(&mut p, 100);
    assert!((v.pos[0] - 6.0).abs() < 0.02, "{}", v.pos[0]);
    assert!((v.vel[0] - 10.0).abs() < 0.02);
    let v = shown(&mut p, 250);
    assert!((v.pos[0] - 7.5).abs() < 0.02, "{}", v.pos[0]);
    let v = shown(&mut p, 400);
    assert!(
        (v.pos[0] - 7.5).abs() < 0.02,
        "held at the limit: {}",
        v.pos[0]
    );
    assert_eq!(v.vel, [0.0; 3]);
    assert_eq!(v.f32_field(abi::F_SPEED), 0.0);
    let v = p.view(2, ms(60_000)).unwrap();
    assert!((v.pos[0] - 7.5).abs() < 0.02);
    assert!(v.age_ms > 59_000);
}

fn frames_with_snap(p: &mut Playback, from_ms: u64, to_ms: u64) -> Vec<u64> {
    let mut snaps = Vec::new();
    let mut t = from_ms;
    while t <= to_ms {
        if p.view(2, ms(t)).unwrap().snap {
            snaps.push(t);
        }
        t += 16;
    }
    snaps
}

#[test]
fn a_teleport_is_applied_at_once_and_snaps_exactly_one_frame() {
    let mut p = playback();
    for i in 0..30u32 {
        let t = i as f32 * 0.05;
        let (pos, flags) = if i < 15 {
            ([t * 2.0, 0.0, 0.0], PlayerFlags::EMPTY)
        } else if i == 15 {
            ([500.0, 0.0, 0.0], PlayerFlags::TELEPORTED)
        } else {
            ([500.0 + (t - 0.75) * 2.0, 0.0, 0.0], PlayerFlags::EMPTY)
        };
        p.push(
            2,
            state(i * 50, pos, [2.0, 0.0, 0.0], 0.0, flags),
            ms(u64::from(i) * 50),
        );
    }
    // The first frame shows the player appearing; after that only the jump snaps.
    let first = p.view(2, ms(120)).unwrap();
    assert!(first.snap);
    let mut previous = first.pos[0];
    let mut jumps = Vec::new();
    let mut snaps = Vec::new();
    let mut t = 136;
    while t < 1600 {
        let v = p.view(2, ms(t)).unwrap();
        if v.snap {
            snaps.push(t);
        }
        if (v.pos[0] - previous).abs() > 5.0 {
            jumps.push(t);
        }
        // Never a position between the two places.
        assert!(v.pos[0] < 2.0 || v.pos[0] > 499.0, "{} at {t}", v.pos[0]);
        previous = v.pos[0];
        t += 16;
    }
    assert_eq!(jumps.len(), 1);
    assert_eq!(
        snaps, jumps,
        "the flag is set on the frame of the jump and no other"
    );
    assert_eq!(p.view(2, ms(1600)).unwrap().u32_field(abi::F_SNAP), 0);
}

#[test]
fn a_fast_car_after_a_short_gap_is_not_a_jump() {
    // 60 m/s, one sample every 50 ms, with two samples lost: 9 m over 150 ms.
    let mut p = playback();
    for i in 0..40u32 {
        if i == 20 || i == 21 {
            continue;
        }
        p.push(
            2,
            state(
                i * 50,
                [i as f32 * 3.0, 0.0, 0.0],
                [60.0, 0.0, 0.0],
                0.0,
                PlayerFlags::EMPTY,
            ),
            ms(u64::from(i) * 50),
        );
    }
    let _ = p.view(2, ms(120));
    let got = frames_with_snap(&mut p, 136, 1500);
    assert!(got.is_empty(), "{got:?}");
}

#[test]
fn a_jump_of_more_than_eight_metres_snaps_and_less_does_not() {
    for (jump, snaps) in [(7.5f32, false), (8.5, true)] {
        let mut p = playback();
        for i in 0..20u32 {
            let x = if i < 10 { 0.0 } else { jump };
            p.push(
                2,
                state(i * 50, [x, 0.0, 0.0], [0.0; 3], 0.0, PlayerFlags::EMPTY),
                ms(u64::from(i) * 50),
            );
        }
        let _ = p.view(2, ms(120));
        let got = frames_with_snap(&mut p, 136, 1000);
        assert_eq!(!got.is_empty(), snaps, "jump {jump}: {got:?}");
        assert!(got.len() <= 1);
        if !snaps {
            // A short step is smoothed over the 50 ms between the samples.
            let mid = p.view(2, ms(475 + 120)).unwrap();
            assert!(
                mid.pos[0] > 0.1 && mid.pos[0] < jump - 0.1,
                "{}",
                mid.pos[0]
            );
        }
    }
}

#[test]
fn a_teleport_that_arrives_after_its_time_still_snaps() {
    let mut p = playback();
    for i in 0..10u32 {
        p.push(
            2,
            state(i * 50, [0.0; 3], [0.0; 3], 0.0, PlayerFlags::EMPTY),
            ms(u64::from(i) * 50),
        );
    }
    for t in (136..1000u64).step_by(16) {
        let _ = p.view(2, ms(t));
    }
    // Sample 10 (t = 500 ms) arrives a second late.
    p.push(
        2,
        state(
            500,
            [100.0, 0.0, 0.0],
            [0.0; 3],
            0.0,
            PlayerFlags::TELEPORTED,
        ),
        ms(1500),
    );
    p.push(
        2,
        state(550, [100.0, 0.0, 0.0], [0.0; 3], 0.0, PlayerFlags::EMPTY),
        ms(1550),
    );
    let v = p.view(2, ms(1600)).unwrap();
    assert!(v.snap);
    assert!((v.pos[0] - 100.0).abs() < 0.01);
    assert!(!p.view(2, ms(1616)).unwrap().snap);
}

#[test]
fn yaw_interpolates_across_the_180_degree_seam() {
    let mut p = playback();
    let yaws = [170.0f32, -170.0, 170.0, -170.0];
    for (i, y) in yaws.iter().enumerate() {
        p.push(
            2,
            state(i as u32 * 100, [0.0; 3], [0.0; 3], *y, PlayerFlags::EMPTY),
            ms(i as u64 * 100),
        );
    }
    let mut t = 120;
    while t <= 120 + 300 {
        let v = p.view(2, ms(t)).unwrap();
        assert!(v.yaw.abs() > 169.0, "yaw {} at {t}", v.yaw);
        assert!((-180.0..=180.0).contains(&v.yaw));
        t += 7;
    }
    let mid = p.view(2, ms(120 + 50)).unwrap();
    assert!((mid.yaw.abs() - 180.0).abs() < 0.2, "{}", mid.yaw);
    // And the same turning the other way round.
    let mut q = playback();
    for (i, y) in [-175.0f32, 175.0].iter().enumerate() {
        q.push(
            2,
            state(i as u32 * 100, [0.0; 3], [0.0; 3], *y, PlayerFlags::EMPTY),
            ms(i as u64 * 100),
        );
    }
    let v = q.view(2, ms(120 + 25)).unwrap();
    assert!(v.yaw.abs() > 175.0, "{}", v.yaw);
}

fn vehicle(t_ms: u32, pos: [f32; 3], rot: [f32; 4], vel: [f32; 3]) -> VehicleState {
    VehicleState {
        owner: 2,
        t_ms,
        record: 0xCA4,
        pos,
        rot: quant::quat_to_wire(rot),
        vel: vel.map(|v| quant::velocity_to_wire(v * 100.0)),
        ang_vel: [0, 0, 157],
        flags: 3,
        health: 128,
    }
}

fn spin(deg: f32) -> [f32; 4] {
    let h = deg.to_radians() / 2.0;
    [0.0, 0.0, h.sin(), h.cos()]
}

fn angle_of(q: [f32; 4]) -> f32 {
    (2.0 * q[2].atan2(q[3])).to_degrees()
}

#[test]
fn vehicle_rotation_is_interpolated_along_the_short_arc() {
    let driving = PlayerFlags::DRIVING | PlayerFlags::IN_VEHICLE;
    let mut p = playback();
    // 90 degrees a second about z, sampled every 50 ms, through the 180 degree seam where
    // the quaternion changes sign.
    for i in 0..30u32 {
        let t = i as f32 * 0.05;
        let deg = 120.0 + 90.0 * t;
        // Every other sample carries the negated quaternion: the same rotation, the other
        // hemisphere, which a naive blend would pass through zero.
        let q = spin(deg).map(|c| if i % 2 == 1 { -c } else { c });
        let pos = [t * 12.0, 0.0, 0.0];
        p.push(
            2,
            state(i * 50, pos, [12.0, 0.0, 0.0], 0.0, driving),
            ms(u64::from(i) * 50),
        );
        p.push_vehicle(
            2,
            vehicle(i * 50, pos, q, [12.0, 0.0, 0.0]),
            ms(u64::from(i) * 50),
        );
    }
    let mut last: Option<[f32; 4]> = None;
    for shown in (100..1300u64).step_by(7) {
        let v = p.view(2, ms(shown + 120)).unwrap();
        let car = v.vehicle.expect("vehicle valid");
        let norm: f32 = car.rot.iter().map(|c| c * c).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-3, "not unit: {norm}");
        let want = 120.0 + 90.0 * (shown as f32 / 1000.0);
        let mut diff = (angle_of(car.rot) - want).rem_euclid(360.0);
        if diff > 180.0 {
            diff -= 360.0;
        }
        assert!(
            diff.abs() < 0.6,
            "at {shown}: {} vs {want}",
            angle_of(car.rot)
        );
        assert!((car.pos[0] - shown as f32 / 1000.0 * 12.0).abs() < 0.05);
        assert_eq!(car.record, 0xCA4);
        assert_eq!(car.flags, 3);
        assert!((car.health as i32 - 50).abs() <= 1);
        assert!((car.ang_vel[2] - 1.57).abs() < 0.01);
        if let Some(prev) = last {
            let dot: f32 = car.rot.iter().zip(prev.iter()).map(|(a, b)| a * b).sum();
            assert!(dot.abs() > 0.9999, "rotation jumped between frames: {dot}");
        }
        last = Some(car.rot);
        assert_eq!(v.f32_field(abi::F_VEH_ROT_R), car.rot[3]);
    }
}

#[test]
fn vehicle_state_is_valid_only_while_fresh_and_driving() {
    let driving = PlayerFlags::DRIVING | PlayerFlags::IN_VEHICLE;
    let mut p = playback();
    for i in 0..10u32 {
        p.push(
            2,
            state(i * 50, [0.0; 3], [0.0; 3], 0.0, driving),
            ms(u64::from(i) * 50),
        );
        p.push_vehicle(
            2,
            vehicle(i * 50, [0.0; 3], spin(0.0), [0.0; 3]),
            ms(u64::from(i) * 50),
        );
    }
    assert!(p.view(2, ms(600)).unwrap().vehicle.is_some());
    assert!(p.view(2, ms(1400)).unwrap().vehicle.is_some());
    assert!(
        p.view(2, ms(1500)).unwrap().vehicle.is_none(),
        "stale after a second"
    );
    // A fresh sample brings it back; clearing removes it.
    p.push_vehicle(2, vehicle(2000, [0.0; 3], spin(0.0), [0.0; 3]), ms(2000));
    assert!(p.view(2, ms(2050)).unwrap().vehicle.is_some());
    p.clear_vehicle(2);
    assert!(p.view(2, ms(2100)).unwrap().vehicle.is_none());
    // A passenger's state without the driving flag shows no vehicle either.
    let mut q = playback();
    for i in 0..10u32 {
        q.push(
            2,
            state(i * 50, [0.0; 3], [0.0; 3], 0.0, PlayerFlags::IN_VEHICLE),
            ms(u64::from(i) * 50),
        );
        q.push_vehicle(
            2,
            vehicle(i * 50, [0.0; 3], spin(0.0), [0.0; 3]),
            ms(u64::from(i) * 50),
        );
    }
    let v = q.view(2, ms(600)).unwrap();
    assert!(v.vehicle.is_none());
    assert_eq!(v.u32_field(abi::F_VEH_VALID), 0);
    assert_eq!(v.f32_field(abi::F_VEH_POS_X), 0.0);
}

#[test]
fn roster_facts_are_part_of_the_view() {
    let mut p = playback();
    let v = p.view(2, ms(0)).unwrap();
    assert!(!v.has_state);
    assert_eq!(v.u32_field(abi::F_HAS_STATE), 0);
    assert_eq!(v.str_field(abi::F_NAME), "V");
    assert_eq!(v.u32_field(abi::F_PLATFORM), 3);
    assert_eq!(v.u32_field(abi::F_BODY), 2);
    assert_eq!(v.u64_field(abi::F_RECORD), 5);
    assert_eq!(v.u32_field(abi::F_SEAT), 255);
    p.update(2, |i| {
        i.weapon = 0xFEED;
        i.health_state = HealthState::Downed;
        i.ping_ms = 42;
    });
    p.push(
        2,
        PlayerState {
            health: 128,
            seat: 2,
            flags: PlayerFlags::CROUCHING | PlayerFlags::TELEPORTED | PlayerFlags::AIMING,
            ..state(
                0,
                [1.0, 2.0, 3.0],
                [3.0, 4.0, 0.0],
                45.0,
                PlayerFlags::EMPTY,
            )
        },
        ms(0),
    );
    let v = p.view(2, ms(10)).unwrap();
    assert!(v.has_state);
    assert_eq!(v.u64_field(abi::F_WEAPON), 0xFEED);
    assert_eq!(v.u32_field(abi::F_HEALTH_STATE), 1);
    assert_eq!(v.u32_field(abi::F_PING_MS), 42);
    assert_eq!(v.u32_field(abi::F_HEALTH), 50);
    assert_eq!(v.u32_field(abi::F_SEAT), 2);
    assert_eq!(v.u32_field(abi::F_MOVE), 2);
    assert_eq!(v.u32_field(abi::F_AGE_MS), 10);
    // The teleport flag is reported through the snap field, never in the flags.
    assert_eq!(
        v.u32_field(abi::F_FLAGS),
        u32::from((PlayerFlags::CROUCHING | PlayerFlags::AIMING).bits())
    );
    assert_eq!(v.u32_field(abi::F_SNAP), 1);
    assert!((v.f32_field(abi::F_POS_Z) - 3.0).abs() < 1e-6);
    assert!((v.f32_field(abi::F_YAW) - 45.0).abs() < 0.01);
    assert!(
        (v.f32_field(abi::F_SPEED)).abs() < 1e-6,
        "held before the first sample: {}",
        v.f32_field(abi::F_SPEED)
    );
    let v = p.view(2, ms(120 + 100)).unwrap();
    assert!((v.f32_field(abi::F_SPEED) - 5.0).abs() < 0.02);
    assert_eq!(v.f32_field(9999), 0.0);
    assert_eq!(v.u32_field(9999), 0);
    assert_eq!(v.str_field(9999), "");
    p.remove(2);
    assert!(p.view(2, ms(0)).is_none());
    assert!(!p.push(
        2,
        state(0, [0.0; 3], [0.0; 3], 0.0, PlayerFlags::EMPTY),
        ms(0)
    ));
}

#[test]
fn a_restarted_sender_clock_starts_a_fresh_track() {
    let mut p = playback();
    for i in 0..40u32 {
        p.push(
            2,
            state(
                5_000_000 + i * 50,
                [1.0, 0.0, 0.0],
                [0.0; 3],
                0.0,
                PlayerFlags::EMPTY,
            ),
            ms(u64::from(i) * 50),
        );
    }
    // The sender's clock restarts near zero and the player is elsewhere.
    for i in 0..40u32 {
        p.push(
            2,
            state(
                100 + i * 50,
                [9.0, 9.0, 0.0],
                [0.0; 3],
                0.0,
                PlayerFlags::EMPTY,
            ),
            ms(2000 + u64::from(i) * 50),
        );
    }
    let v = p.view(2, ms(4200)).unwrap();
    assert!(
        (v.pos[0] - 9.0).abs() < 0.01 && (v.pos[1] - 9.0).abs() < 0.01,
        "{:?}",
        v.pos
    );
}

#[test]
fn buffers_and_windows_stay_bounded_under_a_flood() {
    let mut p = playback();
    let mut rng = Rng(5);
    for i in 0..50_000u32 {
        let t_ms = rng.next_u64() as u32;
        p.push(
            2,
            state(t_ms, [0.0; 3], [0.0; 3], 0.0, PlayerFlags::EMPTY),
            ms(u64::from(i)),
        );
        p.push_vehicle(
            2,
            vehicle(t_ms, [0.0; 3], spin(0.0), [0.0; 3]),
            ms(u64::from(i)),
        );
        if i % 1000 == 0 {
            let _ = p.view(2, ms(u64::from(i)));
        }
    }
    assert_eq!(p.len(), 1);
}

#[test]
fn views_in_the_past_or_before_the_first_sample_hold_the_first_sample() {
    let mut p = playback();
    p.push(
        2,
        state(1000, [3.0, 0.0, 0.0], [0.0; 3], 0.0, PlayerFlags::EMPTY),
        ms(1000),
    );
    p.push(
        2,
        state(1050, [4.0, 0.0, 0.0], [0.0; 3], 0.0, PlayerFlags::EMPTY),
        ms(1050),
    );
    let v = p.view(2, ms(500)).unwrap();
    assert!((v.pos[0] - 3.0).abs() < 1e-6);
    let v = p.view(2, ms(1000 + 120 + 25)).unwrap();
    assert!((v.pos[0] - 3.5).abs() < 0.01);
    assert_eq!(Duration::from_millis(120), p.delay());
    p.set_delay(ms(300));
    let v = p.view(2, ms(1000 + 300 + 25)).unwrap();
    assert!((v.pos[0] - 3.5).abs() < 0.01);
}
