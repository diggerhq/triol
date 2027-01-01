/* Tirol CoreGraphics raster (Q01-1): scan conversion to coverage masks.
 * Original code, Apache-2.0.
 *
 * Anti-aliased mode (exact area): each pixel row is cut into horizontal
 * strips at every edge endpoint and every crossing of two edges inside the
 * row, so no two edges cross inside a strip. Within a strip the edges are
 * ordered by x and the winding number between neighbours is constant; every
 * span the fill rule keeps is a trapezoid, added exactly to the pixels it
 * covers (its left side adds the area to its right, its right side removes
 * it, accumulated per cell and prefix-summed along the row). Coverage is thus
 * the exact area of the filled region in each pixel for either rule,
 * including overlapping and self-intersecting contours.
 *
 * Aliased mode: a pixel is inside when its centre is, with half-open tests in
 * y (y0 <= yc < y1 counts) and x (centres in [xa, xb)), so shared vertices and
 * abutting shapes are never counted twice. */
#include "internal.h"

typedef struct { double ymin; size_t i; } ekey;

static int cmp_ekey(const void *a, const void *b) {
    const ekey *p = a, *q = b;
    if (p->ymin < q->ymin) return -1;
    if (p->ymin > q->ymin) return 1;
    return (p->i > q->i) - (p->i < q->i);
}

typedef struct { double x; int dir; } xing;

static int cmp_xing(const void *a, const void *b) {
    const xing *p = a, *q = b;
    return (p->x > q->x) - (p->x < q->x);
}

static double clampd(double v, double lo, double hi) { return v < lo ? lo : v > hi ? hi : v; }

/* piece inside one row and one column band */
static void cell(double *acc, int w, double xa, double xb, double dy) {
    xa = clampd(xa, 0, w);
    xb = clampd(xb, 0, w);
    double lo = xa < xb ? xa : xb;
    int i = (int)floor(lo);
    if (i > w) i = w;
    if (i < 0) i = 0;
    double f = (xa + xb) / 2 - i;
    f = clampd(f, 0, 1);
    acc[i] += dy * (1 - f);
    acc[i + 1] += dy * f;
}

static void row_segment(double *acc, int w, double x0, double y0, double x1, double y1) {
    if (y0 == y1) return;
    if (x0 == x1) {
        cell(acc, w, x0, x1, y1 - y0);
        return;
    }
    double slope = (y1 - y0) / (x1 - x0);
    double xs = x0, ys = y0;
    int right = x1 > x0;
    for (;;) {
        double xn = right ? floor(xs) + 1 : ceil(xs) - 1;
        int last = right ? xn >= x1 : xn <= x1;
        double yn;
        if (last) { xn = x1; yn = y1; }
        else yn = y0 + (xn - x0) * slope;
        cell(acc, w, xs, xn, yn - ys);
        if (last) break;
        xs = xn;
        ys = yn;
    }
}


typedef struct { double xa, ya, xb, yb; int dir; } rseg;
typedef struct { double xm, x0, x1; int dir; } sseg;

typedef struct {
    rseg *seg; size_t cseg;
    double *ys; size_t cys;
    sseg *ss; size_t css;
} work;

static int cmp_double(const void *a, const void *b) {
    double p = *(const double *)a, q = *(const double *)b;
    return (p > q) - (p < q);
}

static int cmp_sseg(const void *a, const void *b) {
    const sseg *p = a, *q = b;
    return (p->xm > q->xm) - (p->xm < q->xm);
}

static int grow(void **buf, size_t *cap, size_t need, size_t size) {
    if (need <= *cap) return 1;
    size_t nc = *cap ? *cap : 64;
    while (nc < need) nc *= 2;
    void *q = realloc(*buf, nc * size);
    if (!q) return 0;
    *buf = q;
    *cap = nc;
    return 1;
}

static double seg_x(const rseg *s, double y) {
    if (s->yb == s->ya) return s->xa;
    return s->xa + (y - s->ya) * (s->xb - s->xa) / (s->yb - s->ya);
}

