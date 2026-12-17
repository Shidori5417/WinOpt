//! Frame-rate independent animation. All times are monotonic seconds.
use crate::Color;

fn finite(value: f32) -> f32 {
    if value.is_finite() { value } else { 0.0 }
}

/// Interpolate straight RGBA, including opacity.
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = finite(t).clamp(0., 1.);
    std::array::from_fn(|i| {
        let a = finite(a[i]).clamp(0., 1.);
        let b = finite(b[i]).clamp(0., 1.);
        a * (1. - t) + b * t
    })
}

/// Cubic ease-out. Request another frame only while active.
#[derive(Debug, Clone, Copy, Default)]
pub struct Tween {
    from: f32,
    target: f32,
    start: f64,
    duration: f32,
}

impl Tween {
    pub fn new(value: f32) -> Self {
        Self {
            from: finite(value),
            target: finite(value),
            ..Self::default()
        }
    }

    pub fn active(&self) -> bool {
        self.from != self.target
    }

    fn sample(&self, now: f64) -> f32 {
        if !self.active() {
            return self.target;
        }
        let t = ((now - self.start) / f64::from(self.duration)).clamp(0., 1.);
        let remaining = (1. - t).powi(3);
        (f64::from(self.from) * remaining + f64::from(self.target) * (1. - remaining)) as f32
    }

    /// Sample the old curve before redirecting it, even if frames were skipped.
    pub fn update(&mut self, target: f32, now: f64, duration: f32, reduced: bool) -> f32 {
        let target = if target.is_finite() {
            target
        } else {
            self.target
        };
        if reduced || !now.is_finite() || finite(duration) <= 0. {
            *self = Self::new(target);
            return target;
        }
        let value = self.sample(now);
        if value == target {
            *self = Self::new(target);
        } else if target != self.target {
            self.from = value;
            self.target = target;
            self.start = now;
            self.duration = duration;
        }
        value
    }
}

#[derive(Debug, Default)]
pub struct Scroll(Tween);

impl Scroll {
    pub fn active(&self) -> bool {
        self.0.active()
    }

    /// Wheel input is in notches (positive up), offsets in logical pixels.
    pub fn update(&mut self, wheel: f32, max_offset: f32, now: f64, reduced: bool) -> f32 {
        let max = finite(max_offset).max(0.);
        // Accumulate wheel deltas against the destination so fast input is preserved.
        let target = (self.0.target.min(max) - finite(wheel) * 48.).clamp(0., max);
        if self.0.from > max || self.0.target > max {
            self.0 = Tween::new(self.0.sample(now).min(max));
        }
        self.0.update(target, now, 0.16, reduced)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retarget_samples_in_flight_curve_and_stops() {
        let mut t = Tween::new(0.);
        assert_eq!(t.update(8., 1., 1., false), 0.);
        assert_eq!(t.update(0., 1.5, 1., false), 7.);
        assert!(t.active());
        assert_eq!(t.update(0., 2., 1., false), 0.875);
        assert_eq!(t.update(0., 2.5, 1., false), 0.);
        assert!(!t.active());
    }

    #[test]
    fn reduced_motion_and_invalid_timing_stop_immediately() {
        let mut t = Tween::new(f32::NAN);
        assert_eq!(t.update(1., 0., 1., false), 0.);
        assert_eq!(t.update(1., 0.1, 1., true), 1.);
        assert!(!t.active());
        assert_eq!(t.update(2., 1., f32::INFINITY, false), 2.);
        assert_eq!(t.update(f32::NAN, f64::NAN, 1., false), 2.);
        assert!(!t.active());
    }

    #[test]
    fn scroll_accumulates_fractional_notches_and_handles_resize() {
        let mut s = Scroll::default();
        assert_eq!(s.update(-0.5, 200., 0., false), 0.);
        s.update(-1., 200., 0.01, false);
        assert_eq!(s.update(0., 200., 1., false), 72.);
        assert!(!s.active());
        s.update(-1., 200., 2., false);
        assert_eq!(s.update(0., 40., 2.1, false), 40.);
        assert!(!s.active());
        assert_eq!(s.update(1., 40., 2.2, true), 0.);
        assert_eq!(s.update(f32::NAN, -1., 2.3, false), 0.);
        assert!(!s.active());
    }

    #[test]
    fn mix_clamps_progress_and_includes_alpha() {
        let (a, b) = ([0.; 4], [1.; 4]);
        assert_eq!(mix(a, b, 0.25), [0.25; 4]);
        assert_eq!(mix(a, b, -1.), a);
        assert_eq!(mix(a, b, 2.), b);
        assert_eq!(mix(a, b, f32::NAN), a);
    }
}
