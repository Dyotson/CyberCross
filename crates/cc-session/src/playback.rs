//! Section 8: playing back remote state.
//!
//! The session feeds samples in as they arrive; the layer that draws the players asks for
//! each player's state at the current instant. Nothing here reads a clock or does I/O, so
//! the interpolation is tested with synthetic arrival times.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cc_net::Time;
use cc_wire::{
    quant, BodyType, HealthState, Platform, PlayerFlags, PlayerState, VehicleState, MAX_PLAYERS,
};

use crate::view::{RemoteView, VehicleView};

/// Samples kept per player and per stream.
pub const BUFFER: usize = 32;
/// How far back the clock offset looks for the sample that arrived fastest.
pub const OFFSET_WINDOW: Duration = Duration::from_secs(10);
/// Playback delay unless a setting says otherwise.
pub const DEFAULT_DELAY: Duration = Duration::from_millis(120);
/// How long past the newest sample a position is extrapolated before it is held.
pub const MAX_EXTRAPOLATION: Duration = Duration::from_millis(250);
/// A jump longer than this between consecutive samples is applied at once, in metres.
pub const SNAP_DISTANCE: f32 = 8.0;
/// Fastest movement a gap between samples can explain, in metres a second. A longer gap
/// raises the distance that counts as a jump to this speed times the gap.
pub const SNAP_SPEED: f32 = 90.0;
/// A vehicle state older than this no longer counts as fresh.
pub const VEHICLE_FRESH: Duration = Duration::from_secs(1);
/// Longest delay a setting may ask for.
pub const MAX_DELAY: Duration = Duration::from_secs(2);

/// A sample this far older than the newest one means the sender's clock restarted, not that
/// the packet is late.
const CLOCK_RESET_MS: i64 = 2000;
const WINDOW_LIMIT: usize = 1024;

/// A playback shared between the session that feeds it and the layer that reads it.
pub type SharedPlayback = Arc<Mutex<Playback>>;

/// What the roster knows about a player besides their samples.
#[derive(Debug, Clone, PartialEq)]
pub struct PeerInfo {
    /// Display name.
    pub name: String,
    /// Platform the player runs on.
    pub platform: Platform,
    /// Body type the player asked for.
    pub body: BodyType,
    /// Requested character record, 0 for the default.
    pub record: u64,
    /// TweakDB id of the weapon in hand, 0 for none.
    pub weapon: u64,
    /// Alive, downed or dead.
    pub health_state: HealthState,
    /// Round-trip time in milliseconds, 0 when unknown.
    pub ping_ms: u32,
}

impl PeerInfo {
    /// Roster facts of a player who just arrived: nothing equipped, alive, ping unknown.
    pub fn new(name: &str, platform: Platform, body: BodyType, record: u64) -> Self {
        Self {
            name: name.to_owned(),
            platform,
            body,
            record,
            weapon: 0,
            health_state: HealthState::Alive,
            ping_ms: 0,
        }
    }
}

/// Maps the sender's wrapping millisecond clock to a continuous one and tracks the offset
/// between it and the local clock.
#[derive(Debug, Default)]
struct Clock {
    last: Option<u32>,
    unwrapped: i64,
    /// Sliding-window minimum of `arrival - sender time`, both in microseconds. Entries
    /// are increasing in the difference, so the front is the minimum.
    window: VecDeque<(i64, i64)>,
}

impl Clock {
    fn unwrap_ms(&mut self, t_ms: u32) -> i64 {
        self.unwrapped = match self.last {
            None => i64::from(t_ms),
            Some(prev) => {
                let delta = i64::from(t_ms.wrapping_sub(prev) as i32);
                self.unwrapped.saturating_add(delta)
            }
        };
        self.last = Some(t_ms);
        self.unwrapped
    }

