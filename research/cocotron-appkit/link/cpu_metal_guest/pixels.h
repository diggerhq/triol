#include <stdbool.h>
#include <string.h>

enum { Width = 3, Height = 2 };
// Premultiplied BGRA. Distinct rows, channels and alpha, with row padding.
static const unsigned char pixels[Height][Width * 4] = {
    { 0, 0, 255, 255,   0, 128, 0, 128,   255, 0, 0, 255 },
    { 3, 5, 7, 11,      0, 0, 0, 0,       23, 97, 199, 255 }
};

static bool fits(const unsigned char *bytes, size_t length, size_t stride) {
    return bytes && stride >= sizeof pixels[0] && stride <= length / Height;
}

static bool paint(unsigned char *bytes, size_t length, size_t stride) {
    if (!fits(bytes, length, stride)) return false;
    memset(bytes, 0xa5, Height * stride);
    for (size_t y = 0; y < Height; y++)
        memcpy(bytes + y * stride, pixels[y], sizeof pixels[y]);
    return true;
}

static bool matches(const unsigned char *bytes, size_t length, size_t stride) {
    if (!fits(bytes, length, stride)) return false;
    for (size_t y = 0; y < Height; y++)
        if (memcmp(bytes + y * stride, pixels[y], sizeof pixels[y])) return false;
    return true;
}
