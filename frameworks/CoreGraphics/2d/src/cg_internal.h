/* Tirol CoreGraphics 2D: internal declarations. Original code (Q01). */
#ifndef TIROL_CG_INTERNAL_H
#define TIROL_CG_INTERNAL_H

#include <CoreGraphics/CoreGraphics.h>

/* The library needs only these C library functions. They are declared here
 * instead of including hosted headers so the sources compile freestanding for
 * arm64-apple-macos without an SDK (see check.sh). */
void *malloc(size_t n);
void *calloc(size_t n, size_t m);
void *realloc(void *p, size_t n);
void free(void *p);
void qsort(void *base, size_t n, size_t size, int (*cmp)(const void *, const void *));
void abort(void);
long write(int fd, const void *buf, size_t n);
#define cg_memcpy __builtin_memcpy
#define cg_memset __builtin_memset
#define cg_memmove __builtin_memmove
double sqrt(double);
double sin(double);
double cos(double);
double atan2(double, double);
double acos(double);
double floor(double);
double ceil(double);
double fabs(double);
double fmod(double, double);
double pow(double, double);
#define CG_PI 3.14159265358979323846
#define CG_INF __builtin_inf()

static inline double cg_min(double a, double b) { return a < b ? a : b; }
static inline double cg_max(double a, double b) { return a > b ? a : b; }
static inline double cg_clamp01(double v) { return v < 0 ? 0 : (v > 1 ? 1 : v); }
static inline CGPoint cg_pt(double x, double y) { CGPoint p = {x, y}; return p; }
static inline CGPoint cg_xf(const CGAffineTransform *m, double x, double y) {
    if (!m) return cg_pt(x, y);
    return cg_pt(m->a * x + m->c * y + m->tx, m->b * x + m->d * y + m->ty);
}

/* Reference counting shared by every CG object. Single-threaded by design in
 * v0: counts are plain integers (no atomics); see README limits. */
typedef struct cg_obj {
    long refs;
    void (*finalize)(void *self);
} cg_obj;
void *cg_obj_new(size_t size, void (*finalize)(void *));
void *cg_obj_retain(void *o);
void cg_obj_release(void *o);

/* Paths: element list with a point array, in the space they were added. */
struct CGPath {
    cg_obj hdr;
    size_t nel, cap_el;
    uint8_t *types;
    size_t npt, cap_pt;
    CGPoint *pts;
    CGPoint start; /* start of current subpath */
    CGPoint cur;
    bool has_cur;
};
struct CGPath *cg_path_alloc(void);
void cg_path_elem(struct CGPath *p, CGPathElementType t, const CGPoint *pts, int n);

/* Colour */
struct CGColorSpace {
    cg_obj hdr;
    CGColorSpaceModel model;
    size_t ncomp;
    CFStringRef name;
};
struct CGColor {
    cg_obj hdr;
    struct CGColorSpace *space;
    size_t n; /* components including alpha */
    CGFloat comp[5];
};
/* Convert colour components (space model, n including alpha) to straight RGBA. */
void cg_color_to_rgba(CGColorSpaceModel model, size_t n, const CGFloat *comp, double out[4]);

/* Images: always decoded to premultiplied RGBA doubles on demand. */
struct CGDataProvider {
    cg_obj hdr;
    void *info;
    const uint8_t *data;
    size_t size;
    CGDataProviderReleaseDataCallback release;
};
struct CGImage {
    cg_obj hdr;
    size_t w, h, bpc, bpp, bpr;
    struct CGColorSpace *space;
    CGBitmapInfo info;
    bool is_mask;
    bool interpolate;
    uint8_t *pixels; /* owned copy, premultiplied RGBA8 (masks: alpha in A) */
};
/* Pixel format of 8-bit bitmaps (context and image). */
typedef struct cg_fmt {
    int ncomp_color; /* 1 gray, 3 rgb, 0 alpha-only */
    int bytes;       /* per pixel */
    int ri, gi, bi, ai; /* byte offsets; -1 when absent */
    bool premul;
} cg_fmt;
bool cg_fmt_from(CGColorSpaceModel model, size_t bpc, size_t bpp, CGBitmapInfo info, cg_fmt *out);
void cg_fmt_read(const cg_fmt *f, const uint8_t *px, double out[4]);   /* premultiplied */
void cg_fmt_write(const cg_fmt *f, uint8_t *px, const double in[4]);   /* premultiplied in */

/* Gradients */
struct CGGradient {
    cg_obj hdr;
    size_t n;
    double *loc;
    double *rgba; /* straight RGBA per stop */
};
void cg_gradient_eval(const struct CGGradient *g, double t, double out[4]); /* premultiplied */

/* Rasterizer */
typedef struct cg_edges {
    size_t n, cap;
    double *seg; /* x0 y0 x1 y1 per segment, device space */
} cg_edges;
void cg_edges_free(cg_edges *e);
/* Flatten a path (with transform m) into line segments; closes every subpath. */
void cg_flatten(const struct CGPath *p, const CGAffineTransform *m, double tol, cg_edges *out);
/* Accumulate coverage in [0,1] of the edge list into mask (w*h floats, y-up
 * device space with row 0 at y in [0,1)). Mask is overwritten. */
void cg_rasterize(const cg_edges *e, bool eo, bool aa, int w, int h, float *mask, int *box);

/* Stroker: outline of path p (user space) as closed polygons in a new path. */
typedef struct cg_stroke_style {
    double width, miter;
    CGLineCap cap;
    CGLineJoin join;
    const double *dash;
    size_t ndash;
    double phase;
} cg_stroke_style;
struct CGPath *cg_stroke_path(const struct CGPath *p, const cg_stroke_style *s, double tol);
struct CGPath *cg_dash_path(const struct CGPath *p, const double *dash, size_t n, double phase, double tol);

void cg_unsupported(const char *what);

#endif
