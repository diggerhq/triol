/* Tirol R01 (original) */
#ifndef _TIROL_SCHED_H
#define _TIROL_SCHED_H
#include <_tirol_cdefs.h>
__BEGIN_DECLS
struct sched_param { int sched_priority; char __opaque[4]; };
int sched_yield(void);
int sched_get_priority_min(int);
int sched_get_priority_max(int);
__END_DECLS
#endif
