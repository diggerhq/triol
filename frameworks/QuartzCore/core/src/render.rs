//! CPU compositing of a presentation tree.
//!
//! Model: each layer maps its bounds space to its superlayer's bounds space by
//! `p' = position + transform * (p - (bounds.origin + anchorPoint * bounds.size))`.
//! The root's superlayer space is the screen with y up (macOS layer geometry), so
//! the screen map flips y. A `geometryFlipped` layer flips its sublayers about its
//! bounds' horizontal mid-line. Painter's order: background, contents, the
//! subclass content (gradient, shape fill then stroke, text), sublayers sorted by
//! zPosition (stable), border. A layer with opacity < 1 is drawn offscreen with its
//! sublayers and composited once (group opacity). `masksToBounds` clips contents and
//! sublayers to the (rounded) bounds. Coverage is the fraction of a 4x4 grid of
//! samples per pixel inside the shape; colours are evaluated at the pixel centre.
//! Premultiplied RGBA floats, source-over, the screen starts opaque black, and
//! each channel is rounded to 8 bits at the end.

use alloc::vec;
use alloc::vec::Vec;

use crate::backend::{Graphics, IRect, Stroke};
use crate::geom::{Affine, Point, Rect};
use crate::layer::{Layer, LayerId, LayerKind, PathEl};
use crate::math;
use crate::unsupported::{self, Unsupported};
use crate::value::{consts, Color, Prop, Value};

pub const SAMPLES: usize = 4;

/// A contents bitmap: premultiplied RGBA8, rows top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// One layer of a presentation tree; `layer.props` hold presentation values.
#[derive(Clone, Debug)]
pub struct PresNode {
    pub id: LayerId,
    pub layer: Layer,
    pub children: Vec<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct PresTree {
    pub nodes: Vec<PresNode>,
    pub root: Option<usize>,
}

/// Where a layer lands on screen, in paint order; used for damage.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub id: LayerId,
    pub map: Affine,
    pub parity: bool,
    /// Product of ancestor opacities (group context).
    pub group_alpha: f64,
    /// Screen pixels this layer may touch (clipped by masking ancestors and the screen).
    pub extent: IRect,
}

fn screen_map(height: u32) -> Affine {
    Affine {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: -1.0,
        tx: 0.0,
        ty: height as f64,
    }
}

fn rect_of(l: &Layer) -> Rect {
    match l.get(Prop::Bounds) {
        Value::Rect(r) => r,
        _ => Rect::default(),
    }
}

fn point_of(l: &Layer, p: Prop) -> Point {
    match l.get(p) {
        Value::Point(p) => p,
        _ => Point::default(),
    }
}

fn bool_of(l: &Layer, p: Prop) -> bool {
    matches!(l.get(p), Value::Bool(true))
}

fn color_of(l: &Layer, p: Prop) -> Option<Color> {
    match l.get(p) {
        Value::OptColor(c) => c,
        Value::Color(c) => Some(c),
        _ => None,
    }
}

/// Bounds space to superlayer bounds space, or `None` with a perspective term.
pub fn local_map(l: &Layer) -> Option<Affine> {
    let b = rect_of(l);
    let a = point_of(l, Prop::AnchorPoint);
    let pos = point_of(l, Prop::Position);
    let t = match l.get(Prop::Transform) {
        Value::Transform(t) => t.to_affine()?,
        _ => Affine::IDENTITY,
    };
    let ax = b.origin.x + a.x * b.size.width;
    let ay = b.origin.y + a.y * b.size.height;
    Some(
        Affine::translate(-ax, -ay)
            .then(&t)
            .then(&Affine::translate(pos.x, pos.y)),
    )
}

fn flip_map(l: &Layer) -> Affine {
    if bool_of(l, Prop::GeometryFlipped) {
        let b = rect_of(l);
        Affine {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: -1.0,
            tx: 0.0,
            ty: b.min_y() + b.max_y(),
        }
    } else {
        Affine::IDENTITY
    }
}

