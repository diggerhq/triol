/* Tirol CoreGraphics 2D: stroker and dasher. Original code (Q01).
 *
 * The stroke outline is a union of simple pieces (segment quads, joins, caps),
 * each emitted as a closed polygon with positive orientation, so filling the
 * result with the non-zero rule gives the union exactly. */
#include "cg_internal.h"

typedef struct { double x, y; bool smooth; } vtx;
typedef struct { vtx *v; size_t n, cap; bool closed, seg; } poly;
typedef struct { poly *p; size_t n, cap; } polys;

static void vpush(poly *p, double x, double y, bool smooth) {
    if (p->n && p->v[p->n - 1].x == x && p->v[p->n - 1].y == y) return;
    if (p->n == p->cap) {
        size_t nc = p->cap ? p->cap * 2 : 16;
        vtx *q = realloc(p->v, nc * sizeof(vtx));
        if (!q) return;
        p->v = q;
        p->cap = nc;
    }
    p->v[p->n].x = x; p->v[p->n].y = y; p->v[p->n].smooth = smooth;
    p->n++;
}
static poly *newpoly(polys *ps) {
    if (ps->n == ps->cap) {
        size_t nc = ps->cap ? ps->cap * 2 : 8;
        poly *q = realloc(ps->p, nc * sizeof(poly));
        if (!q) return NULL;
        ps->p = q;
        ps->cap = nc;
    }
    poly *p = &ps->p[ps->n++];
    p->v = NULL; p->n = p->cap = 0; p->closed = false; p->seg = false;
    return p;
}
static void freepolys(polys *ps) {
    for (size_t i = 0; i < ps->n; i++) free(ps->p[i].v);
    free(ps->p);
}

static int nseg(double dd, double tol) {
    double n = ceil(sqrt(dd / (tol * 8.0 / 6.0)));
    if (!(n >= 1)) n = 1;
    if (n > 1000) n = 1000;
    return (int)n;
}

/* Flatten keeping subpath structure. Vertices inside a curve are "smooth". */
static void to_polys(const struct CGPath *p, double tol, polys *out) {
    static const int np[5] = {1, 1, 2, 3, 0};
    const CGPoint *q = p->pts;
    poly *cur = NULL;
    double cx = 0, cy = 0;
    for (size_t i = 0; i < p->nel; i++) {
        int t = p->types[i];
        const CGPoint *v = q;
        q += np[t];
        if (t == kCGPathElementMoveToPoint) {
            cur = newpoly(out);
            if (!cur) return;
            cx = v[0].x; cy = v[0].y;
            vpush(cur, cx, cy, false);
            continue;
        }
        if (!cur) continue;
        if (t != kCGPathElementCloseSubpath) cur->seg = true;
        if (t == kCGPathElementAddLineToPoint) {
            vpush(cur, v[0].x, v[0].y, false);
            cx = v[0].x; cy = v[0].y;
        } else if (t == kCGPathElementAddQuadCurveToPoint) {
            double ddx = cx - 2 * v[0].x + v[1].x, ddy = cy - 2 * v[0].y + v[1].y;
            int n = nseg(sqrt(ddx * ddx + ddy * ddy), tol);
            for (int k = 1; k <= n; k++) {
                double tt = (double)k / n, u = 1 - tt;
                vpush(cur, u * u * cx + 2 * u * tt * v[0].x + tt * tt * v[1].x,
                      u * u * cy + 2 * u * tt * v[0].y + tt * tt * v[1].y, k < n);
            }
            cx = v[1].x; cy = v[1].y;
        } else if (t == kCGPathElementAddCurveToPoint) {
            double d1x = cx - 2 * v[0].x + v[1].x, d1y = cy - 2 * v[0].y + v[1].y;
            double d2x = v[0].x - 2 * v[1].x + v[2].x, d2y = v[0].y - 2 * v[1].y + v[2].y;
            int n = nseg(1.5 * cg_max(sqrt(d1x * d1x + d1y * d1y), sqrt(d2x * d2x + d2y * d2y)), tol);
            for (int k = 1; k <= n; k++) {
                double tt = (double)k / n, u = 1 - tt;
                double b0 = u * u * u, b1 = 3 * u * u * tt, b2 = 3 * u * tt * tt, b3 = tt * tt * tt;
                double x = b0 * cx + b1 * v[0].x + b2 * v[1].x + b3 * v[2].x;
                double y = b0 * cy + b1 * v[0].y + b2 * v[1].y + b3 * v[2].y;
                if (k == n) { x = v[2].x; y = v[2].y; }
                vpush(cur, x, y, k < n);
            }
            cx = v[2].x; cy = v[2].y;
        } else { /* close */
            cur->closed = true;
            if (cur->n > 1 && cur->v[cur->n - 1].x == cur->v[0].x && cur->v[cur->n - 1].y == cur->v[0].y) {
                cur->n--;
            }
            cx = cur->v[0].x; cy = cur->v[0].y;
            double sx = cx, sy = cy;
            cur = newpoly(out); /* a segment after close starts at the subpath start */
            if (!cur) return;
            vpush(cur, sx, sy, false);
        }
    }
}

