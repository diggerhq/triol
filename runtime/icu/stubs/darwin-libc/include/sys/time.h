#ifndef TIROL_SHIM_SYS_TIME_H
#define TIROL_SHIM_SYS_TIME_H
#include <_tirol_types.h>
struct timeval { time_t tv_sec; suseconds_t tv_usec; };
struct timezone { int tz_minuteswest; int tz_dsttime; };
__TIROL_BEGIN
int gettimeofday(struct timeval *, void *);
__TIROL_END
#endif
