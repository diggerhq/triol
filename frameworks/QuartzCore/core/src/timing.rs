//! CAMediaTiming and CAMediaTimingFunction.
//!
//! Local time follows the public model: `t = (t_parent - beginTime) * speed + timeOffset`.
//! One iteration lasts `duration`; with `autoreverses` it plays forward then back, so a
//! repeat lasts `2 * duration`. The active duration is `repeatDuration` when set, else
//! `max(repeatCount, 1 if 0) * repeat length`. Fill modes decide what is shown outside it.

/// kCAFillMode*. The discriminant is the wire id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum FillMode {
    Removed = 0,
    Forwards = 1,
    Backwards = 2,
    Both = 3,
}

impl FillMode {
    pub fn from_wire(v: u8) -> Option<FillMode> {
        Some(match v {
            0 => FillMode::Removed,
            1 => FillMode::Forwards,
            2 => FillMode::Backwards,
            3 => FillMode::Both,
            _ => return None,
        })
    }
    fn forwards(self) -> bool {
        matches!(self, FillMode::Forwards | FillMode::Both)
    }
    fn backwards(self) -> bool {
        matches!(self, FillMode::Backwards | FillMode::Both)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MediaTiming {
    pub begin_time: f64,
    pub duration: f64,
    pub speed: f64,
    pub time_offset: f64,
    pub repeat_count: f64,
    pub repeat_duration: f64,
    pub autoreverses: bool,
    pub fill_mode: FillMode,
}

impl Default for MediaTiming {
    fn default() -> Self {
        MediaTiming {
            begin_time: 0.0,
            duration: 0.0,
            speed: 1.0,
            time_offset: 0.0,
            repeat_count: 0.0,
            repeat_duration: 0.0,
            autoreverses: false,
            fill_mode: FillMode::Removed,
        }
    }
}

/// Where a timed object is at a parent time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// Not started and not filling backwards.
    Before,
    /// Showing iteration progress `0..=1` (before easing).
    Active(f64),
    /// Ended. `Some(progress)` when it fills forwards.
    After(Option<f64>),
}

impl MediaTiming {
    pub fn local_time(&self, parent: f64) -> f64 {
        (parent - self.begin_time) * self.speed + self.time_offset
    }

    /// Iteration duration with CAAnimation's default of 0.25 s for 0.
    pub fn simple_duration(&self, default: f64) -> f64 {
        if self.duration > 0.0 {
            self.duration
        } else {
            default
        }
    }

    pub fn active_duration(&self, d: f64) -> f64 {
        if self.repeat_duration > 0.0 {
            return self.repeat_duration;
        }
        let n = if self.repeat_count > 0.0 {
            self.repeat_count
        } else {
            1.0
        };
        n * d * if self.autoreverses { 2.0 } else { 1.0 }
    }

    /// Progress within the iteration at active time `t` in `[0, active]`.
    fn progress_at(&self, t: f64, d: f64) -> f64 {
        if d <= 0.0 {
            return 1.0;
        }
        let cycle = if self.autoreverses { 2.0 * d } else { d };
        let active = self.active_duration(d);
        let mut f = t - crate::math::floor(t / cycle) * cycle;
        if f == 0.0 && t > 0.0 && t >= active {
            // Exactly at the end of a whole cycle: the cycle's final frame.
            f = cycle;
        }
        if self.autoreverses && f > d {
            f = cycle - f;
        }
        crate::math::clamp(f / d, 0.0, 1.0)
    }

    pub fn phase(&self, parent: f64, default_duration: f64) -> Phase {
        let d = self.simple_duration(default_duration);
        let t = self.local_time(parent);
        let active = self.active_duration(d);
        if t < 0.0 {
            return if self.fill_mode.backwards() {
                Phase::Active(self.progress_at(0.0, d))
            } else {
                Phase::Before
            };
        }
        if t >= active {
            return Phase::After(if self.fill_mode.forwards() {
                Some(self.progress_at(active, d))
            } else {
                None
            });
        }
        Phase::Active(self.progress_at(t, d))
    }
}

/// CAMediaTimingFunction: a cubic Bézier from (0,0) to (1,1) with two control points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimingFunction {
    pub c1: (f64, f64),
    pub c2: (f64, f64),
}

impl TimingFunction {
    pub const LINEAR: TimingFunction = TimingFunction::new(0.0, 0.0, 1.0, 1.0);
    pub const EASE_IN: TimingFunction = TimingFunction::new(0.42, 0.0, 1.0, 1.0);
    pub const EASE_OUT: TimingFunction = TimingFunction::new(0.0, 0.0, 0.58, 1.0);
    pub const EASE_IN_EASE_OUT: TimingFunction = TimingFunction::new(0.42, 0.0, 0.58, 1.0);
    pub const DEFAULT: TimingFunction = TimingFunction::new(0.25, 0.1, 0.25, 1.0);

    pub const fn new(x1: f64, y1: f64, x2: f64, y2: f64) -> Self {
        TimingFunction {
            c1: (x1, y1),
            c2: (x2, y2),
        }
    }