fn path_bounds(path: &[PathEl]) -> Option<Rect> {
    let mut pts = Vec::new();
    for e in path {
        match e {
            PathEl::Move(a) | PathEl::Line(a) => pts.push(*a),
            PathEl::Quad(a, b) => pts.extend_from_slice(&[*a, *b]),
            PathEl::Cubic(a, b, c) => pts.extend_from_slice(&[*a, *b, *c]),
            PathEl::Close => {}
        }
    }
    let first = pts.first()?;
    let (mut x0, mut y0, mut x1, mut y1) = (first.x, first.y, first.x, first.y);
    for p in &pts {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    Some(Rect::new(x0, y0, x1 - x0, y1 - y0))
}

/// The part of the layer's own space it may draw into (before masking).
fn visual_rect(l: &Layer) -> Rect {
    let b = rect_of(l);
    if l.kind == LayerKind::Shape {
        if let Value::Path(Some(p)) = l.get(Prop::Path) {
            if let Some(pb) = path_bounds(&p) {
                let pad = l.scalar(Prop::LineWidth).max(0.0) * 2.0 + 1.0;
                let x0 = pb.min_x().min(b.min_x()) - pad;
                let y0 = pb.min_y().min(b.min_y()) - pad;
                let x1 = pb.max_x().max(b.max_x()) + pad;
                let y1 = pb.max_y().max(b.max_y()) + pad;
                return Rect::new(x0, y0, x1 - x0, y1 - y0);
            }
        }
    }
    b
}

fn paint_order(tree: &PresTree, n: usize) -> Vec<usize> {
    let mut kids = tree.nodes[n].children.clone();
    // Stable sort by zPosition.
    kids.sort_by(|a, b| {
        let za = tree.nodes[*a].layer.scalar(Prop::ZPosition);
        let zb = tree.nodes[*b].layer.scalar(Prop::ZPosition);
        za.partial_cmp(&zb).unwrap_or(core::cmp::Ordering::Equal)
    });
    kids
}

fn visible(l: &Layer) -> bool {
    !bool_of(l, Prop::Hidden) && l.scalar(Prop::Opacity) > 0.0
}

/// Placement of every visible layer in paint order.
pub fn layout(tree: &PresTree, width: u32, height: u32) -> Vec<Placed> {
    let mut out = Vec::new();
    if let Some(r) = tree.root {
        let screen = IRect::new(0, 0, width as i32, height as i32);
        layout_rec(tree, r, &screen_map(height), false, 1.0, screen, &mut out);
    }
    out
}

fn layout_rec(
    tree: &PresTree,
    n: usize,
    parent: &Affine,
    parity: bool,
    group_alpha: f64,
    clip: IRect,
    out: &mut Vec<Placed>,
) {
    let node = &tree.nodes[n];
    let l = &node.layer;
    if !visible(l) {
        return;
    }
    let Some(local) = local_map(l) else { return };
    let map = local.then(parent);
    let extent = IRect::covering(&map.bounds_of(&visual_rect(l))).intersect(&clip);
    out.push(Placed {
        id: node.id,
        map,
        parity,
        group_alpha,
        extent,
    });
    let child_clip = if bool_of(l, Prop::MasksToBounds) {
        IRect::covering(&map.bounds_of(&rect_of(l))).intersect(&clip)
    } else {
        clip
    };
    let child_map = flip_map(l).then(&map);
    let cp = parity ^ bool_of(l, Prop::GeometryFlipped);
    let ga = group_alpha * l.scalar(Prop::Opacity);
    for c in paint_order(tree, n) {
        layout_rec(tree, c, &child_map, cp, ga, child_clip, out);
    }
}

/// Features the tree uses that rendering skips.
pub fn check(tree: &PresTree, out: &mut Vec<Unsupported>) {
    for n in &tree.nodes {
        let l = &n.layer;
        let mut note = |u: Unsupported| {
            if !out.contains(&u) {
                out.push(u);
            }
        };
        if l.scalar(Prop::ShadowOpacity) > 0.0 {
            note(unsupported::SHADOW);
        }
        if !matches!(l.get(Prop::SublayerTransform), Value::Transform(t) if t.is_identity()) {
            note(unsupported::SUBLAYER_TRANSFORM);
        }
        if local_map(l).is_none() {
            note(unsupported::PERSPECTIVE);
        }
        if l.kind == LayerKind::Gradient
            && l.get(Prop::GradientType) != Value::Enum(consts::GRADIENT_AXIAL)
        {
            note(unsupported::GRADIENT_TYPE);
        }
    }
}

fn rounded_contains(r: &Rect, radius: f64, x: f64, y: f64) -> bool {
    if x < r.min_x() || x >= r.max_x() || y < r.min_y() || y >= r.max_y() {
        return false;
    }
    let rad = radius.min(r.size.width / 2.0).min(r.size.height / 2.0);
    if rad <= 0.0 {
        return true;
    }
    let cx = x.max(r.min_x() + rad).min(r.max_x() - rad);
    let cy = y.max(r.min_y() + rad).min(r.max_y() - rad);
    let dx = x - cx;
    let dy = y - cy;
    dx * dx + dy * dy <= rad * rad
}

fn premul(c: &Color) -> [f32; 4] {
    let a = math::clamp(c.a, 0.0, 1.0);
    [
        (math::clamp(c.r, 0.0, 1.0) * a) as f32,
        (math::clamp(c.g, 0.0, 1.0) * a) as f32,
        (math::clamp(c.b, 0.0, 1.0) * a) as f32,
        a as f32,
    ]
}

pub struct Renderer<'a> {
    pub tree: &'a PresTree,
    pub images: &'a dyn Fn(u32) -> Option<&'a Image>,
    pub gfx: &'a dyn Graphics,
    pub height: u32,
    pub region: IRect,
    pub unsupported: Vec<Unsupported>,
}

