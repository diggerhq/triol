/* Test-only stand-in (R04): Darwin arm64 (LP64) base types. Original, from public ABI facts. */
#ifndef TIROL_SHIM_TYPES_H
#define TIROL_SHIM_TYPES_H
#define __need_size_t
#define __need_NULL
#define __need_wchar_t
#include <stddef.h>
typedef long ssize_t;
typedef long long off_t;
typedef int pid_t;
typedef unsigned int uid_t;
typedef unsigned int gid_t;
typedef unsigned short mode_t;
typedef long time_t;
typedef unsigned long clock_t;
typedef int suseconds_t;
typedef unsigned int useconds_t;
typedef int wint_t;
typedef int clockid_t;
typedef struct _xlocale *locale_t;
typedef union { char __mbstate8[128]; long long _mbstateL; } __mbstate_t;
typedef __mbstate_t mbstate_t;
struct timespec { time_t tv_sec; long tv_nsec; };
#ifdef __cplusplus
#define __TIROL_BEGIN extern "C" {
#define __TIROL_END }
#else
#define __TIROL_BEGIN
#define __TIROL_END
#endif
#endif