/* Emit a closed polygon with positive orientation. */
static void emit(struct CGPath *o, const double *xy, int n) {
    double a = 0;
    for (int i = 0; i < n; i++) {
        int j = (i + 1) % n;
        a += xy[2 * i] * xy[2 * j + 1] - xy[2 * j] * xy[2 * i + 1];
    }
    if (fabs(a) < 1e-12) return;
    for (int k = 0; k < n; k++) {
        int i = a > 0 ? k : n - 1 - k;
        CGPoint pt = {xy[2 * i], xy[2 * i + 1]};
        cg_path_elem(o, k ? kCGPathElementAddLineToPoint : kCGPathElementMoveToPoint, &pt, 1);
    }
    cg_path_elem(o, kCGPathElementCloseSubpath, NULL, 0);
}
static void circle(struct CGPath *o, double x, double y, double r) {
    CGPathAddEllipseInRect(o, NULL, CGRectMake(x - r, y - r, 2 * r, 2 * r));
}

static void join(struct CGPath *o, const cg_stroke_style *s, double px, double py, double ax, double ay,
                 double bx, double by, bool smooth) {
    /* a: unit direction into the vertex, b: unit direction out of it */
    double hw = s->width / 2;
    double cross = ax * by - ay * bx, dot = ax * bx + ay * by;
    if (fabs(cross) < 1e-12 && dot > 0) return;
    CGLineJoin jt = smooth ? kCGLineJoinMiter : s->join;
    double ml = smooth ? 10 : s->miter;
    if (jt == kCGLineJoinRound) { circle(o, px, py, hw); return; }
    /* outer side: left normals when turning right (cross < 0) */
    double sg = cross > 0 ? -1 : 1;
    double n0x = -ay * hw * sg, n0y = ax * hw * sg, n1x = -by * hw * sg, n1y = bx * hw * sg;
    if (jt == kCGLineJoinMiter) {
        /* miter length ratio = 1/sin(theta/2), theta the angle between segments */
        double cos_t = -dot, sin_half = sqrt((1 - cos_t) / 2);
        if (sin_half > 1e-9 && 1.0 / sin_half <= ml) {
            double mx = n0x + n1x, my = n0y + n1y, ml2 = sqrt(mx * mx + my * my);
            double len = hw / sin_half;
            double q[8] = {px, py, px + n0x, py + n0y, px + mx / ml2 * len, py + my / ml2 * len, px + n1x, py + n1y};
            emit(o, q, 4);
            return;
        }
    }
    double q[6] = {px, py, px + n0x, py + n0y, px + n1x, py + n1y};
    emit(o, q, 3);
}

static void cap(struct CGPath *o, const cg_stroke_style *s, double px, double py, double dx, double dy) {
    /* d: unit direction pointing outward from the path end */
    double hw = s->width / 2;
    if (s->cap == kCGLineCapRound) circle(o, px, py, hw);
    else if (s->cap == kCGLineCapSquare) {
        double nx = -dy * hw, ny = dx * hw, ex = dx * hw, ey = dy * hw;
        double q[8] = {px + nx, py + ny, px + nx + ex, py + ny + ey, px - nx + ex, py - ny + ey, px - nx, py - ny};
        emit(o, q, 4);
    }
}

static void stroke_poly(struct CGPath *o, const poly *p, const cg_stroke_style *s) {
    double hw = s->width / 2;
    size_t n = p->n;
    if (n == 0 || !p->seg) return;
    if (n == 1) { /* zero-length subpath: caps only, oriented along +x */
        if (s->cap == kCGLineCapRound) circle(o, p->v[0].x, p->v[0].y, hw);
        else if (s->cap == kCGLineCapSquare) {
            double q[8] = {p->v[0].x - hw, p->v[0].y - hw, p->v[0].x + hw, p->v[0].y - hw,
                           p->v[0].x + hw, p->v[0].y + hw, p->v[0].x - hw, p->v[0].y + hw};
            emit(o, q, 4);
        }
        return;
    }
    size_t nsegs = p->closed ? n : n - 1;
    for (size_t i = 0; i < nsegs; i++) {
        const vtx *a = &p->v[i], *b = &p->v[(i + 1) % n];
        double dx = b->x - a->x, dy = b->y - a->y, l = sqrt(dx * dx + dy * dy);
        if (l == 0) continue;
        double nx = -dy / l * hw, ny = dx / l * hw;
        double q[8] = {a->x + nx, a->y + ny, b->x + nx, b->y + ny, b->x - nx, b->y - ny, a->x - nx, a->y - ny};
        emit(o, q, 4);
    }
    size_t j0 = p->closed ? 0 : 1, j1 = p->closed ? n : n - 1;
    for (size_t j = j0; j < j1; j++) {
        const vtx *pr = &p->v[(j + n - 1) % n], *v = &p->v[j], *nx = &p->v[(j + 1) % n];
        double ax = v->x - pr->x, ay = v->y - pr->y, la = sqrt(ax * ax + ay * ay);
        double bx = nx->x - v->x, by = nx->y - v->y, lb = sqrt(bx * bx + by * by);
        if (la == 0 || lb == 0) continue;
        join(o, s, v->x, v->y, ax / la, ay / la, bx / lb, by / lb, v->smooth);
    }
    if (!p->closed) {
        double dx = p->v[0].x - p->v[1].x, dy = p->v[0].y - p->v[1].y, l = sqrt(dx * dx + dy * dy);
        cap(o, s, p->v[0].x, p->v[0].y, dx / l, dy / l);
        dx = p->v[n - 1].x - p->v[n - 2].x; dy = p->v[n - 1].y - p->v[n - 2].y; l = sqrt(dx * dx + dy * dy);
        cap(o, s, p->v[n - 1].x, p->v[n - 1].y, dx / l, dy / l);
    }
}

