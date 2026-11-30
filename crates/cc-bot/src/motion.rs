//! Where the bot walks.

use std::f32::consts::TAU;

/// How the bot moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pattern {
    /// Stands still.
    Still,
    /// Walks a circle around a centre.
    Circle,
    /// Paces back and forth along the x axis.
    Line,
    /// Circles around the position another player reports.
    Follow,
}

impl Pattern {
    /// Parses the name used on the command line.
    pub fn parse(s: &str) -> Option<Pattern> {
        match s.to_ascii_lowercase().as_str() {
            "still" => Some(Pattern::Still),
            "circle" => Some(Pattern::Circle),
            "line" => Some(Pattern::Line),
            "follow" => Some(Pattern::Follow),
            _ => None,
        }
    }

    /// The default radius for the pattern.
    pub fn default_radius(self) -> f32 {
        match self {
            Pattern::Follow => 3.0,
            _ => 5.0,
        }
    }

    /// The default speed for the pattern.
    pub fn default_speed(self) -> f32 {
        match self {
            Pattern::Follow => 2.5,
            _ => 3.0,
        }
    }
}

/// What the bot reports for one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    /// Position in metres.
    pub pos: [f32; 3],
    /// Velocity in metres per second.
    pub vel: [f32; 3],
    /// Heading in degrees, -180 to 180.
    pub yaw: f32,
    /// `CC_MOVE_*` value.
    pub move_state: u32,
    /// The position jumped and receivers must not smooth it.
    pub teleported: bool,
}

/// A jump bigger than this many metres in one frame is reported as a teleport.
const TELEPORT: f32 = 6.0;
/// The fastest the bot reports moving while following.
const MAX_FOLLOW_SPEED: f32 = 30.0;

/// The state of a walking bot.
#[derive(Debug, Clone)]
pub struct Motion {
    pattern: Pattern,
    center: [f32; 3],
    radius: f32,
    speed: f32,
    angle: f32,
    offset: f32,
    direction: f32,
    last: Option<[f32; 3]>,
    yaw: f32,
}

fn heading(vx: f32, vy: f32, fallback: f32) -> f32 {
    if vx.hypot(vy) < 0.05 {
        fallback
    } else {
        (-vx).atan2(vy).to_degrees()
    }
}

fn move_state(speed: f32) -> u32 {
    match speed {
        s if s < 0.1 => 0,
        s if s < 2.5 => 1,
        s if s < 5.5 => 2,
        _ => 3,
    }
}

impl Motion {
    /// A bot at `at`. `radius` and `speed` fall back to the pattern's defaults.
    pub fn new(pattern: Pattern, at: [f32; 3], radius: Option<f32>, speed: Option<f32>) -> Motion {
        Motion {
            pattern,
            center: at,
            radius: radius.unwrap_or_else(|| pattern.default_radius()),
            speed: speed.unwrap_or_else(|| pattern.default_speed()),
            angle: 0.0,
            offset: 0.0,
            direction: 1.0,
            last: None,
            yaw: 0.0,
        }
    }

