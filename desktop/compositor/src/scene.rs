//! The compositor core: surfaces, textures, stacking, damage and CPU composition.
//!
//! Coordinates:
//! - *buffer* pixels: the client's wl_buffer;
//! - *surface* (logical) units: buffer pixels divided by the surface's buffer scale;
//! - *output* (physical) pixels: logical units times the output scale (HiDPI 2).
//!
//! Every view keeps a compositor-owned copy of its client's pixels (the
//! texture). A commit copies only the damaged part of the new buffer into the
//! texture and adds the same area, in output pixels, to the output damage.
//! [`Compositor::render`] then repaints only the output damage. A missed damage
//! rectangle therefore leaves stale pixels on screen, which is the failure mode
//! the X01 negative control makes visible.

use alloc::collections::BTreeMap;
use alloc::vec;
use alloc::vec::Vec;

use crate::fb::{blend_over, FrameBuffer};
use crate::region::{Rect, Region};

/// wl_shm formats the compositor accepts (codes from the Wayland protocol).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// `wl_shm.format.argb8888` (0): premultiplied alpha.
    Argb8888,
    /// `wl_shm.format.xrgb8888` (1): alpha byte ignored.
    Xrgb8888,
}

impl Format {
    pub fn from_wl(code: u32) -> Option<Format> {
        match code {
            0 => Some(Format::Argb8888),
            1 => Some(Format::Xrgb8888),
            _ => None,
        }
    }
}

/// Where a commit reads pixels from (a wl_shm buffer on the host or in the guest).
pub trait PixelSource {
    fn width(&self) -> i32;
    fn height(&self) -> i32;
    fn format(&self) -> Format;
    /// Copies `out.len()` pixels of row `y` starting at column `x`, in the
    /// buffer's native 0xAARRGGBB order. Returns false if the memory is gone.
    fn read(&self, x: i32, y: i32, out: &mut [u32]) -> bool;
}

/// What a commit does with the attached buffer.
pub enum Attach<'a> {
    /// No attach request since the last commit: keep the current content.
    Keep,
    /// `attach(NULL)`: unmap.
    Null,
    Buffer(&'a dyn PixelSource),
}

/// The double-buffered surface state applied by one wl_surface.commit.
pub struct Commit<'a> {
    pub attach: Attach<'a>,
    /// wl_surface.damage_buffer rectangles, in buffer pixels.
    pub buffer_damage: Vec<Rect>,
    /// wl_surface.damage rectangles, in surface (logical) units.
    pub surface_damage: Vec<Rect>,
    pub buffer_scale: i32,
}

pub type SurfaceId = u32;

#[derive(Debug, PartialEq, Eq)]
pub enum CommitError {
    UnknownSurface,
    BadScale,
    /// The buffer size is not a multiple of the buffer scale.
    BadSize,
    /// The client's memory could not be read.
    Fault,
}

struct Texture {
    w: i32,
    h: i32,
    /// Premultiplied 0xAARRGGBB, alpha forced to 0xff for xrgb8888.
    px: Vec<u32>,
}

struct View {
    /// Top-left in logical output coordinates.
    x: i32,
    y: i32,
    buffer_scale: i32,
    tex: Option<Texture>,
    /// Only toplevels are placed on screen (X01 has no subsurfaces or popups).
    toplevel: bool,
    mapped: bool,
}

/// One output (the guest framebuffer) and the surfaces composited onto it.
pub struct Compositor {
    width: i32,
    height: i32,
    scale: i32,
    background: u32,
    views: BTreeMap<SurfaceId, View>,
    /// Bottom to top.
    stack: Vec<SurfaceId>,
    damage: Region,
    next_id: SurfaceId,
    placed: i32,
}

/// Logical position of the n-th mapped toplevel (a fixed cascade, X01 has no WM policy yet).
pub fn cascade(n: i32) -> (i32, i32) {
    (32 + 48 * n, 24 + 40 * n)
}

impl Compositor {
    /// An output of `width` x `height` physical pixels at integer `scale`.
    pub fn new(width: i32, height: i32, scale: i32, background: u32) -> Self {
        assert!(width > 0 && height > 0 && scale >= 1);
        Compositor {
            width,
            height,
            scale,
            background: background | 0xff00_0000,
            views: BTreeMap::new(),
            stack: Vec::new(),
            damage: Region::from_rect(Rect::new(0, 0, width, height)),
            next_id: 1,
            placed: 0,
        }
    }

