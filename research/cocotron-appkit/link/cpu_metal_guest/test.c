#include <assert.h>
#include "pixels.h"

int main(void) {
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
