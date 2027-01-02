/* Tirol R01 sysroot shim (original). Shared helpers for the minimal headers
   that let objc4 build for arm64-apple-macos without an Apple SDK. */
#ifndef _TIROL_CDEFS_H
#define _TIROL_CDEFS_H
#ifdef __cplusplus
#define __BEGIN_DECLS extern "C" {
#define __END_DECLS }
#else
#define __BEGIN_DECLS
#define __END_DECLS
#endif
#define __restrict_arr
#define __dead2 __attribute__((__noreturn__))
#define __pure2 __attribute__((__const__))
#define __unused __attribute__((__unused__))
#define __used __attribute__((__used__))
#define __printflike(a,b) __attribute__((__format__(__printf__,a,b)))
#define __header_always_inline static __inline__ __attribute__((__always_inline__))
#define __DARWIN_ALIAS(x)
#define __DARWIN_NULLABILITY_PRAGMA_BEGIN
#define __DARWIN_NULLABILITY_PRAGMA_END
#define __CAST_AWAY_QUALIFIER(v,q,t) ((t)(uintptr_t)(v))
#define __exported_push
#define __exported_pop
#ifndef __has_include
#define __has_include(x) 0
#endif
#endif
