/* Test-only prototypes; see stdio.h. */
#ifndef TIROL_MATRIX_MATH_H
#define TIROL_MATRIX_MATH_H
#define isfinite(x) __builtin_isfinite(x)
#define isnan(x) __builtin_isnan(x)
#define INFINITY __builtin_inff()
#define NAN __builtin_nanf("")
double fabs(double);
double pow(double, double);
double sqrt(double);
double floor(double);
double ceil(double);
double round(double);
double fmin(double, double);
double fmax(double, double);
long lround(double);
#endif
