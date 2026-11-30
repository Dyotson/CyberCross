//! Decides when the local player's state goes out and in what form.

use std::time::Duration;

use cc_net::Time;
use cc_wire::{quant, Message, MoveState, PlayerFlags, PlayerState, VehicleState, MAX_POSITION};

use crate::error::Error;
use crate::local::LocalState;

const MOVING_INTERVAL: Duration = Duration::from_millis(50);
const STILL_INTERVAL: Duration = Duration::from_millis(200);
/// How long nothing may change before the player counts as still. Without it a single
/// repeated sample would drop the rate in the middle of a stop-and-go movement.
const STILL_AFTER: Duration = Duration::from_millis(250);
const POSITION_EPSILON: f32 = 0.01;
const ANGLE_EPSILON: f32 = 0.05;

#[derive(Debug, Clone, Copy)]
struct Reference {
    pos: [f32; 3],
    yaw: f32,
    pitch: f32,
    flags: u32,
}

impl Reference {
    fn of(s: &LocalState) -> Self {
        Self {
            pos: s.pos,
            yaw: s.yaw,
            pitch: s.pitch,
            flags: s.flags,
        }
    }

    fn differs(&self, s: &LocalState) -> bool {
        let moved = self
            .pos
            .iter()
            .zip(&s.pos)
            .any(|(a, b)| (a - b).abs() > POSITION_EPSILON);
        let mut dyaw = (self.yaw - s.yaw).abs() % 360.0;
        if dyaw > 180.0 {
            dyaw = 360.0 - dyaw;
        }
        moved
            || dyaw > ANGLE_EPSILON
            || (self.pitch - s.pitch).abs() > ANGLE_EPSILON
            || self.flags != s.flags
    }
}

/// One stream's schedule: sends happen on a fixed grid so a frame rate that does not divide
/// the interval does not lower the average rate.
#[derive(Debug, Clone, Copy, Default)]
struct Schedule {
    next: Time,
    last: Option<Time>,
}

impl Schedule {
    fn due_at(&self, interval: Duration) -> Time {
        match self.last {
            None => Time::ZERO,
            Some(last) => self.next.min(last.saturating_add(interval)),
        }
    }

    fn sent(&mut self, now: Time, interval: Duration) {
        let grid = self.next.saturating_add(interval);
        self.next = if now >= grid {
            now.saturating_add(interval)
        } else {
            grid
        };
        self.last = Some(now);
    }
}

fn in_range(p: &[f32; 3]) -> bool {
    p.iter().all(|c| c.is_finite() && c.abs() <= MAX_POSITION)
}

#[derive(Debug)]
pub(crate) struct LocalSender {
    clock_origin: u32,
    state: Option<LocalState>,
    sample_clock: u32,
    dirty: bool,
    vehicle_dirty: bool,
    reference: Option<Reference>,
    last_change: Time,
    teleport: bool,
    player: Schedule,
    vehicle: Schedule,
}

impl LocalSender {
    pub(crate) fn new(clock_origin: u32) -> Self {
        Self {
            clock_origin,
            state: None,
            sample_clock: 0,
            dirty: false,
            vehicle_dirty: false,
            reference: None,
            last_change: Time::ZERO,
            teleport: false,
            player: Schedule::default(),
            vehicle: Schedule::default(),
        }
    }

    /// The sender clock in milliseconds, wrapping.
    pub(crate) fn clock_ms(&self, now: Time) -> u32 {
        (now.as_millis() as u32).wrapping_add(self.clock_origin)
    }

    /// Stores the newest sample. A sample with a position that is not finite or lies outside
    /// the protocol's range is refused and changes nothing.
    pub(crate) fn set(&mut self, now: Time, state: LocalState) -> Result<(), Error> {
        if !in_range(&state.pos) || !in_range(&state.vehicle.pos) {
            return Err(Error::BadArgument);
        }
        let teleported = u32::from(PlayerFlags::TELEPORTED.bits()) & state.flags != 0;
        let changed = teleported || self.reference.as_ref().is_none_or(|r| r.differs(&state));
        if changed {
            self.reference = Some(Reference::of(&state));
            self.last_change = now;
        }
        self.teleport |= teleported;
        self.sample_clock = self.clock_ms(now);
        self.dirty = true;
        self.vehicle_dirty = true;
        self.state = Some(state);
        Ok(())
    }

    fn moving(&self, now: Time) -> bool {
        now.saturating_sub(self.last_change) < STILL_AFTER
    }

    fn driving(&self) -> bool {
        self.state
            .is_some_and(|s| s.flags & u32::from(PlayerFlags::DRIVING.bits()) != 0)
    }

