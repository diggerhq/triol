/* L07 negative control: freeing zone A's block through zone B must abort with the
 * reference diagnostic, not succeed. Reaching the end is a failure. Apache-2.0. */
#include "common.h"

static int wrongzone_main(void) {
    malloc_zone_t *a = malloc_create_zone(0, 0);
    malloc_zone_t *b = malloc_create_zone(0, 0);
    void *p = malloc_zone_malloc(a, 48);
    printf("wrongzone freeing A's block through B\n");
    malloc_zone_free(b, p);
    printf("wrongzone FAIL free through the wrong zone returned\n");
    return 1;
}

int wrongzone_entry(void) { return wrongzone_main(); }
L07_MAIN(wrongzone_main)
