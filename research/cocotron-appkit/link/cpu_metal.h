#include <stddef.h>

// Return zero for unsupported scale-one extents or invalid device alignment.
static inline size_t tirolDrawableRow(double w, double h, size_t alignment) {
    if (!(w >= 1 && w <= 800 && h >= 1 && h <= 600) ||
        w != (size_t)w || h != (size_t)h ||
        !alignment || alignment > 4096 || (alignment & (alignment - 1))) return 0;
    if (alignment < 16) alignment = 16;
    return ((size_t)w * 4 + alignment - 1) & ~(alignment - 1);
}