    /// When the next state is due, or `None` when nothing is waiting to go out.
    pub(crate) fn next_due(&self, now: Time) -> Option<Time> {
        self.state?;
        let moving = self.moving(now);
        let interval = if moving {
            MOVING_INTERVAL
        } else {
            STILL_INTERVAL
        };
        let mut best = None;
        if self.dirty || !moving {
            best = Some(self.player.due_at(interval));
        }
        if self.driving() && self.vehicle_dirty {
            let t = self.vehicle.due_at(MOVING_INTERVAL);
            best = Some(best.map_or(t, |b: Time| b.min(t)));
        }
        best
    }

    /// The messages that are due at `now` for the player with id `id`.
    pub(crate) fn due(&mut self, now: Time, id: u8) -> Vec<Message> {
        let mut out = Vec::new();
        let Some(state) = self.state else {
            return out;
        };
        let moving = self.moving(now);
        let interval = if moving {
            MOVING_INTERVAL
        } else {
            STILL_INTERVAL
        };
        if (self.dirty || !moving) && now >= self.player.due_at(interval) {
            let t_ms = if self.dirty {
                self.sample_clock
            } else {
                self.clock_ms(now)
            };
            out.push(Message::PlayerState(self.player_state(&state, id, t_ms)));
            self.teleport = false;
            self.dirty = false;
            self.player.sent(now, interval);
        }
        if self.driving() && self.vehicle_dirty && now >= self.vehicle.due_at(MOVING_INTERVAL) {
            out.push(Message::VehicleState(self.vehicle_state(
                &state,
                id,
                self.sample_clock,
            )));
            self.vehicle_dirty = false;
            self.vehicle.sent(now, MOVING_INTERVAL);
        }
        out
    }

    fn player_state(&self, s: &LocalState, id: u8, t_ms: u32) -> PlayerState {
        let mut flags = PlayerFlags::from_bits_truncate((s.flags & 0xFFFF) as u16);
        flags.set(PlayerFlags::TELEPORTED, self.teleport);
        PlayerState {
            id,
            t_ms,
            flags,
            pos: s.pos,
            vel: s.vel.map(|v| quant::velocity_to_wire(v * 100.0)),
            yaw: quant::angle_to_wire(s.yaw),
            pitch: quant::angle_to_wire(s.pitch),
            health: quant::health_to_wire(s.health as f32),
            move_state: u8::try_from(s.move_state)
                .ok()
                .and_then(MoveState::from_wire)
                .unwrap_or(MoveState::Idle),
            seat: u8::try_from(s.seat).unwrap_or(0xFF),
        }
    }

