//! The few float functions the core needs, without `std` or `libm`, so results
//! are identical on the host and in the guest.

pub const PI: f64 = core::f64::consts::PI;

pub fn floor(x: f64) -> f64 {
    if !x.is_finite() || x.abs() >= 4.5e15 {
        return x;
    }
    let t = x as i64 as f64;
    if t > x {
        t - 1.0
    } else {
        t
    }
}

pub fn round(x: f64) -> f64 {
    floor(x + 0.5)
}

pub fn ceil(x: f64) -> f64 {
    -floor(-x)
}

pub fn abs(x: f64) -> f64 {
    if x < 0.0 {
        -x
    } else {
        x
    }
}

pub fn clamp(x: f64, lo: f64, hi: f64) -> f64 {
    if x < lo {
        lo
    } else if x > hi {
        hi
    } else {
        x
    }
}

/// Newton iteration from a power-of-two estimate; exact enough for geometry.
pub fn sqrt(x: f64) -> f64 {
    if x <= 0.0 || !x.is_finite() {
        return if x == 0.0 || x.is_infinite() { x } else { 0.0 };
    }
    let bits = x.to_bits();
    let mut g = f64::from_bits((bits >> 1) + (1023u64 << 51));
    for _ in 0..6 {
        g = 0.5 * (g + x / g);
    }
    g
}

/// sin and cos by reduction to [-pi/4, pi/4] and Taylor series to x^17 (error < 1e-15).
pub fn sin_cos(x: f64) -> (f64, f64) {
    if !x.is_finite() {
        return (f64::NAN, f64::NAN);
    }
    let q = round(x / (PI / 2.0));
    let r = x - q * (PI / 2.0);
    let r2 = r * r;
    let mut s = r;
    let mut c = 1.0;
    let mut term_s = r;
    let mut term_c = 1.0;
    let mut n = 1.0;
    for _ in 0..8 {
        term_s *= -r2 / ((n + 1.0) * (n + 2.0));
        term_c *= -r2 / (n * (n + 1.0));
        s += term_s;
        c += term_c;
        n += 2.0;
    }
    match (q as i64).rem_euclid(4) {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    }
}

/// atan2 via atan on [0, 1] with argument halving; used only to decompose transforms.
pub fn atan2(y: f64, x: f64) -> f64 {
    if x == 0.0 && y == 0.0 {
        return 0.0;
    }
    let ax = abs(x);
    let ay = abs(y);
    let (t, swap) = if ay > ax {
        (ax / ay, true)
    } else {
        (ay / ax, false)
    };
    let mut a = atan01(t);
    if swap {
        a = PI / 2.0 - a;
    }
    if x < 0.0 {
        a = PI - a;
    }
    if y < 0.0 {
        -a
    } else {
        a
    }
}

fn atan01(t: f64) -> f64 {
    // atan(t) = 2 atan(t / (1 + sqrt(1 + t^2))), twice, then the series.
    let mut t = t;
    let mut k = 1.0;
    for _ in 0..2 {
        t /= 1.0 + sqrt(1.0 + t * t);
        k *= 2.0;
    }
    let t2 = t * t;
    let mut sum = 0.0;
    let mut p = t;
    let mut n = 1.0;
    for i in 0..14 {
        let term = p / n;
        sum += if i % 2 == 0 { term } else { -term };
        p *= t2;
        n += 2.0;
    }
    k * sum
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trig_matches_std() {
        let mut x = -20.0;
        while x < 20.0 {
            let (s, c) = sin_cos(x);
            assert!((s - x.sin()).abs() < 1e-13, "sin {x}");
            assert!((c - x.cos()).abs() < 1e-13, "cos {x}");
            x += 0.0137;
        }
        for &(y, xx) in &[
            (1.0, 2.0),
            (-3.0, 0.5),
            (0.2, -4.0),
            (-1.0, -1.0),
            (5.0, 0.0),
        ] {
            assert!((atan2(y, xx) - f64::atan2(y, xx)).abs() < 1e-12);
        }
        for &v in &[0.0, 1e-9, 0.5, 2.0, 1e12] {
            assert!((sqrt(v) - v.sqrt()).abs() <= 1e-12 * v.sqrt().max(1.0));
        }
        assert_eq!(floor(-0.5), -1.0);
        assert_eq!(round(2.5), 3.0);
    }
}
