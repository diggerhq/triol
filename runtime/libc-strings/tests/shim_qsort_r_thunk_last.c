/* Negative control (test configuration only): a qsort_r that calls the
 * comparator in glibc/POSIX.1-2024 order, compar(a, b, thunk), behind the
 * Darwin prototype. The darwin qsort_r rows must fail by name. */
#include <stddef.h>
#include <string.h>
#include "../src/tgt.h"

typedef int (*thunk_last)(const void *, const void *, void *);

static void qsort_r_thunk_last(void *base, size_t n, size_t w, void *thunk, tgt_cmp_r cmp) {
    thunk_last c = (thunk_last)(void (*)(void))cmp;
    unsigned char *b = base, tmp[64];
    if (w > sizeof tmp) return;
    for (size_t i = 1; i < n; i++)          /* insertion sort */
        for (size_t j = i; j > 0 && c(b + (j - 1) * w, b + j * w, thunk) > 0; j--) {
            memcpy(tmp, b + j * w, w);
            memcpy(b + j * w, b + (j - 1) * w, w);
            memcpy(b + (j - 1) * w, tmp, w);
        }
}

void tgt_shim(struct tgt *t) {
    t->control_op = "qsort_r";
    t->qsort_r = qsort_r_thunk_last;
    t->qsort_r_from = "shim:thunk-last";
}
