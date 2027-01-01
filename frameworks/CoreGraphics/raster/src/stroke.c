/* Tirol CoreGraphics raster (Q01-1): stroker and dasher. Original code,
 * Apache-2.0.
 *
 * The stroke of a polyline is the union of one rectangle per segment, one
 * wedge per join on the outer side of the turn and one cap per open end. We
 * emit it as a single contour per open polyline (left side forward, end cap,
 * right side backward, start cap) and two contours per closed one. At each
 * vertex the inner side runs through the vertex itself ("pivot"), so the
 * contour is exactly the sum of the piece boundaries, all with the same
 * orientation: filled with the nonzero rule it covers the union. The outline
 * is built in user space and mapped to device space point by point, so a
 * non-uniform transform shears the pen as CoreGraphics does.
 *
 * Inside flattened curves the join is always round so curves stay smooth;
 * the style's join applies at element boundaries. Miter joins fall back to
 * bevel when 1/sin(phi/2) > miter limit, phi being the angle between the
 * segments. Dashing walks the flattened subpath; a closed subpath whose
 * pattern is on both at its start and at its end joins its last dash to its
 * first across the start point. */
#include "internal.h"

typedef struct {
    const cgr_affine *m;
    double h;       /* half width */
    double tol;     /* user-space tolerance */
    double miter;
    cgr_cap cap;
    cgr_join join;
    cgr_edges *out;
    /* current contour (device space) */
    size_t n, capn;
    double *xy;
    cgr_status st;
} stroker;

static void put(stroker *s, double x, double y) {
    if (s->st) return;
    if (s->n == s->capn) {
        size_t nc = s->capn ? 2 * s->capn : 64;
        double *q = realloc(s->xy, nc * 2 * sizeof(double));
        if (!q) { s->st = CGR_ENOMEM; return; }
        s->xy = q;
        s->capn = nc;
    }
    cgr_affine_apply(s->m, x, y, &s->xy[2 * s->n], &s->xy[2 * s->n + 1]);
    s->n++;
}

static void end_contour(stroker *s) {
    for (size_t k = 0; k < s->n && !s->st; k++) {
        size_t j = (k + 1) % s->n;
        s->st = cgr_edges_add(s->out, s->xy[2 * k], s->xy[2 * k + 1], s->xy[2 * j], s->xy[2 * j + 1]);
    }
    s->n = 0;
}

/* points on the circle (cx,cy,h) strictly between angles a0 and a0+sweep */
static void arc_pts(stroker *s, double cx, double cy, double a0, double sweep) {
    double step = s->tol < s->h ? 2 * acos(1 - s->tol / s->h) : M_PI / 2;
    if (!(step > 1e-4)) step = 1e-4;
    int k = (int)ceil(fabs(sweep) / step);
    if (k > 100000) k = 100000;
    for (int i = 1; i < k; i++) {
        double a = a0 + sweep * i / k;
        put(s, cx + s->h * cos(a), cy + s->h * sin(a));
    }
}

/* Left side at vertex (px,py) turning from unit d0 to unit d1: emits from
 * P + h*n0 to P + h*n1 with n = d rotated +90 degrees. */
static void join(stroker *s, double px, double py, double d0x, double d0y, double d1x, double d1y, int corner) {
    double h = s->h;
    double n0x = -d0y, n0y = d0x, n1x = -d1y, n1y = d1x;
    double cr = d0x * d1y - d0y * d1x, dot = d0x * d1x + d0y * d1y;
    put(s, px + h * n0x, py + h * n0y);
    if (cr == 0 && dot > 0) return; /* straight on: the next segment continues from here */
    if (cr > 0) {
        /* left turn: left is the inner side; go through the pivot */
        put(s, px, py);
        put(s, px + h * n1x, py + h * n1y);
        return;
    }
    /* right turn or reversal: left is the outer side */
    cgr_join j = corner ? s->join : CGR_JOIN_ROUND;
    if (j == CGR_JOIN_MITER && dot > -1 + 1e-12) {
        double ratio2 = 2 / (1 + dot); /* (1/sin(phi/2))^2 */
        if (ratio2 <= s->miter * s->miter) {
            double k = h / (1 + (n0x * n1x + n0y * n1y));
            put(s, px + (n0x + n1x) * k, py + (n0y + n1y) * k);
        }
    } else if (j == CGR_JOIN_ROUND) {
        double a0 = atan2(n0y, n0x);
        double sweep = atan2(cr, dot); /* signed turn angle in (-pi, pi] */
        if (cr == 0) sweep = -M_PI;    /* reversal: round the front */
        arc_pts(s, px, py, a0, sweep);
    }
    put(s, px + h * n1x, py + h * n1y);
}