    /// Advances by `dt` seconds. `target` is where the player to follow is, if known; the
    /// other patterns ignore it.
    pub fn step(&mut self, dt: f32, target: Option<[f32; 3]>) -> Pose {
        let dt = dt.clamp(0.0, 0.25);
        let r = self.radius;
        let (pos, vel) = match self.pattern {
            Pattern::Still => (self.center, [0.0; 3]),
            Pattern::Circle => {
                self.angle = (self.angle + self.speed / r * dt) % TAU;
                self.orbit(self.center)
            }
            Pattern::Line => {
                self.offset += self.direction * self.speed * dt;
                if self.offset > r {
                    self.offset = r;
                    self.direction = -1.0;
                } else if self.offset < -r {
                    self.offset = -r;
                    self.direction = 1.0;
                }
                let c = self.center;
                (
                    [c[0] + self.offset, c[1], c[2]],
                    [self.direction * self.speed, 0.0, 0.0],
                )
            }
            Pattern::Follow => {
                if let Some(t) = target {
                    self.center = t;
                }
                self.angle = (self.angle + self.speed / r * dt) % TAU;
                let (pos, tangent) = self.orbit(self.center);
                // The velocity that carries the bot to its next spot, so a target that
                // moves is followed smoothly and a target that jumps is not.
                let vel = match self.last {
                    Some(p) if dt > 0.0 => {
                        let v = [
                            (pos[0] - p[0]) / dt,
                            (pos[1] - p[1]) / dt,
                            (pos[2] - p[2]) / dt,
                        ];
                        let m = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                        if m > MAX_FOLLOW_SPEED {
                            [0.0; 3]
                        } else {
                            v
                        }
                    }
                    _ => tangent,
                };
                (pos, vel)
            }
        };
        let teleported = self.last.is_some_and(|p| {
            let d = [pos[0] - p[0], pos[1] - p[1], pos[2] - p[2]];
            (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() > TELEPORT
        });
        self.last = Some(pos);
        self.yaw = heading(vel[0], vel[1], self.yaw);
        Pose {
            pos,
            vel,
            yaw: self.yaw,
            move_state: move_state(vel[0].hypot(vel[1])),
            teleported,
        }
    }

    fn orbit(&self, c: [f32; 3]) -> ([f32; 3], [f32; 3]) {
        let (s, co) = self.angle.sin_cos();
        let r = self.radius;
        (
            [c[0] + r * co, c[1] + r * s, c[2]],
            [-self.speed * s, self.speed * co, 0.0],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
    }

    #[test]
    fn still_stays() {
        let mut m = Motion::new(Pattern::Still, [1.0, 2.0, 3.0], None, None);
        for _ in 0..10 {
            let p = m.step(0.016, Some([50.0, 50.0, 0.0]));
            assert_eq!(p.pos, [1.0, 2.0, 3.0]);
            assert_eq!(p.vel, [0.0; 3]);
            assert_eq!(p.move_state, 0);
        }
    }

    #[test]
    fn circle_keeps_its_radius_and_speed() {
        let c = [10.0, -4.0, 1.0];
        let mut m = Motion::new(Pattern::Circle, c, Some(5.0), Some(3.0));
        let mut travelled = 0.0;
        let mut prev = None;
        for _ in 0..1000 {
            let p = m.step(0.016, None);
            assert!((dist(p.pos, c) - 5.0).abs() < 1e-3);
            assert!((p.vel[0].hypot(p.vel[1]) - 3.0).abs() < 1e-3);
            assert_eq!(p.move_state, 2);
            assert!(!p.teleported);
            if let Some(q) = prev {
                travelled += dist(p.pos, q);
            }
            prev = Some(p.pos);
        }
        assert!((travelled - 3.0 * 0.016 * 999.0).abs() < 0.5, "{travelled}");
    }

    #[test]
    fn line_turns_around_at_its_ends() {
        let mut m = Motion::new(Pattern::Line, [0.0; 3], Some(4.0), Some(2.0));
        let mut min = f32::MAX;
        let mut max = f32::MIN;
        for _ in 0..2000 {
            let p = m.step(0.02, None);
            min = min.min(p.pos[0]);
            max = max.max(p.pos[0]);
            assert_eq!((p.pos[1], p.pos[2]), (0.0, 0.0));
        }
        assert!(
            (max - 4.0).abs() < 0.1 && (min + 4.0).abs() < 0.1,
            "{min} {max}"
        );
    }

    #[test]
    fn follow_circles_a_moving_target_without_teleporting() {
        let mut m = Motion::new(Pattern::Follow, [0.0; 3], Some(3.0), Some(2.5));
        let mut target = [100.0, 50.0, 7.0];
        let first = m.step(0.016, Some(target));
        assert!(
            !first.teleported,
            "the first frame has nothing to jump from"
        );
        for i in 0..600 {
            target[0] += 2.0 * 0.016;
            let p = m.step(0.016, Some(target));
            assert!((dist(p.pos, target) - 3.0).abs() < 1e-3, "frame {i}");
            assert_eq!(p.pos[2], 7.0);
            assert!(!p.teleported);
            assert!(p.vel[0].hypot(p.vel[1]) < 8.0);
        }
        // The target jumps across the map: the bot follows at once and says so.
        let p = m.step(0.016, Some([500.0, 0.0, 0.0]));
        assert!(p.teleported);
        assert!((dist(p.pos, [500.0, 0.0, 0.0]) - 3.0).abs() < 1e-3);
        let p = m.step(0.016, Some([500.0, 0.0, 0.0]));
        assert!(!p.teleported);
    }

    #[test]
    fn follow_without_a_target_circles_the_start() {
        let mut m = Motion::new(Pattern::Follow, [10.0, 10.0, 0.0], None, None);
        let p = m.step(0.016, None);
        assert!((dist(p.pos, [10.0, 10.0, 0.0]) - 3.0).abs() < 1e-3);
    }

    #[test]
    fn heading_and_move_states() {
        assert_eq!(heading(0.0, 1.0, 9.0), 0.0);
        assert!((heading(-1.0, 0.0, 9.0) - 90.0).abs() < 1e-4);
        assert_eq!(heading(0.0, 0.0, 9.0), 9.0);
        assert_eq!([0.0, 1.0, 3.0, 8.0].map(move_state), [0, 1, 2, 3]);
        assert_eq!(Pattern::parse("Circle"), Some(Pattern::Circle));
        assert_eq!(Pattern::parse("spin"), None);
    }
}
