/* L12: Darwin-only libm entry points on top of musl's kernels. Original code, Apache-2.0.
 * Built with musl's internal headers (third_party/musl/src/internal/libm.h) so it can
 * call the hidden argument-reduced kernels __sin, __cos and __tan. */
#include "libm.h"

/* Darwin <math.h> classification values (differ from musl's FP_* macros). */
#define D_FP_NAN 1
#define D_FP_INFINITE 2
#define D_FP_ZERO 3
#define D_FP_NORMAL 4
#define D_FP_SUBNORMAL 5

struct l12_dd { double s, c; };
struct l12_ff { float s, c; };

void sincos(double, double *, double *);
void sincosf(float, float *, float *);

struct l12_dd __sincos_stret(double x) {
  struct l12_dd r;
  sincos(x, &r.s, &r.c);
  return r;
}

struct l12_ff __sincosf_stret(float x) {
  struct l12_ff r;
  sincosf(x, &r.s, &r.c);
  return r;
}

/* pi split for double-double products: PI_HI = RN(pi), PI_LO = RN(pi - PI_HI). */
static const double PI_HI = 3.141592653589793116e+00;  /* 0x400921FB54442D18 */
static const double PI_LO = 1.224646799147353207e-16;  /* 0x3CA1A62633145C07 */

/* Reduce x (finite, |x| < 2^53) to x = k/2 + r with |r| <= 1/4 exactly; returns k mod 4
 * in [0,3] and pi*r as hi + lo. */
static int reduce_pi(double x, double *hi, double *lo, double *r_out) {
  double k = __builtin_rint(2.0 * x);     /* exact: 2x is representable */
  double r = x - 0.5 * k;                 /* exact (Sterbenz-style: same binade or zero) */
  long q = (long)k;
  double h = r * PI_HI;
  double l = __builtin_fma(r, PI_HI, -h) + r * PI_LO;
  *hi = h;
  *lo = l;
  *r_out = r;
  return (int)(q & 3);
}

static double sinpi_core(double x, int want_cos) {
  union { double f; uint64_t i; } u = {x};
  uint64_t ax = u.i & 0x7fffffffffffffffull;
  if (ax >= 0x7ff0000000000000ull) return x - x;                /* inf or nan: nan, invalid */
  if (ax >= 0x4340000000000000ull) return want_cos ? 1.0 : 0.0 * x; /* |x| >= 2^53: even integer */
  double hi, lo, r;
  int q = reduce_pi(x, &hi, &lo, &r);
  if (want_cos) q = (q + 1) & 3;                                /* cos(pi x) = sin(pi (x + 1/2)) */
  if (r == 0.0) {
    if (q & 1) return (q == 1) ? 1.0 : -1.0;
    /* sin(pi n) = +-0 with the sign of x (IEEE 754-2019 sinPi); cos(pi (n + 1/2)) = +0 */
    return want_cos ? 0.0 : 0.0 * x;
  }
  double v;
  switch (q) {
  case 0: v = __sin(hi, lo, 1); break;
  case 1: v = __cos(hi, lo); break;
  case 2: v = -__sin(hi, lo, 1); break;
  default: v = -__cos(hi, lo); break;
  }
  return v;
}

double __sinpi(double x) { return sinpi_core(x, 0); }
double __cospi(double x) { return sinpi_core(x, 1); }

double __tanpi(double x) {
  union { double f; uint64_t i; } u = {x};
  uint64_t ax = u.i & 0x7fffffffffffffffull;
  if (ax >= 0x7ff0000000000000ull) return x - x;
  if (ax >= 0x4340000000000000ull) return 0.0 * x;             /* even integer: +-0, sign of x */
  double hi, lo, r;
  int q = reduce_pi(x, &hi, &lo, &r);
  if (r == 0.0) {
    if (q & 1) return (q == 1) ? 1.0 / 0.0 : -1.0 / 0.0;       /* n + 1/2: +inf for even n */
    /* tanPi(n): +0 for positive even and negative odd n, -0 otherwise */
    double z = (q == 0) ? 0.0 : -0.0;
    return (u.i >> 63) ? -z : z;
  }
  return __tan(hi, lo, q & 1);                                  /* q odd: -1/tan(pi r) */
}

/* binary32 variants: binary64 evaluation (error < 1 ulp of double) then one rounding. */
float __sinpif(float x) { return (float)__sinpi(x); }
float __cospif(float x) { return (float)__cospi(x); }
float __tanpif(float x) { return (float)__tanpi(x); }

struct l12_dd __sincospi_stret(double x) {
  struct l12_dd r = {__sinpi(x), __cospi(x)};
  return r;
}

struct l12_ff __sincospif_stret(float x) {
  struct l12_ff r = {__sinpif(x), __cospif(x)};
  return r;
}

/* Classification (Darwin values). */
int __fpclassifyd(double x) {
  union { double f; uint64_t i; } u = {x};
  uint64_t e = (u.i >> 52) & 0x7ff, m = u.i & 0xfffffffffffffull;
  if (e == 0x7ff) return m ? D_FP_NAN : D_FP_INFINITE;
  if (e == 0) return m ? D_FP_SUBNORMAL : D_FP_ZERO;
  return D_FP_NORMAL;
}

int __fpclassifyf(float x) {
  union { float f; uint32_t i; } u = {x};
  uint32_t e = (u.i >> 23) & 0xff, m = u.i & 0x7fffff;
  if (e == 0xff) return m ? D_FP_NAN : D_FP_INFINITE;
  if (e == 0) return m ? D_FP_SUBNORMAL : D_FP_ZERO;
  return D_FP_NORMAL;
}

int __isfinited(double x) { int c = __fpclassifyd(x); return c != D_FP_NAN && c != D_FP_INFINITE; }
int __isfinitef(float x) { int c = __fpclassifyf(x); return c != D_FP_NAN && c != D_FP_INFINITE; }
int __isinfd(double x) { return __fpclassifyd(x) == D_FP_INFINITE; }
int __isinff(float x) { return __fpclassifyf(x) == D_FP_INFINITE; }
int __isnand(double x) { return __fpclassifyd(x) == D_FP_NAN; }
int __isnanf(float x) { return __fpclassifyf(x) == D_FP_NAN; }
int __isnormald(double x) { return __fpclassifyd(x) == D_FP_NORMAL; }
int __isnormalf(float x) { return __fpclassifyf(x) == D_FP_NORMAL; }
int __signbitd(double x) { union { double f; uint64_t i; } u = {x}; return (int)(u.i >> 63); }
int __signbitf(float x) { union { float f; uint32_t i; } u = {x}; return (int)(u.i >> 31); }

/* math_errhandling on Darwin is MATH_ERREXCEPT (2): libm reports through the floating-point
 * exception flags and never writes errno, so this library needs no libsystem_kernel. */
int __math_errhandling(void) { return 2; }

/* acosh: musl v1.2.5's acosh.c (built as __l12_musl_acosh, tools/build.py WRAP) gives a
 * finite result for most x < -1. The domain is x >= 1: below it, NaN and FE_INVALID. */
double __l12_musl_acosh(double);
double acosh(double x)
{
	if (x < 1)
		return (x - x) / (x - x);
	return __l12_musl_acosh(x);
}
