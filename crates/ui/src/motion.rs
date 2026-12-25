//! How things move. Every value is asked for at a given time, so nothing in here reads a clock or needs a
//! steady frame rate.

use std::f32::consts::TAU;
use std::time::{Duration, Instant};

/// How a movement spends its time, as the two handles of a Bézier curve from corner to corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve {
    x: (f32, f32),
    y: (f32, f32),
}

impl Curve {
    /// Fades and changes of colour.
    pub const EVEN: Curve = Curve::new(0.25, 0.1, 0.25, 1.0);
    /// Things that come to rest where the user sent them.
    pub const SETTLE: Curve = Curve::new(0.3, 0.85, 0.25, 1.0);
    /// Things that go away.
    pub const LEAVE: Curve = Curve::new(0.4, 0.0, 0.5, 1.0);
    pub const STEADY: Curve = Curve::new(0.0, 0.0, 1.0, 1.0);

    /// The numbers of a cubic-bezier in a style sheet.
    pub const fn new(x1: f32, y1: f32, x2: f32, y2: f32) -> Curve {
        Curve { x: (x1, x2), y: (y1, y2) }
    }

    /// The two handles, for Windows composition.
    pub(crate) fn pulls(self) -> ((f32, f32), (f32, f32)) {
        ((self.x.0, self.y.0), (self.x.1, self.y.1))
    }

    /// The part of the way that is done after a part of the time.
    pub fn at(self, time: f32) -> f32 {
        if time <= 0.0 {
            return 0.0;
        }
        if time >= 1.0 {
            return 1.0;
        }
        // Time never runs back along the curve, so halving the rest finds the place for certain.
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..22 {
            let middle = (low + high) / 2.0;
            if bezier(self.x, middle) < time {
                low = middle;
            } else {
                high = middle;
            }
        }
        bezier(self.y, (low + high) / 2.0)
    }
}

fn bezier((first, second): (f32, f32), at: f32) -> f32 {
    let rest = 1.0 - at;
    3.0 * rest * rest * at * first + 3.0 * rest * at * at * second + at * at * at
}

/// A value that takes a known time to its goal.
#[derive(Clone, Copy, Debug)]
pub struct Travel {
    from: f32,
    to: f32,
    start: Option<Instant>,
    time: Duration,
    curve: Curve,
}

impl Travel {
    pub const fn still(value: f32) -> Travel {
        Travel { from: value, to: value, start: None, time: Duration::ZERO, curve: Curve::EVEN }
    }

    /// Sets out from wherever the value is now. Nothing changes when it is on its way there already.
    pub fn go(&mut self, to: f32, now: Instant, time: Duration, curve: Curve) {
        if self.to != to {
            *self = Travel { from: self.at(now), to, start: Some(now), time, curve };
        }
    }

    pub fn at(&self, now: Instant) -> f32 {
        if !self.is_moving(now) {
            return self.to;
        }
        let passed = self.start.map_or(Duration::ZERO, |start| now.saturating_duration_since(start));
        let part = self.curve.at(passed.as_secs_f32() / self.time.as_secs_f32());
        self.from + (self.to - self.from) * part
    }

    pub fn goal(&self) -> f32 {
        self.to
    }

    /// Whether another picture is needed after the one of this moment.
    pub fn is_moving(&self, now: Instant) -> bool {
        self.start.is_some_and(|start| now.saturating_duration_since(start) < self.time)
    }
}

/// How a spring pulls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pull {
    /// Seconds of one swing. Shorter is stiffer.
    pub swing: f32,
    /// At 1 it arrives without going past the goal. Less lets it swing.
    pub damping: f32,
}

impl Pull {
    /// Follows the pointer closely.
    pub const FIRM: Pull = Pull { swing: 0.22, damping: 1.0 };
    /// Goes a little past the goal and comes back.
    pub const LIVELY: Pull = Pull { swing: 0.42, damping: 0.74 };
}

/// A value on a spring. It keeps its speed when the goal changes on the way.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spring {
    pub at: f32,
    pub to: f32,
    /// Change in a second.
    pub speed: f32,
}

impl Spring {
    pub const fn still(value: f32) -> Spring {
        Spring { at: value, to: value, speed: 0.0 }
    }