type Buf = Vec<[f32; 4]>;

impl<'a> Renderer<'a> {
    fn idx(&self, x: i32, y: i32) -> usize {
        ((y - self.region.y) * self.region.w + (x - self.region.x)) as usize
    }

    /// Renders the region into premultiplied RGBA floats over opaque black.
    pub fn render(&mut self) -> Buf {
        let n = (self.region.w.max(0) * self.region.h.max(0)) as usize;
        let mut dst: Buf = vec![[0.0, 0.0, 0.0, 1.0]; n];
        if let Some(r) = self.tree.root {
            self.draw(r, &screen_map(self.height), false, &mut dst, None);
        }
        dst
    }

    fn note(&mut self, u: Unsupported) {
        if !self.unsupported.contains(&u) {
            self.unsupported.push(u);
        }
    }

    /// Adds `color(x, y)` with the coverage of `inside` over the screen rect `area`.
    fn fill(
        &self,
        dst: &mut Buf,
        clip: Option<&[f32]>,
        inv: &Affine,
        area: IRect,
        inside: &mut dyn FnMut(f64, f64) -> bool,
        color: &mut dyn FnMut(f64, f64) -> [f32; 4],
    ) {
        let a = area.intersect(&self.region);
        let s = SAMPLES as f64;
        for y in a.y..a.bottom() {
            for x in a.x..a.right() {
                let mut hits = 0;
                for j in 0..SAMPLES {
                    for i in 0..SAMPLES {
                        let p = inv.apply(Point::new(
                            x as f64 + (i as f64 + 0.5) / s,
                            y as f64 + (j as f64 + 0.5) / s,
                        ));
                        if inside(p.x, p.y) {
                            hits += 1;
                        }
                    }
                }
                if hits == 0 {
                    continue;
                }
                let k = self.idx(x, y);
                let mut cov = hits as f32 / (SAMPLES * SAMPLES) as f32;
                if let Some(c) = clip {
                    cov *= c[k];
                    if cov == 0.0 {
                        continue;
                    }
                }
                let cp = inv.apply(Point::new(x as f64 + 0.5, y as f64 + 0.5));
                let src = color(cp.x, cp.y);
                let sa = src[3] * cov;
                let d = &mut dst[k];
                for c in 0..4 {
                    d[c] = src[c] * cov + d[c] * (1.0 - sa);
                }
            }
        }
    }

