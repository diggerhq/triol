#ifdef CGB_HAVE_SIMD
/* Four pixels per batch, one channel per vector. Cancel 255 in the
 * scalar formula. With weights fs,fd in units of 1/65025, the numerator
 * (including half a unit) is at most 255^4 + floor(255^3/2) < 2^32. */
typedef uint32_t lanes __attribute__((vector_size(16)));

static inline lanes rounded(lanes x) {
    const unsigned den = 255*255*255;
    x += den/2;
    /* Truncate (1-1/256)^-3 after its quadratic term. This estimate
     * never overshoots and misses by < 1 quotient unit. */
    lanes q = (x + 3*(x >> 8) + 6*(x >> 16)) >> 24;
    return q + ((den - 1 - (x - q*den)) >> 31);
}

static inline lanes widen4(const uint8_t *p) {
    typedef uint8_t bytes __attribute__((vector_size(4)));
    bytes b;
    __builtin_memcpy(&b, p, 4);
    return __builtin_convertvector(b, lanes);
}

/* Clear has no source term. Pair R/B and G/A in halfwords, with
 * 255^2 + 128 + 254 < 65536 so carries cannot cross channels. */
static inline lanes attenuate(lanes x, lanes factor) {
    lanes t = (x & 0x00ff00ffu) * factor + 0x00800080u;
    return ((t + ((t >> 8) & 0x00ff00ffu)) >> 8) & 0x00ff00ffu;
}

static size_t pd_span(cgb_mode m, uint8_t *d, const uint8_t *s, int step,
                      const uint8_t *c, unsigned a, size_t n) {
    const lanes zero = {0}, full = zero + 65025u;
    size_t i = 0;
    if (m == CGB_CLEAR) {
        for (; n-i >= 4; i += 4) {
            lanes packed = zero;
            if (c) {
                lanes f = 255u - widen4(c+i);
                __builtin_memcpy(&packed, d+4*i, 16);
                packed = attenuate(packed, f) | (attenuate(packed >> 8, f) << 8);
            }
            __builtin_memcpy(d+4*i, &packed, 16);
        }
        return i;
    }
    for (; n-i >= 4; i += 4) {
        lanes src[4], dst[4], out[4];
#ifdef __ARM_NEON
        /* Deinterleave packed RGBA with NEON shifts, without reading
         * beyond a four-byte solid or the last 16-byte batch. */
        uint32_t solid;
        __builtin_memcpy(&solid, s, 4);
        lanes sv = step ? vreinterpretq_u32_u8(vld1q_u8(s+4*i)) : vdupq_n_u32(solid);
        lanes dv = vreinterpretq_u32_u8(vld1q_u8(d+4*i));
#else
        lanes sv, dv;
        if (step) __builtin_memcpy(&sv, s+4*i, 16);
        else {
            uint32_t solid;
            __builtin_memcpy(&solid, s, 4);
            sv = zero + solid;
        }
        __builtin_memcpy(&dv, d+4*i, 16);
#endif
        for (int j = 0; j < 4; j++) {
            src[j] = (sv >> (8*j)) & 255;
            dst[j] = (dv >> (8*j)) & 255;
        }
        lanes A = src[3]*a, B = dst[3], fs = zero+255, fd = full-A;
        switch (m) {
        case CGB_COPY: fd = zero; break;
        case CGB_SOURCE_IN: fs = B; fd = zero; break;
        case CGB_SOURCE_OUT: fs = 255u-B; fd = zero; break;
        case CGB_SOURCE_ATOP: fs = B; break;
        case CGB_DESTINATION_OVER: fs = 255u-B; fd = full; break;
        case CGB_DESTINATION_IN: fs = zero; fd = A; break;
        case CGB_DESTINATION_OUT: fs = zero; break;
        case CGB_DESTINATION_ATOP: fs = 255u-B; fd = A; break;
        case CGB_XOR: fs = 255u-B; break;
        default: break;
        }
        lanes cov = c ? widen4(c+i) : zero + 255;
#if defined(BAD_COVERAGE) && defined(__ARM_NEON)
        if (m == CGB_NORMAL) cov = zero + 255;
#endif
        /* fs is stored in byte units, fd in units of 1/65025. */
        lanes sw = fs * a * cov;
        lanes dw = fd * cov + (255u-cov)*65025u;
        for (int j = 0; j < 4; j++) {
#ifdef __ARM_NEON
            out[j] = rounded(vmlaq_u32(vmulq_u32(src[j], sw), dst[j], dw));
#else
            out[j] = rounded(src[j]*sw + dst[j]*dw);
#endif
        }
        lanes packed = out[0] | (out[1]<<8) | (out[2]<<16) | (out[3]<<24);
        __builtin_memcpy(d+4*i, &packed, 16);
    }
    return i;
}
#endif
