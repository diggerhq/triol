/* Tirol-original Darwin arm64 build header for L08 (public interface facts only). Apache-2.0. */
#ifndef _TIROL_SCHED_H
#define _TIROL_SCHED_H
#include <_tirol/types.h>
__TIROL_BEGIN
struct sched_param { int sched_priority; char __opaque[4]; };
int sched_yield(void);
int sched_get_priority_min(int);
int sched_get_priority_max(int);
__TIROL_END
#endif