static cgr_status exact_row(double *acc, int w, int r, const cgr_edges *e, const size_t *act, size_t na,
                            cgr_fill_rule rule, work *ws) {
    size_t n = 0;
    if (!grow((void **)&ws->seg, &ws->cseg, na, sizeof(rseg))) return CGR_ENOMEM;
    for (size_t j = 0; j < na; j++) {
        const double *s = e->seg + 4 * act[j];
        double x0 = s[0], y0 = s[1], x1 = s[2], y1 = s[3];
        int dir = 1;
        if (y0 > y1) {
            double t = x0; x0 = x1; x1 = t;
            t = y0; y0 = y1; y1 = t;
            dir = -1;
        }
        double ya = y0 > r ? y0 : r, yb = y1 < r + 1.0 ? y1 : r + 1.0;
        if (ya >= yb) continue;
        double k = (x1 - x0) / (y1 - y0);
        rseg *q = &ws->seg[n++];
        q->xa = x0 + (ya - y0) * k;
        q->xb = x0 + (yb - y0) * k;
        if (ya == y0) q->xa = x0;
        if (yb == y1) q->xb = x1;
        q->ya = ya;
        q->yb = yb;
        q->dir = dir;
    }
    if (n < 2) return CGR_OK; /* a lone edge means a contour outside the mask rows; nothing inside */
    /* strip boundaries: row limits, endpoints, pairwise crossings */
    size_t ny = 0;
    if (!grow((void **)&ws->ys, &ws->cys, 2 * n + 2, sizeof(double))) return CGR_ENOMEM;
    ws->ys[ny++] = r;
    ws->ys[ny++] = r + 1.0;
    for (size_t i = 0; i < n; i++) {
        ws->ys[ny++] = ws->seg[i].ya;
        ws->ys[ny++] = ws->seg[i].yb;
    }
    for (size_t i = 0; i < n; i++) {
        const rseg *a = &ws->seg[i];
        double amin = fmin(a->xa, a->xb), amax = fmax(a->xa, a->xb);
        for (size_t j = i + 1; j < n; j++) {
            const rseg *b = &ws->seg[j];
            if (fmax(b->xa, b->xb) < amin || fmin(b->xa, b->xb) > amax) continue;
            double y0 = fmax(a->ya, b->ya), y1 = fmin(a->yb, b->yb);
            if (y0 >= y1) continue;
            double d0 = seg_x(a, y0) - seg_x(b, y0), d1 = seg_x(a, y1) - seg_x(b, y1);
            if ((d0 < 0 && d1 > 0) || (d0 > 0 && d1 < 0)) {
                double y = y0 + (y1 - y0) * d0 / (d0 - d1);
                if (y > y0 && y < y1) {
                    if (!grow((void **)&ws->ys, &ws->cys, ny + 1, sizeof(double))) return CGR_ENOMEM;
                    ws->ys[ny++] = y;
                }
            }
        }
    }
    qsort(ws->ys, ny, sizeof(double), cmp_double);
    if (!grow((void **)&ws->ss, &ws->css, n, sizeof(sseg))) return CGR_ENOMEM;
    for (size_t t = 0; t + 1 < ny; t++) {
        double s0 = ws->ys[t], s1 = ws->ys[t + 1];
        if (!(s1 > s0)) continue;
        double sm = (s0 + s1) / 2;
        size_t m = 0;
        for (size_t i = 0; i < n; i++) {
            const rseg *a = &ws->seg[i];
            if (a->ya > sm || a->yb < sm) continue;
            sseg *q = &ws->ss[m++];
            q->x0 = seg_x(a, s0);
            q->x1 = seg_x(a, s1);
            q->xm = (q->x0 + q->x1) / 2;
            q->dir = a->dir;
        }
        if (m < 2) continue;
        qsort(ws->ss, m, sizeof(sseg), cmp_sseg);
        int wind = 0;
        for (size_t i = 0; i + 1 < m; i++) {
            wind += ws->ss[i].dir;
            int in = rule == CGR_EVENODD ? (wind & 1) : wind != 0;
            if (!in) continue;
            /* trapezoid between ss[i] and ss[i+1] over [s0, s1] */
            row_segment(acc, w, ws->ss[i].x0, s0, ws->ss[i].x1, s1);
            row_segment(acc, w, ws->ss[i + 1].x1, s1, ws->ss[i + 1].x0, s0);
        }
    }
    return CGR_OK;
}

