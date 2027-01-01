/* Tirol-original Darwin arm64 build header for L08 (public interface facts only). Apache-2.0. */
#ifndef _SYS_TIME_H_
#define _SYS_TIME_H_
#include <_tirol/types.h>
#include <sys/types.h>
#include <time.h>
__TIROL_BEGIN
struct timeval { __darwin_time_t tv_sec; __darwin_suseconds_t tv_usec; };
struct timezone { int tz_minuteswest; int tz_dsttime; };
int gettimeofday(struct timeval *__restrict, void *__restrict);
int utimes(const char *, const struct timeval[2]);
int futimes(int, const struct timeval[2]);
__TIROL_END
#endif
