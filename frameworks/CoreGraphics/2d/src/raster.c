/* Tirol CoreGraphics 2D: flattening and scan conversion. Original code (Q01).
 *
 * Coverage model: 16 sub-scanlines per pixel row; on each, the exact
 * horizontal coverage of every inside span is accumulated (so horizontal
 * resolution is exact, vertical is 1/16 pixel). Winding or even-odd is decided
 * per sub-scanline from signed edge crossings. */
#include "cg_internal.h"

#define SUBS 16

void cg_edges_free(cg_edges *e) {
    free(e->seg);
    e->seg = NULL;
    e->n = e->cap = 0;
}

static void add_seg(cg_edges *e, double x0, double y0, double x1, double y1) {
    if (y0 == y1) return; /* horizontal edges never cross a sample line */
    if (e->n == e->cap) {
        size_t nc = e->cap ? e->cap * 2 : 64;
        double *q = realloc(e->seg, nc * 4 * sizeof(double));
        if (!q) return;
        e->seg = q;
        e->cap = nc;
    }
    double *s = e->seg + 4 * e->n++;
    s[0] = x0; s[1] = y0; s[2] = x1; s[3] = y1;
}

static int seg_count(double dd, double tol) {
    double n = ceil(sqrt(dd / (tol * 8.0 / 6.0)));
    if (!(n >= 1)) n = 1;
    if (n > 1000) n = 1000;
    return (int)n;
}

void cg_flatten(const struct CGPath *p, const CGAffineTransform *m, double tol, cg_edges *out) {
    if (!p) return;
    static const int np[5] = {1, 1, 2, 3, 0};
    const CGPoint *q = p->pts;
    CGPoint cur = {0, 0}, start = {0, 0};
    bool open = false;
    for (size_t i = 0; i < p->nel; i++) {
        int t = p->types[i];
        CGPoint v[3];
        for (int j = 0; j < np[t]; j++) v[j] = cg_xf(m, q[j].x, q[j].y);
        q += np[t];
        switch (t) {
        case kCGPathElementMoveToPoint:
            if (open) add_seg(out, cur.x, cur.y, start.x, start.y);
            start = cur = v[0];
            open = true;
            break;
        case kCGPathElementAddLineToPoint:
            add_seg(out, cur.x, cur.y, v[0].x, v[0].y);
            cur = v[0];
            break;
        case kCGPathElementAddQuadCurveToPoint: {
            double ddx = cur.x - 2 * v[0].x + v[1].x, ddy = cur.y - 2 * v[0].y + v[1].y;
            int n = seg_count(sqrt(ddx * ddx + ddy * ddy), tol);
            CGPoint a = cur;
            for (int k = 1; k <= n; k++) {
                double tt = (double)k / n, u = 1 - tt;
                CGPoint b = {u * u * cur.x + 2 * u * tt * v[0].x + tt * tt * v[1].x,
                             u * u * cur.y + 2 * u * tt * v[0].y + tt * tt * v[1].y};
                if (k == n) b = v[1];
                add_seg(out, a.x, a.y, b.x, b.y);
                a = b;
            }
            cur = v[1];
            break;
        }
        case kCGPathElementAddCurveToPoint: {
            double d1x = cur.x - 2 * v[0].x + v[1].x, d1y = cur.y - 2 * v[0].y + v[1].y;
            double d2x = v[0].x - 2 * v[1].x + v[2].x, d2y = v[0].y - 2 * v[1].y + v[2].y;
            double dd = cg_max(sqrt(d1x * d1x + d1y * d1y), sqrt(d2x * d2x + d2y * d2y));
            int n = seg_count(dd * 1.5, tol);
            CGPoint a = cur;
            for (int k = 1; k <= n; k++) {
                double tt = (double)k / n, u = 1 - tt;
                double b0 = u * u * u, b1 = 3 * u * u * tt, b2 = 3 * u * tt * tt, b3 = tt * tt * tt;
                CGPoint b = {b0 * cur.x + b1 * v[0].x + b2 * v[1].x + b3 * v[2].x,
                             b0 * cur.y + b1 * v[0].y + b2 * v[1].y + b3 * v[2].y};
                if (k == n) b = v[2];
                add_seg(out, a.x, a.y, b.x, b.y);
                a = b;
            }
            cur = v[2];
            break;
        }
        case kCGPathElementCloseSubpath:
            if (open) add_seg(out, cur.x, cur.y, start.x, start.y);
            cur = start;
            open = false;
            break;
        }
    }
    if (open) add_seg(out, cur.x, cur.y, start.x, start.y);
}

typedef struct { double x; int dir; } xing;

static void sort_xings(xing *a, size_t n) { /* insertion sort: n is small per line */
    for (size_t i = 1; i < n; i++) {
        xing k = a[i];
        size_t j = i;
        while (j > 0 && a[j - 1].x > k.x) { a[j] = a[j - 1]; j--; }
        a[j] = k;
    }
}

