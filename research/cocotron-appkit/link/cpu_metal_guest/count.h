#include <stddef.h>

// Format a 64-bit guest count, including zero and a trailing newline.
static size_t formatCount(char digits[32], size_t n) {
    size_t used = 0;
    do {
        digits[used++] = '0' + n % 10;
        n /= 10;
    } while (n);
    for (size_t i = 0; i < used / 2; ++i) {
        char tmp = digits[i];
        digits[i] = digits[used - 1 - i];
        digits[used - 1 - i] = tmp;
    }
    digits[used++] = '\n';
    return used;
}
