//! STUB of the Q01 CoreGraphics interface (`frameworks/CoreGraphics/2d/`, not on
//! main). Just enough geometry to answer the render server's point-coverage
//! queries for the test scene. Not CoreGraphics: curves are flattened into 16
//! segments, strokes have round joins and caps, and text is a box per glyph.

use tirol_quartzcore::backend::{Graphics, Stroke};
use tirol_quartzcore::layer::PathEl;
use tirol_quartzcore::unsupported::Unsupported;
use tirol_quartzcore::value::consts;
use tirol_quartzcore::Rect;

pub struct StubGraphics;

type Poly = Vec<(f64, f64)>;

/// Subpaths as polylines; the flag says whether the subpath was closed.
fn flatten(path: &[PathEl]) -> Vec<(Poly, bool)> {
    const N: usize = 16;
    let mut out: Vec<(Poly, bool)> = Vec::new();
    let mut cur: Poly = Vec::new();
    let mut last = (0.0, 0.0);
    for el in path {
        match el {
            PathEl::Move(p) => {
                if cur.len() > 1 {
                    out.push((std::mem::take(&mut cur), false));
                }
                cur.clear();
                last = (p.x, p.y);
                cur.push(last);
            }
            PathEl::Line(p) => {
                last = (p.x, p.y);
                cur.push(last);
            }
            PathEl::Quad(c, p) => {
                let p0 = last;
                for i in 1..=N {
                    let t = i as f64 / N as f64;
                    let u = 1.0 - t;
                    cur.push((
                        u * u * p0.0 + 2.0 * u * t * c.x + t * t * p.x,
                        u * u * p0.1 + 2.0 * u * t * c.y + t * t * p.y,
                    ));
                }
                last = (p.x, p.y);
            }
            PathEl::Cubic(c1, c2, p) => {
                let p0 = last;
                for i in 1..=N {
                    let t = i as f64 / N as f64;
                    let u = 1.0 - t;
                    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                    cur.push((
                        a * p0.0 + b * c1.x + c * c2.x + d * p.x,
                        a * p0.1 + b * c1.y + c * c2.y + d * p.y,
                    ));
                }
                last = (p.x, p.y);
            }
            PathEl::Close => {
                if let Some(&f) = cur.first() {
                    cur.push(f);
                    last = f;
                    out.push((std::mem::take(&mut cur), true));
                    cur.push(f);
                }
            }
        }
    }
    if cur.len() > 1 {
        out.push((cur, false));
    }
    out
}

fn seg_dist2(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t = if l2 > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (qx, qy) = (a.0 + t * dx - p.0, a.1 + t * dy - p.1);
    qx * qx + qy * qy
}

impl Graphics for StubGraphics {
    fn fill_contains(
        &self,
        path: &[PathEl],
        rule: u8,
        x: f64,
        y: f64,
    ) -> Result<bool, Unsupported> {
        let mut winding = 0i32;
        for (poly, _) in flatten(path) {
            // Fills close every subpath.
            let n = poly.len();
            for i in 0..n {
                let a = poly[i];
                let b = poly[(i + 1) % n];
                if (a.1 <= y) != (b.1 <= y) {
                    let xi = a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0);
                    if x < xi {
                        winding += if b.1 > a.1 { 1 } else { -1 };
                    }
                }
            }
        }
        Ok(if rule == consts::FILL_EVEN_ODD {
            winding % 2 != 0
        } else {
            winding != 0
        })
    }

    fn stroke_contains(
        &self,
        path: &[PathEl],
        s: &Stroke,
        x: f64,
        y: f64,
    ) -> Result<bool, Unsupported> {
        let subs = flatten(path);
        let segs: Vec<((f64, f64), (f64, f64))> = subs
            .iter()
            .flat_map(|(p, _)| p.windows(2).map(|w| (w[0], w[1])))
            .collect();
        let len: Vec<f64> = segs
            .iter()
            .map(|(a, b)| ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt())
            .collect();
        let total: f64 = len.iter().sum();
        let (lo, hi) = (
            s.start.clamp(0.0, 1.0) * total,
            s.end.clamp(0.0, 1.0) * total,
        );
        if hi <= lo {
            return Ok(false);
        }
        let r2 = (s.line_width / 2.0).powi(2);
        let mut acc = 0.0;
        for ((a, b), l) in segs.iter().zip(&len) {
            let (s0, s1) = (acc, acc + l);
            acc = s1;
            let (c0, c1) = (lo.max(s0), hi.min(s1));
            if c1 < c0 || *l == 0.0 {
                continue;
            }
            let pa = (
                a.0 + (b.0 - a.0) * (c0 - s0) / l,
                a.1 + (b.1 - a.1) * (c0 - s0) / l,
            );
            let pb = (
                a.0 + (b.0 - a.0) * (c1 - s0) / l,
                a.1 + (b.1 - a.1) * (c1 - s0) / l,
            );
            if seg_dist2((x, y), pa, pb) <= r2 {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// One line from the top of the bounds (y up); each non-space character is a
    /// box 0.4 em wide and 0.7 em tall on an advance of 0.6 em.
    fn text_contains(
        &self,
        text: &str,
        size: f64,
        align: u8,
        b: &Rect,
        x: f64,
        y: f64,
    ) -> Result<bool, Unsupported> {
        let adv = 0.6 * size;
        let n = text.chars().count() as f64;
        let w = adv * n;
        let x0 = match align {
            consts::ALIGN_RIGHT => b.max_x() - w,
            consts::ALIGN_CENTER => b.min_x() + (b.size.width - w) / 2.0,
            _ => b.min_x(),
        };
        let (top, bottom) = (b.max_y() - 0.1 * size, b.max_y() - 0.8 * size);
        if y < bottom || y >= top || x < x0 {
            return Ok(false);
        }
        let i = ((x - x0) / adv).floor();
        if i >= n {
            return Ok(false);
        }
        let c = text.chars().nth(i as usize).unwrap_or(' ');
        let fx = x - x0 - i * adv;
        Ok(c != ' ' && (0.1 * size..0.5 * size).contains(&fx))
    }
}
