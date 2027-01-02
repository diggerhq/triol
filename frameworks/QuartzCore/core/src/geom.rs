//! CGPoint, CGSize, CGRect, CGAffineTransform and CATransform3D stand-ins with the
//! public field order and conventions. CATransform3D uses row vectors:
//! `x' = x*m11 + y*m21 + z*m31 + m41` (translation lives in m41, m42, m43).

use crate::math;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub origin: Point,
    pub size: Size,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Point { x, y }
    }
}

impl Size {
    pub const fn new(width: f64, height: f64) -> Self {
        Size { width, height }
    }
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Rect {
            origin: Point { x, y },
            size: Size {
                width: w,
                height: h,
            },
        }
    }
    pub fn min_x(&self) -> f64 {
        self.origin.x
    }
    pub fn min_y(&self) -> f64 {
        self.origin.y
    }
    pub fn max_x(&self) -> f64 {
        self.origin.x + self.size.width
    }
    pub fn max_y(&self) -> f64 {
        self.origin.y + self.size.height
    }
}

/// CGAffineTransform: `x' = a*x + c*y + tx`, `y' = b*x + d*y + ty`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub tx: f64,
    pub ty: f64,
}

impl Affine {
    pub const IDENTITY: Affine = Affine {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    };
    pub fn translate(tx: f64, ty: f64) -> Affine {
        Affine {
            tx,
            ty,
            ..Affine::IDENTITY
        }
    }
    pub fn scale(sx: f64, sy: f64) -> Affine {
        Affine {
            a: sx,
            d: sy,
            ..Affine::IDENTITY
        }
    }
    /// `self` first, then `t` (CGAffineTransformConcat(self, t)).
    pub fn then(&self, t: &Affine) -> Affine {
        Affine {
            a: self.a * t.a + self.b * t.c,
            b: self.a * t.b + self.b * t.d,
            c: self.c * t.a + self.d * t.c,
            d: self.c * t.b + self.d * t.d,
            tx: self.tx * t.a + self.ty * t.c + t.tx,
            ty: self.tx * t.b + self.ty * t.d + t.ty,
        }
    }
    pub fn apply(&self, p: Point) -> Point {
        Point::new(
            self.a * p.x + self.c * p.y + self.tx,
            self.b * p.x + self.d * p.y + self.ty,
        )
    }
    pub fn det(&self) -> f64 {
        self.a * self.d - self.b * self.c
    }
    pub fn invert(&self) -> Option<Affine> {
        let det = self.det();
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        let a = self.d / det;
        let b = -self.b / det;
        let c = -self.c / det;
        let d = self.a / det;
        Some(Affine {
            a,
            b,
            c,
            d,
            tx: -(self.tx * a + self.ty * c),
            ty: -(self.tx * b + self.ty * d),
        })
    }
    /// Axis-aligned bounds of `r` after the transform.
    pub fn bounds_of(&self, r: &Rect) -> Rect {
        let pts = [
            self.apply(Point::new(r.min_x(), r.min_y())),
            self.apply(Point::new(r.max_x(), r.min_y())),
            self.apply(Point::new(r.min_x(), r.max_y())),
            self.apply(Point::new(r.max_x(), r.max_y())),
        ];
        let mut x0 = pts[0].x;
        let mut y0 = pts[0].y;
        let mut x1 = x0;
        let mut y1 = y0;
        for p in &pts[1..] {
            x0 = x0.min(p.x);
            y0 = y0.min(p.y);
            x1 = x1.max(p.x);
            y1 = y1.max(p.y);
        }
        Rect::new(x0, y0, x1 - x0, y1 - y0)
    }
}

/// CATransform3D, fields in the public order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform3D {
    pub m: [[f64; 4]; 4],
}

impl Default for Transform3D {
    fn default() -> Self {
        Transform3D::IDENTITY
    }
}

impl Transform3D {
    pub const IDENTITY: Transform3D = Transform3D {
        m: [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ],
    };

