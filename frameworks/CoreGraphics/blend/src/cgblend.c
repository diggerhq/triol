/* Tirol CoreGraphics blend: fixed-point span compositor (Q01-2).
 * Original code, written from the public ISO 32000-2 blend formulas.
 *
 * Arithmetic. Every value is promoted to the scale Q = 255 * 255:
 *   S = src * alpha       (exact: the global alpha never rounds the source)
 *   D = dst * 255
 * A blend result R is computed as an integer numerator in scale Q^2, the
 * coverage lerp adds a factor 255, and the byte is rounded once:
 *   out = round((D*Q*255 + (R - D*Q) * coverage) / Q^2).
 * Q^2 is odd, so there are no ties. Porter-Duff, separable products and
 * PlusLighter/PlusDarker are exact; ColorDodge/ColorBurn and the SoftLight
 * low branch use one rounded integer division in scale Q^2; the SoftLight
 * high branch and the HSL modes work on unpremultiplied colours in 2^-24
 * fixed point. All intermediates fit in signed 64 bits (bounds in comments,
 * with Q < 2^16, so Q^2 < 2^32 and Q^3 < 2^48).
 *
 * CGB_MUTANT (tests only, never in a normal build) plants the three bugs the
 * negative controls must catch:
 *   1  Overlay and HardLight operands swapped
 *   2  blend formulas applied to premultiplied values as if unpremultiplied
 *   3  PlusDarker computed as PlusLighter */
#include "cgblend.h"

#ifndef CGB_MUTANT
#define CGB_MUTANT 0
#endif

#define Q 65025LL          /* 255 * 255 */
#define Q2 (Q * Q)         /* 4228250625, odd */
#define FP_SHIFT 24
#define FP (1LL << FP_SHIFT)

typedef long long i64;

static inline i64 mn(i64 a, i64 b) { return a < b ? a : b; }
static inline i64 mx(i64 a, i64 b) { return a > b ? a : b; }
/* round(a / b) for b > 0, any sign of a */
static inline i64 divr(i64 a, i64 b) {
    return a >= 0 ? (a + b / 2) / b : -((-a + b / 2) / b);
}

/* floor(sqrt(v)) for 0 <= v < 2^62: Newton from a power-of-two start above
 * the root; the iteration decreases monotonically to the floor. */
static i64 isqrt(i64 v) {
    if (v <= 0) return 0;
    int bits = 64 - __builtin_clzll((unsigned long long)v);
    i64 x = 1LL << ((bits + 1) / 2); /* > sqrt(v) */
    for (;;) {
        i64 y = (x + v / x) >> 1;
        if (y >= x) return x;
        x = y;
    }
}

/* ---- separable modes: F = Sa * Da * B(S/Sa, D/Da) in scale Q^2 ---- */

static i64 hardlight_F(i64 S, i64 Sa, i64 D, i64 Da) {
    /* cs <= 1/2: 2 cs cd;  else screen(2 cs - 1, cd) */
    if (2 * S <= Sa) return 2 * S * D;
    i64 T = 2 * S - Sa; /* Sa * (2cs - 1) */
    return T * Da + D * Sa - T * D;
}

static i64 softlight_F(i64 S, i64 Sa, i64 D, i64 Da) {
    if (2 * S <= Sa) /* cd - (1 - 2cs) cd (1 - cd);  |(Sa-2S) D (Da-D)| < Q^3 */
        return Sa * D - divr((Sa - 2 * S) * D * (Da - D), Da);
    /* cd + (2cs - 1)(DD(cd) - cd) with cd in 2^-24 fixed point */
    i64 cd = divr(D * FP, Da); /* <= 2^24 */
    i64 g;                     /* DD(cd) - cd, in FP units, 0 <= g <= FP/4 */
    if (4 * D <= Da) {         /* DD - cd = cd (16cd^2 - 12cd + 3) */
        i64 q = divr((16 * cd - 12 * FP) * cd, FP) + 3 * FP; /* |.| < 2^53 */
        g = divr(cd * q, FP);                                 /* < 2^50 */
    } else {
        g = isqrt(cd * FP) - cd; /* cd * FP <= 2^48 */
    }
    /* (2S - Sa) Da < 2^32, g <= 2^22: product < 2^54 */
    return Sa * D + divr((2 * S - Sa) * Da * g, FP);
}

