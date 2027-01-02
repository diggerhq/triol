//! Layer property keys and the values they carry, with interpolation.

use alloc::string::String;
use alloc::vec::Vec;

use crate::geom::{Affine, Decomposed, Point, Rect, Size, Transform3D};
use crate::layer::PathEl;
use crate::math;

/// A CGColor in sRGB with straight (not premultiplied) alpha, components 0..=1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Color {
    pub const CLEAR: Color = Color::rgba(0.0, 0.0, 0.0, 0.0);
    pub const BLACK: Color = Color::rgba(0.0, 0.0, 0.0, 1.0);
    pub const fn rgba(r: f64, g: f64, b: f64, a: f64) -> Color {
        Color { r, g, b, a }
    }
    fn lerp(&self, o: &Color, t: f64) -> Color {
        Color::rgba(
            lerp(self.r, o.r, t),
            lerp(self.g, o.g, t),
            lerp(self.b, o.b, t),
            lerp(self.a, o.a, t),
        )
    }
}

pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Animatable and non-animatable layer properties, by their public key path.
/// The discriminant is the wire id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u16)]
pub enum Prop {
    Bounds = 1,
    Position = 2,
    ZPosition = 3,
    AnchorPoint = 4,
    Transform = 5,
    SublayerTransform = 6,
    Opacity = 7,
    Hidden = 8,
    BackgroundColor = 9,
    BorderWidth = 10,
    BorderColor = 11,
    CornerRadius = 12,
    MasksToBounds = 13,
    GeometryFlipped = 14,
    Contents = 15,
    ShadowOpacity = 16,
    Speed = 17,
    TimeOffset = 18,
    BeginTime = 19,
    // CAShapeLayer
    Path = 40,
    FillColor = 41,
    StrokeColor = 42,
    LineWidth = 43,
    StrokeStart = 44,
    StrokeEnd = 45,
    FillRule = 46,
    // CAGradientLayer
    Colors = 60,
    Locations = 61,
    StartPoint = 62,
    EndPoint = 63,
    GradientType = 64,
    // CATextLayer
    String = 80,
    FontSize = 81,
    ForegroundColor = 82,
    AlignmentMode = 83,
    // Animation-only sub-key paths
    TransformRotationZ = 100,
    TransformScale = 101,
    TransformScaleX = 102,
    TransformScaleY = 103,
    TransformTranslationX = 104,
    TransformTranslationY = 105,
    PositionX = 106,
    PositionY = 107,
}

const NAMES: &[(Prop, &str)] = &[
    (Prop::Bounds, "bounds"),
    (Prop::Position, "position"),
    (Prop::ZPosition, "zPosition"),
    (Prop::AnchorPoint, "anchorPoint"),
    (Prop::Transform, "transform"),
    (Prop::SublayerTransform, "sublayerTransform"),
    (Prop::Opacity, "opacity"),
    (Prop::Hidden, "hidden"),
    (Prop::BackgroundColor, "backgroundColor"),
    (Prop::BorderWidth, "borderWidth"),
    (Prop::BorderColor, "borderColor"),
    (Prop::CornerRadius, "cornerRadius"),
    (Prop::MasksToBounds, "masksToBounds"),
    (Prop::GeometryFlipped, "geometryFlipped"),
    (Prop::Contents, "contents"),
    (Prop::ShadowOpacity, "shadowOpacity"),
    (Prop::Speed, "speed"),
    (Prop::TimeOffset, "timeOffset"),
    (Prop::BeginTime, "beginTime"),
    (Prop::Path, "path"),
    (Prop::FillColor, "fillColor"),
    (Prop::StrokeColor, "strokeColor"),
    (Prop::LineWidth, "lineWidth"),
    (Prop::StrokeStart, "strokeStart"),
    (Prop::StrokeEnd, "strokeEnd"),
    (Prop::FillRule, "fillRule"),
    (Prop::Colors, "colors"),
    (Prop::Locations, "locations"),
    (Prop::StartPoint, "startPoint"),
    (Prop::EndPoint, "endPoint"),
    (Prop::GradientType, "type"),
    (Prop::String, "string"),
    (Prop::FontSize, "fontSize"),
    (Prop::ForegroundColor, "foregroundColor"),
    (Prop::AlignmentMode, "alignmentMode"),
    (Prop::TransformRotationZ, "transform.rotation.z"),
    (Prop::TransformRotationZ, "transform.rotation"),
    (Prop::TransformScale, "transform.scale"),
    (Prop::TransformScaleX, "transform.scale.x"),
    (Prop::TransformScaleY, "transform.scale.y"),
    (Prop::TransformTranslationX, "transform.translation.x"),
    (Prop::TransformTranslationY, "transform.translation.y"),
    (Prop::PositionX, "position.x"),
    (Prop::PositionY, "position.y"),
];

