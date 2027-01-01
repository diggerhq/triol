/* Tirol R01 (original): minimal Darwin sysroot shim for building objc4; declarations follow the public macOS ABI. */
#ifndef _TIROL_SANDBOX_PRIVATE_H
#define _TIROL_SANDBOX_PRIVATE_H
#include <sys/types.h>
__BEGIN_DECLS
enum sandbox_filter_type { SANDBOX_FILTER_NONE = 0, SANDBOX_FILTER_PATH = 1 };
#define SANDBOX_CHECK_NO_REPORT 0x40000000
int sandbox_check(pid_t, const char *, int, ...);
__END_DECLS
#endif