static i64 sep_F(cgb_mode m, i64 S, i64 Sa, i64 D, i64 Da) {
    if (Sa == 0 || Da == 0) return 0;
    switch (m) {
    case CGB_MULTIPLY: return S * D;
    case CGB_SCREEN: return S * Da + D * Sa - S * D;
#if CGB_MUTANT == 1
    case CGB_OVERLAY: return hardlight_F(S, Sa, D, Da);
    case CGB_HARD_LIGHT: return hardlight_F(D, Da, S, Sa);
#else
    case CGB_OVERLAY: return hardlight_F(D, Da, S, Sa); /* HardLight(cd, cs) */
    case CGB_HARD_LIGHT: return hardlight_F(S, Sa, D, Da);
#endif
    case CGB_DARKEN: return mn(S * Da, D * Sa);
    case CGB_LIGHTEN: return mx(S * Da, D * Sa);
    case CGB_COLOR_DODGE: /* cd = 0: 0;  cs >= 1: 1;  else min(1, cd / (1 - cs)) */
        if (D == 0) return 0;
        if (S >= Sa) return Sa * Da;
        return mn(Sa * Da, divr(D * Sa * Sa, Sa - S)); /* D Sa^2 < Q^3 */
    case CGB_COLOR_BURN: /* cd >= 1: 1;  cs <= 0: 0;  else 1 - min(1, (1 - cd) / cs) */
        if (D >= Da) return Sa * Da;
        if (S == 0) return 0;
        return Sa * Da - mn(Sa * Da, divr((Da - D) * Sa * Sa, S));
    case CGB_SOFT_LIGHT: return softlight_F(S, Sa, D, Da);
    case CGB_DIFFERENCE: { i64 t = S * Da - D * Sa; return t < 0 ? -t : t; }
    case CGB_EXCLUSION: return S * Da + D * Sa - 2 * S * D;
    default: return 0;
    }
}

/* ---- non-separable (HSL) modes, unpremultiplied colours in FP units ---- */

static i64 lum(const i64 *c) { return divr(30 * c[0] + 59 * c[1] + 11 * c[2], 100); }

static void clip_color(i64 *c) {
    i64 l = lum(c), n = mn(c[0], mn(c[1], c[2])), x = mx(c[0], mx(c[1], c[2]));
    for (int i = 0; i < 3; i++) {
        if (n < 0 && l - n > 0) c[i] = l + divr((c[i] - l) * l, l - n);
        if (x > FP && x - l > 0) c[i] = l + divr((c[i] - l) * (FP - l), x - l);
    }
}

static void set_lum(i64 *c, i64 l) {
    i64 d = l - lum(c);
    for (int i = 0; i < 3; i++) c[i] += d;
    clip_color(c);
}

static i64 sat(const i64 *c) { return mx(c[0], mx(c[1], c[2])) - mn(c[0], mn(c[1], c[2])); }

static void set_sat(i64 *c, i64 s) {
    int hi = 0, lo = 0;
    for (int i = 1; i < 3; i++) {
        if (c[i] > c[hi]) hi = i;
        if (c[i] < c[lo]) lo = i;
    }
    if (hi == lo) { c[0] = c[1] = c[2] = 0; return; }
    int mid = 3 - hi - lo;
    c[mid] = divr((c[mid] - c[lo]) * s, c[hi] - c[lo]);
    c[hi] = s;
    c[lo] = 0;
}

static void hsl_F(cgb_mode m, const i64 *S, i64 Sa, const i64 *D, i64 Da, i64 *F) {
    if (Sa == 0 || Da == 0) { F[0] = F[1] = F[2] = 0; return; }
    i64 cs[3], cd[3], t[3];
    for (int i = 0; i < 3; i++) {
#if CGB_MUTANT == 2
        cs[i] = divr(S[i] * FP, Q);
        cd[i] = divr(D[i] * FP, Q);
#else
        cs[i] = divr(S[i] * FP, Sa);
        cd[i] = divr(D[i] * FP, Da);
#endif
    }
    switch (m) {
    case CGB_HUE:
        for (int i = 0; i < 3; i++) t[i] = cs[i];
        set_sat(t, sat(cd)); set_lum(t, lum(cd));
        break;
    case CGB_SATURATION:
        for (int i = 0; i < 3; i++) t[i] = cd[i];
        set_sat(t, sat(cs)); set_lum(t, lum(cd));
        break;
    case CGB_COLOR:
        for (int i = 0; i < 3; i++) t[i] = cs[i];
        set_lum(t, lum(cd));
        break;
    default: /* CGB_LUMINOSITY */
        for (int i = 0; i < 3; i++) t[i] = cd[i];
        set_lum(t, lum(cs));
        break;
    }
    for (int i = 0; i < 3; i++) F[i] = divr(Sa * Da * mx(0, mn(FP, t[i])), FP); /* < 2^56 */
}