impl Prop {
    pub fn from_key_path(s: &str) -> Option<Prop> {
        NAMES.iter().find(|(_, n)| *n == s).map(|(p, _)| *p)
    }
    pub fn key_path(self) -> &'static str {
        NAMES
            .iter()
            .find(|(p, _)| *p == self)
            .map(|(_, n)| *n)
            .unwrap_or("?")
    }
    pub fn from_wire(v: u16) -> Option<Prop> {
        NAMES.iter().find(|(p, _)| *p as u16 == v).map(|(p, _)| *p)
    }
    /// The stored property an animation on this key path modifies.
    pub fn base(self) -> Prop {
        match self {
            Prop::TransformRotationZ
            | Prop::TransformScale
            | Prop::TransformScaleX
            | Prop::TransformScaleY
            | Prop::TransformTranslationX
            | Prop::TransformTranslationY => Prop::Transform,
            Prop::PositionX | Prop::PositionY => Prop::Position,
            p => p,
        }
    }
    /// Whether a model change gets an implicit animation (the CALayer default actions).
    pub fn implicitly_animated(self) -> bool {
        !matches!(
            self,
            Prop::Speed
                | Prop::TimeOffset
                | Prop::BeginTime
                | Prop::MasksToBounds
                | Prop::GeometryFlipped
                | Prop::FillRule
                | Prop::GradientType
                | Prop::String
                | Prop::AlignmentMode
        ) && (self as u16) < 100
    }
}

/// Enumerated string constants (fill rule, gradient type, alignment).
pub mod consts {
    pub const FILL_NONZERO: u8 = 0;
    pub const FILL_EVEN_ODD: u8 = 1;
    pub const GRADIENT_AXIAL: u8 = 0;
    pub const GRADIENT_RADIAL: u8 = 1;
    pub const GRADIENT_CONIC: u8 = 2;
    pub const ALIGN_NATURAL: u8 = 0;
    pub const ALIGN_LEFT: u8 = 1;
    pub const ALIGN_RIGHT: u8 = 2;
    pub const ALIGN_CENTER: u8 = 3;
    pub const ALIGN_JUSTIFIED: u8 = 4;
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Scalar(f64),
    Bool(bool),
    Point(Point),
    Size(Size),
    Rect(Rect),
    Color(Color),
    /// `None` is nil (no colour).
    OptColor(Option<Color>),
    Transform(Transform3D),
    Path(Option<Vec<PathEl>>),
    Colors(Vec<Color>),
    Scalars(Vec<f64>),
    /// A contents image id registered with the render server, 0 = nil.
    Image(u32),
    Text(String),
    Enum(u8),
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum InterpError {
    /// Values of different kinds or shapes.
    Mismatch,
    /// The kind cannot be interpolated; callers switch values discretely.
    Discrete,
}

impl Value {
    pub fn as_scalar(&self) -> Option<f64> {
        match self {
            Value::Scalar(v) => Some(*v),
            _ => None,
        }
    }

