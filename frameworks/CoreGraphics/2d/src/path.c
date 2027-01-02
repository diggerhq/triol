/* Tirol CoreGraphics 2D: CGPath. Original code (Q01). */
#include "cg_internal.h"

static const int k_npts[5] = {1, 1, 2, 3, 0};

static void path_fin(void *o) {
    struct CGPath *p = o;
    free(p->types);
    free(p->pts);
}
struct CGPath *cg_path_alloc(void) { return cg_obj_new(sizeof(struct CGPath), path_fin); }

static bool grow(void **buf, size_t *cap, size_t need, size_t elsz) {
    if (need <= *cap) return true;
    size_t n = *cap ? *cap * 2 : 16;
    while (n < need) n *= 2;
    void *q = realloc(*buf, n * elsz);
    if (!q) return false;
    *buf = q;
    *cap = n;
    return true;
}

void cg_path_elem(struct CGPath *p, CGPathElementType t, const CGPoint *pts, int n) {
    if (!p) return;
    if (!grow((void **)&p->types, &p->cap_el, p->nel + 1, 1) ||
        !grow((void **)&p->pts, &p->cap_pt, p->npt + (size_t)n, sizeof(CGPoint)))
        return; /* out of memory: element dropped */
    p->types[p->nel++] = (uint8_t)t;
    for (int i = 0; i < n; i++) p->pts[p->npt++] = pts[i];
    if (t == kCGPathElementMoveToPoint) {
        p->start = pts[0];
        p->cur = pts[0];
        p->has_cur = true;
    } else if (t == kCGPathElementCloseSubpath) {
        p->cur = p->start;
    } else {
        p->cur = pts[n - 1];
    }
}

/* Emit an implicit moveto when a segment follows a closepath. */
static bool ensure_open(struct CGPath *p) {
    if (!p->has_cur) return false; /* no current point: ignored, as documented */
    if (p->nel && p->types[p->nel - 1] == kCGPathElementCloseSubpath) {
        CGPoint s = p->start;
        cg_path_elem(p, kCGPathElementMoveToPoint, &s, 1);
    }
    return true;
}

CGMutablePathRef CGPathCreateMutable(void) { return cg_path_alloc(); }

CGMutablePathRef CGPathCreateMutableCopyByTransformingPath(CGPathRef src, const CGAffineTransform *m) {
    if (!src) return NULL;
    struct CGPath *p = cg_path_alloc();
    if (!p) return NULL;
    CGPathAddPath(p, m, src);
    return p;
}
CGMutablePathRef CGPathCreateMutableCopy(CGPathRef src) { return CGPathCreateMutableCopyByTransformingPath(src, NULL); }
CGPathRef CGPathCreateCopy(CGPathRef src) { return CGPathCreateMutableCopy(src); }
CGPathRef CGPathCreateCopyByTransformingPath(CGPathRef src, const CGAffineTransform *m) {
    return CGPathCreateMutableCopyByTransformingPath(src, m);
}
CGPathRef CGPathCreateWithRect(CGRect r, const CGAffineTransform *m) {
    struct CGPath *p = cg_path_alloc();
    CGPathAddRect(p, m, r);
    return p;
}
CGPathRef CGPathCreateWithEllipseInRect(CGRect r, const CGAffineTransform *m) {
    struct CGPath *p = cg_path_alloc();
    CGPathAddEllipseInRect(p, m, r);
    return p;
}
CGPathRef CGPathCreateWithRoundedRect(CGRect r, CGFloat cw, CGFloat ch, const CGAffineTransform *m) {
    struct CGPath *p = cg_path_alloc();
    CGPathAddRoundedRect(p, m, r, cw, ch);
    return p;
}
CGPathRef CGPathRetain(CGPathRef p) { return cg_obj_retain((void *)p); }
void CGPathRelease(CGPathRef p) { cg_obj_release((void *)p); }

bool CGPathEqualToPath(CGPathRef a, CGPathRef b) {
    if (a == b) return true;
    if (!a || !b || a->nel != b->nel || a->npt != b->npt) return false;
    for (size_t i = 0; i < a->nel; i++)
        if (a->types[i] != b->types[i]) return false;
    for (size_t i = 0; i < a->npt; i++)
        if (!CGPointEqualToPoint(a->pts[i], b->pts[i])) return false;
    return true;
}

void CGPathMoveToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat x, CGFloat y) {
    CGPoint q = cg_xf(m, x, y);
    cg_path_elem(p, kCGPathElementMoveToPoint, &q, 1);
}
void CGPathAddLineToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat x, CGFloat y) {
    if (!p || !ensure_open(p)) return;
    CGPoint q = cg_xf(m, x, y);
    cg_path_elem(p, kCGPathElementAddLineToPoint, &q, 1);
}
void CGPathAddQuadCurveToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat cx, CGFloat cy, CGFloat x, CGFloat y) {
    if (!p || !ensure_open(p)) return;
    CGPoint q[2] = {cg_xf(m, cx, cy), cg_xf(m, x, y)};
    cg_path_elem(p, kCGPathElementAddQuadCurveToPoint, q, 2);
}
void CGPathAddCurveToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat c1x, CGFloat c1y,
                           CGFloat c2x, CGFloat c2y, CGFloat x, CGFloat y) {
    if (!p || !ensure_open(p)) return;
    CGPoint q[3] = {cg_xf(m, c1x, c1y), cg_xf(m, c2x, c2y), cg_xf(m, x, y)};
    cg_path_elem(p, kCGPathElementAddCurveToPoint, q, 3);
}
void CGPathCloseSubpath(CGMutablePathRef p) {
    if (!p || !p->has_cur) return;
    if (p->nel && p->types[p->nel - 1] == kCGPathElementCloseSubpath) return;
    cg_path_elem(p, kCGPathElementCloseSubpath, NULL, 0);
}

void CGPathAddRect(CGMutablePathRef p, const CGAffineTransform *m, CGRect r) {
    r = CGRectStandardize(r);
    double x0 = r.origin.x, y0 = r.origin.y, x1 = x0 + r.size.width, y1 = y0 + r.size.height;
    CGPathMoveToPoint(p, m, x0, y0);
    CGPathAddLineToPoint(p, m, x1, y0);
    CGPathAddLineToPoint(p, m, x1, y1);
    CGPathAddLineToPoint(p, m, x0, y1);
    CGPathCloseSubpath(p);
}
void CGPathAddRects(CGMutablePathRef p, const CGAffineTransform *m, const CGRect *r, size_t n) {
    for (size_t i = 0; i < n; i++) CGPathAddRect(p, m, r[i]);
}
void CGPathAddLines(CGMutablePathRef p, const CGAffineTransform *m, const CGPoint *pts, size_t n) {
    if (!n) return;
    CGPathMoveToPoint(p, m, pts[0].x, pts[0].y);
    for (size_t i = 1; i < n; i++) CGPathAddLineToPoint(p, m, pts[i].x, pts[i].y);
}

/* Cubic approximation of a circular arc of radius r about (cx,cy) from a0
 * sweeping d (|d| <= pi/2), in user space, then transformed. */
static void arc_seg(struct CGPath *p, const CGAffineTransform *m, double cx, double cy, double rx, double ry,
                    double a0, double d) {
    double k = 4.0 / 3.0 * __builtin_tan(d / 4);
    double c0 = cos(a0), s0 = sin(a0), c1 = cos(a0 + d), s1 = sin(a0 + d);
    CGPathAddCurveToPoint(p, m, cx + rx * (c0 - k * s0), cy + ry * (s0 + k * c0),
                          cx + rx * (c1 + k * s1), cy + ry * (s1 - k * c1), cx + rx * c1, cy + ry * s1);
}
static void arc_sweep(struct CGPath *p, const CGAffineTransform *m, double cx, double cy, double rx, double ry,
                      double a0, double d) {
    double sx = cx + rx * cos(a0), sy = cy + ry * sin(a0);
    if (p->has_cur && !(p->nel && p->types[p->nel - 1] == kCGPathElementCloseSubpath))
        CGPathAddLineToPoint(p, m, sx, sy);
    else
        CGPathMoveToPoint(p, m, sx, sy);
    int n = (int)ceil(fabs(d) / (CG_PI / 2) - 1e-9);
    if (n < 1) n = 1;
    double step = d / n;
    for (int i = 0; i < n; i++) arc_seg(p, m, cx, cy, rx, ry, a0 + i * step, step);
}