    fn draw(
        &mut self,
        n: usize,
        parent: &Affine,
        parity: bool,
        dst: &mut Buf,
        clip: Option<&[f32]>,
    ) {
        let tree = self.tree;
        let l = &tree.nodes[n].layer;
        if !visible(l) {
            return;
        }
        let Some(local) = local_map(l) else {
            self.note(unsupported::PERSPECTIVE);
            return;
        };
        let map = local.then(parent);
        let Some(inv) = map.invert() else { return };
        let opacity = math::clamp(l.scalar(Prop::Opacity), 0.0, 1.0) as f32;
        if opacity < 1.0 {
            let mut off: Buf = vec![[0.0; 4]; dst.len()];
            self.draw_content(n, &map, &inv, parity, &mut off, clip);
            for (d, s) in dst.iter_mut().zip(off.iter()) {
                let sa = s[3] * opacity;
                for c in 0..4 {
                    d[c] = s[c] * opacity + d[c] * (1.0 - sa);
                }
            }
        } else {
            self.draw_content(n, &map, &inv, parity, dst, clip);
        }
    }

    fn draw_content(
        &mut self,
        n: usize,
        map: &Affine,
        inv: &Affine,
        parity: bool,
        dst: &mut Buf,
        clip: Option<&[f32]>,
    ) {
        let tree = self.tree;
        let l = &tree.nodes[n].layer;
        let b = rect_of(l);
        let radius = l.scalar(Prop::CornerRadius).max(0.0);
        let masks = bool_of(l, Prop::MasksToBounds);
        let area = IRect::covering(&map.bounds_of(&b));

        if let Some(bg) = color_of(l, Prop::BackgroundColor) {
            if bg.a > 0.0 {
                let c = premul(&bg);
                self.fill(
                    dst,
                    clip,
                    inv,
                    area,
                    &mut |x, y| rounded_contains(&b, radius, x, y),
                    &mut |_, _| c,
                );
            }
        }

        // The mask for contents and sublayers.
        let own_clip: Option<Vec<f32>> = if masks {
            let mut m: Vec<f32> = vec![0.0; dst.len()];
            let a = area.intersect(&self.region);
            let s = SAMPLES as f64;
            for y in a.y..a.bottom() {
                for x in a.x..a.right() {
                    let mut hits = 0;
                    for j in 0..SAMPLES {
                        for i in 0..SAMPLES {
                            let p = inv.apply(Point::new(
                                x as f64 + (i as f64 + 0.5) / s,
                                y as f64 + (j as f64 + 0.5) / s,
                            ));
                            if rounded_contains(&b, radius, p.x, p.y) {
                                hits += 1;
                            }
                        }
                    }
                    let k = self.idx(x, y);
                    m[k] = hits as f32 / (SAMPLES * SAMPLES) as f32
                        * clip.map(|c| c[k]).unwrap_or(1.0);
                }
            }
            Some(m)
        } else {
            None
        };
        let inner_clip: Option<&[f32]> = match &own_clip {
            Some(m) => Some(m.as_slice()),
            None => clip,
        };

        if let Value::Image(id) = l.get(Prop::Contents) {
            if id != 0 {
                if let Some(img) = (self.images)(id) {
                    let (w, h) = (img.width as f64, img.height as f64);
                    let bb = b;
                    self.fill(
                        dst,
                        inner_clip,
                        inv,
                        area,
                        &mut |x, y| rounded_contains(&bb, 0.0, x, y),
                        &mut |x, y| {
                            let u = (x - bb.min_x()) / bb.size.width;
                            let v = if parity {
                                (y - bb.min_y()) / bb.size.height
                            } else {
                                (bb.max_y() - y) / bb.size.height
                            };
                            let ix =
                                (math::floor(u * w) as i64).clamp(0, img.width as i64 - 1) as usize;
                            let iy = (math::floor(v * h) as i64).clamp(0, img.height as i64 - 1)
                                as usize;
                            let o = (iy * img.width as usize + ix) * 4;
                            let p = &img.rgba[o..o + 4];
                            [
                                p[0] as f32 / 255.0,
                                p[1] as f32 / 255.0,
                                p[2] as f32 / 255.0,
                                p[3] as f32 / 255.0,
                            ]
                        },
                    );
                }
            }
        }

        match l.kind {
            LayerKind::Gradient => self.draw_gradient(l, &b, inv, area, dst, inner_clip),
            LayerKind::Shape => self.draw_shape(l, map, inv, dst, inner_clip),
            LayerKind::Text => self.draw_text(l, &b, inv, area, dst, inner_clip),
            LayerKind::Layer => {}
        }

        let child_map = flip_map(l).then(map);
        let cp = parity ^ bool_of(l, Prop::GeometryFlipped);
        for c in paint_order(tree, n) {
            self.draw(c, &child_map, cp, dst, inner_clip);
        }

        let bw = l.scalar(Prop::BorderWidth);
        if bw > 0.0 {
            if let Some(bc) = color_of(l, Prop::BorderColor) {
                let c = premul(&bc);
                let inner = Rect::new(
                    b.min_x() + bw,
                    b.min_y() + bw,
                    b.size.width - 2.0 * bw,
                    b.size.height - 2.0 * bw,
                );
                let ir = (radius - bw).max(0.0);
                self.fill(
                    dst,
                    clip,
                    inv,
                    area,
                    &mut |x, y| {
                        rounded_contains(&b, radius, x, y)
                            && !(inner.size.width > 0.0
                                && inner.size.height > 0.0
                                && rounded_contains(&inner, ir, x, y))
                    },
                    &mut |_, _| c,
                );
            }
        }
    }