    fn observe(&mut self, arrival_us: i64, sender_ms: i64) {
        let diff = arrival_us.saturating_sub(sender_ms.saturating_mul(1000));
        let horizon = arrival_us.saturating_sub(OFFSET_WINDOW.as_micros() as i64);
        while self.window.front().is_some_and(|&(at, _)| at < horizon) {
            self.window.pop_front();
        }
        while self.window.back().is_some_and(|&(_, d)| d >= diff) {
            self.window.pop_back();
        }
        if self.window.len() >= WINDOW_LIMIT {
            self.window.pop_back();
        }
        self.window.push_back((arrival_us, diff));
    }

    fn offset_us(&self) -> i64 {
        self.window.front().map_or(0, |&(_, d)| d)
    }
}

trait Timed {
    fn u(&self) -> i64;
    fn position(&self) -> [f32; 3];
    fn teleported(&self) -> bool;
    fn snap(&self) -> bool;
    fn set_snap(&mut self, snap: bool);
}

#[derive(Debug, Clone, Copy)]
struct PSample {
    u: i64,
    pos: [f32; 3],
    vel: [f32; 3],
    yaw: f32,
    pitch: f32,
    flags: PlayerFlags,
    health: u8,
    move_state: u32,
    seat: u8,
    snap: bool,
}

#[derive(Debug, Clone, Copy)]
struct VSample {
    u: i64,
    record: u64,
    pos: [f32; 3],
    rot: [f32; 4],
    vel: [f32; 3],
    ang_vel: [f32; 3],
    flags: u8,
    health: u8,
    snap: bool,
}

impl Timed for PSample {
    fn u(&self) -> i64 {
        self.u
    }
    fn position(&self) -> [f32; 3] {
        self.pos
    }
    fn teleported(&self) -> bool {
        self.flags.contains(PlayerFlags::TELEPORTED)
    }
    fn snap(&self) -> bool {
        self.snap
    }
    fn set_snap(&mut self, snap: bool) {
        self.snap = snap;
    }
}

impl Timed for VSample {
    fn u(&self) -> i64 {
        self.u
    }
    fn position(&self) -> [f32; 3] {
        self.pos
    }
    fn teleported(&self) -> bool {
        false
    }
    fn snap(&self) -> bool {
        self.snap
    }
    fn set_snap(&mut self, snap: bool) {
        self.snap = snap;
    }
}

fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// Recomputes whether the sample at `i` starts a jump from the one before it.
fn refresh_snap<S: Timed>(buf: &mut VecDeque<S>, i: usize) {
    let prev = i
        .checked_sub(1)
        .and_then(|p| buf.get(p))
        .map(|p| (p.position(), p.u()));
    if let Some(s) = buf.get_mut(i) {
        let jump = prev.is_some_and(|(p, pu)| {
            let gap = (s.u() - pu).max(0) as f32 / 1000.0;
            distance(p, s.position()) > SNAP_DISTANCE.max(SNAP_SPEED * gap)
        });
        let snap = prev.is_some() && (s.teleported() || jump);
        s.set_snap(snap);
    }
}

/// Puts a sample in sender-time order. Returns where it went, or `None` for a duplicate or
/// a sample older than everything a full buffer holds.
fn insert<S: Timed>(buf: &mut VecDeque<S>, s: S) -> Option<usize> {
    let idx = buf.partition_point(|x| x.u() < s.u());
    if buf.get(idx).is_some_and(|x| x.u() == s.u()) {
        return None;
    }
    if buf.len() >= BUFFER && idx == 0 {
        return None;
    }
    buf.insert(idx, s);
    let mut idx = idx;
    if buf.len() > BUFFER {
        buf.pop_front();
        idx = idx.saturating_sub(1);
    }
    refresh_snap(buf, idx);
    refresh_snap(buf, idx + 1);
    Some(idx)
}