/* Split polylines into dashes. Returns a new set of open polylines. */
static void dash_polys(const polys *in, const double *dash, size_t nd, double phase, polys *out) {
    double total = 0;
    for (size_t i = 0; i < nd; i++) total += dash[i] > 0 ? dash[i] : 0;
    if (total <= 0) { /* no usable pattern: copy */
        for (size_t i = 0; i < in->n; i++) {
            poly *d = newpoly(out);
            if (!d) return;
            d->seg = in->p[i].seg;
            for (size_t k = 0; k < in->p[i].n; k++) vpush(d, in->p[i].v[k].x, in->p[i].v[k].y, in->p[i].v[k].smooth);
            if (in->p[i].closed && in->p[i].n) vpush(d, in->p[i].v[0].x, in->p[i].v[0].y, false);
        }
        return;
    }
    for (size_t pi = 0; pi < in->n; pi++) {
        const poly *p = &in->p[pi];
        size_t n = p->n;
        if (n < 2) continue;
        double ph = fmod(phase, total);
        if (ph < 0) ph += total;
        size_t di = 0;
        while (ph >= dash[di]) { ph -= dash[di]; di = (di + 1) % nd; }
        double left = dash[di] - ph;
        bool on = (di % 2) == 0;
        poly *d = NULL;
        if (on) { d = newpoly(out); if (!d) return; d->seg = true; vpush(d, p->v[0].x, p->v[0].y, false); }
        size_t nsegs = p->closed ? n : n - 1;
        for (size_t i = 0; i < nsegs; i++) {
            const vtx *a = &p->v[i], *b = &p->v[(i + 1) % n];
            double dx = b->x - a->x, dy = b->y - a->y, l = sqrt(dx * dx + dy * dy), pos = 0;
            while (l - pos > left) {
                pos += left;
                double x = a->x + dx * pos / l, y = a->y + dy * pos / l;
                if (on) vpush(d, x, y, false);
                on = !on;
                di = (di + 1) % nd;
                left = dash[di];
                if (on) { d = newpoly(out); if (!d) return; d->seg = true; vpush(d, x, y, false); }
            }
            left -= l - pos;
            if (on) vpush(d, b->x, b->y, b->smooth);
        }
    }
}

struct CGPath *cg_dash_path(const struct CGPath *p, const double *dash, size_t nd, double phase, double tol) {
    struct CGPath *o = cg_path_alloc();
    if (!o || !p) return o;
    polys in = {0}, ds = {0};
    to_polys(p, tol, &in);
    dash_polys(&in, dash, nd, phase, &ds);
    for (size_t i = 0; i < ds.n; i++) {
        for (size_t k = 0; k < ds.p[i].n; k++) {
            CGPoint pt = {ds.p[i].v[k].x, ds.p[i].v[k].y};
            cg_path_elem(o, k ? kCGPathElementAddLineToPoint : kCGPathElementMoveToPoint, &pt, 1);
        }
    }
    freepolys(&in);
    freepolys(&ds);
    return o;
}

struct CGPath *cg_stroke_path(const struct CGPath *p, const cg_stroke_style *s, double tol) {
    struct CGPath *o = cg_path_alloc();
    if (!o || !p || !(s->width > 0)) return o;
    polys in = {0};
    to_polys(p, tol, &in);
    bool dashed = false;
    if (s->ndash) {
        for (size_t i = 0; i < s->ndash; i++) if (s->dash[i] > 0) dashed = true;
    }
    if (dashed) {
        polys ds = {0};
        dash_polys(&in, s->dash, s->ndash, s->phase, &ds);
        freepolys(&in);
        in = ds;
    }
    /* a subpath that is only a moveto is not stroked; a zero-length segment
     * gets its caps (stroke_poly, n == 1) */
    for (size_t i = 0; i < in.n; i++) stroke_poly(o, &in.p[i], s);
    freepolys(&in);
    return o;
}
