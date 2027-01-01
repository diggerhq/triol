/* Tirol R01 (original): minimal Darwin sysroot shim for building objc4; declarations follow the public macOS ABI. */
#ifndef _TIROL_SIMPLE_H
#define _TIROL_SIMPLE_H
#include <_tirol_cdefs.h>
__BEGIN_DECLS
#define ASL_LEVEL_ERR 3
void _simple_asl_log(int, const char *, const char *);
__END_DECLS
#endif
