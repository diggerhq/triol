/* Tirol-original Darwin arm64 build header for L08 (public interface facts only). Apache-2.0. */
#ifndef _TIROL_MACH_MACH_H
#define _TIROL_MACH_MACH_H
#include <_tirol/types.h>
typedef __darwin_natural_t natural_t;
typedef __darwin_mach_port_t mach_port_t;
typedef int kern_return_t;
typedef mach_port_t thread_t;
#define MACH_PORT_NULL 0
#define KERN_SUCCESS 0
__TIROL_BEGIN
mach_port_t mach_thread_self(void);
__TIROL_END
#endif
