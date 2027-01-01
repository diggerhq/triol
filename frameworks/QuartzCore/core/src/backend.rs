//! What the render server needs from its host process.
//!
//! [`Surface`] is the compositor's buffer (X01 draws XRGB8888 with an explicit
//! stride). [`Graphics`] is the CoreGraphics rasterizer (Q01) for shape paths and
//! text. Neither prerequisite is on `main` yet, so tests use stubs under
//! `tests/stubs/`; [`NoGraphics`] reports shape and text layers as unsupported.

use crate::geom::Rect;
use crate::layer::PathEl;
use crate::unsupported::{self, Unsupported};

/// An integer pixel rectangle, half-open, origin top-left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct IRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl IRect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> IRect {
        IRect { x, y, w, h }
    }
    pub fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn intersect(&self, o: &IRect) -> IRect {
        let x = self.x.max(o.x);
        let y = self.y.max(o.y);
        let r = self.right().min(o.right());
        let b = self.bottom().min(o.bottom());
        if r <= x || b <= y {
            IRect::default()
        } else {
            IRect::new(x, y, r - x, b - y)
        }
    }
    pub fn union(&self, o: &IRect) -> IRect {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        let r = self.right().max(o.right());
        let b = self.bottom().max(o.bottom());
        IRect::new(x, y, r - x, b - y)
    }
    /// The pixels touched by a float rectangle.
    pub fn covering(r: &Rect) -> IRect {
        let ok = r.size.width > 0.0
            && r.size.height > 0.0
            && r.origin.x.is_finite()
            && r.origin.y.is_finite();
        if !ok {
            return IRect::default();
        }
        let lim = 1.0e6;
        let x0 = crate::math::floor(crate::math::clamp(r.min_x(), -lim, lim)) as i32;
        let y0 = crate::math::floor(crate::math::clamp(r.min_y(), -lim, lim)) as i32;
        let x1 = crate::math::ceil(crate::math::clamp(r.max_x(), -lim, lim)) as i32;
        let y1 = crate::math::ceil(crate::math::clamp(r.max_y(), -lim, lim)) as i32;
        IRect::new(x0, y0, x1 - x0, y1 - y0)
    }
}

/// The compositor-side buffer a frame is drawn into: XRGB8888 little endian
/// (bytes B, G, R, X), `stride` bytes per row.
pub trait Surface {
    fn width(&self) -> u32;
    fn height(&self) -> u32;
    fn stride(&self) -> usize;
    fn pixels_mut(&mut self) -> &mut [u8];
    /// The frame is complete; `damage` is the rectangle that changed.
    fn present(&mut self, damage: IRect);
}

/// Stroke parameters of a CAShapeLayer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub line_width: f64,
    pub start: f64,
    pub end: f64,
}

/// Point-coverage queries in the layer's own coordinate space. A real backend
/// answers from a CoreGraphics rasterization; the render server samples it.
pub trait Graphics {
    /// Whether `(x, y)` is inside the filled path (`rule`: `value::consts::FILL_*`).
    fn fill_contains(&self, path: &[PathEl], rule: u8, x: f64, y: f64)
        -> Result<bool, Unsupported>;
    /// Whether `(x, y)` is inside the stroke of the `start..end` fraction of the path.
    fn stroke_contains(
        &self,
        path: &[PathEl],
        stroke: &Stroke,
        x: f64,
        y: f64,
    ) -> Result<bool, Unsupported>;
    /// Whether `(x, y)` is inked by `text` laid out in `bounds`.
    fn text_contains(
        &self,
        text: &str,
        font_size: f64,
        align: u8,
        bounds: &Rect,
        x: f64,
        y: f64,
    ) -> Result<bool, Unsupported>;
}

/// No CoreGraphics: shape and text layers are reported unsupported.
pub struct NoGraphics;

impl Graphics for NoGraphics {
    fn fill_contains(&self, _: &[PathEl], _: u8, _: f64, _: f64) -> Result<bool, Unsupported> {
        Err(unsupported::PATH_RASTER)
    }
    fn stroke_contains(
        &self,
        _: &[PathEl],
        _: &Stroke,
        _: f64,
        _: f64,
    ) -> Result<bool, Unsupported> {
        Err(unsupported::PATH_RASTER)
    }
    fn text_contains(
        &self,
        _: &str,
        _: f64,
        _: u8,
        _: &Rect,
        _: f64,
        _: f64,
    ) -> Result<bool, Unsupported> {
        Err(unsupported::TEXT_RASTER)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rects() {
        let a = IRect::new(0, 0, 10, 10);
        let b = IRect::new(5, 5, 10, 10);
        assert_eq!(a.intersect(&b), IRect::new(5, 5, 5, 5));
        assert_eq!(a.union(&b), IRect::new(0, 0, 15, 15));
        assert!(a.intersect(&IRect::new(20, 20, 1, 1)).is_empty());
        assert_eq!(
            IRect::covering(&Rect::new(0.5, 0.5, 1.0, 1.0)),
            IRect::new(0, 0, 2, 2)
        );
        assert!(IRect::covering(&Rect::new(0.0, 0.0, f64::NAN, 1.0)).is_empty());
    }
}
