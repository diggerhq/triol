/* Double-precision oracle for Q01-2. Original code written directly from the
 * public ISO 32000-2:2020 section 11.3.5 blend formulas (separable B(cb, cs),
 * non-separable Lum/ClipColor/SetLum/Sat/SetSat) and the Porter-Duff
 * operators, with the same compositing model as Q01's double compositor:
 *   D' = D + (B(S * alpha, D) - D) * coverage   (premultiplied, normalised)
 * It shares no code with src/cgblend.c. Output: channel values in byte units
 * (0..255, unrounded). */
#include "ref.h"

#include <math.h>

static double dmin(double a, double b) { return a < b ? a : b; }
static double dmax(double a, double b) { return a > b ? a : b; }

/* ISO 32000-2 Table 136: B(cb, cs), cb backdrop, cs source */
static double B_sep(int m, double cb, double cs) {
    switch (m) {
    case 1: return cb * cs;                              /* Multiply */
    case 2: return cb + cs - cb * cs;                    /* Screen */
    case 3: return B_sep(9, cs, cb);                     /* Overlay = HardLight(cs, cb) */
    case 4: return dmin(cb, cs);                         /* Darken */
    case 5: return dmax(cb, cs);                         /* Lighten */
    case 6:                                              /* ColorDodge */
        if (cb == 0) return 0;
        if (cs >= 1) return 1;
        return dmin(1, cb / (1 - cs));
    case 7:                                              /* ColorBurn */
        if (cb == 1) return 1;
        if (cs == 0) return 0;
        return 1 - dmin(1, (1 - cb) / cs);
    case 8: {                                            /* SoftLight */
        if (cs <= 0.5) return cb - (1 - 2 * cs) * cb * (1 - cb);
        double D = cb <= 0.25 ? ((16 * cb - 12) * cb + 4) * cb : sqrt(cb);
        return cb + (2 * cs - 1) * (D - cb);
    }
    case 9:                                              /* HardLight */
        if (cs <= 0.5) return cb * 2 * cs;
        return B_sep(2, cb, 2 * cs - 1);
    case 10: return fabs(cb - cs);                       /* Difference */
    case 11: return cb + cs - 2 * cb * cs;               /* Exclusion */
    }
    return cs;
}

static double Lum(const double c[3]) { return 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]; }

static void ClipColor(double c[3]) {
    double l = Lum(c);
    double n = dmin(c[0], dmin(c[1], c[2]));
    double x = dmax(c[0], dmax(c[1], c[2]));
    if (n < 0)
        for (int i = 0; i < 3; i++) c[i] = l + (c[i] - l) * l / (l - n);
    if (x > 1)
        for (int i = 0; i < 3; i++) c[i] = l + (c[i] - l) * (1 - l) / (x - l);
}

static void SetLum(double c[3], double l) {
    double d = l - Lum(c);
    for (int i = 0; i < 3; i++) c[i] += d;
    ClipColor(c);
}

static double Sat(const double c[3]) {
    return dmax(c[0], dmax(c[1], c[2])) - dmin(c[0], dmin(c[1], c[2]));
}

static void SetSat(double c[3], double s) {
    /* sort indices by value: lo <= mid <= hi */
    int o[3] = {0, 1, 2};
    for (int a = 0; a < 2; a++)
        for (int b = 0; b < 2 - a; b++)
            if (c[o[b]] > c[o[b + 1]]) { int t = o[b]; o[b] = o[b + 1]; o[b + 1] = t; }
    double lo = c[o[0]], mid = c[o[1]], hi = c[o[2]];
    double r[3];
    if (hi > lo) {
        r[o[1]] = (mid - lo) * s / (hi - lo);
        r[o[2]] = s;
    } else {
        r[o[1]] = 0;
        r[o[2]] = 0;
    }
    r[o[0]] = 0;
    for (int i = 0; i < 3; i++) c[i] = r[i];
}

