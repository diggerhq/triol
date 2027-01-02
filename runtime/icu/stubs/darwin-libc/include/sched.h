#ifndef TIROL_SHIM_SCHED_H
#define TIROL_SHIM_SCHED_H
#include <_tirol_types.h>
struct sched_param { int sched_priority; char __opaque[4]; };
__TIROL_BEGIN
int sched_yield(void);
__TIROL_END
#endif