void CGPathAddEllipseInRect(CGMutablePathRef p, const CGAffineTransform *m, CGRect r) {
    if (!p) return;
    r = CGRectStandardize(r);
    double rx = r.size.width / 2, ry = r.size.height / 2;
    double cx = r.origin.x + rx, cy = r.origin.y + ry;
    CGPathMoveToPoint(p, m, cx + rx, cy);
    for (int i = 0; i < 4; i++) arc_seg(p, m, cx, cy, rx, ry, i * CG_PI / 2, CG_PI / 2);
    CGPathCloseSubpath(p);
}

void CGPathAddRoundedRect(CGMutablePathRef p, const CGAffineTransform *m, CGRect r, CGFloat cw, CGFloat ch) {
    if (!p) return;
    r = CGRectStandardize(r);
    if (cw <= 0 || ch <= 0) { CGPathAddRect(p, m, r); return; }
    if (cw > r.size.width / 2) cw = r.size.width / 2;
    if (ch > r.size.height / 2) ch = r.size.height / 2;
    double x0 = r.origin.x, y0 = r.origin.y, x1 = x0 + r.size.width, y1 = y0 + r.size.height;
    CGPathMoveToPoint(p, m, x0 + cw, y0);
    CGPathAddLineToPoint(p, m, x1 - cw, y0);
    arc_seg(p, m, x1 - cw, y0 + ch, cw, ch, -CG_PI / 2, CG_PI / 2);
    CGPathAddLineToPoint(p, m, x1, y1 - ch);
    arc_seg(p, m, x1 - cw, y1 - ch, cw, ch, 0, CG_PI / 2);
    CGPathAddLineToPoint(p, m, x0 + cw, y1);
    arc_seg(p, m, x0 + cw, y1 - ch, cw, ch, CG_PI / 2, CG_PI / 2);
    CGPathAddLineToPoint(p, m, x0, y0 + ch);
    arc_seg(p, m, x0 + cw, y0 + ch, cw, ch, CG_PI, CG_PI / 2);
    CGPathCloseSubpath(p);
}

void CGPathAddRelativeArc(CGMutablePathRef p, const CGAffineTransform *m, CGFloat x, CGFloat y, CGFloat r,
                          CGFloat a0, CGFloat d) {
    if (!p) return;
    arc_sweep(p, m, x, y, r, r, a0, d);
}

void CGPathAddArc(CGMutablePathRef p, const CGAffineTransform *m, CGFloat x, CGFloat y, CGFloat r,
                  CGFloat a0, CGFloat a1, bool clockwise) {
    if (!p) return;
    /* y-up user space: clockwise means decreasing angle. A sweep wraps into
     * one turn; an exact multiple of a full turn draws a full circle. */
    double d = a1 - a0;
    if (!clockwise) {
        if (d < 0) { d = fmod(d, 2 * CG_PI); if (d < 0) d += 2 * CG_PI; }
        else if (d > 2 * CG_PI) d = 2 * CG_PI;
    } else {
        if (d > 0) { d = fmod(d, 2 * CG_PI); if (d > 0) d -= 2 * CG_PI; }
        else if (d < -2 * CG_PI) d = -2 * CG_PI;
    }
    arc_sweep(p, m, x, y, r, r, a0, d);
}

void CGPathAddArcToPoint(CGMutablePathRef p, const CGAffineTransform *m, CGFloat x1, CGFloat y1,
                         CGFloat x2, CGFloat y2, CGFloat r) {
    if (!p || !p->has_cur) return;
    CGPoint c0 = p->cur;
    if (m) c0 = CGPointApplyAffineTransform(c0, CGAffineTransformInvert(*m));
    double ux = c0.x - x1, uy = c0.y - y1, vx = x2 - x1, vy = y2 - y1;
    double lu = sqrt(ux * ux + uy * uy), lv = sqrt(vx * vx + vy * vy);
    double cross = ux * vy - uy * vx;
    if (r <= 0 || lu == 0 || lv == 0 || fabs(cross) < 1e-12 * lu * lv) {
        CGPathAddLineToPoint(p, m, x1, y1);
        return;
    }
    ux /= lu; uy /= lu; vx /= lv; vy /= lv;
    double cosang = ux * vx + uy * vy;
    double half = acos(cosang < -1 ? -1 : (cosang > 1 ? 1 : cosang)) / 2;
    double t = r / __builtin_tan(half);
    double t1x = x1 + ux * t, t1y = y1 + uy * t, t2x = x1 + vx * t, t2y = y1 + vy * t;
    double bx = ux + vx, by = uy + vy, bl = sqrt(bx * bx + by * by);
    double dist = r / sin(half);
    double cx = x1 + bx / bl * dist, cy = y1 + by / bl * dist;
    double a0 = atan2(t1y - cy, t1x - cx), a1 = atan2(t2y - cy, t2x - cx);
    double d = a1 - a0;
    while (d > CG_PI) d -= 2 * CG_PI;
    while (d < -CG_PI) d += 2 * CG_PI;
    CGPathAddLineToPoint(p, m, t1x, t1y);
    arc_sweep(p, m, cx, cy, r, r, a0, d);
}