static void B_nonsep(int m, const double cb[3], const double cs[3], double out[3]) {
    double t[3];
    for (int i = 0; i < 3; i++) t[i] = (m == 13 || m == 15) ? cb[i] : cs[i];
    switch (m) {
    case 12: SetSat(t, Sat(cb)); SetLum(t, Lum(cb)); break;   /* Hue: cs with Sat(cb), Lum(cb) */
    case 13: SetSat(t, Sat(cs)); SetLum(t, Lum(cb)); break;   /* Saturation */
    case 14: SetLum(t, Lum(cb)); break;                       /* Color */
    case 15: SetLum(t, Lum(cs)); break;                       /* Luminosity */
    }
    for (int i = 0; i < 3; i++) out[i] = t[i];
}

void ref_pixel(int m, const uint8_t s8[4], const uint8_t d8[4], int alpha, int coverage, double out[4]) {
    double s[4], d[4];
    double ga = alpha / 255.0;
    for (int i = 0; i < 4; i++) { s[i] = s8[i] / 255.0 * ga; d[i] = d8[i] / 255.0; }
    ref_blend(m, s, d, coverage / 255.0, out);
    for (int i = 0; i < 4; i++) out[i] *= 255.0;
}

void ref_blend(int m, const double s[4], const double d[4], double cov, double out[4]) {
    double r[4];
    double as = s[3], ab = d[3];
    switch (m) {
    case 0: for (int i = 0; i < 4; i++) r[i] = s[i] + d[i] * (1 - as); break;          /* Normal: src over */
    case 16: for (int i = 0; i < 4; i++) r[i] = 0; break;                              /* Clear */
    case 17: for (int i = 0; i < 4; i++) r[i] = s[i]; break;                           /* Copy */
    case 18: for (int i = 0; i < 4; i++) r[i] = s[i] * ab; break;                      /* SourceIn */
    case 19: for (int i = 0; i < 4; i++) r[i] = s[i] * (1 - ab); break;                /* SourceOut */
    case 20: for (int i = 0; i < 4; i++) r[i] = s[i] * ab + d[i] * (1 - as); break;    /* SourceAtop */
    case 21: for (int i = 0; i < 4; i++) r[i] = d[i] + s[i] * (1 - ab); break;         /* DestinationOver */
    case 22: for (int i = 0; i < 4; i++) r[i] = d[i] * as; break;                      /* DestinationIn */
    case 23: for (int i = 0; i < 4; i++) r[i] = d[i] * (1 - as); break;                /* DestinationOut */
    case 24: for (int i = 0; i < 4; i++) r[i] = d[i] * as + s[i] * (1 - ab); break;    /* DestinationAtop */
    case 25: for (int i = 0; i < 4; i++) r[i] = s[i] * (1 - ab) + d[i] * (1 - as); break; /* XOR */
    case 27: for (int i = 0; i < 4; i++) r[i] = dmin(1, s[i] + d[i]); break;           /* PlusLighter */
    case 26: {                                                                         /* PlusDarker */
        r[3] = dmin(1, as + ab);
        for (int i = 0; i < 3; i++) r[i] = dmax(0, r[3] - ((as - s[i]) + (ab - d[i])));
        break;
    }
    default: {
        /* ISO 32000-2 11.3.3 with unpremultiplied colours:
         * ar = as + ab - as ab;
         * ar cr = (1 - ab) as cs + (1 - as) ab cb + as ab B(cb, cs) */
        double cs[3], cb[3], B[3];
        for (int i = 0; i < 3; i++) {
            cs[i] = as > 0 ? s[i] / as : 0;
            cb[i] = ab > 0 ? d[i] / ab : 0;
        }
        if (m <= 11)
            for (int i = 0; i < 3; i++) B[i] = B_sep(m, cb[i], cs[i]);
        else
            B_nonsep(m, cb, cs, B);
        r[3] = as + ab - as * ab;
        for (int i = 0; i < 3; i++) r[i] = (1 - ab) * s[i] + (1 - as) * d[i] + as * ab * B[i];
        break;
    }
    }
    for (int i = 0; i < 4; i++) {
        out[i] = d[i] + (r[i] - d[i]) * cov;
    }
}
