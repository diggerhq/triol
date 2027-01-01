/* Tirol R01 (original): minimal Darwin sysroot shim for building objc4; declarations follow the public macOS ABI. */
#ifndef _TIROL_OSCACHECONTROL_H
#define _TIROL_OSCACHECONTROL_H
#include <stddef.h>
#include <_tirol_cdefs.h>
__BEGIN_DECLS
void sys_icache_invalidate(void *, size_t);
void sys_dcache_flush(void *, size_t);
__END_DECLS
#endif