    /// Moves on by the time given in seconds. Comes to rest once it is closer to the goal than the remainder and
    /// hardly moves. Returns true while still moving. The result is exact, however long the steps are.
    pub fn step(&mut self, seconds: f32, pull: Pull, remainder: f32) -> bool {
        if self.at == self.to && self.speed == 0.0 {
            return false;
        }
        let away = self.at - self.to;
        let rate = TAU / pull.swing.max(0.001);
        let damping = pull.damping.clamp(0.05, 1.0);
        let left = (-damping * rate * seconds).exp();
        let push = self.speed + damping * rate * away;
        let (away, speed) = if damping > 0.999 {
            (left * (away + push * seconds), left * (self.speed - rate * push * seconds))
        } else {
            let turn = rate * (1.0 - damping * damping).sqrt();
            let (sine, cosine) = (turn * seconds).sin_cos();
            let back = damping * rate * self.speed + rate * rate * away;
            (left * (away * cosine + push / turn * sine), left * (self.speed * cosine - back / turn * sine))
        };
        (self.at, self.speed) = (self.to + away, speed);
        if away.abs() < remainder && speed.abs() < remainder * rate {
            *self = Spring::still(self.to);
        }
        self.speed != 0.0 || self.at != self.to
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_curve_keeps_its_ends_and_never_turns_back() {
        for curve in [Curve::EVEN, Curve::SETTLE, Curve::LEAVE, Curve::STEADY] {
            assert_eq!((curve.at(-1.0), curve.at(0.0), curve.at(1.0), curve.at(2.0)), (0.0, 0.0, 1.0, 1.0));
            let way: Vec<f32> = (0..=100).map(|part| curve.at(part as f32 / 100.0)).collect();
            assert!(way.windows(2).all(|pair| pair[1] >= pair[0] - 0.0001));
        }
        assert!((Curve::STEADY.at(0.3) - 0.3).abs() < 0.0001);
        // The value every browser gives for "ease" at half the time.
        assert!((Curve::EVEN.at(0.5) - 0.8024).abs() < 0.001);
    }

    #[test]
    fn a_new_goal_starts_where_the_value_is() {
        let start = Instant::now();
        let after = |millis| start + Duration::from_millis(millis);
        let time = Duration::from_millis(200);
        let mut width = Travel::still(10.0);
        assert!(!width.is_moving(start));
        width.go(110.0, start, time, Curve::STEADY);
        assert!((width.at(after(100)) - 60.0).abs() < 0.01);
        width.go(10.0, after(100), time, Curve::STEADY);
        assert!((width.at(after(100)) - 60.0).abs() < 0.01);
        // The same goal once more does not start it again.
        width.go(10.0, after(200), time, Curve::STEADY);
        assert!((width.at(after(200)) - 35.0).abs() < 0.01);
        assert!(width.is_moving(after(299)) && !width.is_moving(after(300)));
        assert_eq!(width.at(after(300)), 10.0);
    }

    #[test]
    fn a_spring_moves_alike_at_every_frame_rate() {
        for pull in [Pull::FIRM, Pull::LIVELY] {
            let after_a_tenth = |frames: u32| {
                let mut spring = Spring { at: 0.0, to: 100.0, speed: 40.0 };
                (0..frames).for_each(|_| {
                    spring.step(0.1 / frames as f32, pull, 0.001);
                });
                spring
            };
            let (slow, quick) = (after_a_tenth(3), after_a_tenth(24));
            assert!((slow.at - quick.at).abs() < 0.02 && (slow.speed - quick.speed).abs() < 0.5);
        }
    }

    #[test]
    fn only_a_lively_spring_goes_past_its_goal() {
        let furthest = |pull| {
            let mut spring = Spring { to: 100.0, ..Spring::still(0.0) };
            let mut most = 0.0f32;
            let mut frames = 0;
            while spring.step(1.0 / 120.0, pull, 0.1) {
                most = most.max(spring.at);
                frames += 1;
                assert!(frames < 240);
            }
            assert_eq!(spring, Spring::still(100.0));
            most
        };
        assert!(furthest(Pull::FIRM) <= 100.0);
        assert!((101.0..106.0).contains(&furthest(Pull::LIVELY)));
    }
}