    pub fn is_identity(&self) -> bool {
        *self == Transform3D::IDENTITY
    }

    /// CATransform3DMakeTranslation.
    pub fn translation(tx: f64, ty: f64, tz: f64) -> Self {
        let mut t = Self::IDENTITY;
        t.m[3][0] = tx;
        t.m[3][1] = ty;
        t.m[3][2] = tz;
        t
    }

    /// CATransform3DMakeScale.
    pub fn scale(sx: f64, sy: f64, sz: f64) -> Self {
        let mut t = Self::IDENTITY;
        t.m[0][0] = sx;
        t.m[1][1] = sy;
        t.m[2][2] = sz;
        t
    }

    /// CATransform3DMakeRotation: `angle` radians about (x, y, z); a zero axis gives identity.
    /// About +z a positive angle turns +x towards +y.
    pub fn rotation(angle: f64, x: f64, y: f64, z: f64) -> Self {
        let len = math::sqrt(x * x + y * y + z * z);
        if len == 0.0 {
            return Self::IDENTITY;
        }
        let (x, y, z) = (x / len, y / len, z / len);
        let (s, c) = math::sin_cos(angle);
        let k = 1.0 - c;
        // Row-vector form: the transpose of the column-vector Rodrigues matrix.
        Transform3D {
            m: [
                [c + k * x * x, k * x * y + s * z, k * x * z - s * y, 0.0],
                [k * x * y - s * z, c + k * y * y, k * y * z + s * x, 0.0],
                [k * x * z + s * y, k * y * z - s * x, c + k * z * z, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
        }
    }

    /// CATransform3DConcat(a, b): `a` first, then `b`.
    pub fn concat(&self, b: &Transform3D) -> Transform3D {
        let mut r = [[0.0; 4]; 4];
        for (i, row) in r.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell = (0..4).map(|k| self.m[i][k] * b.m[k][j]).sum();
            }
        }
        Transform3D { m: r }
    }

    /// The flattened 2D map of the layer plane (z = 0), or `None` with a perspective term.
    pub fn to_affine(&self) -> Option<Affine> {
        let m = &self.m;
        if m[0][3] != 0.0 || m[1][3] != 0.0 || m[3][3] == 0.0 {
            return None;
        }
        let w = m[3][3];
        Some(Affine {
            a: m[0][0] / w,
            b: m[0][1] / w,
            c: m[1][0] / w,
            d: m[1][1] / w,
            tx: m[3][0] / w,
            ty: m[3][1] / w,
        })
    }

    pub fn from_affine(t: &Affine) -> Self {
        let mut r = Self::IDENTITY;
        r.m[0][0] = t.a;
        r.m[0][1] = t.b;
        r.m[1][0] = t.c;
        r.m[1][1] = t.d;
        r.m[3][0] = t.tx;
        r.m[3][1] = t.ty;
        r
    }

    /// True when the matrix only moves points within the z = 0 plane.
    pub fn is_planar(&self) -> bool {
        let m = &self.m;
        m[0][2] == 0.0
            && m[1][2] == 0.0
            && m[0][3] == 0.0
            && m[1][3] == 0.0
            && m[2][0] == 0.0
            && m[2][1] == 0.0
            && m[2][3] == 0.0
            && m[3][3] == 1.0
    }
}

/// A 2D decomposition (translate, rotate, skew, scale), used to interpolate transforms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Decomposed {
    pub tx: f64,
    pub ty: f64,
    pub sx: f64,
    pub sy: f64,
    pub angle: f64,
    pub skew: f64,
}

