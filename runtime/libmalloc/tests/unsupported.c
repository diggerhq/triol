/* L07 unsupported control: an entry point Tirol declares but does not implement must
 * trap (T0 UNSUPPORTED), not return a plausible answer. Guest only. Apache-2.0. */
#include "common.h"

int unsupported_entry(void) {
    printf("unsupported calling malloc_zone_print\n");
    malloc_zone_print(malloc_default_zone(), 1);
    printf("unsupported FAIL stub returned\n");
    return 1;
}
