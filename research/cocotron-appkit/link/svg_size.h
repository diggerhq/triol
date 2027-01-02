#pragma once
#include <stdint.h>

// Limit each dimension before computing the byte count or allocating RGBA.
static inline uint32_t svg_pixel_bytes(uint32_t width, uint32_t height) {
    if (!width || !height || width > 8192 || height > 8192)
        return 0;
    return width * height * 4;
}
