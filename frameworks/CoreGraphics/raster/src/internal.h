/* Tirol CoreGraphics raster (Q01-1): internal types. Original code, Apache-2.0. */
#ifndef CGR_INTERNAL_H
#define CGR_INTERNAL_H

#include "cgraster.h"
#include <math.h>
#include <stdlib.h>
#include <string.h>

#ifndef M_PI
#define M_PI 3.14159265358979323846
#endif

struct cgr_path {
    size_t nverb, capverb, npt, cappt;
    unsigned char *verb;
    double *pt; /* x,y pairs */
    cgr_status err;
    int has_cur;     /* current point exists */
    double cx, cy;   /* current point */
    double sx, sy;   /* start of current subpath */
};

/* One flattened subpath. Vertex flag 1 marks a corner (an element boundary),
 * 0 a vertex inside a flattened curve or arc; the stroker uses the style's
 * join at corners and a round join inside curves so curves stay smooth. */
typedef struct cgr_poly {
    size_t n, cap;
    double *xy;
    unsigned char *corner;
    int closed;
    int drawn; /* had at least one segment or a close (zero-length caps) */
    double dx, dy; /* cap direction when all points coincide (0,0 = user +x) */
} cgr_poly;

typedef struct cgr_polys { size_t n, cap; cgr_poly *p; } cgr_polys;

void cgr_polys_free(cgr_polys *ps);
cgr_status cgr_poly_push(cgr_poly *p, double x, double y, int corner);
cgr_poly *cgr_polys_add(cgr_polys *ps);
/* Flatten p under m (NULL = identity) into subpaths within tol. */
cgr_status cgr_flatten_polys(const cgr_path *p, const cgr_affine *m, double tol, cgr_polys *out);
cgr_status cgr_edges_add(cgr_edges *e, double x0, double y0, double x1, double y1);
int cgr_finite(double v);

#endif
