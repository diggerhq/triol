#pragma once
#if !defined(__APPLE__) || !defined(__arm64__) || defined(__arm64e__) || !defined(__LP64__)
#error "Tirol userland requires arm64 Darwin LP64"
#endif
#define __DARWIN_ONLY_UNIX_CONFORMANCE 1
#define __DARWIN_ONLY_64_BIT_INO_T 1
#define __DARWIN_ONLY_VERS_1050 1
#define __DARWIN_UNIX03 1
#define __DARWIN_64_BIT_INO_T 1
#define __DARWIN_VERS_1050 1
#define __DARWIN_C_FULL 900000L
#define __DARWIN_C_ANSI 010000L
#if defined(_POSIX_C_SOURCE) && !defined(_DARWIN_C_SOURCE)
#define __DARWIN_C_LEVEL _POSIX_C_SOURCE
#else
#define __DARWIN_C_LEVEL __DARWIN_C_FULL
#endif
#ifdef __cplusplus
#define __BEGIN_DECLS extern "C" {
#define __END_DECLS }
#else
#define __BEGIN_DECLS
#define __END_DECLS
#endif
#define __STRING(x) #x
#define __CONCAT(x,y) x##y
#define __DARWIN_ALIAS(x) __asm("_" #x)
#define __DARWIN_ALIAS_I(x) __DARWIN_ALIAS(x)
#define __DARWIN_INODE64(x) __DARWIN_ALIAS(x)
#define __DARWIN_1050(x) __DARWIN_ALIAS(x)
#define __DARWIN_EXTSN(x) __asm("_" #x "$DARWIN_EXTSN")
#if __DARWIN_NON_CANCELABLE
#define __DARWIN_ALIAS_C(x) __asm("_" #x "$NOCANCEL")
#else
#define __DARWIN_ALIAS_C(x) __DARWIN_ALIAS(x)
#endif
#define __DARWIN_ALIAS_STARTING(mac,ios,alias) alias
#define __dead2 __attribute__((noreturn))
#define __dead __dead2
#define __pure2 __attribute__((const))
#define __unused __attribute__((unused))
#define __used __attribute__((used))
#define __packed __attribute__((packed))
#define __aligned(n) __attribute__((aligned(n)))
#define __deprecated __attribute__((deprecated))
#define __deprecated_msg(x) __attribute__((deprecated(x)))
#define __printflike(i,j) __attribute__((format(printf,i,j)))
#define __scanflike(i,j) __attribute__((format(scanf,i,j)))
#define __strftimelike(i) __attribute__((format(strftime,i,0)))
#define __strfmonlike(i,j) __attribute__((format(strfmon,i,j)))
#define __predict_true(x) __builtin_expect(!!(x),1)
#define __predict_false(x) __builtin_expect(!!(x),0)
#define __darwin_obsz(p) __builtin_object_size(p,1)
#define __darwin_obsz0(p) __builtin_object_size(p,0)
#define __header_always_inline static __inline__ __attribute__((always_inline))
#define __header_inline static __inline__
#define __private_extern__ extern __attribute__((visibility("hidden")))
#define __swift_unavailable(...)
#define __POSIX_C_DEPRECATED(...)
#define __counted_by(...)
#define __sized_by(...)
#define __null_terminated
#define __single
#define __unsafe_indexable
#define __nullable_result
#define __cold __attribute__((cold))
#define __disable_tail_calls __attribute__((disable_tail_calls))
#define __FBSDID(s)
#define __RCSID(s)
#define __SCCSID(s)
#define __COPYRIGHT(s)
#define __IDSTRING(n,s)
#define __swift_nonisolated_unsafe
#define __sized_by_or_null(...)
#define __counted_by_or_null(...)
#define __result_use_check __attribute__((warn_unused_result))
#define __alloc_size(...) __attribute__((alloc_size(__VA_ARGS__)))
#define __alloc_align(n) __attribute__((alloc_align(n)))
#define __pure __attribute__((pure))
