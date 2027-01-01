//! CAAnimation subclasses: CABasicAnimation, CAKeyframeAnimation, CAAnimationGroup.

use alloc::vec::Vec;

use crate::timing::{MediaTiming, Phase, TimingFunction};
use crate::unsupported::{self, Unsupported};
use crate::value::{get_sub, set_sub, InterpError, Prop, Value};

/// CAAnimation's duration when `duration` is 0.
pub const DEFAULT_DURATION: f64 = 0.25;

/// kCAAnimation* calculation modes. The discriminant is the wire id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum CalcMode {
    Linear = 0,
    Discrete = 1,
    Paced = 2,
    Cubic = 3,
    CubicPaced = 4,
}

impl CalcMode {
    pub fn from_wire(v: u8) -> Option<CalcMode> {
        Some(match v {
            0 => CalcMode::Linear,
            1 => CalcMode::Discrete,
            2 => CalcMode::Paced,
            3 => CalcMode::Cubic,
            4 => CalcMode::CubicPaced,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AnimKind {
    Basic {
        from: Option<Value>,
        to: Option<Value>,
        by: Option<Value>,
    },
    Keyframe {
        values: Vec<Value>,
        /// Empty means evenly spaced.
        key_times: Vec<f64>,
        calc: CalcMode,
        /// Per segment; empty means linear.
        functions: Vec<TimingFunction>,
    },
    Group {
        children: Vec<Animation>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    /// `None` only for groups.
    pub key_path: Option<Prop>,
    pub timing: MediaTiming,
    /// `None` is linear pacing.
    pub function: Option<TimingFunction>,
    pub additive: bool,
    pub cumulative: bool,
    pub removed_on_completion: bool,
    pub kind: AnimKind,
}

impl Animation {
    pub fn basic(key_path: Prop, from: Option<Value>, to: Option<Value>) -> Animation {
        Animation {
            key_path: Some(key_path),
            timing: MediaTiming::default(),
            function: None,
            additive: false,
            cumulative: false,
            removed_on_completion: true,
            kind: AnimKind::Basic { from, to, by: None },
        }
    }

    pub fn keyframe(key_path: Prop, values: Vec<Value>) -> Animation {
        Animation {
            key_path: Some(key_path),
            timing: MediaTiming::default(),
            function: None,
            additive: false,
            cumulative: false,
            removed_on_completion: true,
            kind: AnimKind::Keyframe {
                values,
                key_times: Vec::new(),
                calc: CalcMode::Linear,
                functions: Vec::new(),
            },
        }
    }

    pub fn group(children: Vec<Animation>) -> Animation {
        Animation {
            key_path: None,
            timing: MediaTiming::default(),
            function: None,
            additive: false,
            cumulative: false,
            removed_on_completion: true,
            kind: AnimKind::Group { children },
        }
    }

    pub fn with_duration(mut self, d: f64) -> Self {
        self.timing.duration = d;
        self
    }

    pub fn phase(&self, t: f64) -> Phase {
        self.timing.phase(t, DEFAULT_DURATION)
    }

    /// True once the animation is over at parent time `t` and will be removed.
    pub fn finished(&self, t: f64) -> bool {
        self.removed_on_completion && matches!(self.phase(t), Phase::After(_))
    }

    /// A feature this animation uses and the core does not implement, if any.
    pub fn check(&self) -> Result<(), Unsupported> {
        if self.cumulative {
            return Err(unsupported::CUMULATIVE);
        }
        match &self.kind {
            AnimKind::Keyframe { calc, .. } => match calc {
                CalcMode::Linear | CalcMode::Discrete => Ok(()),
                _ => Err(unsupported::CALC_MODE),
            },
            AnimKind::Group { children } => children.iter().try_for_each(|c| c.check()),
            AnimKind::Basic { .. } => Ok(()),
        }
    }

    /// Applies this animation at parent time `t` to the current values of the layer.
    /// `get` reads the value under the animation, `set` writes the result.
    pub fn apply(&self, t: f64, props: &mut dyn PropAccess) {
        let progress = match self.phase(t) {
            Phase::Active(p) | Phase::After(Some(p)) => p,
            Phase::Before | Phase::After(None) => return,
        };
        let eased = match self.function {
            Some(f) => f.apply(progress),
            None => progress,
        };
        match &self.kind {
            AnimKind::Group { children } => {
                let d = self.timing.simple_duration(DEFAULT_DURATION);
                let local = eased * d;
                for c in children {
                    // A group clips its children to its own active time.
                    c.apply(local, props);
                }
            }
            AnimKind::Basic { from, to, by } => {
                let Some(key) = self.key_path else { return };
                let Some(cur) = read(props, key) else { return };
                let base = if self.additive {
                    zero_like(&cur)
                } else {
                    Some(cur.clone())
                };
                let Some(base) = base else { return };
                let (a, b) = match (from, to, by) {
                    (Some(f), Some(t), _) => (f.clone(), t.clone()),
                    (Some(f), None, Some(y)) => match f.add(y) {
                        Ok(b) => (f.clone(), b),
                        Err(_) => return,
                    },
                    (None, Some(t), Some(y)) => match t.add(&neg(y)) {
                        Ok(a) => (a, t.clone()),
                        Err(_) => return,
                    },
                    (Some(f), None, None) => (f.clone(), base.clone()),
                    (None, Some(t), None) => (base.clone(), t.clone()),
                    (None, None, Some(y)) => match base.add(y) {
                        Ok(b) => (base.clone(), b),
                        Err(_) => return,
                    },
                    (None, None, None) => return,
                };
                let Some(v) = mix(&a, &b, eased) else { return };
                finish(props, key, &cur, v, self.additive);
            }
            AnimKind::Keyframe {
                values,
                key_times,
                calc,
                functions,
            } => {
                let Some(key) = self.key_path else { return };
                let Some(cur) = read(props, key) else { return };
                let Some(v) = keyframe_value(values, key_times, *calc, functions, eased) else {
                    return;
                };
                finish(props, key, &cur, v, self.additive);
            }
        }
    }
}

/// Read/write access to one layer's presentation values.
pub trait PropAccess {
    fn get(&self, prop: Prop) -> Value;
    fn set(&mut self, prop: Prop, v: Value);
}

fn read(props: &dyn PropAccess, key: Prop) -> Option<Value> {
    let base = props.get(key.base());
    if key.base() == key {
        Some(base)
    } else {
        get_sub(key, &base)
    }
}

fn finish(props: &mut dyn PropAccess, key: Prop, cur: &Value, v: Value, additive: bool) {
    let v = if additive {
        match cur.add(&v) {
            Ok(s) => s,
            Err(_) => return,
        }
    } else {
        v
    };
    if key.base() == key {
        props.set(key, v);
    } else if let Value::Scalar(s) = v {
        let base = props.get(key.base());
        if let Some(nb) = set_sub(key, &base, s) {
            props.set(key.base(), nb);
        }
    }
}

fn mix(a: &Value, b: &Value, t: f64) -> Option<Value> {
    match a.interpolate(b, t) {
        Ok(v) => Some(v),
        // Values that cannot be interpolated switch halfway (hypothesis; to check on a Mac).
        Err(InterpError::Discrete) => Some(if t < 0.5 { a.clone() } else { b.clone() }),
        Err(InterpError::Mismatch) => None,
    }
}

fn zero_like(v: &Value) -> Option<Value> {
    use crate::geom::{Point, Rect, Size, Transform3D};
    Some(match v {
        Value::Scalar(_) => Value::Scalar(0.0),
        Value::Point(_) => Value::Point(Point::default()),
        Value::Size(_) => Value::Size(Size::default()),
        Value::Rect(_) => Value::Rect(Rect::default()),
        Value::Color(_) => Value::Color(crate::value::Color::CLEAR),
        Value::Transform(_) => Value::Transform(Transform3D::IDENTITY),
        _ => return None,
    })
}

fn neg(v: &Value) -> Value {
    use crate::geom::{Point, Rect, Size};
    match v {
        Value::Scalar(x) => Value::Scalar(-x),
        Value::Point(p) => Value::Point(Point::new(-p.x, -p.y)),
        Value::Size(s) => Value::Size(Size::new(-s.width, -s.height)),
        Value::Rect(r) => Value::Rect(Rect::new(
            -r.origin.x,
            -r.origin.y,
            -r.size.width,
            -r.size.height,
        )),
        other => other.clone(),
    }
}

fn keyframe_value(
    values: &[Value],
    key_times: &[f64],
    calc: CalcMode,
    functions: &[TimingFunction],
    p: f64,
) -> Option<Value> {
    let n = values.len();
    if n == 0 {
        return None;
    }
    match calc {
        CalcMode::Discrete => {
            // keyTimes has n + 1 entries (or n); default: each value for 1/n.
            let idx = if key_times.len() >= n {
                let mut i = 0;
                while i + 1 < n && p >= key_times[i + 1] {
                    i += 1;
                }
                i
            } else {
                let i = crate::math::floor(p * n as f64) as usize;
                i.min(n - 1)
            };
            Some(values[idx].clone())
        }
        CalcMode::Linear => {
            if n == 1 {
                return Some(values[0].clone());
            }
            let kt = |i: usize| -> f64 {
                if key_times.len() == n {
                    key_times[i]
                } else {
                    i as f64 / (n - 1) as f64
                }
            };
            if p <= kt(0) {
                return Some(values[0].clone());
            }
            if p >= kt(n - 1) {
                return Some(values[n - 1].clone());
            }
            let mut i = 0;
            while i + 2 < n && p >= kt(i + 1) {
                i += 1;
            }
            let span = kt(i + 1) - kt(i);
            let mut local = if span > 0.0 { (p - kt(i)) / span } else { 1.0 };
            if let Some(f) = functions.get(i) {
                local = f.apply(local);
            }
            mix(&values[i], &values[i + 1], local)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Point;
    use alloc::collections::BTreeMap;
    use alloc::vec;

    struct Map(BTreeMap<Prop, Value>);
    impl PropAccess for Map {
        fn get(&self, p: Prop) -> Value {
            self.0
                .get(&p)
                .cloned()
                .unwrap_or_else(|| crate::layer::default_value(p))
        }
        fn set(&mut self, p: Prop, v: Value) {
            self.0.insert(p, v);
        }
    }

    fn opacity_at(a: &Animation, t: f64, model: f64) -> f64 {
        let mut m = Map(BTreeMap::new());
        m.set(Prop::Opacity, Value::Scalar(model));
        a.apply(t, &mut m);
        m.get(Prop::Opacity).as_scalar().unwrap()
    }

    #[test]
    fn basic_from_to_by() {
        let mut a = Animation::basic(
            Prop::Opacity,
            Some(Value::Scalar(0.0)),
            Some(Value::Scalar(1.0)),
        )
        .with_duration(1.0);
        assert_eq!(opacity_at(&a, 0.25, 0.7), 0.25);
        assert_eq!(opacity_at(&a, 2.0, 0.7), 0.7); // removed: model shows
        a.kind = AnimKind::Basic {
            from: None,
            to: Some(Value::Scalar(1.0)),
            by: None,
        };
        assert_eq!(opacity_at(&a, 0.5, 0.0), 0.5);
        a.kind = AnimKind::Basic {
            from: None,
            to: None,
            by: Some(Value::Scalar(0.5)),
        };
        assert!((opacity_at(&a, 0.5, 0.2) - 0.45).abs() < 1e-12);
        a.additive = true;
        a.kind = AnimKind::Basic {
            from: Some(Value::Scalar(0.0)),
            to: Some(Value::Scalar(0.2)),
            by: None,
        };
        assert!((opacity_at(&a, 0.5, 0.5) - 0.6).abs() < 1e-12);
    }

    #[test]
    fn keyframes_linear_discrete() {
        let mut a = Animation::keyframe(
            Prop::Opacity,
            vec![Value::Scalar(0.0), Value::Scalar(1.0), Value::Scalar(0.0)],
        )
        .with_duration(1.0);
        assert_eq!(opacity_at(&a, 0.25, 9.0), 0.5);
        assert_eq!(opacity_at(&a, 0.75, 9.0), 0.5);
        if let AnimKind::Keyframe {
            key_times, calc, ..
        } = &mut a.kind
        {
            *key_times = vec![0.0, 0.8, 1.0];
            *calc = CalcMode::Linear;
        }
        assert!((opacity_at(&a, 0.4, 9.0) - 0.5).abs() < 1e-12);
        if let AnimKind::Keyframe {
            key_times, calc, ..
        } = &mut a.kind
        {
            key_times.clear();
            *calc = CalcMode::Discrete;
        }
        assert_eq!(opacity_at(&a, 0.3, 9.0), 0.0);
        assert_eq!(opacity_at(&a, 0.4, 9.0), 1.0);
        assert_eq!(opacity_at(&a, 0.9, 9.0), 0.0);
    }

    #[test]
    fn group_and_subkeys() {
        let mut child = Animation::basic(
            Prop::PositionX,
            Some(Value::Scalar(0.0)),
            Some(Value::Scalar(10.0)),
        )
        .with_duration(1.0);
        child.timing.begin_time = 1.0;
        let g = Animation::group(vec![child]).with_duration(2.0);
        let mut m = Map(BTreeMap::new());
        m.set(Prop::Position, Value::Point(Point::new(50.0, 7.0)));
        g.apply(1.5, &mut m);
        assert_eq!(m.get(Prop::Position), Value::Point(Point::new(5.0, 7.0)));
        let mut m2 = Map(BTreeMap::new());
        m2.set(Prop::Position, Value::Point(Point::new(50.0, 7.0)));
        g.apply(0.5, &mut m2);
        assert_eq!(m2.get(Prop::Position), Value::Point(Point::new(50.0, 7.0)));
    }

    #[test]
    fn unsupported_features_are_named() {
        let mut a = Animation::keyframe(Prop::Opacity, vec![]);
        if let AnimKind::Keyframe { calc, .. } = &mut a.kind {
            *calc = CalcMode::Paced;
        }
        assert_eq!(a.check(), Err(unsupported::CALC_MODE));
        let mut b = Animation::basic(Prop::Opacity, None, None);
        b.cumulative = true;
        assert_eq!(
            Animation::group(vec![b]).check(),
            Err(unsupported::CUMULATIVE)
        );
    }
}