enum Place<'a, S> {
    /// Before the first sample, or waiting for a jump: stay at this sample.
    Hold(&'a S),
    /// Between two samples, a fraction of the way from the first.
    Between(&'a S, &'a S, f32),
    /// Past the newest sample by this many microseconds.
    After(&'a S, i64),
}

fn place<S: Timed>(buf: &VecDeque<S>, target_us: i64, offset_us: i64) -> Option<Place<'_, S>> {
    let local = |s: &S| s.u().saturating_mul(1000).saturating_add(offset_us);
    let first = buf.front()?;
    let n = buf.partition_point(|s| local(s) <= target_us);
    let Some(a) = n.checked_sub(1).and_then(|i| buf.get(i)) else {
        return Some(Place::Hold(first));
    };
    Some(match buf.get(n) {
        Some(b) if b.snap() => Place::Hold(a),
        Some(b) => {
            let (la, lb) = (local(a), local(b));
            let span = (lb - la).max(1) as f64;
            let t = ((target_us - la) as f64 / span).clamp(0.0, 1.0);
            Place::Between(a, b, t as f32)
        }
        None => Place::After(a, target_us.saturating_sub(local(a))),
    })
}

/// Whether a jump became due since `reported` up to `target_us`.
fn snap_due<S: Timed>(buf: &VecDeque<S>, reported: i64, target_us: i64, offset_us: i64) -> bool {
    buf.iter().any(|s| {
        let l = s.u().saturating_mul(1000).saturating_add(offset_us);
        s.snap() && l > reported && l <= target_us
    })
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        lerp(a[0], b[0], t),
        lerp(a[1], b[1], t),
        lerp(a[2], b[2], t),
    ]
}

/// Interpolates degrees along the shorter arc and wraps the result into [-180, 180).
fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    let mut d = (b - a) % 360.0;
    if d > 180.0 {
        d -= 360.0;
    } else if d < -180.0 {
        d += 360.0;
    }
    wrap_degrees(a + d * t)
}

fn wrap_degrees(deg: f32) -> f32 {
    let mut d = deg % 360.0;
    if d >= 180.0 {
        d -= 360.0;
    } else if d < -180.0 {
        d += 360.0;
    }
    d
}

/// Normalised linear interpolation along the shorter way round.
fn nlerp(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let dot: f32 = a.iter().zip(&b).map(|(x, y)| x * y).sum();
    let sign = if dot < 0.0 { -1.0 } else { 1.0 };
    let mut q = [0.0f32; 4];
    for ((o, x), y) in q.iter_mut().zip(&a).zip(&b) {
        *o = lerp(*x, *y * sign, t);
    }
    let norm = q.iter().map(|c| c * c).sum::<f32>().sqrt();
    if norm <= f32::EPSILON || !norm.is_finite() {
        return a;
    }
    q.map(|c| c / norm)
}

fn extrapolate(pos: [f32; 3], vel: [f32; 3], us: i64) -> [f32; 3] {
    let limit = MAX_EXTRAPOLATION.as_micros() as i64;
    let s = us.clamp(0, limit) as f32 / 1_000_000.0;
    [
        pos[0] + vel[0] * s,
        pos[1] + vel[1] * s,
        pos[2] + vel[2] * s,
    ]
}

#[derive(Debug)]
struct Track {
    info: PeerInfo,
    clock: Clock,
    players: VecDeque<PSample>,
    vehicles: VecDeque<VSample>,
    newest_u: Option<i64>,
    last_arrival_us: Option<i64>,
    vehicle_arrival_us: Option<i64>,
    reported_player: i64,
    reported_vehicle: i64,
    late_snap: bool,
    viewed: bool,
}

impl Track {
    fn new(info: PeerInfo) -> Self {
        Self {
            info,
            clock: Clock::default(),
            players: VecDeque::new(),
            vehicles: VecDeque::new(),
            newest_u: None,
            last_arrival_us: None,
            vehicle_arrival_us: None,
            reported_player: i64::MIN,
            reported_vehicle: i64::MIN,
            late_snap: false,
            viewed: false,
        }
    }

