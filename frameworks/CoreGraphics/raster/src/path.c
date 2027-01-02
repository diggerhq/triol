/* Tirol CoreGraphics raster (Q01-1): affine transforms, path building and
 * flattening. Original code, Apache-2.0.
 *
 * Curves are flattened with a uniform parameter step whose count comes from
 * the bound on the second difference of the control polygon (for a Bezier of
 * degree n the distance to its chord polygon with k steps is at most
 * n(n-1)/8 * max|second difference| / k^2). Arcs become cubic Beziers of at
 * most 90 degrees with the standard 4/3*tan(theta/4) handle length. */
#include "internal.h"

int cgr_finite(double v) { return v == v && v - v == 0.0; }

cgr_affine cgr_affine_identity(void) { cgr_affine m = {1, 0, 0, 1, 0, 0}; return m; }

cgr_affine cgr_affine_make(double a, double b, double c, double d, double tx, double ty) {
    cgr_affine m = {a, b, c, d, tx, ty};
    return m;
}

cgr_affine cgr_affine_concat(cgr_affine t1, cgr_affine t2) {
    cgr_affine r;
    r.a = t1.a * t2.a + t1.b * t2.c;
    r.b = t1.a * t2.b + t1.b * t2.d;
    r.c = t1.c * t2.a + t1.d * t2.c;
    r.d = t1.c * t2.b + t1.d * t2.d;
    r.tx = t1.tx * t2.a + t1.ty * t2.c + t2.tx;
    r.ty = t1.tx * t2.b + t1.ty * t2.d + t2.ty;
    return r;
}

void cgr_affine_apply(const cgr_affine *m, double x, double y, double *ox, double *oy) {
    *ox = m->a * x + m->c * y + m->tx;
    *oy = m->b * x + m->d * y + m->ty;
}

/* ---- path storage ---- */

cgr_path *cgr_path_new(void) { return calloc(1, sizeof(cgr_path)); }

void cgr_path_free(cgr_path *p) {
    if (!p) return;
    free(p->verb);
    free(p->pt);
    free(p);
}

void cgr_path_reset(cgr_path *p) {
    p->nverb = p->npt = 0;
    p->err = CGR_OK;
    p->has_cur = 0;
}

cgr_status cgr_path_status(const cgr_path *p) { return p->err; }
size_t cgr_path_count(const cgr_path *p) { return p->nverb; }

int cgr_path_current(const cgr_path *p, double *x, double *y) {
    if (!p->has_cur) return 0;
    if (x) *x = p->cx;
    if (y) *y = p->cy;
    return 1;
}

static int fail(cgr_path *p, cgr_status s) {
    if (p->err == CGR_OK) p->err = s;
    return 0;
}

static int emit(cgr_path *p, cgr_verb v, const double *xy, size_t n) {
    if (p->err != CGR_OK) return 0;
    for (size_t i = 0; i < 2 * n; i++)
        if (!cgr_finite(xy[i])) return fail(p, CGR_EINVAL);
    if (p->nverb == p->capverb) {
        size_t nc = p->capverb ? 2 * p->capverb : 16;
        unsigned char *q = realloc(p->verb, nc);
        if (!q) return fail(p, CGR_ENOMEM);
        p->verb = q;
        p->capverb = nc;
    }
    if (p->npt + n > p->cappt) {
        size_t nc = p->cappt ? 2 * p->cappt : 32;
        while (nc < p->npt + n) nc *= 2;
        double *q = realloc(p->pt, nc * 2 * sizeof(double));
        if (!q) return fail(p, CGR_ENOMEM);
        p->pt = q;
        p->cappt = nc;
    }
    p->verb[p->nverb++] = (unsigned char)v;
    memcpy(p->pt + 2 * p->npt, xy, n * 2 * sizeof(double));
    p->npt += n;
    if (n) {
        p->cx = xy[2 * n - 2];
        p->cy = xy[2 * n - 1];
    }
    return 1;
}

void cgr_path_move_to(cgr_path *p, double x, double y) {
    double v[2] = {x, y};
    if (emit(p, CGR_MOVE, v, 1)) {
        p->has_cur = 1;
        p->sx = x;
        p->sy = y;
    }
}

void cgr_path_line_to(cgr_path *p, double x, double y) {
    if (!p->has_cur) { fail(p, CGR_ENOPOINT); return; }
    double v[2] = {x, y};
    emit(p, CGR_LINE, v, 1);
}

