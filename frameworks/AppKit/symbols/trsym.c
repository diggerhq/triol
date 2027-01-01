/* U10-4: Tirol system symbols: configuration model and outline renderer.
 * Original code (Apache-2.0). Every primitive is a signed distance in grid
 * units (negative inside); strokes widen with the weight factor, fills grow
 * or shrink by an outset, erasers keep their size. Coverage is
 * analytic per subsample (2x2 per pixel) from the composite distance. */
#include "trsym.h"

#include <math.h>

#define TRSYM_PI 3.14159265358979323846
#include <stdlib.h>
#include <string.h>

typedef enum {
    TRSYM_P_LINE, TRSYM_P_ARC, TRSYM_P_DISC, TRSYM_P_ELL, TRSYM_P_ELLF,
    TRSYM_P_BOX, TRSYM_P_FRAME, TRSYM_P_POLY
} trsym_op;

typedef struct {
    trsym_op op;
    int erase;
    float a[25];
} trsym_prim;

typedef struct {
    const char *name;
    int first, count;
} trsym_glyph;

#include "glyphs.inc"

#define NGLYPHS (sizeof trsym_glyphs / sizeof *trsym_glyphs)
#define GRID 16.0
#define DESCENT 2.5 /* grid units below the baseline (baseline at y=13.5) */
#define TRSYM_MAX_PRIMS 64 /* per glyph, enforced by tools/glyphs.py */
#define SS 2        /* subsamples per axis, each with analytic coverage */

/* ---- configuration -------------------------------------------------- */

trsym_config trsym_config_point_size(double pt, trsym_weight w) {
    trsym_config c = {TRSYM_HAS_POINT_SIZE | TRSYM_HAS_WEIGHT, pt, w, TRSYM_SCALE_DEFAULT};
    return c;
}

trsym_config trsym_config_point_size_scale(double pt, trsym_weight w, int scale) {
    trsym_config c = {TRSYM_HAS_POINT_SIZE | TRSYM_HAS_WEIGHT | TRSYM_HAS_SCALE, pt, w, scale};
    return c;
}

trsym_config trsym_config_scale(int scale) {
    trsym_config c = {TRSYM_HAS_SCALE, 0, TRSYM_REGULAR, scale};
    return c;
}

trsym_config trsym_config_apply(trsym_config base, trsym_config applied) {
    trsym_config r = base;
#ifdef TRSYM_FAULT_BASE_WINS
    /* Fault build: the receiver's values win over the applied ones. */
    trsym_config t = base;
    base = applied;
    applied = t;
    r = base;
#endif
    if (applied.set & TRSYM_HAS_POINT_SIZE) r.point_size = applied.point_size;
    if (applied.set & TRSYM_HAS_WEIGHT) r.weight = applied.weight;
    if (applied.set & TRSYM_HAS_SCALE) r.scale = applied.scale;
    r.set = base.set | applied.set;
    return r;
}

trsym_config trsym_config_resolve(trsym_config c) {
    if (!(c.set & TRSYM_HAS_POINT_SIZE)) c.point_size = TRSYM_DEFAULT_POINT_SIZE;
    if (!(c.set & TRSYM_HAS_WEIGHT)) c.weight = TRSYM_REGULAR;
    if (!(c.set & TRSYM_HAS_SCALE) || c.scale == TRSYM_SCALE_DEFAULT) c.scale = TRSYM_SCALE_MEDIUM;
    c.set = TRSYM_HAS_POINT_SIZE | TRSYM_HAS_WEIGHT | TRSYM_HAS_SCALE;
    return c;
}

/* Public NSFontWeight constants, in step order. */
static const double font_weights[TRSYM_NWEIGHTS] = {-0.8, -0.6, -0.4, 0.0, 0.23, 0.3, 0.4, 0.56, 0.62};
static const char *const weight_names[TRSYM_NWEIGHTS] = {
    "ultraLight", "thin", "light", "regular", "medium", "semibold", "bold", "heavy", "black"};
/* Stroke multiplier per step: Tirol's weight table. */
static const double weight_factors[TRSYM_NWEIGHTS] = {
#ifdef TRSYM_FAULT_BOLD_THIN
    0.35, 0.5, 0.7, 1.0, 1.15, 1.3, 0.8, 1.75, 2.0 /* fault: bold thinner than regular */
#else
    0.35, 0.5, 0.7, 1.0, 1.15, 1.3, 1.5, 1.75, 2.0
#endif
};

trsym_weight trsym_weight_from_font_weight(double w) {
    int best = TRSYM_REGULAR;
    for (int i = 0; i < TRSYM_NWEIGHTS; i++)
        if (fabs(w - font_weights[i]) < fabs(w - font_weights[best])) best = i;
    return (trsym_weight)best;
}

const char *trsym_weight_name(trsym_weight w) {
    return (unsigned)w < TRSYM_NWEIGHTS ? weight_names[w] : "?";
}

