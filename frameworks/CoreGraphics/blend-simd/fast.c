/* Build the pinned library privately for unchanged modes, layers, tiny
 * tails and the full-opacity Normal shortcut. Keep its public header. */
#include "cgblend.h"
#define cgb_span base_span
#define cgb_pixel base_pixel
#include "../blend/src/cgblend.c"
#undef cgb_pixel
#undef cgb_span
#include "tables.h"
#include "pd.h"

/* Cancel the common global alpha or 255 before rounding. For byte
 * divisors b, ceil(2^48/b) introduces < 2^-8 error for biased n < 2^40,
 * smaller than the minimum distance 1/b to the next integer. */
static inline i64 ratio(uint64_t n, unsigned b) {
#ifdef BAD_RECIP
    if (b == 37) return ((__uint128_t)(n + b/2) * reciprocal[36]) >> 48;
#endif
    return ((__uint128_t)(n + b/2) * reciprocal[b]) >> 48;
}

/* Valid premultiplied inputs give 0 <= R <= Q^2, so interpolation
 * cannot require a clamp. Keep the oracle's single final rounding. */
static inline uint8_t finish_byte(uint64_t R, uint64_t D, unsigned cov) {
    return (R*cov + D*Q*(255-cov) + Q2/2) / Q2;
}

static inline __attribute__((always_inline))
void blend(cgb_mode m, uint8_t *o, const uint8_t *s, const uint8_t *d, i64 ga, int cov) {
    i64 sa = s[3], da = d[3], A = sa * ga, B = da * 255;
    i64 product = A * B, f[3] = {0};
    if (product && m >= CGB_HUE) {
        i64 cs[3], cd[3];
        for (int i = 0; i < 3; i++) {
            cs[i] = ratio(s[i] * FP, sa);
            cd[i] = ratio(d[i] * FP, da);
        }
        i64 *t = (m == CGB_HUE || m == CGB_COLOR) ? cs : cd;
        i64 l = lum(m == CGB_LUMINOSITY ? cs : cd);
        if (m == CGB_HUE) set_sat(t, sat(cd));
        if (m == CGB_SATURATION) set_sat(t, sat(cs));
        set_lum(t, l);
        for (int i = 0; i < 3; i++)
            f[i] = divr(product * mx(0, mn(FP, t[i])), FP);
    } else if (m == CGB_COLOR_DODGE || m == CGB_COLOR_BURN || product) {
        for (int i = 0; i < 3; i++) {
            i64 u = s[i], v = d[i], D = v * 255;
            /* Slot zero multiplies by 255. At a singular endpoint a
             * zero numerator stays zero, otherwise even v=sa=1 gives
             * v*sa*255 >= da, so the clamp returns product. */
            if (m == CGB_COLOR_DODGE)
                f[i] = mn(product, ratio(D * A * sa, sa - u));
            else if (m == CGB_COLOR_BURN)
                f[i] = product - mn(product, ratio((B-D) * A * sa, u));
            else if (2*u <= sa)
                f[i] = A * D - ratio((sa - 2*u) * ga * D * (da-v), da);
            else
                f[i] = A * D + divr((2*u-sa) * ga * B *
                    soft_delta[da*(da+1)/2 + v], FP);
        }
    }
    for (int i = 0; i < 3; i++) {
        i64 D = d[i] * 255;
        o[i] = finish_byte(s[i] * ga * (Q-B) + D * (Q-A) + f[i], D, cov);
    }
    o[3] = finish_byte(A*Q + B*Q - product, B, cov);
}

void cgb_pixel(cgb_mode m, uint8_t o[4], const uint8_t s[4],
               const uint8_t d[4], uint8_t a, uint8_t c) {
    if ((m >= CGB_COLOR_DODGE && m <= CGB_SOFT_LIGHT) ||
        (m >= CGB_HUE && m <= CGB_LUMINOSITY))
        blend(m, o, s, d, a, c);
    else base_pixel(m, o, s, d, a, c);
}

int cgb_span(cgb_mode m, uint8_t *d, const uint8_t *s, int step,
             const uint8_t *c, uint8_t a, size_t n) {
    if ((unsigned)step > 1 || (unsigned)m >= CGB_MODE_COUNT) return -1;
    if (!n) return 0;
    switch (m) {
#define FAST(M) case M: \
        for (size_t i = 0; i < n; i++) \
            if (!c || c[i]) blend(M, d+4*i, s+4*i*step, d+4*i, a, c ? c[i] : 255); \
        return 0;
    FAST(CGB_COLOR_DODGE)
    FAST(CGB_COLOR_BURN)
    FAST(CGB_SOFT_LIGHT)
    FAST(CGB_HUE)
    FAST(CGB_SATURATION)
    FAST(CGB_COLOR)
    FAST(CGB_LUMINOSITY)
#undef FAST
    default: break;
    }
#ifdef CGB_HAVE_SIMD
    if (simd_on && ((m == CGB_NORMAL && (a != 255 || c)) ||
                    (m >= CGB_CLEAR && m <= CGB_XOR))) {
        size_t i = pd_span(m, d, s, step, c, a, n);
        if (i == n) return 0;
        return base_span(m, d+4*i, s+4*i*step, step, c ? c+i : NULL, a, n-i);
    }
#endif
    return base_span(m, d, s, step, c, a, n);
}