/* Add weight w times the coverage of [xa,xb) to row (w pixels). */
static void span(float *row, int w, double xa, double xb, float wgt) {
    if (xa < 0) xa = 0;
    if (xb > w) xb = w;
    if (xb <= xa) return;
    int ia = (int)floor(xa), ib = (int)floor(xb);
    if (ia == ib) { row[ia] += (float)((xb - xa) * wgt); return; }
    row[ia] += (float)((ia + 1 - xa) * wgt);
    for (int i = ia + 1; i < ib; i++) row[i] += wgt;
    if (ib < w) row[ib] += (float)((xb - ib) * wgt);
}

typedef struct { double ymin; size_t i; } edge_key;
static int cmp_ymin(const void *a, const void *b) {
    const edge_key *p = a, *q = b;
    return p->ymin < q->ymin ? -1 : p->ymin > q->ymin ? 1 : (p->i > q->i) - (p->i < q->i);
}

/* box (may be NULL) receives the touched region {x0, r0, x1, r1}, half-open;
 * the mask is zero outside it. */
void cg_rasterize(const cg_edges *e, bool eo, bool aa, int w, int h, float *mask, int *box) {
    cg_memset(mask, 0, sizeof(float) * (size_t)w * (size_t)h);
    if (box) box[0] = box[1] = box[2] = box[3] = 0;
    if (!e->n) return;
    xing *xs = malloc(sizeof(xing) * e->n);
    edge_key *ord = malloc(sizeof(edge_key) * e->n);
    size_t *act = malloc(sizeof(size_t) * e->n);
    if (!xs || !ord || !act) { free(xs); free(ord); free(act); return; }
    double ymin = CG_INF, ymax = -CG_INF, xmin = CG_INF, xmax = -CG_INF;
    for (size_t i = 0; i < e->n; i++) {
        const double *s = e->seg + 4 * i;
        ymin = cg_min(ymin, cg_min(s[1], s[3]));
        ymax = cg_max(ymax, cg_max(s[1], s[3]));
        xmin = cg_min(xmin, cg_min(s[0], s[2]));
        xmax = cg_max(xmax, cg_max(s[0], s[2]));
        ord[i].ymin = cg_min(s[1], s[3]);
        ord[i].i = i;
    }
    /* active edge list: edges sorted by top, admitted per row, dropped when passed */
    qsort(ord, e->n, sizeof *ord, cmp_ymin);
    int r0 = (int)floor(ymin), r1 = (int)ceil(ymax);
    if (r0 < 0) r0 = 0;
    if (r1 > h) r1 = h;
    int c0 = (int)floor(xmin) - 1, c1 = (int)ceil(xmax) + 1;
    if (c0 < 0) c0 = 0;
    if (c1 > w) c1 = w;
    if (box && r0 < r1 && c0 < c1) { box[0] = c0; box[1] = r0; box[2] = c1; box[3] = r1; }
    int subs = aa ? SUBS : 1;
    float wgt = 1.0f / (float)subs;
    size_t next = 0, na = 0;
    for (int r = r0; r < r1; r++) {
        float *row = mask + (size_t)r * (size_t)w;
        while (next < e->n) {
            if (ord[next].ymin >= r + 1) break;
            act[na++] = ord[next++].i;
        }
        size_t keep = 0;
        for (size_t i = 0; i < na; i++) {
            const double *s = e->seg + 4 * act[i];
            if (cg_max(s[1], s[3]) > r) act[keep++] = act[i];
        }
        na = keep;
        for (int sl = 0; sl < subs; sl++) {
            double y = r + (sl + 0.5) / subs;
            size_t n = 0;
            for (size_t j = 0; j < na; j++) {
                const double *s = e->seg + 4 * act[j];
                double y0 = s[1], y1 = s[3];
                /* half-open in y so shared vertices count once */
                if ((y0 <= y) == (y1 <= y)) continue;
                xs[n].x = s[0] + (y - y0) * (s[2] - s[0]) / (y1 - y0);
                xs[n].dir = y1 > y0 ? 1 : -1;
                n++;
            }
            if (n < 2) continue;
            sort_xings(xs, n);
            int wind = 0;
            for (size_t i = 0; i + 1 < n; i++) {
                wind += xs[i].dir;
                bool in = eo ? (wind & 1) : wind != 0;
                if (!in) continue;
                double xa = xs[i].x, xb = xs[i + 1].x;
                if (aa) span(row, w, xa, xb, wgt);
                else {
                    /* pixel centres in [xa, xb) */
                    int ia = (int)ceil(xa - 0.5), ib = (int)ceil(xb - 0.5);
                    if (ia < 0) ia = 0;
                    if (ib > w) ib = w;
                    for (int k = ia; k < ib; k++) row[k] += 1.0f;
                }
            }
        }
        for (int x = c0; x < c1; x++)
            if (row[x] > 1.0f) row[x] = 1.0f;
    }
    free(xs);
    free(ord);
    free(act);
}