    pub fn width(&self) -> i32 {
        self.width
    }
    pub fn height(&self) -> i32 {
        self.height
    }
    pub fn scale(&self) -> i32 {
        self.scale
    }
    pub fn damage(&self) -> &Region {
        &self.damage
    }
    fn screen(&self) -> Rect {
        Rect::new(0, 0, self.width, self.height)
    }

    pub fn create_surface(&mut self) -> SurfaceId {
        let id = self.next_id;
        self.next_id += 1;
        self.views.insert(
            id,
            View {
                x: 0,
                y: 0,
                buffer_scale: 1,
                tex: None,
                toplevel: false,
                mapped: false,
            },
        );
        id
    }

    /// Gives the surface the toplevel role; it is placed when first mapped.
    pub fn set_toplevel(&mut self, id: SurfaceId) {
        if let Some(v) = self.views.get_mut(&id) {
            v.toplevel = true;
        }
    }

    /// Mapped surface identities in painting order, back to front.
    pub fn mapped_surfaces(&self) -> &[SurfaceId] {
        &self.stack
    }

    pub fn is_mapped(&self, id: SurfaceId) -> bool {
        self.views.get(&id).is_some_and(|v| v.mapped)
    }

    /// Output-pixel rectangle of a view, or empty.
    pub fn view_rect(&self, id: SurfaceId) -> Rect {
        match self.views.get(&id) {
            Some(v) => self.rect_of(v),
            None => Rect::new(0, 0, 0, 0),
        }
    }

    fn rect_of(&self, v: &View) -> Rect {
        match (&v.tex, v.mapped) {
            (Some(t), true) => {
                let s = self.scale;
                Rect::new(
                    v.x * s,
                    v.y * s,
                    t.w / v.buffer_scale * s,
                    t.h / v.buffer_scale * s,
                )
            }
            _ => Rect::new(0, 0, 0, 0),
        }
    }

    fn add_damage(&mut self, r: Rect) {
        let r = r.intersect(&self.screen());
        self.damage.add(r);
    }

    /// Damages everything (e.g. after the framebuffer was lost).
    pub fn damage_all(&mut self) {
        self.add_damage(self.screen());
    }

    fn unmap(&mut self, id: SurfaceId) {
        let r = self.view_rect(id);
        self.add_damage(r);
        if let Some(v) = self.views.get_mut(&id) {
            v.mapped = false;
            v.tex = None;
        }
        self.stack.retain(|s| *s != id);
    }

    /// wl_surface.destroy, or the role object going away.
    pub fn destroy_surface(&mut self, id: SurfaceId) {
        self.unmap(id);
        self.views.remove(&id);
    }

    /// Removes the toplevel role (xdg_toplevel.destroy): the view is unmapped.
    pub fn clear_toplevel(&mut self, id: SurfaceId) {
        self.unmap(id);
        if let Some(v) = self.views.get_mut(&id) {
            v.toplevel = false;
        }
    }

