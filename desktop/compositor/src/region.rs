//! Rectangles and regions in integer pixel space.
//!
//! A [`Region`] is a set of pixels kept as a list of pairwise-disjoint
//! rectangles. Operations are simple and quadratic in the rectangle count,
//! which stays small for damage (a handful per frame).

use alloc::vec::Vec;

/// A half-open rectangle `[x, x+w) x [y, y+h)`. Empty when `w <= 0 || h <= 0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Rect { x, y, w, h }
    }

    pub fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }

    pub fn right(&self) -> i32 {
        self.x.saturating_add(self.w)
    }

    pub fn bottom(&self) -> i32 {
        self.y.saturating_add(self.h)
    }

    /// Builds a rectangle from edges; empty if inverted.
    pub fn from_edges(x0: i32, y0: i32, x1: i32, y1: i32) -> Self {
        Rect::new(
            x0,
            y0,
            x1.saturating_sub(x0).max(0),
            y1.saturating_sub(y0).max(0),
        )
    }

    pub fn intersect(&self, o: &Rect) -> Rect {
        Rect::from_edges(
            self.x.max(o.x),
            self.y.max(o.y),
            self.right().min(o.right()),
            self.bottom().min(o.bottom()),
        )
    }

    pub fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }

    /// Smallest rectangle holding both (empty inputs ignored).
    pub fn union_bounds(&self, o: &Rect) -> Rect {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        Rect::from_edges(
            self.x.min(o.x),
            self.y.min(o.y),
            self.right().max(o.right()),
            self.bottom().max(o.bottom()),
        )
    }

    /// `self` minus `o`, as up to four disjoint rectangles.
    fn subtract_into(&self, o: &Rect, out: &mut Vec<Rect>) {
        let i = self.intersect(o);
        if i.is_empty() {
            if !self.is_empty() {
                out.push(*self);
            }
            return;
        }
        // Top band, bottom band (full width), then left and right of the middle band.
        let parts = [
            Rect::from_edges(self.x, self.y, self.right(), i.y),
            Rect::from_edges(self.x, i.bottom(), self.right(), self.bottom()),
            Rect::from_edges(self.x, i.y, i.x, i.bottom()),
            Rect::from_edges(i.right(), i.y, self.right(), i.bottom()),
        ];
        out.extend(parts.iter().filter(|r| !r.is_empty()).copied());
    }
}

/// A set of pixels as disjoint rectangles.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Region {
    rects: Vec<Rect>,
}

impl Region {
    pub fn new() -> Self {
        Region { rects: Vec::new() }
    }

    pub fn from_rect(r: Rect) -> Self {
        let mut g = Region::new();
        g.add(r);
        g
    }

    pub fn rects(&self) -> &[Rect] {
        &self.rects
    }

    pub fn is_empty(&self) -> bool {
        self.rects.is_empty()
    }

    pub fn clear(&mut self) {
        self.rects.clear();
    }

    /// Adds the pixels of `r` (only the part not already covered is stored).
    pub fn add(&mut self, r: Rect) {
        if r.is_empty() {
            return;
        }
        let mut pieces = alloc::vec![r];
        for have in &self.rects {
            let mut next = Vec::new();
            for p in &pieces {
                p.subtract_into(have, &mut next);
            }
            pieces = next;
            if pieces.is_empty() {
                return;
            }
        }
        self.rects.extend(pieces);
    }

    pub fn add_region(&mut self, o: &Region) {
        for r in &o.rects {
            self.add(*r);
        }
    }

    pub fn subtract(&mut self, r: Rect) {
        if r.is_empty() {
            return;
        }
        let mut next = Vec::with_capacity(self.rects.len());
        for have in &self.rects {
            have.subtract_into(&r, &mut next);
        }
        self.rects = next;
    }

    /// Keeps only pixels inside `clip`.
    pub fn intersect_rect(&mut self, clip: Rect) {
        self.rects = self
            .rects
            .iter()
            .map(|r| r.intersect(&clip))
            .filter(|r| !r.is_empty())
            .collect();
    }

    pub fn contains(&self, px: i32, py: i32) -> bool {
        self.rects.iter().any(|r| r.contains(px, py))
    }

    pub fn area(&self) -> i64 {
        self.rects.iter().map(|r| r.w as i64 * r.h as i64).sum()
    }

    pub fn bounds(&self) -> Rect {
        self.rects
            .iter()
            .fold(Rect::new(0, 0, 0, 0), |acc, r| acc.union_bounds(r))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::Lcg;

    const N: i32 = 24;

    fn bitmap(g: &Region) -> [[bool; N as usize]; N as usize] {
        let mut m = [[false; N as usize]; N as usize];
        for (y, row) in m.iter_mut().enumerate() {
            for (x, cell) in row.iter_mut().enumerate() {
                *cell = g.contains(x as i32, y as i32);
            }
        }
        m
    }

    fn rect_bitmap(m: &mut [[bool; N as usize]; N as usize], r: Rect, v: bool) {
        for (y, row) in m.iter_mut().enumerate() {
            for (x, cell) in row.iter_mut().enumerate() {
                if r.contains(x as i32, y as i32) {
                    *cell = v;
                }
            }
        }
    }

    fn rand_rect(l: &mut Lcg) -> Rect {
        Rect::new(
            l.below(N as u32) as i32 - 2,
            l.below(N as u32) as i32 - 2,
            l.below(12) as i32 - 1,
            l.below(12) as i32 - 1,
        )
    }

    #[test]
    fn region_matches_bitmap_model() {
        let mut l = Lcg(7);
        for _ in 0..400 {
            let mut g = Region::new();
            let mut m = [[false; N as usize]; N as usize];
            for _ in 0..8 {
                let r = rand_rect(&mut l);
                match l.below(3) {
                    0 | 1 => {
                        g.add(r);
                        rect_bitmap(&mut m, r, true);
                    }
                    _ => {
                        g.subtract(r);
                        rect_bitmap(&mut m, r, false);
                    }
                }
                assert_eq!(bitmap(&g), m);
                // Disjointness: the stored area equals the pixel count.
                let count = m.iter().flatten().filter(|c| **c).count() as i64;
                let inside: i64 = g
                    .rects()
                    .iter()
                    .map(|r| r.intersect(&Rect::new(0, 0, N, N)))
                    .map(|r| r.w.max(0) as i64 * r.h.max(0) as i64)
                    .sum();
                assert_eq!(inside, count);
            }
        }
    }

    #[test]
    fn intersect_and_bounds() {
        let mut g = Region::from_rect(Rect::new(0, 0, 10, 10));
        g.add(Rect::new(20, 20, 5, 5));
        assert_eq!(g.bounds(), Rect::new(0, 0, 25, 25));
        g.intersect_rect(Rect::new(5, 5, 100, 100));
        assert_eq!(g.area(), 25 + 25);
        assert!(!g.contains(4, 4));
        assert!(g.contains(22, 22));
    }
}