    fn draw_gradient(
        &mut self,
        l: &Layer,
        b: &Rect,
        inv: &Affine,
        area: IRect,
        dst: &mut Buf,
        clip: Option<&[f32]>,
    ) {
        if l.get(Prop::GradientType) != Value::Enum(consts::GRADIENT_AXIAL) {
            self.note(unsupported::GRADIENT_TYPE);
            return;
        }
        let Value::Colors(colors) = l.get(Prop::Colors) else {
            return;
        };
        if colors.is_empty() || b.size.width <= 0.0 || b.size.height <= 0.0 {
            return;
        }
        let locs = match l.get(Prop::Locations) {
            Value::Scalars(v) if v.len() == colors.len() => v,
            _ => {
                let n = colors.len();
                (0..n)
                    .map(|i| {
                        if n == 1 {
                            0.0
                        } else {
                            i as f64 / (n - 1) as f64
                        }
                    })
                    .collect()
            }
        };
        let s = point_of(l, Prop::StartPoint);
        let e = point_of(l, Prop::EndPoint);
        let (dx, dy) = (e.x - s.x, e.y - s.y);
        let len2 = dx * dx + dy * dy;
        let bb = *b;
        self.fill(
            dst,
            clip,
            inv,
            area,
            &mut |x, y| rounded_contains(&bb, 0.0, x, y),
            &mut |x, y| {
                let u = (x - bb.min_x()) / bb.size.width;
                let v = (y - bb.min_y()) / bb.size.height;
                let t = if len2 > 0.0 {
                    ((u - s.x) * dx + (v - s.y) * dy) / len2
                } else {
                    0.0
                };
                premul(&gradient_at(&colors, &locs, t))
            },
        );
    }

