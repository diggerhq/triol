/* Tirol R01 (original) */
#ifndef _TIROL_MACH_TIME_H
#define _TIROL_MACH_TIME_H
#include <stdint.h>
#include <_tirol_cdefs.h>
__BEGIN_DECLS
typedef struct mach_timebase_info { uint32_t numer, denom; } mach_timebase_info_data_t, *mach_timebase_info_t;
uint64_t mach_absolute_time(void);
uint64_t mach_continuous_time(void);
int mach_timebase_info(mach_timebase_info_t);
__END_DECLS
#endif