    fn reset(&mut self) {
        self.clock.window.clear();
        self.players.clear();
        self.vehicles.clear();
        self.newest_u = None;
        self.reported_player = i64::MIN;
        self.reported_vehicle = i64::MIN;
        self.late_snap = false;
        self.viewed = false;
    }

    /// Places `t_ms` on the continuous sender clock, restarting the track when the clock
    /// has plainly been reset, and records the arrival for the offset.
    fn admit(&mut self, t_ms: u32, arrival_us: i64) -> i64 {
        let u = self.clock.unwrap_ms(t_ms);
        if self
            .newest_u
            .is_some_and(|n| u.saturating_add(CLOCK_RESET_MS) < n)
        {
            self.reset();
        }
        self.newest_u = Some(self.newest_u.map_or(u, |n| n.max(u)));
        self.clock.observe(arrival_us, u);
        u
    }

    fn note_late_snap(&mut self, buf_idx: Option<usize>, vehicle: bool) {
        let Some(idx) = buf_idx else { return };
        let offset = self.clock.offset_us();
        let (late, reported) = if vehicle {
            (
                late_snap_at(&self.vehicles, idx, offset),
                self.reported_vehicle,
            )
        } else {
            (
                late_snap_at(&self.players, idx, offset),
                self.reported_player,
            )
        };
        if late.is_some_and(|l| l <= reported) {
            self.late_snap = true;
        }
    }
}

fn late_snap_at<S: Timed>(buf: &VecDeque<S>, idx: usize, offset: i64) -> Option<i64> {
    [idx, idx + 1]
        .into_iter()
        .filter_map(|i| buf.get(i))
        .filter(|s| s.snap())
        .map(|s| s.u().saturating_mul(1000).saturating_add(offset))
        .min()
}

/// The remote players of a session, their sample buffers and roster facts.
///
/// Time is the caller's monotonic clock as a `Duration`; arrival times must not run
/// backwards. `view` moves the playback forward, so call it once per frame and player.
#[derive(Debug)]
pub struct Playback {
    delay: Duration,
    tracks: BTreeMap<u8, Track>,
}

impl Default for Playback {
    fn default() -> Self {
        Self::new(DEFAULT_DELAY)
    }
}

fn us(t: Time) -> i64 {
    t.as_micros().min(i64::MAX as u128) as i64
}

impl Playback {
    /// An empty playback that draws players `delay` behind the present.
    pub fn new(delay: Duration) -> Self {
        Self {
            delay: delay.min(MAX_DELAY),
            tracks: BTreeMap::new(),
        }
    }

    /// Wraps a playback for sharing between threads.
    pub fn shared(delay: Duration) -> SharedPlayback {
        Arc::new(Mutex::new(Self::new(delay)))
    }

    /// The playback delay.
    pub fn delay(&self) -> Duration {
        self.delay
    }

    /// Changes the playback delay (at most `MAX_DELAY`).
    pub fn set_delay(&mut self, delay: Duration) {
        self.delay = delay.min(MAX_DELAY);
    }

    /// Starts tracking a player, replacing any earlier player with that id. Ids outside
    /// `1..=MAX_PLAYERS` are ignored.
    pub fn add(&mut self, player: u8, info: PeerInfo) {
        if (1..=MAX_PLAYERS).contains(&player) {
            self.tracks.insert(player, Track::new(info));
        }
    }

    /// Forgets a player and every sample of theirs.
    pub fn remove(&mut self, player: u8) {
        self.tracks.remove(&player);
    }

    /// Forgets everyone.
    pub fn clear(&mut self) {
        self.tracks.clear();
    }

    /// Whether the player is tracked.
    pub fn contains(&self, player: u8) -> bool {
        self.tracks.contains_key(&player)
    }

    /// Number of tracked players.
    pub fn len(&self) -> usize {
        self.tracks.len()
    }