    /// Applies one wl_surface.commit.
    pub fn commit(&mut self, id: SurfaceId, c: Commit<'_>) -> Result<(), CommitError> {
        if c.buffer_scale < 1 {
            return Err(CommitError::BadScale);
        }
        let s = self.scale;
        let v = self.views.get(&id).ok_or(CommitError::UnknownSurface)?;
        let src = match c.attach {
            Attach::Null => {
                self.unmap(id);
                return Ok(());
            }
            Attach::Keep => None,
            Attach::Buffer(b) => Some(b),
        };
        let old_rect = self.rect_of(v);
        let was_mapped = v.mapped;
        let scale_changed = v.buffer_scale != c.buffer_scale;

        // Buffer-pixel rectangles that change in the texture.
        let mut buf_dmg = Region::new();
        #[cfg(not(feature = "drop-damage"))]
        for r in &c.buffer_damage {
            buf_dmg.add(*r);
        }
        #[cfg(feature = "drop-damage")]
        let _ = &c.buffer_damage; // negative control: damage_buffer is lost
        for r in &c.surface_damage {
            let b = c.buffer_scale;
            buf_dmg.add(Rect::new(
                r.x.saturating_mul(b),
                r.y.saturating_mul(b),
                r.w.saturating_mul(b),
                r.h.saturating_mul(b),
            ));
        }

        let mut full = false;
        if let Some(b) = src {
            let (w, h) = (b.width(), b.height());
            if w <= 0 || h <= 0 || w % c.buffer_scale != 0 || h % c.buffer_scale != 0 {
                return Err(CommitError::BadSize);
            }
            let v = self.views.get_mut(&id).ok_or(CommitError::UnknownSurface)?;
            let fresh = match &v.tex {
                Some(t) => t.w != w || t.h != h,
                None => true,
            };
            if fresh {
                v.tex = Some(Texture {
                    w,
                    h,
                    px: vec![0; (w * h) as usize],
                });
                buf_dmg = Region::from_rect(Rect::new(0, 0, w, h));
                full = true;
            }
            buf_dmg.intersect_rect(Rect::new(0, 0, w, h));
            let opaque = b.format() == Format::Xrgb8888;
            let t = v.tex.as_mut().ok_or(CommitError::Fault)?;
            for r in buf_dmg.rects() {
                for y in r.y..r.bottom() {
                    let row = &mut t.px[(y * w + r.x) as usize..(y * w + r.right()) as usize];
                    if !b.read(r.x, y, row) {
                        return Err(CommitError::Fault);
                    }
                    if opaque {
                        row.iter_mut().for_each(|p| *p |= 0xff00_0000);
                    }
                }
            }
        }

        let v = self.views.get_mut(&id).ok_or(CommitError::UnknownSurface)?;
        v.buffer_scale = c.buffer_scale;
        if v.tex.is_none() {
            return Ok(()); // nothing to show yet (e.g. the initial xdg commit)
        }
        if !v.mapped && v.toplevel {
            v.mapped = true;
            let (x, y) = cascade(self.placed);
            v.x = x;
            v.y = y;
            self.placed += 1;
            self.stack.push(id);
            full = true;
        }
        let v = &self.views[&id];
        let new_rect = self.rect_of(v);
        if !v.mapped {
            return Ok(());
        }
        if full || scale_changed || !was_mapped || old_rect != new_rect {
            self.add_damage(old_rect);
            self.add_damage(new_rect);
        } else {
            let b = v.buffer_scale;
            let rects: Vec<Rect> = buf_dmg
                .rects()
                .iter()
                .map(|r| {
                    // Buffer pixels to output pixels, rounding outward.
                    let x0 = (r.x * s).div_euclid(b);
                    let y0 = (r.y * s).div_euclid(b);
                    let x1 = (r.right() * s + b - 1).div_euclid(b);
                    let y1 = (r.bottom() * s + b - 1).div_euclid(b);
                    Rect::from_edges(
                        new_rect.x + x0,
                        new_rect.y + y0,
                        new_rect.x + x1,
                        new_rect.y + y1,
                    )
                    .intersect(&new_rect)
                })
                .collect();
            for r in rects {
                self.add_damage(r);
            }
        }
        Ok(())
    }

    /// Repaints the damaged part of the output into `fb` and returns it.
    pub fn render(&mut self, fb: &mut FrameBuffer<'_>) -> Region {
        let mut dmg = core::mem::take(&mut self.damage);
        dmg.intersect_rect(
            self.screen()
                .intersect(&Rect::new(0, 0, fb.width(), fb.height())),
        );
        for r in dmg.rects() {
            self.paint(fb, *r);
        }
        dmg
    }

    /// Repaints the whole output regardless of damage (reference path for tests).
    pub fn render_full(&mut self, fb: &mut FrameBuffer<'_>) {
        self.damage.clear();
        let r = self
            .screen()
            .intersect(&Rect::new(0, 0, fb.width(), fb.height()));
        self.paint(fb, r);
    }

