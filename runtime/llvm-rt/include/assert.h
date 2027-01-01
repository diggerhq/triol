/* Tirol-original Darwin arm64 build header for L08 (public interface facts only). Apache-2.0. */
#include <_tirol/types.h>
#undef assert
#ifdef NDEBUG
#define assert(e) ((void)0)
#else
__TIROL_BEGIN
void __assert_rtn(const char *, const char *, int, const char *) __TIROL_NORETURN;
__TIROL_END
#define assert(e) (__builtin_expect(!(e), 0) ? __assert_rtn(__func__, __FILE__, __LINE__, #e) : (void)0)
#endif
#if !defined(__cplusplus) && __STDC_VERSION__ >= 201112L && __STDC_VERSION__ < 202311L
#define static_assert _Static_assert
#endif