/* ---- one pixel ---- */

static inline uint8_t finish(i64 R, i64 D, i64 cov) {
    i64 Dn = D * Q;                          /* scale Q^2 */
    i64 O = Dn * 255 + (R - Dn) * cov;       /* |.| < 2^41 */
    if (O < 0) O = 0;
    if (O > 255 * Q2) O = 255 * Q2;
    return (uint8_t)((O + Q2 / 2) / Q2);
}

static inline __attribute__((always_inline)) void px(cgb_mode m, uint8_t *o, const uint8_t *s, const uint8_t *d, i64 ga, i64 cov) {
    i64 S[4], D[4], R[4];
    for (int i = 0; i < 4; i++) { S[i] = s[i] * ga; D[i] = d[i] * 255LL; }
    i64 Sa = S[3], Da = D[3];
    switch (m) {
    case CGB_NORMAL: for (int i = 0; i < 4; i++) R[i] = S[i] * Q + D[i] * (Q - Sa); break;
    case CGB_CLEAR: R[0] = R[1] = R[2] = R[3] = 0; break;
    case CGB_COPY: for (int i = 0; i < 4; i++) R[i] = S[i] * Q; break;
    case CGB_SOURCE_IN: for (int i = 0; i < 4; i++) R[i] = S[i] * Da; break;
    case CGB_SOURCE_OUT: for (int i = 0; i < 4; i++) R[i] = S[i] * (Q - Da); break;
    case CGB_SOURCE_ATOP: for (int i = 0; i < 4; i++) R[i] = S[i] * Da + D[i] * (Q - Sa); break;
    case CGB_DESTINATION_OVER: for (int i = 0; i < 4; i++) R[i] = S[i] * (Q - Da) + D[i] * Q; break;
    case CGB_DESTINATION_IN: for (int i = 0; i < 4; i++) R[i] = D[i] * Sa; break;
    case CGB_DESTINATION_OUT: for (int i = 0; i < 4; i++) R[i] = D[i] * (Q - Sa); break;
    case CGB_DESTINATION_ATOP: for (int i = 0; i < 4; i++) R[i] = S[i] * (Q - Da) + D[i] * Sa; break;
    case CGB_XOR: for (int i = 0; i < 4; i++) R[i] = S[i] * (Q - Da) + D[i] * (Q - Sa); break;
#if CGB_MUTANT == 3
    case CGB_PLUS_DARKER:
#endif
    case CGB_PLUS_LIGHTER: for (int i = 0; i < 4; i++) R[i] = mn(Q, S[i] + D[i]) * Q; break;
#if CGB_MUTANT != 3
    case CGB_PLUS_DARKER: {
        i64 ra = mn(Q, Sa + Da);
        for (int i = 0; i < 3; i++) R[i] = mx(0, ra - ((Sa - S[i]) + (Da - D[i]))) * Q;
        R[3] = ra * Q;
        break;
    }
#endif
    default: {
        /* R = (1 - Da) S + (1 - Sa) D + Sa Da B */
        i64 F[3];
        if (m >= CGB_HUE) hsl_F(m, S, Sa, D, Da, F);
        else
            for (int i = 0; i < 3; i++) {
#if CGB_MUTANT == 2
                /* Q^2 B(S, D) taken as straight colour, then scaled by Sa Da */
                F[i] = divr(sep_F(m, S[i], Q, D[i], Q) * divr(Sa * Da, Q), Q);
                if (Sa == 0 || Da == 0) F[i] = 0;
#else
                F[i] = sep_F(m, S[i], Sa, D[i], Da);
#endif
            }
        for (int i = 0; i < 3; i++) R[i] = S[i] * (Q - Da) + D[i] * (Q - Sa) + F[i];
        R[3] = Sa * Q + Da * Q - Sa * Da;
        break;
    }
    }
    for (int i = 0; i < 4; i++) o[i] = finish(R[i], D[i], cov);
}

void cgb_pixel(cgb_mode mode, uint8_t out[4], const uint8_t src[4],
               const uint8_t dst[4], uint8_t alpha, uint8_t coverage) {
    if ((unsigned)mode >= CGB_MODE_COUNT) return;
    uint8_t o[4];
    px(mode, o, src, dst, alpha, coverage);
    for (int i = 0; i < 4; i++) out[i] = o[i];
}

