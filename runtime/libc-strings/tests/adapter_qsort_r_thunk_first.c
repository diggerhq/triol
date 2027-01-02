/* Positive control (test configuration only, glibc): Darwin-order qsort_r
 * built on glibc's thunk-last qsort_r with a trampoline. Shows the darwin
 * qsort_r rows can pass; it is not a Tirol implementation. */
#define _GNU_SOURCE 1
#include <stdlib.h>
#include "../src/tgt.h"

struct ctx { void *thunk; tgt_cmp_r cmp; };

static int tramp(const void *a, const void *b, void *p) {
    struct ctx *c = p;
    return c->cmp(c->thunk, a, b);
}

static void qsort_r_thunk_first(void *base, size_t n, size_t w, void *thunk, tgt_cmp_r cmp) {
    struct ctx c = { thunk, cmp };
    qsort_r(base, n, w, tramp, &c);
}

void tgt_shim(struct tgt *t) {
    t->control_op = "qsort_r";
    t->qsort_r = qsort_r_thunk_first;
    t->qsort_r_from = "adapter:glibc";
}