impl Decomposed {
    /// `m = scale(sx, sy) * skewX(skew) * rotate(angle) * translate` in row-vector order.
    pub fn of(t: &Affine) -> Decomposed {
        let (a, b, c, d) = (t.a, t.b, t.c, t.d);
        let mut sx = math::sqrt(a * a + b * b);
        let (mut ra, mut rb) = if sx != 0.0 {
            (a / sx, b / sx)
        } else {
            (1.0, 0.0)
        };
        let mut skew = ra * c + rb * d;
        let mut rc = c - ra * skew;
        let mut rd = d - rb * skew;
        let sy = math::sqrt(rc * rc + rd * rd);
        if sy != 0.0 {
            rc /= sy;
            rd /= sy;
            skew /= sy;
        }
        if ra * rd - rb * rc < 0.0 {
            // Reflection: fold it into a negative x scale.
            sx = -sx;
            ra = -ra;
            rb = -rb;
            skew = -skew;
        }
        let _ = rc;
        Decomposed {
            tx: t.tx,
            ty: t.ty,
            sx,
            sy,
            angle: math::atan2(rb, ra),
            skew,
        }
    }

    pub fn compose(&self) -> Affine {
        let (s, c) = math::sin_cos(self.angle);
        // rows: [sx, 0] then skew row [skew*sy... ] built as S * K * R.
        let r = Affine {
            a: c,
            b: s,
            c: -s,
            d: c,
            tx: 0.0,
            ty: 0.0,
        };
        let k = Affine {
            a: 1.0,
            b: 0.0,
            c: self.skew,
            d: 1.0,
            tx: 0.0,
            ty: 0.0,
        };
        let sc = Affine::scale(self.sx, self.sy);
        let mut m = sc.then(&k).then(&r);
        m.tx = self.tx;
        m.ty = self.ty;
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: &Affine, b: &Affine) -> bool {
        (a.a - b.a).abs() < 1e-9
            && (a.b - b.b).abs() < 1e-9
            && (a.c - b.c).abs() < 1e-9
            && (a.d - b.d).abs() < 1e-9
            && (a.tx - b.tx).abs() < 1e-9
            && (a.ty - b.ty).abs() < 1e-9
    }

    #[test]
    fn rotation_about_z_matches_public_layout() {
        let r = Transform3D::rotation(0.5, 0.0, 0.0, 1.0);
        assert!((r.m[0][0] - 0.5f64.cos()).abs() < 1e-15);
        assert!((r.m[0][1] - 0.5f64.sin()).abs() < 1e-15);
        assert!((r.m[1][0] + 0.5f64.sin()).abs() < 1e-15);
        let p = r.to_affine().unwrap().apply(Point::new(1.0, 0.0));
        assert!((p.y - 0.5f64.sin()).abs() < 1e-15);
        assert!(r.is_planar());
        assert!(!Transform3D::rotation(0.5, 1.0, 0.0, 0.0).is_planar());
    }

    #[test]
    fn concat_order_is_first_then_second() {
        let t = Transform3D::scale(2.0, 2.0, 1.0).concat(&Transform3D::translation(10.0, 0.0, 0.0));
        let p = t.to_affine().unwrap().apply(Point::new(1.0, 1.0));
        assert_eq!(p, Point::new(12.0, 2.0));
    }

    #[test]
    fn decompose_round_trips() {
        let cases = [
            Affine::IDENTITY,
            Transform3D::rotation(2.0, 0.0, 0.0, 1.0)
                .to_affine()
                .unwrap(),
            Affine::scale(-2.0, 3.0).then(&Affine::translate(4.0, 5.0)),
            Affine {
                a: 1.0,
                b: 0.3,
                c: 0.7,
                d: 1.2,
                tx: 3.0,
                ty: -1.0,
            },
        ];
        for m in cases {
            assert!(close(&Decomposed::of(&m).compose(), &m), "{m:?}");
        }
    }

    #[test]
    fn inverse() {
        let m = Affine {
            a: 1.0,
            b: 0.3,
            c: 0.7,
            d: 1.2,
            tx: 3.0,
            ty: -1.0,
        };
        assert!(close(&m.then(&m.invert().unwrap()), &Affine::IDENTITY));
        assert!(Affine::scale(0.0, 1.0).invert().is_none());
    }
}