    fn vehicle_state(&self, s: &LocalState, id: u8, t_ms: u32) -> VehicleState {
        let v = &s.vehicle;
        VehicleState {
            owner: id,
            t_ms,
            record: v.record,
            pos: v.pos,
            rot: quant::quat_to_wire(v.rot),
            vel: v.vel.map(|c| quant::velocity_to_wire(c * 100.0)),
            ang_vel: v.ang_vel.map(|c| quant::velocity_to_wire(c * 100.0)),
            flags: (v.flags & 0xFF) as u8,
            health: quant::health_to_wire(v.health as f32),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(n: u64) -> Time {
        Duration::from_millis(n)
    }

    fn count_over(
        sender: &mut LocalSender,
        from: u64,
        to: u64,
        step: u64,
        mut sample: impl FnMut(u64) -> LocalState,
    ) -> (usize, usize) {
        let (mut players, mut vehicles) = (0, 0);
        let mut t = from;
        while t < to {
            sender.set(ms(t), sample(t)).unwrap();
            for m in sender.due(ms(t), 2) {
                match m {
                    Message::PlayerState(_) => players += 1,
                    Message::VehicleState(_) => vehicles += 1,
                    _ => {}
                }
            }
            t += step;
        }
        (players, vehicles)
    }

    fn walking(t: u64) -> LocalState {
        LocalState {
            pos: [t as f32 / 1000.0 * 3.0, 0.0, 0.0],
            vel: [3.0, 0.0, 0.0],
            ..LocalState::default()
        }
    }

    #[test]
    fn moving_player_sends_twenty_per_second() {
        let mut s = LocalSender::new(0);
        let (players, vehicles) = count_over(&mut s, 0, 10_000, 5, walking);
        assert_eq!(vehicles, 0);
        assert!((199..=201).contains(&players), "{players}");
    }

    #[test]
    fn frame_rate_that_does_not_divide_the_interval_keeps_the_rate() {
        let mut s = LocalSender::new(0);
        let (players, _) = count_over(&mut s, 0, 10_000, 16, walking);
        assert!((150..=201).contains(&players), "{players}");
        let mut s = LocalSender::new(0);
        let (players, _) = count_over(&mut s, 0, 10_000, 7, walking);
        assert!((190..=201).contains(&players), "{players}");
    }

    #[test]
    fn still_player_sends_five_per_second() {
        let mut s = LocalSender::new(0);
        count_over(&mut s, 0, 1000, 5, |_| LocalState::default());
        let (players, _) = count_over(&mut s, 1000, 11_000, 5, |_| LocalState::default());
        assert!((49..=51).contains(&players), "{players}");
    }

    #[test]
    fn rate_follows_the_movement() {
        let mut s = LocalSender::new(0);
        count_over(&mut s, 0, 1000, 10, |_| LocalState::default());
        let (still, _) = count_over(&mut s, 1000, 4000, 10, |_| LocalState::default());
        let (moving, _) = count_over(&mut s, 4000, 5000, 10, walking);
        let still_pos = walking(4999).pos;
        let resting = |_| LocalState {
            pos: still_pos,
            ..LocalState::default()
        };
        count_over(&mut s, 5000, 6000, 10, resting);
        let (still_again, _) = count_over(&mut s, 6000, 9000, 10, resting);
        assert!((14..=16).contains(&still), "{still}");
        assert!((19..=21).contains(&moving), "{moving}");
        assert!((14..=16).contains(&still_again), "{still_again}");
    }

    #[test]
    fn small_drift_counts_as_still() {
        let mut s = LocalSender::new(0);
        let jitter = |t: u64| LocalState {
            pos: [(t % 7) as f32 * 0.001, 0.0, 0.0],
            ..LocalState::default()
        };
        count_over(&mut s, 0, 1000, 10, jitter);
        let (players, _) = count_over(&mut s, 1000, 6000, 10, jitter);
        assert!((24..=26).contains(&players), "{players}");
    }

    #[test]
    fn vehicle_state_goes_out_only_while_driving() {
        let mut s = LocalSender::new(0);
        let driving = |t: u64| LocalState {
            flags: u32::from(PlayerFlags::DRIVING.bits() | PlayerFlags::IN_VEHICLE.bits()),
            ..walking(t)
        };
        let (_, vehicles) = count_over(&mut s, 0, 2000, 5, driving);
        assert!((39..=41).contains(&vehicles), "{vehicles}");
        let (_, vehicles) = count_over(&mut s, 2000, 4000, 5, walking);
        assert_eq!(vehicles, 0);
    }

    #[test]
    fn teleport_flag_is_latched_until_a_state_goes_out() {
        let mut s = LocalSender::new(0);
        s.set(ms(0), walking(0)).unwrap();
        assert_eq!(s.due(ms(0), 2).len(), 1);
        // The flag is set in one frame; the next frame, before the next send is due, clears it.
        let tele = LocalState {
            flags: u32::from(PlayerFlags::TELEPORTED.bits()),
            ..walking(10)
        };
        s.set(ms(10), tele).unwrap();
        assert!(s.due(ms(10), 2).is_empty());
        s.set(ms(20), walking(20)).unwrap();
        assert!(s.due(ms(20), 2).is_empty());
        s.set(ms(50), walking(50)).unwrap();
        let sent = s.due(ms(50), 2);
        let Some(Message::PlayerState(st)) = sent.first() else {
            panic!("no state")
        };
        assert!(st.flags.contains(PlayerFlags::TELEPORTED));
        s.set(ms(100), walking(100)).unwrap();
        let sent = s.due(ms(100), 2);
        let Some(Message::PlayerState(st)) = sent.first() else {
            panic!("no state")
        };
        assert!(!st.flags.contains(PlayerFlags::TELEPORTED));
    }

    #[test]
    fn invalid_samples_are_refused() {
        let mut s = LocalSender::new(0);
        let mut bad = LocalState::default();
        bad.pos[1] = f32::NAN;
        assert_eq!(s.set(ms(0), bad), Err(Error::BadArgument));
        bad.pos = [0.0, 0.0, 200_000.0];
        assert_eq!(s.set(ms(0), bad), Err(Error::BadArgument));
        assert!(s.next_due(ms(0)).is_none());
    }

    #[test]
    fn clock_wraps_and_starts_at_the_origin() {
        let s = LocalSender::new(u32::MAX - 500);
        assert_eq!(s.clock_ms(ms(0)), u32::MAX - 500);
        assert_eq!(s.clock_ms(ms(1000)), 499);
    }

    #[test]
    fn quantisation_matches_the_wire_helpers() {
        let mut s = LocalSender::new(0);
        let st = LocalState {
            pos: [1.5, -2.25, 100.0],
            vel: [3.0, -3.0, 0.0],
            yaw: 90.0,
            pitch: -45.0,
            health: 50,
            move_state: 2,
            seat: 255,
            ..LocalState::default()
        };
        s.set(ms(7), st).unwrap();
        let sent = s.due(ms(7), 3);
        let Some(Message::PlayerState(p)) = sent.first() else {
            panic!("no state")
        };
        assert_eq!(p.id, 3);
        assert_eq!(p.t_ms, 7);
        assert_eq!(p.vel, [300, -300, 0]);
        assert_eq!(p.yaw, 16384);
        assert_eq!(p.pitch, -8192);
        assert_eq!(p.health, 128);
        assert_eq!(p.move_state, MoveState::Jog);
        assert_eq!(p.seat, 255);
    }
}
