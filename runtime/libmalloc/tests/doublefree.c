/* L07 negative control: a second free of the same block must abort, not corrupt the
 * free lists. Reaching the end is a failure. Apache-2.0. */
#include "common.h"

static int doublefree_main(void) {
    void *keep = malloc(700);   /* keeps the tiny region from draining */
    void *p = malloc(700);
    free(p);
    printf("doublefree freeing a block twice\n");
    free(p);
    printf("doublefree FAIL second free returned\n");
    free(keep);
    return 1;
}

int doublefree_entry(void) { return doublefree_main(); }
L07_MAIN(doublefree_main)