/* ---- SIMD: Normal, alpha 255, full coverage: out = s + round(d (255 - sa) / 255) ---- */

static int simd_on = 1;

#if defined(__SSE2__) && !defined(CGB_NO_SIMD)
#include <emmintrin.h>
#define CGB_HAVE_SIMD 1
/* 4 pixels: 16 bytes of src and dst */
static inline __m128i over4(__m128i s, __m128i d) {
    const __m128i z = _mm_setzero_si128(), c255 = _mm_set1_epi16(255), c128 = _mm_set1_epi16(128);
    /* broadcast alpha (byte 3 of each pixel) into every 16-bit lane of that pixel */
    __m128i a = _mm_srli_epi32(s, 24);
    a = _mm_or_si128(a, _mm_slli_epi32(a, 16));     /* a . a . per pixel, 16-bit lanes 0 and 1 */
    __m128i alo = _mm_unpacklo_epi32(a, a), ahi = _mm_unpackhi_epi32(a, a);
    __m128i ia_lo = _mm_sub_epi16(c255, alo), ia_hi = _mm_sub_epi16(c255, ahi);
    __m128i dlo = _mm_unpacklo_epi8(d, z), dhi = _mm_unpackhi_epi8(d, z);
    __m128i tlo = _mm_add_epi16(_mm_mullo_epi16(dlo, ia_lo), c128);
    __m128i thi = _mm_add_epi16(_mm_mullo_epi16(dhi, ia_hi), c128);
    tlo = _mm_srli_epi16(_mm_add_epi16(tlo, _mm_srli_epi16(tlo, 8)), 8); /* exact round(x/255) */
    thi = _mm_srli_epi16(_mm_add_epi16(thi, _mm_srli_epi16(thi, 8)), 8);
    return _mm_adds_epu8(s, _mm_packus_epi16(tlo, thi)); /* saturates like the scalar clamp */
}
static size_t simd_over(uint8_t *d, const uint8_t *s, int step, size_t n) {
    size_t i = 0;
    __m128i sv = _mm_set1_epi32((int)((uint32_t)s[0] | (uint32_t)s[1] << 8 | (uint32_t)s[2] << 16 | (uint32_t)s[3] << 24));
    for (; i + 4 <= n; i += 4) {
        if (step) sv = _mm_loadu_si128((const __m128i *)(const void *)(s + 4 * i));
        __m128i dv = _mm_loadu_si128((const __m128i *)(void *)(d + 4 * i));
        _mm_storeu_si128((__m128i *)(void *)(d + 4 * i), over4(sv, dv));
    }
    return i;
}
#elif defined(__ARM_NEON) && !defined(CGB_NO_SIMD)
#include <arm_neon.h>
#define CGB_HAVE_SIMD 1
static size_t simd_over(uint8_t *d, const uint8_t *s, int step, size_t n) {
    size_t i = 0;
    uint8x8x4_t sv = { { vdup_n_u8(s[0]), vdup_n_u8(s[1]), vdup_n_u8(s[2]), vdup_n_u8(s[3]) } };
    for (; i + 8 <= n; i += 8) {
        if (step) sv = vld4_u8(s + 4 * i);
        uint8x8x4_t dv = vld4_u8(d + 4 * i), ov;
        uint8x8_t ia = vmvn_u8(sv.val[3]); /* 255 - sa */
        for (int c = 0; c < 4; c++) {
            uint16x8_t t = vmlal_u8(vdupq_n_u16(128), dv.val[c], ia);
            t = vaddq_u16(t, vshrq_n_u16(t, 8));
            ov.val[c] = vqadd_u8(sv.val[c], vshrn_n_u16(t, 8)); /* exact round(x/255), saturating */
        }
        vst4_u8(d + 4 * i, ov);
    }
    return i;
}
#endif

int cgb_simd(int enable) {
    simd_on = enable;
#ifdef CGB_HAVE_SIMD
    return 1;
#else
    return 0;
#endif
}

/* ---- spans ---- */