void CGPathAddPath(CGMutablePathRef dst, const CGAffineTransform *m, CGPathRef src) {
    if (!dst || !src) return;
    const CGPoint *q = src->pts;
    for (size_t i = 0; i < src->nel; i++) {
        int t = src->types[i], n = k_npts[t];
        CGPoint tp[3];
        for (int j = 0; j < n; j++) tp[j] = cg_xf(m, q[j].x, q[j].y);
        if (t == kCGPathElementMoveToPoint || t == kCGPathElementCloseSubpath || ensure_open(dst))
            cg_path_elem(dst, t, tp, n);
        q += n;
    }
}

bool CGPathIsEmpty(CGPathRef p) { return !p || p->nel == 0; }

bool CGPathIsRect(CGPathRef p, CGRect *rect) {
    if (!p) return false;
    size_t n = p->nel;
    if (n < 4 || n > 6 || p->types[0] != kCGPathElementMoveToPoint) return false;
    size_t lines = 0;
    for (size_t i = 1; i < n; i++) {
        if (p->types[i] == kCGPathElementAddLineToPoint) lines++;
        else if (!(p->types[i] == kCGPathElementCloseSubpath && i == n - 1)) return false;
    }
    if (lines < 3 || lines > 4) return false;
    const CGPoint *q = p->pts;
    if (lines == 4 && !CGPointEqualToPoint(q[4], q[0])) return false;
    for (int i = 0; i < 4; i++) {
        CGPoint a = q[i], b = q[(i + 1) % 4];
        if (a.x != b.x && a.y != b.y) return false;
    }
    bool horiz0 = q[0].y == q[1].y;
    for (int i = 0; i < 4; i++) {
        CGPoint a = q[i], b = q[(i + 1) % 4];
        bool h = a.y == b.y;
        if (h != ((i % 2 == 0) == horiz0)) return false;
        if (CGPointEqualToPoint(a, b)) return false;
    }
    if (rect) {
        double x0 = cg_min(q[0].x, q[2].x), y0 = cg_min(q[0].y, q[2].y);
        *rect = CGRectMake(x0, y0, fabs(q[2].x - q[0].x), fabs(q[2].y - q[0].y));
    }
    return true;
}

CGPoint CGPathGetCurrentPoint(CGPathRef p) { return (p && p->has_cur) ? p->cur : CGPointZero; }

CGRect CGPathGetBoundingBox(CGPathRef p) {
    if (!p || p->npt == 0) return CGRectNull;
    double x0 = CG_INF, y0 = CG_INF, x1 = -CG_INF, y1 = -CG_INF;
    for (size_t i = 0; i < p->npt; i++) {
        x0 = cg_min(x0, p->pts[i].x); y0 = cg_min(y0, p->pts[i].y);
        x1 = cg_max(x1, p->pts[i].x); y1 = cg_max(y1, p->pts[i].y);
    }
    return CGRectMake(x0, y0, x1 - x0, y1 - y0);
}

/* Extend [lo,hi] by the extrema of a cubic Bezier in one coordinate. */
static void cubic_extrema(double p0, double p1, double p2, double p3, double *lo, double *hi) {
    double a = -p0 + 3 * p1 - 3 * p2 + p3, b = 2 * (p0 - 2 * p1 + p2), c = p1 - p0;
    double ts[2];
    int n = 0;
    if (fabs(a) < 1e-12) {
        if (fabs(b) > 1e-12) ts[n++] = -c / b;
    } else {
        double disc = b * b - 4 * a * c;
        if (disc >= 0) {
            double s = sqrt(disc);
            ts[n++] = (-b + s) / (2 * a);
            ts[n++] = (-b - s) / (2 * a);
        }
    }
    for (int i = 0; i < n; i++) {
        double t = ts[i];
        if (t <= 0 || t >= 1) continue;
        double u = 1 - t;
        double v = u * u * u * p0 + 3 * u * u * t * p1 + 3 * u * t * t * p2 + t * t * t * p3;
        if (v < *lo) *lo = v;
        if (v > *hi) *hi = v;
    }
}