    /// Linear interpolation `a + (b - a) * t` in the value's own space.
    pub fn interpolate(&self, b: &Value, t: f64) -> Result<Value, InterpError> {
        use Value::*;
        Ok(match (self, b) {
            (Scalar(x), Scalar(y)) => Scalar(lerp(*x, *y, t)),
            (Point(p), Point(q)) => Point(crate::geom::Point::new(
                lerp(p.x, q.x, t),
                lerp(p.y, q.y, t),
            )),
            (Size(p), Size(q)) => Size(crate::geom::Size::new(
                lerp(p.width, q.width, t),
                lerp(p.height, q.height, t),
            )),
            (Rect(p), Rect(q)) => Rect(crate::geom::Rect::new(
                lerp(p.origin.x, q.origin.x, t),
                lerp(p.origin.y, q.origin.y, t),
                lerp(p.size.width, q.size.width, t),
                lerp(p.size.height, q.size.height, t),
            )),
            (Color(p), Color(q)) => Color(p.lerp(q, t)),
            (OptColor(p), OptColor(q)) => {
                // nil animates as transparent black.
                let p = p.unwrap_or(crate::value::Color::CLEAR);
                let q = q.unwrap_or(crate::value::Color::CLEAR);
                OptColor(Some(p.lerp(&q, t)))
            }
            (Transform(p), Transform(q)) => Transform(interp_transform(p, q, t)?),
            (Colors(p), Colors(q)) if p.len() == q.len() => {
                Colors(p.iter().zip(q).map(|(x, y)| x.lerp(y, t)).collect())
            }
            (Scalars(p), Scalars(q)) if p.len() == q.len() => {
                Scalars(p.iter().zip(q).map(|(x, y)| lerp(*x, *y, t)).collect())
            }
            (Path(Some(p)), Path(Some(q))) => Path(Some(interp_path(p, q, t)?)),
            (Bool(_), Bool(_))
            | (Image(_), Image(_))
            | (Text(_), Text(_))
            | (Enum(_), Enum(_))
            | (Path(_), Path(_)) => return Err(InterpError::Discrete),
            _ => return Err(InterpError::Mismatch),
        })
    }