int cgb_span(cgb_mode mode, uint8_t *dst, const uint8_t *src, int src_step,
             const uint8_t *coverage, uint8_t alpha, size_t n) {
    if ((unsigned)mode >= CGB_MODE_COUNT || (src_step != 0 && src_step != 1)) return -1;
    size_t i = 0;
#ifdef CGB_HAVE_SIMD
    if (simd_on && mode == CGB_NORMAL && alpha == 255 && !coverage) i = simd_over(dst, src, src_step, n);
#endif
    const size_t sstep = src_step ? 4 : 0;
    /* one loop per mode, so px() is specialised and its mode switch folds */
#define CGB_LOOP(M)                                                          \
    case M:                                                                  \
        for (; i < n; i++) {                                                 \
            uint8_t cov = coverage ? coverage[i] : 255;                      \
            if (cov) px(M, dst + 4 * i, src + sstep * i, dst + 4 * i, alpha, cov); \
        }                                                                    \
        break;
    switch (mode) {
    CGB_LOOP(CGB_NORMAL) CGB_LOOP(CGB_MULTIPLY) CGB_LOOP(CGB_SCREEN) CGB_LOOP(CGB_OVERLAY)
    CGB_LOOP(CGB_DARKEN) CGB_LOOP(CGB_LIGHTEN) CGB_LOOP(CGB_COLOR_DODGE) CGB_LOOP(CGB_COLOR_BURN)
    CGB_LOOP(CGB_SOFT_LIGHT) CGB_LOOP(CGB_HARD_LIGHT) CGB_LOOP(CGB_DIFFERENCE) CGB_LOOP(CGB_EXCLUSION)
    CGB_LOOP(CGB_HUE) CGB_LOOP(CGB_SATURATION) CGB_LOOP(CGB_COLOR) CGB_LOOP(CGB_LUMINOSITY)
    CGB_LOOP(CGB_CLEAR) CGB_LOOP(CGB_COPY) CGB_LOOP(CGB_SOURCE_IN) CGB_LOOP(CGB_SOURCE_OUT)
    CGB_LOOP(CGB_SOURCE_ATOP) CGB_LOOP(CGB_DESTINATION_OVER) CGB_LOOP(CGB_DESTINATION_IN)
    CGB_LOOP(CGB_DESTINATION_OUT) CGB_LOOP(CGB_DESTINATION_ATOP) CGB_LOOP(CGB_XOR)
    CGB_LOOP(CGB_PLUS_DARKER) CGB_LOOP(CGB_PLUS_LIGHTER)
    default: break;
    }
#undef CGB_LOOP
    return 0;
}

/* ---- transparency layers ---- */

void cgb_layer_begin(cgb_surface *l) {
    for (uint32_t y = 0; y < l->height; y++) {
        uint8_t *row = l->px + (size_t)y * l->stride;
        for (size_t i = 0; i < (size_t)l->width * 4; i++) row[i] = 0;
    }
}

int cgb_layer_end(cgb_surface *dst, int32_t x, int32_t y, const cgb_surface *l,
                  cgb_mode mode, uint8_t alpha, const uint8_t *clip, size_t clip_stride) {
    if ((unsigned)mode >= CGB_MODE_COUNT) return -1;
    /* intersect [x, x+w) x [y, y+h) with the destination, in 64-bit */
    long long x0 = x < 0 ? 0 : x, y0 = y < 0 ? 0 : y;
    long long x1 = mn((long long)x + l->width, dst->width), y1 = mn((long long)y + l->height, dst->height);
    for (long long r = y0; r < y1; r++) {
        size_t lr = (size_t)(r - y), lc = (size_t)(x0 - x);
        const uint8_t *cv = clip ? clip + lr * clip_stride + lc : (const uint8_t *)0;
        if (x1 > x0)
            cgb_span(mode, dst->px + (size_t)r * dst->stride + (size_t)x0 * 4,
                     l->px + lr * l->stride + lc * 4, 1, cv, alpha, (size_t)(x1 - x0));
    }
    return 0;
}

static const char *const names[CGB_MODE_COUNT] = {
    "Normal", "Multiply", "Screen", "Overlay", "Darken", "Lighten", "ColorDodge",
    "ColorBurn", "SoftLight", "HardLight", "Difference", "Exclusion", "Hue",
    "Saturation", "Color", "Luminosity", "Clear", "Copy", "SourceIn", "SourceOut",
    "SourceAtop", "DestinationOver", "DestinationIn", "DestinationOut",
    "DestinationAtop", "XOR", "PlusDarker", "PlusLighter",
};

const char *cgb_mode_name(cgb_mode m) { return (unsigned)m < CGB_MODE_COUNT ? names[m] : "?"; }