/* End cap at P for direction d: from P + h*n (already emitted) to P - h*n (emitted here). */
static void cap(stroker *s, double px, double py, double dx, double dy) {
    double h = s->h, nx = -dy, ny = dx;
    if (s->cap == CGR_CAP_SQUARE) {
        put(s, px + h * (nx + dx), py + h * (ny + dy));
        put(s, px + h * (-nx + dx), py + h * (-ny + dy));
    } else if (s->cap == CGR_CAP_ROUND) {
        arc_pts(s, px, py, atan2(ny, nx), -M_PI);
    }
    put(s, px - h * nx, py - h * ny);
}

static void unit(double x, double y, double *ux, double *uy) {
    double l = hypot(x, y);
    *ux = x / l;
    *uy = y / l;
}

/* A zero-length piece. With no direction (a degenerate subpath) only round
 * caps paint, as in the PDF imaging model CG follows; a zero-length dash has
 * the direction of its segment, so square caps paint an oriented square. */
static void degenerate(stroker *s, double px, double py, double dx, double dy) {
    if (s->cap == CGR_CAP_BUTT) return;
    if (dx == 0 && dy == 0) {
        if (s->cap != CGR_CAP_ROUND) return;
        dx = 1;
    }
    unit(dx, dy, &dx, &dy);
    put(s, px - s->h * dy, py + s->h * dx);
    cap(s, px, py, dx, dy);    /* front half */
    cap(s, px, py, -dx, -dy);  /* back half */
    s->n--;                    /* last point repeats the first */
    end_contour(s);
}

static void stroke_poly(stroker *s, const cgr_poly *p) {
    size_t n = p->n;
    const double *q = p->xy;
    int closed = p->closed;
    if (closed && n > 1 && q[0] == q[2 * n - 2] && q[1] == q[2 * n - 1]) n--;
    if (n == 0) return;
    if (n == 1) {
        if (p->drawn) degenerate(s, q[0], q[1], p->dx, p->dy);
        return;
    }
    size_t nseg = closed ? n : n - 1;
    double *d = malloc(sizeof(double) * 2 * nseg);
    if (!d) { s->st = CGR_ENOMEM; return; }
    for (size_t i = 0; i < nseg; i++) {
        size_t j = (i + 1) % n;
        unit(q[2 * j] - q[2 * i], q[2 * j + 1] - q[2 * i + 1], &d[2 * i], &d[2 * i + 1]);
    }
    if (closed) {
        for (size_t k = 0; k < n; k++) {
            size_t pk = (k + n - 1) % n;
            join(s, q[2 * k], q[2 * k + 1], d[2 * pk], d[2 * pk + 1], d[2 * k], d[2 * k + 1], p->corner[k]);
        }
        end_contour(s);
        for (size_t kk = n; kk-- > 0;) {
            /* backward: incoming -d[k], outgoing -d[k-1] */
            size_t pk = (kk + n - 1) % n;
            join(s, q[2 * kk], q[2 * kk + 1], -d[2 * kk], -d[2 * kk + 1], -d[2 * pk], -d[2 * pk + 1], p->corner[kk]);
        }
        end_contour(s);
    } else {
        put(s, q[0] - s->h * d[1], q[1] + s->h * d[0]);
        for (size_t k = 1; k + 1 < n; k++)
            join(s, q[2 * k], q[2 * k + 1], d[2 * k - 2], d[2 * k - 1], d[2 * k], d[2 * k + 1], p->corner[k]);
        double ex = q[2 * n - 2], ey = q[2 * n - 1], dx = d[2 * nseg - 2], dy = d[2 * nseg - 1];
        put(s, ex - s->h * dy, ey + s->h * dx);
        cap(s, ex, ey, dx, dy);
        for (size_t k = n - 2; k >= 1; k--)
            join(s, q[2 * k], q[2 * k + 1], -d[2 * k], -d[2 * k + 1], -d[2 * k - 2], -d[2 * k - 1], p->corner[k]);
        put(s, q[0] + s->h * d[1], q[1] - s->h * d[0]);
        cap(s, q[0], q[1], -d[0], -d[1]);
        s->n--; /* the start cap ends on the first point */
        end_contour(s);
    }
    free(d);
}