    /// `self + d` for additive animations and `byValue`.
    pub fn add(&self, d: &Value) -> Result<Value, InterpError> {
        use Value::*;
        Ok(match (self, d) {
            (Scalar(x), Scalar(y)) => Scalar(x + y),
            (Point(p), Point(q)) => Point(crate::geom::Point::new(p.x + q.x, p.y + q.y)),
            (Size(p), Size(q)) => Size(crate::geom::Size::new(
                p.width + q.width,
                p.height + q.height,
            )),
            (Rect(p), Rect(q)) => Rect(crate::geom::Rect::new(
                p.origin.x + q.origin.x,
                p.origin.y + q.origin.y,
                p.size.width + q.size.width,
                p.size.height + q.size.height,
            )),
            (Color(p), Color(q)) => Color(crate::value::Color::rgba(
                p.r + q.r,
                p.g + q.g,
                p.b + q.b,
                p.a + q.a,
            )),
            (Transform(p), Transform(q)) => Transform(q.concat(p)),
            _ => return Err(InterpError::Discrete),
        })
    }
}

fn interp_transform(p: &Transform3D, q: &Transform3D, t: f64) -> Result<Transform3D, InterpError> {
    let (Some(a), Some(b)) = (p.to_affine(), q.to_affine()) else {
        return Err(InterpError::Discrete);
    };
    if !p.is_planar() || !q.is_planar() {
        return Err(InterpError::Discrete);
    }
    let da = Decomposed::of(&a);
    let db = Decomposed::of(&b);
    // Shortest way round (hypothesis; to check against Mac captures).
    let mut d_angle = db.angle - da.angle;
    if d_angle > math::PI {
        d_angle -= 2.0 * math::PI;
    } else if d_angle < -math::PI {
        d_angle += 2.0 * math::PI;
    }
    let r = Decomposed {
        tx: lerp(da.tx, db.tx, t),
        ty: lerp(da.ty, db.ty, t),
        sx: lerp(da.sx, db.sx, t),
        sy: lerp(da.sy, db.sy, t),
        angle: da.angle + d_angle * t,
        skew: lerp(da.skew, db.skew, t),
    };
    Ok(Transform3D::from_affine(&r.compose()))
}

fn interp_path(p: &[PathEl], q: &[PathEl], t: f64) -> Result<Vec<PathEl>, InterpError> {
    if p.len() != q.len() {
        return Err(InterpError::Discrete);
    }
    let lp = |a: &Point, b: &Point| Point::new(lerp(a.x, b.x, t), lerp(a.y, b.y, t));
    p.iter()
        .zip(q)
        .map(|(a, b)| match (a, b) {
            (PathEl::Move(x), PathEl::Move(y)) => Ok(PathEl::Move(lp(x, y))),
            (PathEl::Line(x), PathEl::Line(y)) => Ok(PathEl::Line(lp(x, y))),
            (PathEl::Quad(x1, x2), PathEl::Quad(y1, y2)) => {
                Ok(PathEl::Quad(lp(x1, y1), lp(x2, y2)))
            }
            (PathEl::Cubic(x1, x2, x3), PathEl::Cubic(y1, y2, y3)) => {
                Ok(PathEl::Cubic(lp(x1, y1), lp(x2, y2), lp(x3, y3)))
            }
            (PathEl::Close, PathEl::Close) => Ok(PathEl::Close),
            _ => Err(InterpError::Discrete),
        })
        .collect()
}

/// Sub-key-path helpers: read and write one component of a stored value.
pub fn get_sub(prop: Prop, base: &Value) -> Option<Value> {
    match (prop, base) {
        (Prop::PositionX, Value::Point(p)) => Some(Value::Scalar(p.x)),
        (Prop::PositionY, Value::Point(p)) => Some(Value::Scalar(p.y)),
        (_, Value::Transform(m)) => {
            let d = Decomposed::of(&m.to_affine()?);
            Some(Value::Scalar(match prop {
                Prop::TransformRotationZ => d.angle,
                Prop::TransformScale | Prop::TransformScaleX => d.sx,
                Prop::TransformScaleY => d.sy,
                Prop::TransformTranslationX => d.tx,
                Prop::TransformTranslationY => d.ty,
                _ => return None,
            }))
        }
        _ => None,
    }
}

pub fn set_sub(prop: Prop, base: &Value, v: f64) -> Option<Value> {
    match (prop, base) {
        (Prop::PositionX, Value::Point(p)) => Some(Value::Point(Point::new(v, p.y))),
        (Prop::PositionY, Value::Point(p)) => Some(Value::Point(Point::new(p.x, v))),
        (_, Value::Transform(m)) => {
            let mut d = Decomposed::of(&m.to_affine()?);
            match prop {
                Prop::TransformRotationZ => d.angle = v,
                Prop::TransformScale => {
                    d.sx = v;
                    d.sy = v;
                }
                Prop::TransformScaleX => d.sx = v,
                Prop::TransformScaleY => d.sy = v,
                Prop::TransformTranslationX => d.tx = v,
                Prop::TransformTranslationY => d.ty = v,
                _ => return None,
            }
            Some(Value::Transform(Transform3D::from_affine(&d.compose())))
        }
        _ => None,
    }
}

/// Used by the renderer: a transform for the affine part only.
pub fn affine_of(v: &Value) -> Option<Affine> {
    match v {
        Value::Transform(t) => t.to_affine(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_paths_round_trip() {
        for (p, n) in NAMES {
            assert_eq!(Prop::from_key_path(n), Some(*p));
            assert_eq!(Prop::from_wire(*p as u16), Some(*p));
        }
        assert_eq!(Prop::from_key_path("nope"), None);
    }

    #[test]
    fn transform_interpolation_rotates_not_shears() {
        let a = Transform3D::IDENTITY;
        let b = Transform3D::rotation(math::PI / 2.0, 0.0, 0.0, 1.0);
        let Value::Transform(m) = Value::Transform(a)
            .interpolate(&Value::Transform(b), 0.5)
            .unwrap()
        else {
            panic!()
        };
        let want = Transform3D::rotation(math::PI / 4.0, 0.0, 0.0, 1.0);
        for i in 0..4 {
            for j in 0..4 {
                assert!((m.m[i][j] - want.m[i][j]).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn nil_color_animates_as_clear() {
        let v = Value::OptColor(None)
            .interpolate(&Value::OptColor(Some(Color::rgba(1.0, 0.0, 0.0, 1.0))), 0.5)
            .unwrap();
        assert_eq!(v, Value::OptColor(Some(Color::rgba(0.5, 0.0, 0.0, 0.5))));
    }

    #[test]
    fn sub_keys() {
        let t = Value::Transform(Transform3D::rotation(0.3, 0.0, 0.0, 1.0));
        let Some(Value::Scalar(a)) = get_sub(Prop::TransformRotationZ, &t) else {
            panic!()
        };
        assert!((a - 0.3).abs() < 1e-12);
        let s = set_sub(Prop::TransformScale, &t, 2.0).unwrap();
        let Some(Value::Scalar(sx)) = get_sub(Prop::TransformScaleY, &s) else {
            panic!()
        };
        assert!((sx - 2.0).abs() < 1e-12);
    }
}