double trsym_weight_factor(trsym_weight w) {
    return (unsigned)w < TRSYM_NWEIGHTS ? weight_factors[w] : 1.0;
}

double trsym_scale_factor(int scale) {
    switch (scale) {
    case TRSYM_SCALE_SMALL: return 0.8;
    case TRSYM_SCALE_LARGE: return 1.25;
    default: return 1.0;
    }
}

/* ---- table ---------------------------------------------------------- */

int trsym_lookup(const char *name) {
    if (!name) return -1;
    size_t lo = 0, hi = NGLYPHS;
    while (lo < hi) {
        size_t mid = (lo + hi) / 2;
        int c = strcmp(trsym_glyphs[mid].name, name);
        if (c == 0) return (int)mid;
        if (c < 0) lo = mid + 1;
        else hi = mid;
    }
    return -1;
}

size_t trsym_count(void) { return NGLYPHS; }

const char *trsym_name(size_t i) { return i < NGLYPHS ? trsym_glyphs[i].name : NULL; }

/* ---- distances ------------------------------------------------------ */

static double seg_dist(double px, double py, double x0, double y0, double x1, double y1) {
    double dx = x1 - x0, dy = y1 - y0, l = dx * dx + dy * dy;
    double t = l > 0 ? ((px - x0) * dx + (py - y0) * dy) / l : 0;
    t = t < 0 ? 0 : t > 1 ? 1 : t;
    return hypot(px - (x0 + t * dx), py - (y0 + t * dy));
}

static double rrect(double x, double y, const float *a) {
    double cx = (a[0] + a[2]) / 2, cy = (a[1] + a[3]) / 2;
    double hx = fabs(a[2] - a[0]) / 2, hy = fabs(a[3] - a[1]) / 2;
    double r = a[4];
    if (r > hx) r = hx;
    if (r > hy) r = hy;
    double qx = fabs(x - cx) - (hx - r), qy = fabs(y - cy) - (hy - r);
    double ox = qx > 0 ? qx : 0, oy = qy > 0 ? qy : 0;
    double in = qx > qy ? qx : qy;
    return hypot(ox, oy) + (in < 0 ? in : 0) - r;
}

