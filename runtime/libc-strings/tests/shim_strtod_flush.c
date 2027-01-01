/* Negative control (test configuration only): a strtod that flushes
 * subnormal results to +-0 instead of returning the nearest denormal.
 * strtod.erange.denormal_nearest must fail by name. */
#include <math.h>
#include <stdlib.h>
#include "../src/tgt.h"

static double strtod_flush(const char *s, char **end) {
    double v = strtod(s, end);
    return fpclassify(v) == FP_SUBNORMAL ? copysign(0.0, v) : v;
}

void tgt_shim(struct tgt *t) {
    t->control_op = "strtod";
    t->strtod = strtod_flush;
    t->strtod_from = "shim:flush-denormal";
}