cgr_status cgr_rasterize(const cgr_edges *e, cgr_fill_rule rule, int aa, int w, int h, float *mask, int *box) {
    if (w < 0 || h < 0 || (w && h && !mask)) return CGR_EINVAL;
    if (mask) memset(mask, 0, sizeof(float) * (size_t)w * (size_t)h);
    if (box) box[0] = box[1] = box[2] = box[3] = 0;
    if (!e->n || !w || !h) return CGR_OK;
    for (size_t i = 0; i < 4 * e->n; i++)
        if (!cgr_finite(e->seg[i])) return CGR_EINVAL;
    ekey *ord = malloc(sizeof(ekey) * e->n);
    size_t *act = malloc(sizeof(size_t) * e->n);
    xing *xs = malloc(sizeof(xing) * e->n);
    double *acc = calloc((size_t)w + 2, sizeof(double));
    if (!ord || !act || !xs || !acc) {
        free(ord); free(act); free(xs); free(acc);
        return CGR_ENOMEM;
    }
    double ymin = INFINITY, ymax = -INFINITY, xmin = INFINITY, xmax = -INFINITY;
    for (size_t i = 0; i < e->n; i++) {
        const double *s = e->seg + 4 * i;
        double a = fmin(s[1], s[3]), b = fmax(s[1], s[3]);
        ymin = fmin(ymin, a);
        ymax = fmax(ymax, b);
        xmin = fmin(xmin, fmin(s[0], s[2]));
        xmax = fmax(xmax, fmax(s[0], s[2]));
        ord[i].ymin = a;
        ord[i].i = i;
    }
    qsort(ord, e->n, sizeof *ord, cmp_ekey);
    int r0 = ymin < 0 ? 0 : ymin >= h ? h : (int)floor(ymin);
    int r1 = ymax <= 0 ? 0 : ymax > h ? h : (int)ceil(ymax);
    int bx0 = w, bx1 = 0, by0 = h, by1 = 0;
    size_t next = 0, na = 0;
    work ws = {0};
    cgr_status st = CGR_OK;
    for (int r = r0; r < r1; r++) {
        while (next < e->n && ord[next].ymin < r + 1) act[na++] = ord[next++].i;
        size_t keep = 0;
        for (size_t j = 0; j < na; j++) {
            const double *s = e->seg + 4 * act[j];
            if (fmax(s[1], s[3]) > r) act[keep++] = act[j];
        }
        na = keep;
        float *row = mask + (size_t)r * (size_t)w;
        int touched = 0;
        if (aa) {
            st = exact_row(acc, w, r, e, act, na, rule, &ws);
            if (st != CGR_OK) break;
            double a = 0;
            for (int k = 0; k < w; k++) {
                a += acc[k];
                acc[k] = 0;
                double c = a < 1e-9 ? 0 : a > 1 - 1e-9 ? 1 : a;
                row[k] = (float)c;
                if (c > 0) {
                    if (k < bx0) bx0 = k;
                    if (k + 1 > bx1) bx1 = k + 1;
                    touched = 2;
                }
            }
            acc[w] = acc[w + 1] = 0;
        } else {
            double y = r + 0.5;
            size_t n = 0;
            for (size_t j = 0; j < na; j++) {
                const double *s = e->seg + 4 * act[j];
                double y0 = s[1], y1 = s[3];
                if ((y0 <= y) == (y1 <= y)) continue;
                xs[n].x = s[0] + (y - y0) * (s[2] - s[0]) / (y1 - y0);
                xs[n].dir = y1 > y0 ? 1 : -1;
                n++;
            }
            if (n < 2) continue;
            qsort(xs, n, sizeof *xs, cmp_xing);
            int wind = 0;
            for (size_t i = 0; i + 1 < n; i++) {
                wind += xs[i].dir;
                int in = rule == CGR_EVENODD ? (wind & 1) : wind != 0;
                if (!in) continue;
                double ia = ceil(xs[i].x - 0.5), ib = ceil(xs[i + 1].x - 0.5);
                int ka = ia < 0 ? 0 : ia > w ? w : (int)ia;
                int kb = ib < 0 ? 0 : ib > w ? w : (int)ib;
                for (int k = ka; k < kb; k++) row[k] = 1.0f;
                if (ka < kb) {
                    if (ka < bx0) bx0 = ka;
                    if (kb > bx1) bx1 = kb;
                    touched = 2;
                }
            }
        }
        if (touched == 2) {
            if (r < by0) by0 = r;
            by1 = r + 1;
        }
    }
    if (box && bx0 < bx1 && by0 < by1) {
        box[0] = bx0; box[1] = by0; box[2] = bx1; box[3] = by1;
    }
    free(ord); free(act); free(xs); free(acc);
    free(ws.seg); free(ws.ys); free(ws.ss);
    return st;
}

static cgr_status to_a8(const cgr_edges *e, cgr_fill_rule rule, int aa, uint8_t *mask, int w, int h, size_t stride) {
    if (w < 0 || h < 0 || stride < (size_t)w) return CGR_EINVAL;
    float *f = malloc(sizeof(float) * ((size_t)w * (size_t)h + 1));
    if (!f) return CGR_ENOMEM;
    cgr_status st = cgr_rasterize(e, rule, aa, w, h, f, NULL);
    if (st == CGR_OK)
        for (int j = 0; j < h; j++)
            for (int i = 0; i < w; i++)
                mask[(size_t)j * stride + i] = (uint8_t)lrintf(f[(size_t)j * w + i] * 255.0f);
    free(f);
    return st;
}

cgr_status cgr_fill_a8(const cgr_path *p, const cgr_affine *m, cgr_fill_rule rule, int aa,
                       uint8_t *mask, int w, int h, size_t stride) {
    cgr_edges e;
    cgr_edges_init(&e);
#ifdef CGR_MUTANT_SWAP_FILL_RULE
    rule = rule == CGR_NONZERO ? CGR_EVENODD : CGR_NONZERO; /* negative-control build only */
#endif
    cgr_status st = cgr_flatten(p, m, CGR_DEFAULT_TOLERANCE, &e);
    if (st == CGR_OK) st = to_a8(&e, rule, aa, mask, w, h, stride);
    cgr_edges_free(&e);
    return st;
}

cgr_status cgr_stroke_a8(const cgr_path *p, const cgr_stroke_style *s, const cgr_affine *m, int aa,
                         uint8_t *mask, int w, int h, size_t stride) {
    cgr_edges e;
    cgr_edges_init(&e);
    cgr_status st = cgr_stroke_edges(p, s, m, CGR_DEFAULT_TOLERANCE, &e);
    if (st == CGR_OK) st = to_a8(&e, CGR_NONZERO, aa, mask, w, h, stride);
    cgr_edges_free(&e);
    return st;
}
