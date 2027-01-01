/* Q01-1 unit checks: error paths and API facts the frozen vectors do not cover. */
#include "cgraster.h"
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int fails;
#define CHECK(c) do { if (!(c)) { printf("FAIL %s:%d %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)

int main(void)
{
    cgr_affine id = cgr_affine_identity();
    uint8_t m[16 * 16];

    /* segment without a current point */
    cgr_path *p = cgr_path_new();
    cgr_path_line_to(p, 1, 1);
    CHECK(cgr_path_status(p) == CGR_ENOPOINT);
    CHECK(cgr_fill_a8(p, &id, CGR_NONZERO, 1, m, 16, 16, 16) == CGR_ENOPOINT);
    cgr_path_reset(p);
    CHECK(cgr_path_status(p) == CGR_OK && cgr_path_count(p) == 0);

    /* non-finite coordinates and negative radius */
    cgr_path_move_to(p, NAN, 0);
    CHECK(cgr_path_status(p) == CGR_EINVAL);
    cgr_path_reset(p);
    cgr_path_move_to(p, 0, 0);
    cgr_path_arc_to(p, 1, 0, 1, 1, -1);
    CHECK(cgr_path_status(p) == CGR_EINVAL);

    /* close returns the current point to the subpath start */
    double x, y;
    cgr_path_reset(p);
    cgr_path_move_to(p, 2, 3);
    cgr_path_line_to(p, 8, 3);
    cgr_path_close(p);
    CHECK(cgr_path_current(p, &x, &y) && x == 2 && y == 3);

    /* bad tolerance and bad stroke styles */
    cgr_edges e;
    cgr_edges_init(&e);
    CHECK(cgr_flatten(p, &id, 0, &e) == CGR_EINVAL);
    CHECK(cgr_flatten(p, &id, NAN, &e) == CGR_EINVAL);
    cgr_stroke_style s;
    cgr_stroke_style_default(&s);
    s.width = -1;
    CHECK(cgr_stroke_edges(p, &s, &id, 0.02, &e) == CGR_EINVAL);
    cgr_stroke_style_default(&s);
    double dash[2] = { 2, -1 };
    s.dash = dash; s.ndash = 2;
    CHECK(cgr_stroke_edges(p, &s, &id, 0.02, &e) == CGR_EINVAL);

    /* zero width strokes paint nothing; all-zero dash draws solid */
    cgr_stroke_style_default(&s);
    s.width = 0;
    memset(m, 7, sizeof m);
    CHECK(cgr_stroke_a8(p, &s, &id, 1, m, 16, 16, 16) == CGR_OK);
    int any = 0;
    for (size_t i = 0; i < sizeof m; i++) any |= m[i];
    CHECK(!any);
    cgr_stroke_style_default(&s);
    double zero[2] = { 0, 0 };
    s.dash = zero; s.ndash = 2; s.width = 2;
    CHECK(cgr_stroke_a8(p, &s, &id, 1, m, 16, 16, 16) == CGR_OK);
    CHECK(m[3 * 16 + 5] == 255);

    /* rasterize rejects bad sizes and non-finite edges; box is half-open */
    float cov[16 * 16];
    int box[4];
    cgr_edges_free(&e);
    cgr_edges_init(&e);
    CHECK(cgr_rasterize(&e, CGR_NONZERO, 1, -1, 4, cov, box) == CGR_EINVAL);
    cgr_path_reset(p);
    cgr_path_rect(p, 2, 3, 4, 5);
    CHECK(cgr_flatten(p, &id, 0.02, &e) == CGR_OK);
    CHECK(cgr_rasterize(&e, CGR_NONZERO, 1, 16, 16, cov, box) == CGR_OK);
    CHECK(box[0] == 2 && box[1] == 3 && box[2] == 6 && box[3] == 8);
    CHECK(cov[3 * 16 + 2] == 1.0f && cov[2 * 16 + 2] == 0.0f && cov[3 * 16 + 6] == 0.0f);
    if (e.n) e.seg[0] = INFINITY;
    CHECK(cgr_rasterize(&e, CGR_NONZERO, 1, 16, 16, cov, box) == CGR_EINVAL);

    /* affine concat order: t1 then t2 */
    cgr_affine t = cgr_affine_concat(cgr_affine_make(2, 0, 0, 2, 0, 0), cgr_affine_make(1, 0, 0, 1, 5, 0));
    cgr_affine_apply(&t, 1, 1, &x, &y);
    CHECK(x == 7 && y == 2);

    cgr_edges_free(&e);
    cgr_path_free(p);
    printf("== unit: %s\n", fails ? "FAIL" : "pass");
    return fails ? 1 : 0;
}