    /// True when nobody is tracked.
    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }

    /// Ids of the tracked players in ascending order.
    pub fn ids(&self) -> Vec<u8> {
        self.tracks.keys().copied().collect()
    }

    /// The roster facts of a player.
    pub fn info(&self, player: u8) -> Option<&PeerInfo> {
        self.tracks.get(&player).map(|t| &t.info)
    }

    /// Changes the roster facts of a player. Returns false for an unknown player.
    pub fn update(&mut self, player: u8, f: impl FnOnce(&mut PeerInfo)) -> bool {
        match self.tracks.get_mut(&player) {
            Some(t) => {
                f(&mut t.info);
                true
            }
            None => false,
        }
    }

    /// Adds a `PlayerState` that arrived at `arrival`. Returns false when the player is not
    /// tracked or the sample is a duplicate or too late to matter.
    pub fn push(&mut self, player: u8, sample: PlayerState, arrival: Time) -> bool {
        let Some(track) = self.tracks.get_mut(&player) else {
            return false;
        };
        let arrival_us = us(arrival);
        let u = track.admit(sample.t_ms, arrival_us);
        let s = PSample {
            u,
            pos: sample.pos,
            vel: sample.vel.map(|v| quant::velocity_from_wire(v) / 100.0),
            yaw: quant::angle_from_wire(sample.yaw),
            pitch: quant::angle_from_wire(sample.pitch),
            flags: sample.flags,
            health: sample.health,
            move_state: u32::from(sample.move_state.to_wire()),
            seat: sample.seat,
            snap: false,
        };
        let placed = insert(&mut track.players, s);
        track.note_late_snap(placed, false);
        track.last_arrival_us = Some(
            track
                .last_arrival_us
                .map_or(arrival_us, |l| l.max(arrival_us)),
        );
        placed.is_some()
    }

    /// Adds a `VehicleState` that arrived at `arrival`, with the same rules as `push`.
    pub fn push_vehicle(&mut self, player: u8, sample: VehicleState, arrival: Time) -> bool {
        let Some(track) = self.tracks.get_mut(&player) else {
            return false;
        };
        let arrival_us = us(arrival);
        let u = track.admit(sample.t_ms, arrival_us);
        let s = VSample {
            u,
            record: sample.record,
            pos: sample.pos,
            rot: quant::quat_from_wire(sample.rot),
            vel: sample.vel.map(|v| quant::velocity_from_wire(v) / 100.0),
            ang_vel: sample.ang_vel.map(|v| f32::from(v) / 100.0),
            flags: sample.flags,
            health: sample.health,
            snap: false,
        };
        let placed = insert(&mut track.vehicles, s);
        track.note_late_snap(placed, true);
        track.vehicle_arrival_us = Some(
            track
                .vehicle_arrival_us
                .map_or(arrival_us, |l| l.max(arrival_us)),
        );
        placed.is_some()
    }

    /// Drops a player's vehicle samples, for example when they got out.
    pub fn clear_vehicle(&mut self, player: u8) {
        if let Some(t) = self.tracks.get_mut(&player) {
            t.vehicles.clear();
            t.vehicle_arrival_us = None;
            t.reported_vehicle = i64::MIN;
        }
    }

    /// The player as they are drawn at `now`, or `None` for an unknown player.
    pub fn view(&mut self, player: u8, now: Time) -> Option<RemoteView> {
        let delay_us = self.delay.as_micros() as i64;
        let track = self.tracks.get_mut(&player)?;
        let now_us = us(now);
        let target = now_us.saturating_sub(delay_us);
        let offset = track.clock.offset_us();

        let mut view = RemoteView {
            id: player,
            name: track.info.name.clone(),
            platform: track.info.platform,
            body: track.info.body,
            record: track.info.record,
            weapon: track.info.weapon,
            health_state: track.info.health_state,
            ping_ms: track.info.ping_ms,
            has_state: false,
            age_ms: 0,
            snap: false,
            pos: [0.0; 3],
            vel: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            flags: 0,
            health: 0,
            move_state: 0,
            seat: 255,
            vehicle: None,
        };

        let mut snap = false;
        let mut driving = true;
        if let Some(p) = place(&track.players, target, offset) {
            view.has_state = true;
            let discrete = match p {
                Place::Hold(a) => {
                    view.pos = a.pos;
                    view.yaw = a.yaw;
                    view.pitch = a.pitch;
                    a
                }
                Place::Between(a, b, t) => {
                    view.pos = lerp3(a.pos, b.pos, t);
                    view.vel = lerp3(a.vel, b.vel, t);
                    view.yaw = lerp_angle(a.yaw, b.yaw, t);
                    view.pitch = lerp(a.pitch, b.pitch, t);
                    a
                }
                Place::After(a, dt) => {
                    view.pos = extrapolate(a.pos, a.vel, dt);
                    if dt <= MAX_EXTRAPOLATION.as_micros() as i64 {
                        view.vel = a.vel;
                    }
                    view.yaw = a.yaw;
                    view.pitch = a.pitch;
                    a
                }
            };
            let mut flags = discrete.flags;
            flags.remove(PlayerFlags::TELEPORTED);
            driving = flags.contains(PlayerFlags::DRIVING);
            view.flags = u32::from(flags.bits());
            view.health = quant::health_from_wire(discrete.health).round() as u32;
            view.move_state = discrete.move_state;
            view.seat = u32::from(discrete.seat);
            snap = snap_due(&track.players, track.reported_player, target, offset);
            track.reported_player = track.reported_player.max(target);
            view.age_ms = track.last_arrival_us.map_or(0, |l| {
                (now_us.saturating_sub(l) / 1000).clamp(0, i64::from(u32::MAX)) as u32
            });
        }

        let veh_fresh = track
            .vehicle_arrival_us
            .is_some_and(|l| now_us.saturating_sub(l) <= VEHICLE_FRESH.as_micros() as i64);
        if let Some(p) = place(&track.vehicles, target, offset) {
            let state = match p {
                Place::Hold(a) => VehicleView {
                    record: a.record,
                    pos: a.pos,
                    rot: a.rot,
                    vel: [0.0; 3],
                    ang_vel: a.ang_vel,
                    flags: u32::from(a.flags),
                    health: 0,
                }
                .with_health(a.health),
                Place::Between(a, b, t) => VehicleView {
                    record: a.record,
                    pos: lerp3(a.pos, b.pos, t),
                    rot: nlerp(a.rot, b.rot, t),
                    vel: lerp3(a.vel, b.vel, t),
                    ang_vel: lerp3(a.ang_vel, b.ang_vel, t),
                    flags: u32::from(a.flags),
                    health: 0,
                }
                .with_health(a.health),
                Place::After(a, dt) => VehicleView {
                    record: a.record,
                    pos: extrapolate(a.pos, a.vel, dt),
                    rot: a.rot,
                    vel: if dt <= MAX_EXTRAPOLATION.as_micros() as i64 {
                        a.vel
                    } else {
                        [0.0; 3]
                    },
                    ang_vel: a.ang_vel,
                    flags: u32::from(a.flags),
                    health: 0,
                }
                .with_health(a.health),
            };
            if veh_fresh && driving {
                view.vehicle = Some(state);
                snap |= snap_due(&track.vehicles, track.reported_vehicle, target, offset);
            }
            track.reported_vehicle = track.reported_vehicle.max(target);
        }

        if view.has_state {
            if !track.viewed {
                snap = true;
            }
            track.viewed = true;
            if track.late_snap {
                snap = true;
                track.late_snap = false;
            }
        }
        view.snap = snap;
        Some(view)
    }
}

