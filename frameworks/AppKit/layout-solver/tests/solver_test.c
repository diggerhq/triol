// U07-3 unit tests for the additions: priority modes, edit variables,
// pixel rounding and RTL attribute mapping. Plain C99.
#include "solver.h"
#include <math.h>
#include <stdio.h>

static int fails;
#define CHECK(c) do { if (!(c)) { fprintf(stderr, "FAIL %s:%d %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)
#define NEAR(a, b) (fabs((a) - (b)) < 1e-6)

// x == 0 at strength 2 against three x == 10 at strength 1.
static double tug(enum tl_mode mode) {
    tl_solver *s = tl_solver_new();
    CHECK(tl_solver_set_mode(s, mode) == TL_OK);
    int x = tl_solver_new_var(s);
    tl_term t = {x, 1};
    CHECK(tl_solver_add(s, &t, 1, 0, TL_EQ, 2.0) == TL_OK);
    for (int i = 0; i < 3; i++) CHECK(tl_solver_add(s, &t, 1, -10, TL_EQ, 1.0) == TL_OK);
    double v = tl_solver_value(s, x);
    tl_solver_free(s);
    return v;
}

int main(void) {
    // modes: weighted lets three weak constraints outvote one stronger one;
    // lexicographic never trades a higher level for any amount of lower ones
    CHECK(NEAR(tug(TL_MODE_WEIGHTED), 10));
    CHECK(NEAR(tug(TL_MODE_LEXICOGRAPHIC), 0));
    {
        tl_solver *s = tl_solver_new();
        int x = tl_solver_new_var(s);
        tl_term t = {x, 1};
        CHECK(tl_solver_set_mode(s, 7) == TL_INVALID);
        CHECK(tl_solver_set_mode(s, TL_MODE_LEXICOGRAPHIC) == TL_OK);
        // levels inserted out of order still rank by strength: x <= 5 @3 beats x >= 8 @2 beats x == 20 @1
        CHECK(tl_solver_add(s, &t, 1, -20, TL_EQ, 1.0) == TL_OK);
        CHECK(tl_solver_add(s, &t, 1, -5, TL_LE, 3.0) == TL_OK);
        CHECK(tl_solver_add(s, &t, 1, -8, TL_GE, 2.0) == TL_OK);
        CHECK(NEAR(tl_solver_value(s, x), 5));
        CHECK(tl_solver_set_mode(s, TL_MODE_WEIGHTED) == TL_INVALID); // after the first add
        // TL_MAX_LEVELS distinct strengths, then overflow leaves the solver unchanged
        for (int i = 3; i < TL_MAX_LEVELS; i++) CHECK(tl_solver_add(s, &t, 1, 0, TL_GE, 10.0 + i) == TL_OK);
        size_t n = tl_solver_count(s);
        CHECK(tl_solver_add(s, &t, 1, 0, TL_GE, 1000.0) == TL_OVERFLOW);
        CHECK(tl_solver_count(s) == n);
        CHECK(tl_solver_add(s, &t, 1, -1, TL_GE, 2.0) == TL_OK); // existing level still fine
        tl_solver_free(s);
    }
    // edit variables
    {
        tl_solver *s = tl_solver_new();
        int x = tl_solver_new_var(s), y = tl_solver_new_var(s);
        tl_term tx = {x, 1}, sum[2] = {{x, 1}, {y, 1}};
        CHECK(tl_solver_add(s, &tx, 1, -50, TL_LE, TL_REQUIRED) == TL_OK); // x <= 50
        CHECK(tl_solver_add(s, sum, 2, -100, TL_EQ, TL_REQUIRED) == TL_OK); // x + y == 100
        CHECK(tl_solver_add_edit(s, x, TL_REQUIRED, 0) == TL_INVALID);
        CHECK(tl_solver_add_edit(s, 99, 1000, 0) == TL_INVALID);
        CHECK(tl_solver_add_edit(s, x, 1000, NAN) == TL_INVALID);
        CHECK(tl_solver_suggest(s, x, 1) == TL_INVALID); // no edit yet
        CHECK(tl_solver_add_edit(s, x, 1000, 10) == TL_OK);
        CHECK(tl_solver_has_edit(s, x) && !tl_solver_has_edit(s, y));
        CHECK(tl_solver_add_edit(s, x, 1000, 10) == TL_INVALID); // one edit per variable
        CHECK(NEAR(tl_solver_value(s, x), 10) && NEAR(tl_solver_value(s, y), 90));
        CHECK(tl_solver_suggest(s, x, 80) == TL_OK); // clamped by the required x <= 50
        CHECK(NEAR(tl_solver_value(s, x), 50) && NEAR(tl_solver_value(s, y), 50));
        CHECK(tl_solver_suggest(s, x, 20) == TL_OK); // back inside: dual simplex frees the slack
        CHECK(NEAR(tl_solver_value(s, x), 20) && NEAR(tl_solver_value(s, y), 80));
        CHECK(tl_solver_suggest(s, x, -30) == TL_OK);
        CHECK(NEAR(tl_solver_value(s, x), -30) && NEAR(tl_solver_value(s, y), 130));
        CHECK(tl_solver_suggest(s, x, INFINITY) == TL_INVALID);
        // a second edit on y, weaker: x wins the conflict on x + y == 100
        CHECK(tl_solver_add_edit(s, y, 1, 0) == TL_OK);
        CHECK(tl_solver_suggest(s, y, 10) == TL_OK);
        CHECK(NEAR(tl_solver_value(s, x), -30) && NEAR(tl_solver_value(s, y), 130));
        CHECK(tl_solver_suggest(s, x, 45) == TL_OK);
        CHECK(NEAR(tl_solver_value(s, x), 45) && NEAR(tl_solver_value(s, y), 55));
        size_t n = tl_solver_count(s);
        CHECK(tl_solver_remove_edit(s, x) == TL_OK);
        CHECK(tl_solver_count(s) == n - 1);
        CHECK(tl_solver_suggest(s, x, 1) == TL_INVALID);
        // y's edit (10) now rules but x <= 50 is required: x = 50, y = 50
        CHECK(NEAR(tl_solver_value(s, x), 50) && NEAR(tl_solver_value(s, y), 50));
        CHECK(tl_solver_remove_edit(s, x) == TL_INVALID);
        tl_solver_free(s);
    }
    // pixel rounding
    {
        double v, lo, len, lo2, len2;
        CHECK(tl_round_to_scale(33.25, 2, &v) == TL_OK && v == 33.5);
        CHECK(tl_round_to_scale(33.2, 1, &v) == TL_OK && v == 33);
        CHECK(tl_round_to_scale(0.5, 1, &v) == TL_OK && v == 1);
        CHECK(tl_round_to_scale(-0.5, 1, &v) == TL_OK && v == 0); // half up, not away from zero
        CHECK(tl_round_to_scale(0.25, 2, &v) == TL_OK && v == 0.5);
        CHECK(tl_round_to_scale(1, 0, &v) == TL_INVALID);
        CHECK(tl_round_to_scale(1, INFINITY, &v) == TL_INVALID);
        CHECK(tl_round_to_scale(NAN, 1, &v) == TL_INVALID);
        // thirds of 100: abutting spans stay abutting, lengths absorb the error
        CHECK(tl_round_span(0, 100.0 / 3, 1, &lo, &len) == TL_OK);
        CHECK(tl_round_span(100.0 / 3, 100.0 / 3, 1, &lo2, &len2) == TL_OK);
        CHECK(lo == 0 && len == 33 && lo2 == 33 && len2 == 34 && lo + len == lo2);
        CHECK(tl_round_span(100.0 / 3, 100.0 / 3, 2, &lo2, &len2) == TL_OK && lo2 == 33.5 && len2 == 33);
    }
    // RTL attribute mapping
    {
        tl_term t[2];
        CHECK(tl_attr_terms(0, TL_ATTR_LEADING, TL_LTR, 1, t) == 1 && t[0].var == 0 && t[0].coeff == 1);
        CHECK(tl_attr_terms(0, TL_ATTR_TRAILING, TL_LTR, 1, t) == 2 && t[1].var == 2);
        CHECK(tl_attr_terms(0, TL_ATTR_LEADING, TL_RTL, 1, t) == 2 && t[0].var == 0 && t[0].coeff == -1 &&
              t[1].var == 2 && t[1].coeff == -1);
        CHECK(tl_attr_terms(0, TL_ATTR_TRAILING, TL_RTL, 2, t) == 1 && t[0].var == 0 && t[0].coeff == -2);
        CHECK(tl_attr_terms(4, TL_ATTR_LEFT, TL_RTL, 1, t) == 1 && t[0].var == 4); // left is absolute
        CHECK(tl_attr_terms(4, TL_ATTR_CENTER_Y, TL_RTL, 1, t) == 2 && t[0].var == 5 && t[1].var == 7 &&
              t[1].coeff == 0.5);
        CHECK(tl_attr_terms(0, (enum tl_attr)99, TL_LTR, 1, t) == 0);
    }
    if (fails) return 1;
    printf("solver additions: ok\n");
    return 0;
}
