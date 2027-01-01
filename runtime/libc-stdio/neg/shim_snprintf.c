/* Negative control (L05-3): snprintf returns the truncated length instead
 * of the would-be length. LD_PRELOAD only; test configuration. Apache-2.0. */
#include <stdarg.h>
#include <stddef.h>
#include <stdio.h>

int snprintf(char *b, size_t n, const char *f, ...) {
    va_list ap;
    va_start(ap, f);
    int r = vsnprintf(b, n, f, ap);
    va_end(ap);
    if (r >= 0 && (size_t)r >= n) r = n ? (int)(n - 1) : 0;
    return r;
}