    /// functionWithName: for the public kCAMediaTimingFunction* names.
    pub fn named(name: &str) -> Option<TimingFunction> {
        Some(match name {
            "linear" => Self::LINEAR,
            "easeIn" => Self::EASE_IN,
            "easeOut" => Self::EASE_OUT,
            "easeInEaseOut" => Self::EASE_IN_EASE_OUT,
            "default" => Self::DEFAULT,
            _ => return None,
        })
    }

    fn bez(a: f64, b: f64, t: f64) -> f64 {
        // B(t) with P0 = 0, P3 = 1.
        let u = 1.0 - t;
        3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
    }

    fn bez_d(a: f64, b: f64, t: f64) -> f64 {
        let u = 1.0 - t;
        3.0 * u * u * a + 6.0 * u * t * (b - a) + 3.0 * t * t * (1.0 - b)
    }

    /// Eased progress for input progress `x` in `[0, 1]`.
    pub fn apply(&self, x: f64) -> f64 {
        if *self == Self::LINEAR {
            return x;
        }
        let x = crate::math::clamp(x, 0.0, 1.0);
        let (x1, y1) = self.c1;
        let (x2, y2) = self.c2;
        // Newton from t = x, falling back to bisection.
        let mut t = x;
        for _ in 0..8 {
            let err = Self::bez(x1, x2, t) - x;
            if crate::math::abs(err) < 1e-9 {
                return Self::bez(y1, y2, t);
            }
            let d = Self::bez_d(x1, x2, t);
            if crate::math::abs(d) < 1e-6 {
                break;
            }
            t -= err / d;
            if !(0.0..=1.0).contains(&t) {
                break;
            }
        }
        let (mut lo, mut hi) = (0.0, 1.0);
        t = x;
        for _ in 0..60 {
            let v = Self::bez(x1, x2, t);
            if crate::math::abs(v - x) < 1e-10 {
                break;
            }
            if v < x {
                lo = t;
            } else {
                hi = t;
            }
            t = 0.5 * (lo + hi);
        }
        Self::bez(y1, y2, t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_time_formula() {
        let m = MediaTiming {
            begin_time: 2.0,
            speed: 2.0,
            time_offset: 0.5,
            ..Default::default()
        };
        assert_eq!(m.local_time(3.0), 2.5);
    }

    #[test]
    fn phases_and_fill() {
        let m = MediaTiming {
            begin_time: 1.0,
            duration: 2.0,
            ..Default::default()
        };
        assert_eq!(m.phase(0.5, 0.25), Phase::Before);
        assert_eq!(m.phase(2.0, 0.25), Phase::Active(0.5));
        assert_eq!(m.phase(3.0, 0.25), Phase::After(None));
        let f = MediaTiming {
            fill_mode: FillMode::Both,
            ..m
        };
        assert_eq!(f.phase(0.5, 0.25), Phase::Active(0.0));
        assert_eq!(f.phase(9.0, 0.25), Phase::After(Some(1.0)));
    }

    #[test]
    fn repeat_and_autoreverse() {
        let m = MediaTiming {
            duration: 1.0,
            repeat_count: 2.0,
            autoreverses: true,
            fill_mode: FillMode::Forwards,
            ..Default::default()
        };
        assert_eq!(m.active_duration(1.0), 4.0);
        assert_eq!(m.phase(0.5, 0.25), Phase::Active(0.5));
        assert_eq!(m.phase(1.5, 0.25), Phase::Active(0.5));
        assert_eq!(m.phase(1.75, 0.25), Phase::Active(0.25));
        assert_eq!(m.phase(4.0, 0.25), Phase::After(Some(0.0)));
        let half = MediaTiming {
            repeat_count: 1.5,
            autoreverses: false,
            ..m
        };
        assert_eq!(half.phase(5.0, 0.25), Phase::After(Some(0.5)));
        let whole = MediaTiming {
            repeat_count: 2.0,
            autoreverses: false,
            ..m
        };
        assert_eq!(whole.phase(5.0, 0.25), Phase::After(Some(1.0)));
        // Default duration for 0.
        assert_eq!(
            MediaTiming::default().phase(0.125, 0.25),
            Phase::Active(0.5)
        );
    }

    #[test]
    fn timing_functions() {
        for f in [
            TimingFunction::LINEAR,
            TimingFunction::EASE_IN,
            TimingFunction::EASE_OUT,
            TimingFunction::EASE_IN_EASE_OUT,
            TimingFunction::DEFAULT,
        ] {
            assert!(f.apply(0.0).abs() < 1e-9);
            assert!((f.apply(1.0) - 1.0).abs() < 1e-9);
            let mut prev = 0.0;
            for i in 1..=100 {
                let y = f.apply(i as f64 / 100.0);
                assert!(y >= prev - 1e-12);
                prev = y;
            }
        }
        assert!((TimingFunction::EASE_IN_EASE_OUT.apply(0.5) - 0.5).abs() < 1e-9);
        assert!(TimingFunction::EASE_IN.apply(0.5) < 0.5);
        assert!(TimingFunction::EASE_OUT.apply(0.5) > 0.5);
        assert_eq!(
            TimingFunction::named("easeOut"),
            Some(TimingFunction::EASE_OUT)
        );
    }
}