CGRect CGPathGetPathBoundingBox(CGPathRef p) {
    if (!p || p->npt == 0) return CGRectNull;
    double x0 = CG_INF, y0 = CG_INF, x1 = -CG_INF, y1 = -CG_INF;
    const CGPoint *q = p->pts;
    CGPoint cur = {0, 0};
    for (size_t i = 0; i < p->nel; i++) {
        int t = p->types[i], n = k_npts[t];
        if (n) {
            CGPoint e = q[n - 1];
            x0 = cg_min(x0, e.x); y0 = cg_min(y0, e.y); x1 = cg_max(x1, e.x); y1 = cg_max(y1, e.y);
            if (t != kCGPathElementMoveToPoint) {
                x0 = cg_min(x0, cur.x); y0 = cg_min(y0, cur.y); x1 = cg_max(x1, cur.x); y1 = cg_max(y1, cur.y);
            }
        }
        if (t == kCGPathElementAddQuadCurveToPoint) {
            CGPoint c1 = {cur.x + 2.0 / 3 * (q[0].x - cur.x), cur.y + 2.0 / 3 * (q[0].y - cur.y)};
            CGPoint c2 = {q[1].x + 2.0 / 3 * (q[0].x - q[1].x), q[1].y + 2.0 / 3 * (q[0].y - q[1].y)};
            cubic_extrema(cur.x, c1.x, c2.x, q[1].x, &x0, &x1);
            cubic_extrema(cur.y, c1.y, c2.y, q[1].y, &y0, &y1);
        } else if (t == kCGPathElementAddCurveToPoint) {
            cubic_extrema(cur.x, q[0].x, q[1].x, q[2].x, &x0, &x1);
            cubic_extrema(cur.y, q[0].y, q[1].y, q[2].y, &y0, &y1);
        }
        if (n) cur = q[n - 1];
        q += n;
    }
    return CGRectMake(x0, y0, x1 - x0, y1 - y0);
}

bool CGPathContainsPoint(CGPathRef p, const CGAffineTransform *m, CGPoint pt, bool eo) {
    if (!p) return false;
    cg_edges e = {0};
    cg_flatten(p, m, 0.01, &e);
    int wind = 0;
    for (size_t i = 0; i < e.n; i++) {
        double *s = e.seg + 4 * i;
        double ax = s[0], ay = s[1], bx = s[2], by = s[3];
        if ((ay <= pt.y) == (by <= pt.y)) continue;
        double x = ax + (pt.y - ay) * (bx - ax) / (by - ay);
        if (x > pt.x) wind += by > ay ? 1 : -1;
    }
    cg_edges_free(&e);
    return eo ? (wind & 1) != 0 : wind != 0;
}

void CGPathApply(CGPathRef p, void *info, CGPathApplierFunction fn) {
    if (!p || !fn) return;
    CGPoint *q = p->pts;
    for (size_t i = 0; i < p->nel; i++) {
        CGPathElement el = {(CGPathElementType)p->types[i], q};
        fn(info, &el);
        q += k_npts[p->types[i]];
    }
}

CGPathRef CGPathCreateCopyByStrokingPath(CGPathRef p, const CGAffineTransform *m, CGFloat w, CGLineCap cap,
                                         CGLineJoin join, CGFloat miter) {
    if (!p) return NULL;
    cg_stroke_style s = {w, miter, cap, join, NULL, 0, 0};
    struct CGPath *out = cg_stroke_path(p, &s, 0.05);
    if (m && out) {
        struct CGPath *t = CGPathCreateMutableCopyByTransformingPath(out, m);
        cg_obj_release(out);
        out = t;
    }
    return out;
}
CGPathRef CGPathCreateCopyByDashingPath(CGPathRef p, const CGAffineTransform *m, CGFloat phase,
                                        const CGFloat *lengths, size_t n) {
    if (!p) return NULL;
    struct CGPath *out = cg_dash_path(p, lengths, n, phase, 0.05);
    if (m && out) {
        struct CGPath *t = CGPathCreateMutableCopyByTransformingPath(out, m);
        cg_obj_release(out);
        out = t;
    }
    return out;
}
