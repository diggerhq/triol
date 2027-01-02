/* Tirol-original Darwin arm64 build header for L08 (public interface facts only). Apache-2.0. */
#ifndef _TIROL_FENV_H
#define _TIROL_FENV_H
#include <_tirol/types.h>
typedef struct { unsigned long long __fpsr; unsigned long long __fpcr; } fenv_t;
typedef unsigned short fexcept_t;
#define FE_INEXACT 0x0010
#define FE_UNDERFLOW 0x0008
#define FE_OVERFLOW 0x0004
#define FE_DIVBYZERO 0x0002
#define FE_INVALID 0x0001
#define FE_DENORMAL 0x0080
#define FE_ALL_EXCEPT 0x009f
#define FE_TONEAREST 0x00000000
#define FE_UPWARD 0x00400000
#define FE_DOWNWARD 0x00800000
#define FE_TOWARDZERO 0x00C00000
__TIROL_BEGIN
extern const fenv_t _FE_DFL_ENV;
#define FE_DFL_ENV (&_FE_DFL_ENV)
int feclearexcept(int); int fegetexceptflag(fexcept_t *, int); int feraiseexcept(int);
int fesetexceptflag(const fexcept_t *, int); int fetestexcept(int); int fegetround(void);
int fesetround(int); int fegetenv(fenv_t *); int feholdexcept(fenv_t *); int fesetenv(const fenv_t *);
int feupdateenv(const fenv_t *);
__TIROL_END
#endif
