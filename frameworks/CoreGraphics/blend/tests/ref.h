/* Double-precision oracle (tests only). */
#ifndef TIROL_CGBLEND_REF_H
#define TIROL_CGBLEND_REF_H
#include <stdint.h>
/* m: CGBlendMode value 0..27; alpha, coverage 0..255; out in byte units, unrounded */
void ref_pixel(int m, const uint8_t s[4], const uint8_t d[4], int alpha, int coverage, double out[4]);
/* normalised premultiplied s (alpha already applied) and d, coverage in [0,1]; out normalised */
void ref_blend(int m, const double s[4], const double d[4], double cov, double out[4]);
#endif
