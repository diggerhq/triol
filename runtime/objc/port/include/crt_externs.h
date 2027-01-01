/* Tirol R01 (original): minimal Darwin sysroot shim for building objc4; declarations follow the public macOS ABI. */
#ifndef _TIROL_CRT_EXTERNS_H
#define _TIROL_CRT_EXTERNS_H
#include <_tirol_cdefs.h>
__BEGIN_DECLS
char ***_NSGetArgv(void); int *_NSGetArgc(void); char ***_NSGetEnviron(void); char **_NSGetProgname(void);
struct mach_header_64 *_NSGetMachExecuteHeader(void);
__END_DECLS
#endif
