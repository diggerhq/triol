/* Tirol-original Darwin arm64 build header for L08 (public interface facts only). Apache-2.0. */
#ifndef _SYS_SYSCTL_H_
#define _SYS_SYSCTL_H_
#include <_tirol/types.h>
#include <sys/types.h>
__TIROL_BEGIN
#define CTL_KERN 1
#define CTL_HW 6
#define HW_NCPU 3
#define HW_AVAILCPU 25
int sysctl(int *, unsigned, void *, size_t *, void *, size_t);
int sysctlbyname(const char *, void *, size_t *, void *, size_t);
__TIROL_END
#endif
