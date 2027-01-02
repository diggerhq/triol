#include <assert.h>
#include "pixels.h"
#include "count.h"

int main(void) {
    char digits[32];
    assert(formatCount(digits, 0) == 2 && !memcmp(digits, "0\n", 2));
    assert(formatCount(digits, 102) == 4 && !memcmp(digits, "102\n", 4));
    if (sizeof(size_t) == 8) {
        assert(formatCount(digits, (size_t)-1) == 21);
        assert(!memcmp(digits, "18446744073709551615\n", 21));
    }
    unsigned char buf[8192];
    for (size_t stride = 16; stride <= 4096; stride *= 2) {
        size_t len = Height * stride;
        assert(!paint(NULL, len, stride));
        assert(!paint(buf, len - 1, stride));
        assert(!paint(buf, len, 11));
        assert(!paint(buf, len, (size_t)-1));
        assert(paint(buf, len, stride));
        assert(buf[2] == 255 && buf[stride] == 3 && buf[stride + 10] == 199);
        assert(matches(buf, len, stride));
        assert(!matches(buf, len - 1, stride));
        buf[12] ^= 1;
        assert(matches(buf, len, stride));
        for (size_t y = 0; y < Height; y++)
            for (size_t x = 0; x < Width * 4; x++) {
                buf[y * stride + x] ^= 1;
                assert(!matches(buf, len, stride));
                buf[y * stride + x] ^= 1;
            }
        memcpy(buf, buf + stride, 12);
        assert(!matches(buf, len, stride));
    }
}
