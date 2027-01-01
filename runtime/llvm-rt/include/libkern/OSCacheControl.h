/* Tirol-original Darwin arm64 build header for L08 (public interface facts only). Apache-2.0. */
#ifndef _TIROL_OSCACHECONTROL_H
#define _TIROL_OSCACHECONTROL_H
#include <_tirol/types.h>
#include <stddef.h>
__TIROL_BEGIN
void sys_icache_invalidate(void *, size_t);
void sys_dcache_flush(void *, size_t);
__TIROL_END
#endif