/* ---- dashing ---- */

typedef struct {
    const double *len;
    size_t nlen; /* even */
    size_t i;    /* current entry; even = on */
    double left; /* remaining length in the current entry */
} dasher;

static cgr_status piece_start(cgr_polys *out, cgr_poly **cur, double x, double y, double ux, double uy) {
    *cur = cgr_polys_add(out);
    if (!*cur) return CGR_ENOMEM;
    (*cur)->drawn = 1;
    (*cur)->dx = ux;
    (*cur)->dy = uy;
    return cgr_poly_push(*cur, x, y, 1);
}

static cgr_status dash_poly(const cgr_poly *p, dasher ds, cgr_polys *out) {
    size_t n = p->n;
    const double *q = p->xy;
    if (n == 0 || !p->drawn) return CGR_OK;
    if (n == 1) {
        /* zero-length subpath: caps only if the pattern starts on */
        if (ds.i % 2 == 0) {
            cgr_poly *c = cgr_polys_add(out);
            if (!c) return CGR_ENOMEM;
            c->drawn = 1;
            return cgr_poly_push(c, q[0], q[1], 1);
        }
        return CGR_OK;
    }
    size_t first = out->n; /* index of the first piece of this subpath */
    int start_on = ds.i % 2 == 0, toggled = 0;
    cgr_poly *cur = NULL;
    cgr_status st = CGR_OK;
    size_t nseg = p->closed ? n : n - 1;
    for (size_t k = 0; k < nseg && st == CGR_OK; k++) {
        size_t j = (k + 1) % n;
        double ax = q[2 * k], ay = q[2 * k + 1], bx = q[2 * j], by = q[2 * j + 1];
        double sl = hypot(bx - ax, by - ay);
        if (sl == 0) continue;
        double ux = (bx - ax) / sl, uy = (by - ay) / sl;
        if (k == 0 && start_on) st = piece_start(out, &cur, ax, ay, ux, uy);
        double pos = 0;
        while (st == CGR_OK && ds.left < sl - pos) {
            pos += ds.left;
            double x = ax + ux * pos, y = ay + uy * pos;
            if (ds.i % 2 == 0) {
                st = cgr_poly_push(cur, x, y, 1);
                cur = NULL;
            } else {
                st = piece_start(out, &cur, x, y, ux, uy);
            }
            ds.i = (ds.i + 1) % ds.nlen;
            ds.left = ds.len[ds.i];
            toggled = 1;
        }
        ds.left -= sl - pos;
        if (st == CGR_OK && ds.i % 2 == 0 && cur) st = cgr_poly_push(cur, bx, by, p->corner[j]);
    }
    if (st != CGR_OK || !p->closed) return st;
    int end_on = ds.i % 2 == 0 && cur != NULL;
    if (start_on && end_on && !toggled) {
        /* never turned off: the whole closed subpath, with its closing join */
        out->p[first].closed = 1;
        return CGR_OK;
    }
#ifndef CGR_MUTANT_NO_DASH_REJOIN
    if (start_on && end_on && out->n - first >= 2) {
        /* rejoin: append the first dash to the last one across the start */
        cgr_poly *a = &out->p[first], *z = &out->p[out->n - 1];
        for (size_t k = 0; k < a->n && st == CGR_OK; k++)
            st = cgr_poly_push(z, a->xy[2 * k], a->xy[2 * k + 1], a->corner[k]);
        a->n = 0; /* emptied; skipped by the stroker */
        a->drawn = 0;
    }
#endif
    return st;
}