static double poly(double x, double y, const float *a) {
    int n = (int)a[0], in = 0;
    const float *v = a + 1;
    double d = 1e9;
    for (int i = 0, j = n - 1; i < n; j = i++) {
        double xi = v[2 * i], yi = v[2 * i + 1], xj = v[2 * j], yj = v[2 * j + 1];
        double e = seg_dist(x, y, xj, yj, xi, yi);
        if (e < d) d = e;
        if ((yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi) in = !in;
    }
    return in ? -d : d;
}

static double arc(double x, double y, const float *a) {
    double dx = x - a[0], dy = y - a[1];
    double span = a[4] - a[3];
    if (span >= 360) return fabs(hypot(dx, dy) - a[2]);
    double th = atan2(dy, dx) * 180 / TRSYM_PI;
    double t = fmod(th - a[3], 360);
    if (t < 0) t += 360;
    if (t <= span) return fabs(hypot(dx, dy) - a[2]);
    double r0 = a[3] * TRSYM_PI / 180, r1 = a[4] * TRSYM_PI / 180;
    double d0 = hypot(x - (a[0] + a[2] * cos(r0)), y - (a[1] + a[2] * sin(r0)));
    double d1 = hypot(x - (a[0] + a[2] * cos(r1)), y - (a[1] + a[2] * sin(r1)));
    return d0 < d1 ? d0 : d1;
}

static double ellipse(double x, double y, const float *a) {
    double k = hypot((x - a[0]) / a[2], (y - a[1]) / a[3]);
    double m = a[2] < a[3] ? a[2] : a[3];
    return (k - 1) * m;
}

/* Signed distance of p, with stroke factor f and fill outset o applied. */
static double sdf(const trsym_prim *p, double x, double y, double f, double o) {
    const float *a = p->a;
    switch (p->op) {
    case TRSYM_P_LINE: return seg_dist(x, y, a[0], a[1], a[2], a[3]) - a[4] * f / 2;
    case TRSYM_P_ARC: return arc(x, y, a) - a[5] * f / 2;
    case TRSYM_P_DISC: return hypot(x - a[0], y - a[1]) - a[2] - o;
    case TRSYM_P_ELL: return fabs(ellipse(x, y, a)) - a[4] * f / 2;
    case TRSYM_P_ELLF: return ellipse(x, y, a) - o;
    case TRSYM_P_BOX: return rrect(x, y, a) - o;
    case TRSYM_P_FRAME: return fabs(rrect(x, y, a)) - a[5] * f / 2;
    case TRSYM_P_POLY: return poly(x, y, a) - o;
    }
    return 1e9;
}

/* Conservative bounds in grid units, padded by `pad`. */
static void bounds(const trsym_prim *p, double pad, double b[4]) {
    const float *a = p->a;
    double x0 = 0, y0 = 0, x1 = GRID, y1 = GRID;
    switch (p->op) {
    case TRSYM_P_LINE:
        x0 = fmin(a[0], a[2]), x1 = fmax(a[0], a[2]), y0 = fmin(a[1], a[3]), y1 = fmax(a[1], a[3]);
        pad += a[4] * 2;
        break;
    case TRSYM_P_ARC: x0 = a[0] - a[2], x1 = a[0] + a[2], y0 = a[1] - a[2], y1 = a[1] + a[2], pad += a[5] * 2; break;
    case TRSYM_P_DISC: x0 = a[0] - a[2], x1 = a[0] + a[2], y0 = a[1] - a[2], y1 = a[1] + a[2]; break;
    case TRSYM_P_ELL:
    case TRSYM_P_ELLF:
        x0 = a[0] - a[2], x1 = a[0] + a[2], y0 = a[1] - a[3], y1 = a[1] + a[3];
        pad += (p->op == TRSYM_P_ELL ? a[4] * 2 : 0) + 1;
        break;
    case TRSYM_P_BOX: x0 = fmin(a[0], a[2]), x1 = fmax(a[0], a[2]), y0 = fmin(a[1], a[3]), y1 = fmax(a[1], a[3]); break;
    case TRSYM_P_FRAME:
        x0 = fmin(a[0], a[2]), x1 = fmax(a[0], a[2]), y0 = fmin(a[1], a[3]), y1 = fmax(a[1], a[3]);
        pad += a[5] * 2;
        break;
    case TRSYM_P_POLY: {
        int n = (int)a[0];
        x0 = y0 = 1e9, x1 = y1 = -1e9;
        for (int i = 0; i < n; i++) {
            x0 = fmin(x0, a[1 + 2 * i]), x1 = fmax(x1, a[1 + 2 * i]);
            y0 = fmin(y0, a[2 + 2 * i]), y1 = fmax(y1, a[2 + 2 * i]);
        }
        break;
    }
    }
    b[0] = x0 - pad, b[1] = y0 - pad, b[2] = x1 + pad, b[3] = y1 + pad;
}

/* ---- renderer ------------------------------------------------------- */

int trsym_render(size_t index, trsym_config c, int backing, trsym_bitmap *out) {
    if (!out || index >= NGLYPHS || backing < 1 || backing > 4) return -1;
    memset(out, 0, sizeof *out);
    c = trsym_config_resolve(c);
    if (!(c.point_size > 0 && c.point_size <= 512)) return -1;
    double f = trsym_weight_factor(c.weight);
    double o = 0.35 * (f - 1); /* fill outset in grid units */
    long px = lround(c.point_size * trsym_scale_factor(c.scale) * backing);
    if (px < 1) px = 1;
    int s = (int)px;
    unsigned char *alpha = calloc((size_t)s * (size_t)s, 1);
    if (!alpha) return -1;
    const trsym_glyph *g = &trsym_glyphs[index];
    double box[TRSYM_MAX_PRIMS][4];
    int n = g->count;
    if (n > TRSYM_MAX_PRIMS) {
        free(alpha);
        return -1; /* tools/glyphs.py rejects such glyphs */
    }
    for (int i = 0; i < n; i++) {
        const trsym_prim *p = &trsym_prims[g->first + i];
        bounds(p, (p->erase ? 0.1 : fabs(o) + 0.1 + 2 * f) + GRID / s, box[i]);
    }
    double k = GRID / s;      /* grid units per pixel */
    double kk = k / SS;       /* grid units per subsample */
    for (int y = 0; y < s; y++)
        for (int x = 0; x < s; x++) {
            double cov = 0;
            for (int sy = 0; sy < SS; sy++)
                for (int sx = 0; sx < SS; sx++) {
                    double ux = (x + (sx + 0.5) / SS) * k, uy = (y + (sy + 0.5) / SS) * k;
                    /* Ordered composite of signed distances: ink is a union,
                       an eraser subtracts what was drawn before it. */
                    double d = 1e9;
                    for (int i = 0; i < n; i++) {
                        if (ux < box[i][0] || ux > box[i][2] || uy < box[i][1] || uy > box[i][3]) continue;
                        const trsym_prim *p = &trsym_prims[g->first + i];
                        double e = sdf(p, ux, uy, p->erase ? 1.0 : f, p->erase ? 0.0 : o);
                        if (p->erase) d = d > -e ? d : -e;
                        else d = d < e ? d : e;
                    }
                    double c = 0.5 - d / kk; /* analytic coverage of one subsample */
                    cov += c < 0 ? 0 : c > 1 ? 1 : c;
                }
            alpha[y * s + x] = (unsigned char)lround(cov * 255 / (SS * SS));
        }
    out->width = out->height = s;
    out->baseline = (int)lround(s * DESCENT / GRID);
    out->alpha = alpha;
    return 0;
}

void trsym_bitmap_free(trsym_bitmap *b) {
    if (!b) return;
    free(b->alpha);
    b->alpha = NULL;
}
