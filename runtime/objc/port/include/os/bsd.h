/* Tirol R01 (original): minimal Darwin sysroot shim for building objc4; declarations follow the public macOS ABI. */
#ifndef _TIROL_OS_BSD_H
#define _TIROL_OS_BSD_H
#include <stdbool.h>
#include <_tirol_cdefs.h>
__BEGIN_DECLS
bool os_parse_boolean(const char *, bool *);
__END_DECLS
#endif
