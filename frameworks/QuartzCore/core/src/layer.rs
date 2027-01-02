//! The layer record shared by the model tree (client) and the render tree (server).

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::geom::{Point, Rect, Transform3D};
use crate::value::{consts, Color, Prop, Value};

/// A layer's identity, stable across commits. 0 is never used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LayerId(pub u32);

/// CALayer and the subclasses AppKit uses. The discriminant is the wire id.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LayerKind {
    Layer = 0,
    Shape = 1,
    Gradient = 2,
    Text = 3,
}

impl LayerKind {
    pub fn from_wire(v: u8) -> Option<LayerKind> {
        Some(match v {
            0 => LayerKind::Layer,
            1 => LayerKind::Shape,
            2 => LayerKind::Gradient,
            3 => LayerKind::Text,
            _ => return None,
        })
    }
}

/// A CGPath element (CGPathElementType order: move, line, quad, cubic, close).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathEl {
    Move(Point),
    Line(Point),
    Quad(Point, Point),
    Cubic(Point, Point, Point),
    Close,
}

/// Whether `prop` is a stored property of a layer of `kind`.
pub fn applies(kind: LayerKind, prop: Prop) -> bool {
    let p = prop as u16;
    match p {
        1..=19 => true,
        40..=46 => kind == LayerKind::Shape,
        60..=64 => kind == LayerKind::Gradient,
        80..=83 => kind == LayerKind::Text,
        _ => false,
    }
}

/// The public default of each stored property.
pub fn default_value(prop: Prop) -> Value {
    use Prop::*;
    match prop {
        Bounds => Value::Rect(Rect::default()),
        Position => Value::Point(Point::default()),
        ZPosition | BorderWidth | CornerRadius | ShadowOpacity | TimeOffset | BeginTime
        | StrokeStart => Value::Scalar(0.0),
        AnchorPoint => Value::Point(Point::new(0.5, 0.5)),
        Transform | SublayerTransform => Value::Transform(Transform3D::IDENTITY),
        Opacity | Speed | StrokeEnd | LineWidth => Value::Scalar(1.0),
        Hidden | MasksToBounds | GeometryFlipped => Value::Bool(false),
        BackgroundColor | StrokeColor => Value::OptColor(None),
        BorderColor | FillColor => Value::OptColor(Some(Color::BLACK)),
        Contents => Value::Image(0),
        Path => Value::Path(None),
        FillRule => Value::Enum(consts::FILL_NONZERO),
        Colors => Value::Colors(Vec::new()),
        Locations => Value::Scalars(Vec::new()),
        StartPoint => Value::Point(Point::new(0.5, 0.0)),
        EndPoint => Value::Point(Point::new(0.5, 1.0)),
        GradientType => Value::Enum(consts::GRADIENT_AXIAL),
        String => Value::Text(alloc::string::String::new()),
        FontSize => Value::Scalar(36.0),
        ForegroundColor => Value::OptColor(Some(Color::rgba(1.0, 1.0, 1.0, 1.0))),
        AlignmentMode => Value::Enum(consts::ALIGN_NATURAL),
        // Sub-key paths are never stored.
        TransformRotationZ
        | TransformScale
        | TransformScaleX
        | TransformScaleY
        | TransformTranslationX
        | TransformTranslationY
        | PositionX
        | PositionY => Value::Scalar(0.0),
    }
}

/// Whether `v` has the kind `prop` stores.
pub fn well_typed(prop: Prop, v: &Value) -> bool {
    core::mem::discriminant(&default_value(prop)) == core::mem::discriminant(v)
}

#[derive(Clone, Debug)]
pub struct Layer {
    pub kind: LayerKind,
    pub superlayer: Option<LayerId>,
    pub sublayers: Vec<LayerId>,
    pub props: BTreeMap<Prop, Value>,
}

impl Layer {
    pub fn new(kind: LayerKind) -> Layer {
        Layer {
            kind,
            superlayer: None,
            sublayers: Vec::new(),
            props: BTreeMap::new(),
        }
    }

    pub fn get(&self, prop: Prop) -> Value {
        self.props
            .get(&prop)
            .cloned()
            .unwrap_or_else(|| default_value(prop))
    }

    pub fn scalar(&self, prop: Prop) -> f64 {
        self.get(prop).as_scalar().unwrap_or(0.0)
    }
}

/// Convenience for building text values.
pub fn text(s: &str) -> Value {
    Value::Text(String::from(s))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_are_well_typed() {
        for w in 1..200u16 {
            if let Some(p) = Prop::from_wire(w) {
                assert!(well_typed(p, &default_value(p)));
            }
        }
        assert!(applies(LayerKind::Shape, Prop::StrokeEnd));
        assert!(!applies(LayerKind::Layer, Prop::StrokeEnd));
        assert!(!applies(LayerKind::Layer, Prop::TransformScale));
    }
}