    fn paint(&self, fb: &mut FrameBuffer<'_>, clip: Rect) {
        fb.fill(clip, self.background);
        let s = self.scale;
        for id in &self.stack {
            let v = &self.views[id];
            let Some(t) = &v.tex else { continue };
            let vr = self.rect_of(v);
            let r = vr.intersect(&clip);
            if r.is_empty() {
                continue;
            }
            let b = v.buffer_scale;
            for py in r.y..r.bottom() {
                let by = ((py - vr.y) * b / s).min(t.h - 1);
                let row = fb.row_mut(py);
                for px in r.x..r.right() {
                    let bx = ((px - vr.x) * b / s).min(t.w - 1);
                    let src = t.px[(by * t.w + bx) as usize];
                    let off = px as usize * 4;
                    let dst =
                        u32::from_le_bytes([row[off], row[off + 1], row[off + 2], row[off + 3]]);
                    row[off..off + 4].copy_from_slice(&blend_over(src, dst).to_le_bytes());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::Lcg;

    struct Buf {
        w: i32,
        h: i32,
        f: Format,
        px: Vec<u32>,
    }
    impl PixelSource for Buf {
        fn width(&self) -> i32 {
            self.w
        }
        fn height(&self) -> i32 {
            self.h
        }
        fn format(&self) -> Format {
            self.f
        }
        fn read(&self, x: i32, y: i32, out: &mut [u32]) -> bool {
            let i = (y * self.w + x) as usize;
            out.copy_from_slice(&self.px[i..i + out.len()]);
            true
        }
    }

    fn fill(b: &mut Buf, r: Rect, c: u32) {
        let r = r.intersect(&Rect::new(0, 0, b.w, b.h));
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                b.px[(y * b.w + x) as usize] = c;
            }
        }
    }

    fn commit(c: &mut Compositor, id: SurfaceId, b: &Buf, bd: &[Rect], sd: &[Rect], scale: i32) {
        c.commit(
            id,
            Commit {
                attach: Attach::Buffer(b),
                buffer_damage: bd.to_vec(),
                surface_damage: sd.to_vec(),
                buffer_scale: scale,
            },
        )
        .unwrap();
    }

    /// Incremental rendering must equal a full repaint after every commit.
    /// Under the `drop-damage` negative control this is expected to fail.
    #[test]
    #[cfg_attr(feature = "drop-damage", ignore)]
    fn incremental_equals_full_repaint() {
        let (w, h) = (160, 120);
        let mut l = Lcg(42);
        for round in 0..60 {
            let mut c = Compositor::new(w, h, 2, 0x203040);
            let mut inc = vec![0u8; (w * h * 4) as usize];
            let mut refb = vec![0u8; (w * h * 4) as usize];
            let mut bufs = Vec::new();
            let mut ids = Vec::new();
            for k in 0..3 {
                let id = c.create_surface();
                c.set_toplevel(id);
                let scale = 1 + (k + round) % 2;
                let (bw, bh) = (16 * scale * (1 + k), 12 * scale * (2 - k % 2));
                let f = if k == 1 {
                    Format::Argb8888
                } else {
                    Format::Xrgb8888
                };
                let mut b = Buf {
                    w: bw,
                    h: bh,
                    f,
                    px: vec![0x80402010; (bw * bh) as usize],
                };
                fill(
                    &mut b,
                    Rect::new(0, 0, bw, bh),
                    0x80000000 | l.next() & 0x007f7f7f,
                );
                commit(&mut c, id, &b, &[], &[], scale);
                bufs.push((b, scale));
                ids.push(id);
            }
            for _ in 0..12 {
                let k = l.below(3) as usize;
                let (b, scale) = &mut bufs[k];
                let r = Rect::new(
                    l.below(b.w as u32) as i32,
                    l.below(b.h as u32) as i32,
                    1 + l.below(20) as i32,
                    1 + l.below(20) as i32,
                );
                let col = 0x80000000 | (l.next() & 0x007f7f7f);
                fill(b, r, col);
                let (bd, sd) = if l.below(2) == 0 {
                    (vec![r], vec![])
                } else {
                    let s = *scale;
                    (
                        vec![],
                        vec![Rect::from_edges(
                            r.x / s,
                            r.y / s,
                            (r.right() + s - 1) / s,
                            (r.bottom() + s - 1) / s,
                        )],
                    )
                };
                commit(&mut c, ids[k], b, &bd, &sd, *scale);
                c.render(&mut FrameBuffer::new(&mut inc, w, h, w * 4));
                c.render_full(&mut FrameBuffer::new(&mut refb, w, h, w * 4));
                assert!(inc == refb, "incremental frame differs from full repaint");
            }
        }
    }

    #[test]
    fn scale2_maps_buffer_pixels_one_to_one() {
        let mut c = Compositor::new(200, 160, 2, 0x000000);
        let id = c.create_surface();
        c.set_toplevel(id);
        let mut b = Buf {
            w: 20,
            h: 10,
            f: Format::Xrgb8888,
            px: vec![0x00112233; 200],
        };
        fill(&mut b, Rect::new(3, 4, 1, 1), 0x00ff0000);
        commit(&mut c, id, &b, &[], &[], 2);
        let mut m = vec![0u8; 200 * 160 * 4];
        let mut fb = FrameBuffer::new(&mut m, 200, 160, 800);
        c.render(&mut fb);
        // cascade(0) = (32, 24) logical = (64, 48) physical.
        assert_eq!(c.view_rect(id), Rect::new(64, 48, 20, 10));
        assert_eq!(fb.pixel(64 + 3, 48 + 4), 0xffff0000);
        assert_eq!(fb.pixel(64 + 4, 48 + 4), 0xff112233);
        assert_eq!(fb.pixel(63, 48), 0xff000000);
    }

    #[test]
    fn scale1_buffer_is_upscaled_nearest() {
        let mut c = Compositor::new(200, 160, 2, 0);
        let id = c.create_surface();
        c.set_toplevel(id);
        let mut b = Buf {
            w: 4,
            h: 4,
            f: Format::Xrgb8888,
            px: vec![0; 16],
        };
        fill(&mut b, Rect::new(1, 1, 1, 1), 0x00abcdef);
        commit(&mut c, id, &b, &[], &[], 1);
        let mut m = vec![0u8; 200 * 160 * 4];
        let mut fb = FrameBuffer::new(&mut m, 200, 160, 800);
        c.render(&mut fb);
        assert_eq!(c.view_rect(id), Rect::new(64, 48, 8, 8));
        for (dx, dy) in [(2, 2), (3, 2), (2, 3), (3, 3)] {
            assert_eq!(fb.pixel(64 + dx, 48 + dy), 0xffabcdef);
        }
        assert_eq!(fb.pixel(64 + 4, 48 + 2), 0xff000000);
    }

    #[test]
    fn undamaged_change_stays_stale() {
        // Damage is a contract: pixels changed without damage are not picked up.
        let mut c = Compositor::new(100, 100, 1, 0);
        let id = c.create_surface();
        c.set_toplevel(id);
        let mut b = Buf {
            w: 10,
            h: 10,
            f: Format::Xrgb8888,
            px: vec![0x00000011; 100],
        };
        commit(&mut c, id, &b, &[], &[], 1);
        let mut m = vec![0u8; 100 * 100 * 4];
        c.render(&mut FrameBuffer::new(&mut m, 100, 100, 400));
        fill(&mut b, Rect::new(0, 0, 10, 10), 0x00000022);
        commit(&mut c, id, &b, &[Rect::new(0, 0, 5, 10)], &[], 1);
        let painted = c.render(&mut FrameBuffer::new(&mut m, 100, 100, 400));
        assert_eq!(painted.area(), 50);
        let fb = FrameBuffer::new(&mut m, 100, 100, 400);
        let (x0, y0) = cascade(0);
        #[cfg(not(feature = "drop-damage"))]
        assert_eq!(fb.pixel(x0 + 1, y0 + 1), 0xff000022);
        assert_eq!(fb.pixel(x0 + 7, y0 + 1), 0xff000011);
    }

    #[test]
    fn unmap_and_destroy_damage_old_area() {
        let mut c = Compositor::new(100, 100, 1, 0x000010);
        let id = c.create_surface();
        c.set_toplevel(id);
        let b = Buf {
            w: 10,
            h: 10,
            f: Format::Xrgb8888,
            px: vec![0x00ffffff; 100],
        };
        commit(&mut c, id, &b, &[], &[], 1);
        let mut m = vec![0u8; 100 * 100 * 4];
        c.render(&mut FrameBuffer::new(&mut m, 100, 100, 400));
        c.destroy_surface(id);
        let painted = c.render(&mut FrameBuffer::new(&mut m, 100, 100, 400));
        assert_eq!(painted.area(), 100);
        let fb = FrameBuffer::new(&mut m, 100, 100, 400);
        assert_eq!(fb.pixel(cascade(0).0, cascade(0).1), 0xff000010);
    }

    #[test]
    fn bad_sizes_and_scales_are_refused() {
        let mut c = Compositor::new(100, 100, 2, 0);
        let id = c.create_surface();
        let b = Buf {
            w: 5,
            h: 4,
            f: Format::Xrgb8888,
            px: vec![0; 20],
        };
        let mk = |s| Commit {
            attach: Attach::Buffer(&b),
            buffer_damage: vec![],
            surface_damage: vec![],
            buffer_scale: s,
        };
        assert_eq!(c.commit(id, mk(2)), Err(CommitError::BadSize));
        assert_eq!(c.commit(id, mk(0)), Err(CommitError::BadScale));
        assert_eq!(c.commit(99, mk(1)), Err(CommitError::UnknownSurface));
    }
}