void cgr_path_quad_to(cgr_path *p, double cx, double cy, double x, double y) {
    if (!p->has_cur) { fail(p, CGR_ENOPOINT); return; }
    double v[4] = {cx, cy, x, y};
    emit(p, CGR_QUAD, v, 2);
}

void cgr_path_cubic_to(cgr_path *p, double c1x, double c1y, double c2x, double c2y, double x, double y) {
    if (!p->has_cur) { fail(p, CGR_ENOPOINT); return; }
    double v[6] = {c1x, c1y, c2x, c2y, x, y};
    emit(p, CGR_CUBIC, v, 3);
}

void cgr_path_close(cgr_path *p) {
    if (!p->has_cur) return; /* CG ignores a close with no subpath */
    if (emit(p, CGR_CLOSE, NULL, 0)) {
        p->cx = p->sx;
        p->cy = p->sy;
    }
}

static void arc_segment(cgr_path *p, double cx, double cy, double r, double t0, double t1) {
    double k = 4.0 / 3.0 * tan((t1 - t0) / 4.0);
    double c0 = cos(t0), s0 = sin(t0), c1 = cos(t1), s1 = sin(t1);
    cgr_path_cubic_to(p, cx + r * (c0 - k * s0), cy + r * (s0 + k * c0),
                      cx + r * (c1 + k * s1), cy + r * (s1 - k * c1),
                      cx + r * c1, cy + r * s1);
}

void cgr_path_arc(cgr_path *p, double cx, double cy, double r, double a0, double a1, int clockwise) {
    if (p->err) return;
    if (!cgr_finite(cx) || !cgr_finite(cy) || !cgr_finite(r) || !cgr_finite(a0) || !cgr_finite(a1) || r < 0) {
        fail(p, CGR_EINVAL);
        return;
    }
    double sweep = a1 - a0;
    const double two_pi = 2 * M_PI;
    if (!clockwise) {
        if (sweep >= two_pi) sweep = two_pi;
        else while (sweep < 0) sweep += two_pi;
    } else {
        if (sweep <= -two_pi) sweep = -two_pi;
        else while (sweep > 0) sweep -= two_pi;
    }
    double x0 = cx + r * cos(a0), y0 = cy + r * sin(a0);
    if (p->has_cur) cgr_path_line_to(p, x0, y0);
    else cgr_path_move_to(p, x0, y0);
    if (r == 0 || sweep == 0) return;
    int n = (int)ceil(fabs(sweep) / (M_PI / 2) - 1e-9);
    if (n < 1) n = 1;
    for (int i = 0; i < n; i++)
        arc_segment(p, cx, cy, r, a0 + sweep * i / n, a0 + sweep * (i + 1) / n);
}

void cgr_path_arc_to(cgr_path *p, double x1, double y1, double x2, double y2, double r) {
    if (p->err) return;
    if (!p->has_cur) { fail(p, CGR_ENOPOINT); return; }
    if (!cgr_finite(r) || r < 0) { fail(p, CGR_EINVAL); return; }
    double x0 = p->cx, y0 = p->cy;
    double ux = x0 - x1, uy = y0 - y1, vx = x2 - x1, vy = y2 - y1;
    double lu = hypot(ux, uy), lv = hypot(vx, vy);
    double cr = (x1 - x0) * vy - (y1 - y0) * vx;
    if (r == 0 || lu == 0 || lv == 0 || fabs(cr) <= 1e-12 * lu * lv) {
        cgr_path_line_to(p, x1, y1);
        return;
    }
    ux /= lu; uy /= lu; vx /= lv; vy /= lv;
    double cosang = ux * vx + uy * vy;
    if (cosang > 1) cosang = 1;
    if (cosang < -1) cosang = -1;
    double half = acos(cosang) / 2; /* half of the angle at the corner */
    double dist = r / tan(half);
    double tx0 = x1 + ux * dist, ty0 = y1 + uy * dist;
    double tx1 = x1 + vx * dist, ty1 = y1 + vy * dist;
    double bx = ux + vx, by = uy + vy, lb = hypot(bx, by);
    double h = r / sin(half);
    double ccx = x1 + bx / lb * h, ccy = y1 + by / lb * h;
    double a0 = atan2(ty0 - ccy, tx0 - ccx), a1 = atan2(ty1 - ccy, tx1 - ccx);
    cgr_path_arc(p, ccx, ccy, r, a0, a1, cr < 0);
}

