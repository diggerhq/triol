// U07 solver unit tests, verbatim from worker/U07 c1519f9 (tests/solver_test.c): U07-3 must pass them unchanged as a drop-in.
#include "solver.h"
#include <math.h>
#include <stdio.h>
#include <stdlib.h>

static int fails;
#define CHECK(c) do { if (!(c)) { fprintf(stderr, "FAIL %s:%d %s\n", __FILE__, __LINE__, #c); fails++; } } while (0)
#define NEAR(a, b) (fabs((a) - (b)) < 1e-6)

int main(void) {
    tl_solver *s = tl_solver_new();
    int x = tl_solver_new_var(s), y = tl_solver_new_var(s);
    // x + y == 100 (required), x == 30 (strong), x == 80 (weak) -> x = 30, y = 70
    tl_term sum[2] = {{x, 1}, {y, 1}};
    CHECK(tl_solver_add(s, sum, 2, -100, TL_EQ, TL_REQUIRED) == TL_OK);
    tl_term tx[1] = {{x, 1}};
    CHECK(tl_solver_add(s, tx, 1, -80, TL_EQ, 1.0) == TL_OK);
    CHECK(tl_solver_add(s, tx, 1, -30, TL_EQ, 1000.0) == TL_OK);
    CHECK(NEAR(tl_solver_value(s, x), 30) && NEAR(tl_solver_value(s, y), 70));
    // y <= 50 (required) moves x against the strong edit: x = 50
    tl_term ty[1] = {{y, 1}};
    CHECK(tl_solver_add(s, ty, 1, -50, TL_LE, TL_REQUIRED) == TL_OK);
    CHECK(NEAR(tl_solver_value(s, x), 50) && NEAR(tl_solver_value(s, y), 50));
    // y >= 60 (required) conflicts: rejected, solver unchanged
    size_t before = tl_solver_count(s);
    CHECK(tl_solver_add(s, ty, 1, -60, TL_GE, TL_REQUIRED) == TL_UNSATISFIABLE);
    CHECK(tl_solver_count(s) == before);
    CHECK(NEAR(tl_solver_value(s, x), 50) && NEAR(tl_solver_value(s, y), 50));
    // x == 0 and x == 1 both required: the second fails (all-dummy row path)
    tl_solver *t = tl_solver_new();
    int z = tl_solver_new_var(t);
    tl_term tz[1] = {{z, 1}};
    CHECK(tl_solver_add(t, tz, 1, 0, TL_EQ, TL_REQUIRED) == TL_OK);
    CHECK(tl_solver_add(t, tz, 1, -1, TL_EQ, TL_REQUIRED) == TL_UNSATISFIABLE);
    CHECK(tl_solver_add(t, tz, 1, 0, TL_EQ, TL_REQUIRED) == TL_OK); // redundant is fine
    CHECK(NEAR(tl_solver_value(t, z), 0));
    // argument checks
    tl_term bad[1] = {{99, 1}};
    CHECK(tl_solver_add(t, bad, 1, 0, TL_EQ, 1.0) == TL_INVALID);
    CHECK(tl_solver_add(t, tz, 1, NAN, TL_EQ, 1.0) == TL_INVALID);
    CHECK(tl_solver_add(t, tz, 1, 0, TL_EQ, 0.0) == TL_INVALID);
    CHECK(tl_solver_add(t, tz, TL_MAX_TERMS + 1, 0, TL_EQ, 1.0) == TL_OVERFLOW);
    tl_solver_free(t);
    tl_solver_free(s);
    if (fails) return 1;
    printf("solver: ok\n");
    return 0;
}
