/* Tirol R01 (original): minimal Darwin sysroot shim for building objc4; declarations follow the public macOS ABI. */
#ifndef _TIROL_SYS_TIME_H
#define _TIROL_SYS_TIME_H
#include <sys/types.h>
#include <time.h>
__BEGIN_DECLS
struct timeval { time_t tv_sec; suseconds_t tv_usec; };
int gettimeofday(struct timeval *, void *);
__END_DECLS
#endif