void cgr_path_rect(cgr_path *p, double x, double y, double w, double h) {
    cgr_path_move_to(p, x, y);
    cgr_path_line_to(p, x + w, y);
    cgr_path_line_to(p, x + w, y + h);
    cgr_path_line_to(p, x, y + h);
    cgr_path_close(p);
}

void cgr_path_ellipse(cgr_path *p, double x, double y, double w, double h) {
    /* four quarter arcs starting at (max x, mid y), increasing angle */
    const double k = 0.55228474983079339840; /* 4/3*(sqrt(2)-1) */
    double rx = w / 2, ry = h / 2, cx = x + rx, cy = y + ry;
    cgr_path_move_to(p, cx + rx, cy);
    cgr_path_cubic_to(p, cx + rx, cy + k * ry, cx + k * rx, cy + ry, cx, cy + ry);
    cgr_path_cubic_to(p, cx - k * rx, cy + ry, cx - rx, cy + k * ry, cx - rx, cy);
    cgr_path_cubic_to(p, cx - rx, cy - k * ry, cx - k * rx, cy - ry, cx, cy - ry);
    cgr_path_cubic_to(p, cx + k * rx, cy - ry, cx + rx, cy - k * ry, cx + rx, cy);
    cgr_path_close(p);
}

/* ---- polylines ---- */

void cgr_polys_free(cgr_polys *ps) {
    for (size_t i = 0; i < ps->n; i++) {
        free(ps->p[i].xy);
        free(ps->p[i].corner);
    }
    free(ps->p);
    ps->p = NULL;
    ps->n = ps->cap = 0;
}

cgr_poly *cgr_polys_add(cgr_polys *ps) {
    if (ps->n == ps->cap) {
        size_t nc = ps->cap ? 2 * ps->cap : 8;
        cgr_poly *q = realloc(ps->p, nc * sizeof *q);
        if (!q) return NULL;
        ps->p = q;
        ps->cap = nc;
    }
    cgr_poly *r = &ps->p[ps->n++];
    memset(r, 0, sizeof *r);
    return r;
}

cgr_status cgr_poly_push(cgr_poly *p, double x, double y, int corner) {
    if (p->n && p->xy[2 * p->n - 2] == x && p->xy[2 * p->n - 1] == y) {
        if (corner) p->corner[p->n - 1] = 1;
        return CGR_OK; /* drop exact duplicates */
    }
    if (p->n == p->cap) {
        size_t nc = p->cap ? 2 * p->cap : 16;
        double *q = realloc(p->xy, nc * 2 * sizeof(double));
        if (!q) return CGR_ENOMEM;
        p->xy = q;
        unsigned char *c = realloc(p->corner, nc);
        if (!c) return CGR_ENOMEM;
        p->corner = c;
        p->cap = nc;
    }
    p->xy[2 * p->n] = x;
    p->xy[2 * p->n + 1] = y;
    p->corner[p->n] = (unsigned char)(corner != 0);
    p->n++;
    return CGR_OK;
}

static int steps_for(double dd, double factor, double tol) {
    double n = ceil(sqrt(factor * dd / tol));
    if (!(n >= 1)) n = 1;
    if (n > 4096) n = 4096;
    return (int)n;
}

