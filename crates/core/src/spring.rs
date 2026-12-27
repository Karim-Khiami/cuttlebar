//! The formula of a damped spring.
//!
//! The compositor runs the real animation. This copy answers one question it
//! can't: how fast is it moving right now? A new animation starts with that
//! speed, so an interruption doesn't jerk.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spring {
    /// 0 swings forever, 1 doesn't swing at all.
    pub damping: f32,
    /// Seconds. The docs call it the time of one swing, but measured on screen the
    /// compositor swings with `omega = 1 / period`, which is 6.3 times slower.
    pub period: f32,
}

impl Spring {
    /// For things that move or change size.
    pub const MOVE: Self = Self { damping: 0.82, period: 0.055 };
    /// For icons under the pointer.
    pub const ICON: Self = Self { damping: 0.6, period: 0.05 };
    /// For things that appear and disappear.
    pub const FADE: Self = Self { damping: 1.0, period: 0.04 };

    /// Distance from the target and speed after `t` seconds.
    pub fn at(self, t: f32, distance: f32, speed: f32) -> (f32, f32) {
        let omega = self.period.recip();
        let decay = self.damping * omega;
        if self.damping < 0.999 {
            let wave = omega * (1.0 - self.damping * self.damping).sqrt();
            let b = (speed + decay * distance) / wave;
            let (sin, cos) = (wave * t).sin_cos();
            let e = (-decay * t).exp();
            let place = e * (distance * cos + b * sin);
            let speed =
                e * ((b * wave - decay * distance) * cos - (distance * wave + decay * b) * sin);
            (place, speed)
        } else {
            let b = speed + omega * distance;
            let e = (-omega * t).exp();
            (e * (distance + b * t), e * (b - omega * (distance + b * t)))
        }
    }
}

/// One animated number.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Motion {
    pub target: f32,
    distance: f32,
    speed: f32,
    started: f64,
}

impl Motion {
    pub fn resting(at: f32) -> Self {
        Self { target: at, distance: 0.0, speed: 0.0, started: 0.0 }
    }

    /// Place and speed at a time in seconds.
    pub fn now(&self, spring: Spring, time: f64) -> (f32, f32) {
        let t = (time - self.started).max(0.0) as f32;
        let (distance, speed) = spring.at(t, self.distance, self.speed);
        (self.target + distance, speed)
    }

    /// Goes to a new target from wherever it is, and returns the speed that the
    /// new animation has to start with.
    pub fn retarget(&mut self, target: f32, spring: Spring, time: f64) -> f32 {
        let (place, speed) = self.now(spring, time);
        *self = Self { target, distance: place - target, speed, started: time };
        speed
    }

    /// Gives it this speed at the place where it is, with the same target.
    pub fn push(&mut self, speed: f32, spring: Spring, time: f64) {
        self.retarget(self.target, spring, time);
        self.speed = speed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Spring; 3] = [Spring::MOVE, Spring::ICON, Spring::FADE];

    #[test]
    fn starts_where_it_was_and_comes_to_rest() {
        for spring in ALL {
            assert_eq!(spring.at(0.0, 80.0, -300.0), (80.0, -300.0));
            let (distance, speed) = spring.at(1.0, 80.0, -300.0);
            assert!(distance.abs() < 0.01 && speed.abs() < 0.1, "{spring:?}");
        }
    }

    #[test]
    fn the_speed_matches_the_movement() {
        for spring in ALL {
            for step in 1..40 {
                let (t, h) = (step as f32 * 0.002, 1e-4);
                let (before, _) = spring.at(t - h, 50.0, 200.0);
                let (after, _) = spring.at(t + h, 50.0, 200.0);
                let (_, speed) = spring.at(t, 50.0, 200.0);
                let measured = (after - before) / (2.0 * h);
                assert!((measured - speed).abs() < 60.0, "{spring:?} {t}: {measured} {speed}");
            }
        }
    }

    #[test]
    fn an_interruption_keeps_place_and_speed() {
        let spring = Spring::MOVE;
        let mut motion = Motion::resting(0.0);
        motion.retarget(100.0, spring, 5.0);
        let (place, speed) = motion.now(spring, 5.02);
        assert!(place > 1.0 && place < 99.0 && speed > 0.0);
        let handed_over = motion.retarget(-40.0, spring, 5.02);
        let (place_after, speed_after) = motion.now(spring, 5.02);
        assert!((place - place_after).abs() < 0.01);
        assert_eq!((speed, speed), (handed_over, speed_after));
        assert!((motion.now(spring, 7.0).0 + 40.0).abs() < 0.01);
    }

    #[test]
    fn a_push_moves_it_away_and_it_comes_back() {
        let spring = Spring::MOVE;
        let mut motion = Motion::resting(10.0);
        motion.push(-620.0, spring, 1.0);
        let highest = (0..100).map(|i| motion.now(spring, 1.0 + i as f64 * 0.005).0);
        let highest = highest.fold(f32::MAX, f32::min);
        assert!((-7.0..-1.0).contains(&highest), "{highest}");
        assert!((motion.now(spring, 3.0).0 - 10.0).abs() < 0.01);
    }
}