impl VehicleView {
    fn with_health(mut self, wire: u8) -> Self {
        self.health = quant::health_from_wire(wire).round() as u32;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cc_wire::MoveState;

    fn ms(n: u64) -> Time {
        Duration::from_millis(n)
    }

    fn sample(t_ms: u32, x: f32, vx_cm: i16, yaw_deg: f32) -> PlayerState {
        PlayerState {
            id: 2,
            t_ms,
            flags: PlayerFlags::EMPTY,
            pos: [x, 0.0, 0.0],
            vel: [vx_cm, 0, 0],
            yaw: quant::angle_to_wire(yaw_deg),
            pitch: 0,
            health: 255,
            move_state: MoveState::Jog,
            seat: 255,
        }
    }

    fn playback() -> Playback {
        let mut p = Playback::new(ms(120));
        p.add(
            2,
            PeerInfo::new("V", Platform::Linux, BodyType::Feminine, 7),
        );
        p
    }

    #[test]
    fn clock_unwrap_follows_the_u32_wrap() {
        let mut c = Clock::default();
        let a = c.unwrap_ms(u32::MAX - 10);
        let b = c.unwrap_ms(5);
        assert_eq!(b - a, 16);
        let late = c.unwrap_ms(u32::MAX - 3);
        assert_eq!(late - a, 7);
    }

    #[test]
    fn offset_is_the_minimum_over_the_window() {
        let mut c = Clock::default();
        c.observe(100_000, 0);
        c.observe(1_020_000, 1000);
        c.observe(2_030_000, 2000);
        assert_eq!(c.offset_us(), 20_000);
        // The sample that gave the minimum ages out after ten seconds.
        c.observe(12_500_000, 12_000);
        assert_eq!(c.offset_us(), 500_000);
    }

    #[test]
    fn angle_interpolation_takes_the_short_way() {
        assert!((lerp_angle(170.0, -170.0, 0.5).abs() - 180.0).abs() < 1e-3);
        assert!((lerp_angle(-170.0, 170.0, 0.25) - (-175.0)).abs() < 1e-3);
        assert!((lerp_angle(10.0, 30.0, 0.5) - 20.0).abs() < 1e-4);
    }

    #[test]
    fn nlerp_flips_to_the_nearer_hemisphere() {
        let a = [0.0, 0.0, 0.0, 1.0];
        let b = [0.0, 0.0, 0.0, -1.0];
        let q = nlerp(a, b, 0.5);
        assert!((q[3] - 1.0).abs() < 1e-5, "{q:?}");
    }

    #[test]
    fn unknown_players_are_refused() {
        let mut p = playback();
        assert!(!p.push(3, sample(0, 0.0, 0, 0.0), ms(0)));
        assert!(p.view(3, ms(0)).is_none());
        p.add(0, PeerInfo::new("x", Platform::Linux, BodyType::Unknown, 0));
        p.add(9, PeerInfo::new("x", Platform::Linux, BodyType::Unknown, 0));
        assert_eq!(p.ids(), vec![2]);
    }

    #[test]
    fn interpolates_between_samples() {
        let mut p = playback();
        for i in 0..10u32 {
            // 10 m/s along x, one sample per 50 ms, no network delay.
            p.push(
                2,
                sample(i * 50, i as f32 * 0.5, 1000, 0.0),
                ms(u64::from(i) * 50),
            );
        }
        let v = p.view(2, ms(120 + 225)).unwrap();
        assert!(v.has_state);
        assert!((v.pos[0] - 2.25).abs() < 1e-3, "{:?}", v.pos);
    }

    #[test]
    fn buffer_is_bounded() {
        let mut p = playback();
        for i in 0..200u32 {
            p.push(2, sample(i * 50, 0.0, 0, 0.0), ms(u64::from(i) * 50));
        }
        let t = p.tracks.get(&2).unwrap();
        assert_eq!(t.players.len(), BUFFER);
        assert!(t.clock.window.len() <= WINDOW_LIMIT);
    }
}