cgr_status cgr_flatten_polys(const cgr_path *p, const cgr_affine *m, double tol, cgr_polys *out) {
    if (p->err) return p->err;
    if (!(tol > 0) || !cgr_finite(tol)) return CGR_EINVAL;
    cgr_affine id = cgr_affine_identity();
    if (!m) m = &id;
    const double *q = p->pt;
    cgr_poly *cur = NULL;
    double px = 0, py = 0;
    cgr_status st = CGR_OK;
    for (size_t i = 0; i < p->nverb && st == CGR_OK; i++) {
        int v = p->verb[i];
        double d[6] = {0, 0, 0, 0, 0, 0};
        int np = v == CGR_MOVE || v == CGR_LINE ? 1 : v == CGR_QUAD ? 2 : v == CGR_CUBIC ? 3 : 0;
        for (int j = 0; j < np; j++) cgr_affine_apply(m, q[2 * j], q[2 * j + 1], &d[2 * j], &d[2 * j + 1]);
        q += 2 * np;
        if (v == CGR_MOVE) {
            cur = cgr_polys_add(out);
            if (!cur) return CGR_ENOMEM;
            st = cgr_poly_push(cur, d[0], d[1], 1);
            px = d[0];
            py = d[1];
            continue;
        }
        if (!cur) return CGR_ENOPOINT;
        if (v == CGR_CLOSE) {
            cur->closed = 1;
            cur->drawn = 1;
            /* a later segment without a move starts a new subpath at the start */
            double sx = cur->xy[0], sy = cur->xy[1];
            if (i + 1 < p->nverb && p->verb[i + 1] != CGR_MOVE) {
                cur = cgr_polys_add(out);
                if (!cur) return CGR_ENOMEM;
                st = cgr_poly_push(cur, sx, sy, 1);
            }
            px = sx;
            py = sy;
            continue;
        }
        cur->drawn = 1;
        if (v == CGR_LINE) {
            st = cgr_poly_push(cur, d[0], d[1], 1);
        } else if (v == CGR_QUAD) {
            double ddx = px - 2 * d[0] + d[2], ddy = py - 2 * d[1] + d[3];
            int n = steps_for(hypot(ddx, ddy), 0.25, tol);
            for (int k = 1; k <= n && st == CGR_OK; k++) {
                double t = (double)k / n, u = 1 - t;
                double x = u * u * px + 2 * u * t * d[0] + t * t * d[2];
                double y = u * u * py + 2 * u * t * d[1] + t * t * d[3];
                if (k == n) { x = d[2]; y = d[3]; }
                st = cgr_poly_push(cur, x, y, k == n);
            }
        } else {
            double a1 = hypot(px - 2 * d[0] + d[2], py - 2 * d[1] + d[3]);
            double a2 = hypot(d[0] - 2 * d[2] + d[4], d[1] - 2 * d[3] + d[5]);
            int n = steps_for(a1 > a2 ? a1 : a2, 0.75, tol);
            for (int k = 1; k <= n && st == CGR_OK; k++) {
                double t = (double)k / n, u = 1 - t;
                double b0 = u * u * u, b1 = 3 * u * u * t, b2 = 3 * u * t * t, b3 = t * t * t;
                double x = b0 * px + b1 * d[0] + b2 * d[2] + b3 * d[4];
                double y = b0 * py + b1 * d[1] + b2 * d[3] + b3 * d[5];
                if (k == n) { x = d[4]; y = d[5]; }
                st = cgr_poly_push(cur, x, y, k == n);
            }
        }
        px = cur->xy[2 * cur->n - 2];
        py = cur->xy[2 * cur->n - 1];
    }
    return st;
}

/* ---- edges ---- */

void cgr_edges_init(cgr_edges *e) { memset(e, 0, sizeof *e); }

void cgr_edges_free(cgr_edges *e) {
    free(e->seg);
    cgr_edges_init(e);
}

cgr_status cgr_edges_add(cgr_edges *e, double x0, double y0, double x1, double y1) {
    if (y0 == y1) return CGR_OK; /* horizontal edges carry no winding */
    if (e->n == e->cap) {
        size_t nc = e->cap ? 2 * e->cap : 64;
        double *q = realloc(e->seg, nc * 4 * sizeof(double));
        if (!q) return CGR_ENOMEM;
        e->seg = q;
        e->cap = nc;
    }
    double *s = e->seg + 4 * e->n++;
    s[0] = x0; s[1] = y0; s[2] = x1; s[3] = y1;
    return CGR_OK;
}

cgr_status cgr_flatten(const cgr_path *p, const cgr_affine *m, double tol, cgr_edges *out) {
    cgr_polys ps = {0};
    cgr_status st = cgr_flatten_polys(p, m, tol, &ps);
    for (size_t i = 0; i < ps.n && st == CGR_OK; i++) {
        const cgr_poly *c = &ps.p[i];
        for (size_t k = 0; k < c->n && st == CGR_OK; k++) {
            size_t j = (k + 1) % c->n;
            st = cgr_edges_add(out, c->xy[2 * k], c->xy[2 * k + 1], c->xy[2 * j], c->xy[2 * j + 1]);
        }
    }
    cgr_polys_free(&ps);
    return st;
}