void cgr_stroke_style_default(cgr_stroke_style *s) {
    memset(s, 0, sizeof *s);
    s->width = 1;
    s->miter_limit = 10;
    s->cap = CGR_CAP_BUTT;
    s->join = CGR_JOIN_MITER;
}

cgr_status cgr_stroke_edges(const cgr_path *p, const cgr_stroke_style *style, const cgr_affine *m,
                            double tol, cgr_edges *out) {
    if (p->err) return p->err;
    if (!cgr_finite(style->width) || style->width < 0 || !cgr_finite(style->miter_limit) ||
        !(tol > 0) || !cgr_finite(tol) || (unsigned)style->cap > CGR_CAP_SQUARE ||
        (unsigned)style->join > CGR_JOIN_BEVEL)
        return CGR_EINVAL;
    cgr_affine id = cgr_affine_identity();
    if (!m) m = &id;
    double pp = m->a * m->a + m->b * m->b + m->c * m->c + m->d * m->d;
    double det = m->a * m->d - m->b * m->c;
    double disc = pp * pp - 4 * det * det;
    double smax = sqrt((pp + sqrt(disc > 0 ? disc : 0)) / 2);
    if (!cgr_finite(smax)) return CGR_EINVAL;
    if (style->width == 0 || smax == 0) return CGR_OK;

    /* dash pattern: validate, double odd counts, drop all-zero patterns */
    double *pat = NULL;
    size_t npat = 0;
    double period = 0;
    if (style->dash && style->ndash) {
        for (size_t i = 0; i < style->ndash; i++) {
            if (!cgr_finite(style->dash[i]) || style->dash[i] < 0) return CGR_EINVAL;
            period += style->dash[i];
        }
        if (!cgr_finite(style->dash_phase)) return CGR_EINVAL;
        if (period > 0) {
            npat = style->ndash % 2 ? 2 * style->ndash : style->ndash;
            pat = malloc(sizeof(double) * npat);
            if (!pat) return CGR_ENOMEM;
            for (size_t i = 0; i < npat; i++) pat[i] = style->dash[i % style->ndash];
            if (style->ndash % 2) period *= 2;
        }
    }

    stroker s = {0};
    s.m = m;
    s.h = style->width / 2;
    s.tol = tol / smax;
    s.miter = style->miter_limit;
    s.cap = style->cap;
    s.join = style->join;
    s.out = out;

    cgr_polys polys = {0}, dashed = {0};
    cgr_status st = cgr_flatten_polys(p, NULL, s.tol, &polys);
    cgr_polys *use = &polys;
    if (st == CGR_OK && pat) {
        dasher ds = {pat, npat, 0, 0};
        double off = fmod(style->dash_phase, period);
        if (off < 0) off += period;
        while (off > 0 && off >= pat[ds.i]) {
            off -= pat[ds.i];
            ds.i = (ds.i + 1) % npat;
        }
        ds.left = pat[ds.i] - off;
        for (size_t i = 0; i < polys.n && st == CGR_OK; i++) st = dash_poly(&polys.p[i], ds, &dashed);
        use = &dashed;
    }
    for (size_t i = 0; i < use->n && st == CGR_OK; i++) {
        stroke_poly(&s, &use->p[i]);
        st = s.st;
    }
    free(s.xy);
    free(pat);
    cgr_polys_free(&polys);
    cgr_polys_free(&dashed);
    return st;
}
