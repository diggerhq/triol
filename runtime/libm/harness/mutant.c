/* L12 negative controls (test configuration only). Original, Apache-2.0.
 * tools/build.py renames one musl function to __l12_inner_<fn> and compiles this file with
 * -DL12_MUTANT_<NAME>; the wrapper below moves that function's result by one ULP, for all
 * inputs or for about 1 input in 1024. The vector must flag each one. */
#include <stdint.h>

static uint64_t mix(uint64_t v) { return (v * 0x9E3779B97F4A7C15ull) >> 54; } /* 10 bits */

static double up(double r) {
  union { double d; uint64_t u; } x = {r};
  if (r != r || r == 1.0 / 0.0 || r == -1.0 / 0.0) return r;
  if (r == 0) { x.u = 1; return x.d; }
  x.u += (x.u >> 63) ? (uint64_t)-1 : 1; /* next value away from -inf */
  return x.d;
}
static float downf(float r) {
  union { float f; uint32_t u; } x = {r};
  if (r != r || r == 0 || r == 1.0f / 0.0f || r == -1.0f / 0.0f) return r;
  x.u += (x.u >> 31) ? 1 : (uint32_t)-1; /* next value toward -inf */
  return x.f;
}
static uint64_t bits(double v) { union { double d; uint64_t u; } x = {v}; return x.u; }
static uint32_t bitsf(float v) { union { float f; uint32_t u; } x = {v}; return x.u; }

#if defined(L12_MUTANT_CBRT_UP_ALL)
double __l12_inner_cbrt(double);
double cbrt(double x) { return up(__l12_inner_cbrt(x)); }
#elif defined(L12_MUTANT_SIN_UP_SPARSE)
double __l12_inner_sin(double);
double sin(double x) {
  double r = __l12_inner_sin(x);
  return mix(bits(x)) == 0 ? up(r) : r;
}
#elif defined(L12_MUTANT_EXPF_DOWN_SPARSE)
float __l12_inner_expf(float);
float expf(float x) {
  float r = __l12_inner_expf(x);
  return mix(bitsf(x)) == 0 ? downf(r) : r;
}
#else
#error "no mutant selected"
#endif
