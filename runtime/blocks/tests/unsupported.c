/* L09: a declared Blocks entry point Tirol does not implement must trap and be reported
 * as T0 UNSUPPORTED (Tirol-only: on the Mac _Block_use_GC is an old GC-era hook).
 * Original, Apache-2.0. */
#include "common.h"

void _Block_use_GC(void);

int unsupported_entry(void) {
    printf("calling _Block_use_GC\n");
    _Block_use_GC();
    printf("unsupported FAIL: returned\n");
    return 1;
}
