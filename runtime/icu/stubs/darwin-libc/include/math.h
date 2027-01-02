/* Test-only stand-in (R04): C99 math declarations; long double is double on Darwin arm64. Original. */
#ifndef TIROL_SHIM_MATH_H
#define TIROL_SHIM_MATH_H
#define FP_NAN 1
#define FP_INFINITE 2
#define FP_ZERO 3
#define FP_NORMAL 4
#define FP_SUBNORMAL 5
#define HUGE_VAL __builtin_huge_val()
#define HUGE_VALF __builtin_huge_valf()
#define HUGE_VALL __builtin_huge_vall()
#define INFINITY __builtin_inff()
#define NAN __builtin_nanf("")
#define FP_ILOGB0 (-2147483647 - 1)
#define FP_ILOGBNAN (-2147483647 - 1)
#define MATH_ERRNO 1
#define MATH_ERREXCEPT 2
#define math_errhandling MATH_ERREXCEPT
typedef float float_t;
typedef double double_t;
#define fpclassify(x) __builtin_fpclassify(FP_NAN, FP_INFINITE, FP_NORMAL, FP_SUBNORMAL, FP_ZERO, (x))
#define isnan(x) __builtin_isnan(x)
#define isinf(x) __builtin_isinf(x)
#define isfinite(x) __builtin_isfinite(x)
#define isnormal(x) __builtin_isnormal(x)
#define signbit(x) __builtin_signbit(x)
#define isgreater(x, y) __builtin_isgreater((x), (y))
#define isgreaterequal(x, y) __builtin_isgreaterequal((x), (y))
#define isless(x, y) __builtin_isless((x), (y))
#define islessequal(x, y) __builtin_islessequal((x), (y))
#define islessgreater(x, y) __builtin_islessgreater((x), (y))
#define isunordered(x, y) __builtin_isunordered((x), (y))
#ifdef __cplusplus
extern "C" {
#endif
#define __TIROL_M1(n) double n(double); float n##f(float); long double n##l(long double);
#define __TIROL_M2(n) double n(double, double); float n##f(float, float); long double n##l(long double, long double);
__TIROL_M1(acos) __TIROL_M1(asin) __TIROL_M1(atan) __TIROL_M2(atan2) __TIROL_M1(cos) __TIROL_M1(sin)
__TIROL_M1(tan) __TIROL_M1(acosh) __TIROL_M1(asinh) __TIROL_M1(atanh) __TIROL_M1(cosh) __TIROL_M1(sinh)
__TIROL_M1(tanh) __TIROL_M1(exp) __TIROL_M1(exp2) __TIROL_M1(expm1) __TIROL_M1(log) __TIROL_M1(log10)
__TIROL_M1(log2) __TIROL_M1(log1p) __TIROL_M1(logb) __TIROL_M1(cbrt) __TIROL_M1(fabs) __TIROL_M2(hypot)
__TIROL_M2(pow) __TIROL_M1(sqrt) __TIROL_M1(erf) __TIROL_M1(erfc) __TIROL_M1(lgamma) __TIROL_M1(tgamma)
__TIROL_M1(ceil) __TIROL_M1(floor) __TIROL_M1(nearbyint) __TIROL_M1(rint) __TIROL_M1(round)
__TIROL_M1(trunc) __TIROL_M2(fmod) __TIROL_M2(remainder) __TIROL_M2(copysign) __TIROL_M2(nextafter)
__TIROL_M2(fdim) __TIROL_M2(fmax) __TIROL_M2(fmin)
#undef __TIROL_M1
#undef __TIROL_M2
double frexp(double, int *); float frexpf(float, int *); long double frexpl(long double, int *);
double ldexp(double, int); float ldexpf(float, int); long double ldexpl(long double, int);
double modf(double, double *); float modff(float, float *); long double modfl(long double, long double *);
double scalbn(double, int); float scalbnf(float, int); long double scalbnl(long double, int);
double scalbln(double, long); float scalblnf(float, long); long double scalblnl(long double, long);
int ilogb(double); int ilogbf(float); int ilogbl(long double);
long lrint(double); long lrintf(float); long lrintl(long double);
long long llrint(double); long long llrintf(float); long long llrintl(long double);
long lround(double); long lroundf(float); long lroundl(long double);
long long llround(double); long long llroundf(float); long long llroundl(long double);
double remquo(double, double, int *); float remquof(float, float, int *); long double remquol(long double, long double, int *);
double nan(const char *); float nanf(const char *); long double nanl(const char *);
double nexttoward(double, long double); float nexttowardf(float, long double); long double nexttowardl(long double, long double);
double fma(double, double, double); float fmaf(float, float, float); long double fmal(long double, long double, long double);
#ifdef __cplusplus
}
#endif
#endif
