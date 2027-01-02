#include "cpu_metal.h"
#include <assert.h>
#include <math.h>

int main(void) {
    assert(tirolDrawableRow(1, 1, 1) == 16);
    assert(tirolDrawableRow(48, 32, 256) == 256);
    assert(tirolDrawableRow(800, 600, 64) == 3200);
    assert(tirolDrawableRow(800, 600, 4096) == 4096);
    assert(!tirolDrawableRow(NAN, 1, 16));
    assert(!tirolDrawableRow(1, INFINITY, 16));
    assert(!tirolDrawableRow(-1, 1, 16));
    assert(!tirolDrawableRow(1, 0, 16));
    assert(!tirolDrawableRow(1.5, 1, 16));
    assert(!tirolDrawableRow(1, 1.5, 16));
    assert(!tirolDrawableRow(801, 1, 16));
    assert(!tirolDrawableRow(1, 601, 16));
    assert(!tirolDrawableRow(1, 1, 0));
    assert(!tirolDrawableRow(1, 1, 48));
    assert(!tirolDrawableRow(1, 1, 8192));
}
