/* GA8, GA16 and RGBW pixel formats to RGBA. Original code, Apache-2.0.
 *
 * Layouts are hypotheses (README, PROVENANCE.json unknowns), pinned only by
 * the original vectors in tests/vectors.json until U12-2 reference captures:
 *   GA8   2 bytes per pixel: gray, alpha
 *   GA16  4 bytes per pixel: gray, alpha as little-endian uint16
 *   RGBW  8 bytes per pixel: red, green, blue, alpha as little-endian uint16
 * Building with -DTC_MUTANT_SWAP swaps gray/alpha and red/blue: the
 * negative control that the vectors must catch. */
#include "codecs.h"

unsigned tc_pixel_size(uint32_t fmt) {
    switch (fmt) {
    case TC_PIX_GA8: return 2;
    case TC_PIX_GA16: return 4;
    case TC_PIX_RGBW: return 8;
    default: return 0;
    }
}

#ifdef TC_MUTANT_SWAP
enum { G_AT = 1, A_AT = 0, R_AT = 2, B_AT = 0 };
#else
enum { G_AT = 0, A_AT = 1, R_AT = 0, B_AT = 2 };
#endif

static uint16_t u16(const uint8_t *p) { return (uint16_t)(p[0] | p[1] << 8); }

/* One pixel as four 16-bit channels. */
static void px16(uint32_t fmt, const uint8_t *p, uint16_t o[4]) {
    switch (fmt) {
    case TC_PIX_GA8:
        o[0] = o[1] = o[2] = (uint16_t)(p[G_AT] * 257u);
        o[3] = (uint16_t)(p[A_AT] * 257u);
        break;
    case TC_PIX_GA16:
        o[0] = o[1] = o[2] = u16(p + 2 * G_AT);
        o[3] = u16(p + 2 * A_AT);
        break;
    default: /* RGBW */
        o[0] = u16(p + 2 * R_AT);
        o[1] = u16(p + 2);
        o[2] = u16(p + 2 * B_AT);
        o[3] = u16(p + 6);
        break;
    }
}

static int check(uint32_t fmt, const void *src, size_t n, uint32_t w, uint32_t h, size_t bpr,
                 const void *dst, size_t cap, size_t chan_bytes) {
    unsigned ps = tc_pixel_size(fmt);
    if (!ps) return TC_ERR_UNSUPPORTED;
    if (!src || !dst || w == 0 || h == 0 || w > 65536 || h > 65536) return TC_ERR_ARG;
    uint64_t row = (uint64_t)w * ps;
    if (bpr < row) return TC_ERR_ARG;
    if ((uint64_t)bpr * (h - 1) + row > n) return TC_ERR_TRUNCATED;
    if ((uint64_t)w * h * 4 * chan_bytes > cap) return TC_ERR_OVERFLOW;
    return TC_OK;
}

int tc_pixels_rgba16(uint32_t fmt, const uint8_t *src, size_t n, uint32_t w, uint32_t h,
                     size_t bpr, uint16_t *dst, size_t cap) {
    int e = check(fmt, src, n, w, h, bpr, dst, cap, 2);
    if (e) return e;
    unsigned ps = tc_pixel_size(fmt);
    for (uint32_t y = 0; y < h; y++)
        for (uint32_t x = 0; x < w; x++)
            px16(fmt, src + (size_t)y * bpr + (size_t)x * ps, dst + ((size_t)y * w + x) * 4);
    return TC_OK;
}

int tc_pixels_rgba8(uint32_t fmt, const uint8_t *src, size_t n, uint32_t w, uint32_t h,
                    size_t bpr, uint8_t *dst, size_t cap) {
    int e = check(fmt, src, n, w, h, bpr, dst, cap, 1);
    if (e) return e;
    unsigned ps = tc_pixel_size(fmt);
    for (uint32_t y = 0; y < h; y++)
        for (uint32_t x = 0; x < w; x++) {
            uint16_t c[4];
            px16(fmt, src + (size_t)y * bpr + (size_t)x * ps, c);
            uint8_t *o = dst + ((size_t)y * w + x) * 4;
            for (unsigned k = 0; k < 4; k++) o[k] = (uint8_t)((c[k] * 255u + 32767u) / 65535u);
        }
    return TC_OK;
}
