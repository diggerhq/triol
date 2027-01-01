/* Tirol CoreGraphics raster (Q01-1): path geometry, stroker and A8 coverage
 * rasterizer. Standalone C11, libm only; no CoreFoundation or Foundation.
 * Original code, Apache-2.0.
 *
 * Coordinates: user space points are mapped to device space by an affine
 * transform in CoreGraphics order (x' = a*x + c*y + tx, y' = b*x + d*y + ty).
 * Device pixel (i, j) covers [i, i+1) x [j, j+1); mask row j is stored at
 * mask + j*stride. The library never flips y: callers that want a y-up
 * context fold the flip into the transform. */
#ifndef CGRASTER_H
#define CGRASTER_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct cgr_affine { double a, b, c, d, tx, ty; } cgr_affine;

typedef enum cgr_status {
    CGR_OK = 0,
    CGR_ENOMEM = 1,   /* allocation failed */
    CGR_EINVAL = 2,   /* NaN/infinite input, negative width or dash, bad size */
    CGR_ENOPOINT = 3  /* segment added with no current point */
} cgr_status;

typedef enum cgr_fill_rule { CGR_NONZERO = 0, CGR_EVENODD = 1 } cgr_fill_rule;
typedef enum cgr_cap { CGR_CAP_BUTT = 0, CGR_CAP_ROUND = 1, CGR_CAP_SQUARE = 2 } cgr_cap;
typedef enum cgr_join { CGR_JOIN_MITER = 0, CGR_JOIN_ROUND = 1, CGR_JOIN_BEVEL = 2 } cgr_join;

/* ---- affine transforms ---- */
cgr_affine cgr_affine_identity(void);
cgr_affine cgr_affine_make(double a, double b, double c, double d, double tx, double ty);
/* t1 then t2 (CGAffineTransformConcat order) */
cgr_affine cgr_affine_concat(cgr_affine t1, cgr_affine t2);
void cgr_affine_apply(const cgr_affine *m, double x, double y, double *ox, double *oy);

/* ---- paths (user-space points; elements as in CGPath) ---- */
typedef enum cgr_verb { CGR_MOVE = 0, CGR_LINE = 1, CGR_QUAD = 2, CGR_CUBIC = 3, CGR_CLOSE = 4 } cgr_verb;
typedef struct cgr_path cgr_path;

cgr_path *cgr_path_new(void);
void cgr_path_free(cgr_path *p);
void cgr_path_reset(cgr_path *p);
/* First error recorded by any builder call; later calls are ignored. */
cgr_status cgr_path_status(const cgr_path *p);
size_t cgr_path_count(const cgr_path *p);          /* elements */
int cgr_path_current(const cgr_path *p, double *x, double *y); /* 1 if a current point exists */

void cgr_path_move_to(cgr_path *p, double x, double y);
void cgr_path_line_to(cgr_path *p, double x, double y);
void cgr_path_quad_to(cgr_path *p, double cx, double cy, double x, double y);
void cgr_path_cubic_to(cgr_path *p, double c1x, double c1y, double c2x, double c2y, double x, double y);
void cgr_path_close(cgr_path *p);
/* CGPathAddArc: circle centre (cx, cy), radius r, angles in radians measured
 * from +x towards +y; clockwise != 0 sweeps with decreasing angle. Adds a line
 * from the current point to the arc start, or a move when there is none. */
void cgr_path_arc(cgr_path *p, double cx, double cy, double r, double a0, double a1, int clockwise);
/* CGPathAddArcToPoint: tangent arc between current->(x1,y1) and (x1,y1)->(x2,y2). */
void cgr_path_arc_to(cgr_path *p, double x1, double y1, double x2, double y2, double r);
void cgr_path_rect(cgr_path *p, double x, double y, double w, double h);
void cgr_path_ellipse(cgr_path *p, double x, double y, double w, double h);

/* ---- flattening ---- */
/* Device-space line segments (x0 y0 x1 y1 per segment). */
typedef struct cgr_edges { size_t n, cap; double *seg; } cgr_edges;
void cgr_edges_init(cgr_edges *e);
void cgr_edges_free(cgr_edges *e);
/* Flatten p under m to within tol device pixels; closes every subpath. */
cgr_status cgr_flatten(const cgr_path *p, const cgr_affine *m, double tol, cgr_edges *out);

/* ---- stroking ---- */
typedef struct cgr_stroke_style {
    double width;        /* user space */
    double miter_limit;  /* CG default 10 */
    cgr_cap cap;
    cgr_join join;
    const double *dash;  /* NULL or ndash == 0: solid */
    size_t ndash;        /* odd counts repeat the pattern, as in CG */
    double dash_phase;
} cgr_stroke_style;
void cgr_stroke_style_default(cgr_stroke_style *s);
/* Outline of the stroke of p as closed device-space polygons to be filled
 * with the nonzero rule. The stroke is built in user space (so a
 * non-uniform m shears the pen, as in CG) within tol device pixels. */
cgr_status cgr_stroke_edges(const cgr_path *p, const cgr_stroke_style *s, const cgr_affine *m,
                            double tol, cgr_edges *out);

/* ---- rasterizing ---- */
/* Q01's cg_rasterize boundary: coverage in [0,1] of the closed edge set into
 * mask (w*h floats, overwritten). aa != 0: exact analytic area per pixel
 * (signed-area accumulation, fill rule applied to the accumulated winding);
 * aa == 0: a pixel is in iff its centre is inside (half-open, top-left).
 * box (may be NULL) receives the touched region {x0, y0, x1, y1}, half-open;
 * the mask is zero outside it. */
cgr_status cgr_rasterize(const cgr_edges *e, cgr_fill_rule rule, int aa, int w, int h,
                         float *mask, int *box);

/* A8 convenience: mask[j*stride + i] = round(255 * coverage). */
cgr_status cgr_fill_a8(const cgr_path *p, const cgr_affine *m, cgr_fill_rule rule, int aa,
                       uint8_t *mask, int w, int h, size_t stride);
cgr_status cgr_stroke_a8(const cgr_path *p, const cgr_stroke_style *s, const cgr_affine *m, int aa,
                         uint8_t *mask, int w, int h, size_t stride);

/* Default flattening tolerance in device pixels used by the *_a8 calls. */
#define CGR_DEFAULT_TOLERANCE 0.02

#ifdef __cplusplus
}
#endif
#endif