    fn draw_shape(
        &mut self,
        l: &Layer,
        map: &Affine,
        inv: &Affine,
        dst: &mut Buf,
        clip: Option<&[f32]>,
    ) {
        let Value::Path(Some(path)) = l.get(Prop::Path) else {
            return;
        };
        let area = IRect::covering(&map.bounds_of(&visual_rect(l)));
        let rule = match l.get(Prop::FillRule) {
            Value::Enum(e) => e,
            _ => consts::FILL_NONZERO,
        };
        let gfx = self.gfx;
        let mut err = None;
        if let Some(fc) = color_of(l, Prop::FillColor) {
            let c = premul(&fc);
            self.fill(
                dst,
                clip,
                inv,
                area,
                &mut |x, y| match gfx.fill_contains(&path, rule, x, y) {
                    Ok(v) => v,
                    Err(u) => {
                        err = Some(u);
                        false
                    }
                },
                &mut |_, _| c,
            );
        }
        let lw = l.scalar(Prop::LineWidth);
        if let Some(sc) = color_of(l, Prop::StrokeColor) {
            if lw > 0.0 {
                let st = Stroke {
                    line_width: lw,
                    start: l.scalar(Prop::StrokeStart),
                    end: l.scalar(Prop::StrokeEnd),
                };
                let c = premul(&sc);
                self.fill(
                    dst,
                    clip,
                    inv,
                    area,
                    &mut |x, y| match gfx.stroke_contains(&path, &st, x, y) {
                        Ok(v) => v,
                        Err(u) => {
                            err = Some(u);
                            false
                        }
                    },
                    &mut |_, _| c,
                );
            }
        }
        if let Some(u) = err {
            self.note(u);
        }
    }

    fn draw_text(
        &mut self,
        l: &Layer,
        b: &Rect,
        inv: &Affine,
        area: IRect,
        dst: &mut Buf,
        clip: Option<&[f32]>,
    ) {
        let Value::Text(s) = l.get(Prop::String) else {
            return;
        };
        if s.is_empty() {
            return;
        }
        let Some(fg) = color_of(l, Prop::ForegroundColor) else {
            return;
        };
        let size = l.scalar(Prop::FontSize);
        let align = match l.get(Prop::AlignmentMode) {
            Value::Enum(e) => e,
            _ => consts::ALIGN_NATURAL,
        };
        let c = premul(&fg);
        let gfx = self.gfx;
        let bb = *b;
        let mut err = None;
        self.fill(
            dst,
            clip,
            inv,
            area,
            &mut |x, y| match gfx.text_contains(&s, size, align, &bb, x, y) {
                Ok(v) => v,
                Err(u) => {
                    err = Some(u);
                    false
                }
            },
            &mut |_, _| c,
        );
        if let Some(u) = err {
            self.note(u);
        }
    }
}

/// CGGradient evaluation in straight RGBA, clamped at both ends.
pub fn gradient_at(colors: &[Color], locs: &[f64], t: f64) -> Color {
    let n = colors.len();
    if t <= locs[0] {
        return colors[0];
    }
    if t >= locs[n - 1] {
        return colors[n - 1];
    }
    let mut i = 0;
    while i + 2 < n && t >= locs[i + 1] {
        i += 1;
    }
    let span = locs[i + 1] - locs[i];
    let f = if span > 0.0 {
        (t - locs[i]) / span
    } else {
        1.0
    };
    let (a, b) = (colors[i], colors[i + 1]);
    Color::rgba(
        a.r + (b.r - a.r) * f,
        a.g + (b.g - a.g) * f,
        a.b + (b.b - a.b) * f,
        a.a + (b.a - a.a) * f,
    )
}

/// Writes a rendered region into an XRGB8888 buffer (bytes B, G, R, 0xFF).
pub fn store(buf: &[[f32; 4]], region: IRect, out: &mut [u8], stride: usize) {
    for y in 0..region.h {
        for x in 0..region.w {
            let p = buf[(y * region.w + x) as usize];
            let q = |v: f32| -> u8 {
                let v = v.clamp(0.0, 1.0) * 255.0;
                math::round(v as f64) as u8
            };
            let o = (region.y + y) as usize * stride + (region.x + x) as usize * 4;
            out[o] = q(p[2]);
            out[o + 1] = q(p[1]);
            out[o + 2] = q(p[0]);
            out[o + 3] = 0xFF;
        }
    }
}
