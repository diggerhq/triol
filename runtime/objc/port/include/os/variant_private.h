/* Tirol R01 (original): minimal Darwin sysroot shim for building objc4; declarations follow the public macOS ABI. */
#ifndef _TIROL_OS_VARIANT_PRIVATE_H
#define _TIROL_OS_VARIANT_PRIVATE_H
#include <stdbool.h>
/* Tirol ships no internal builds: every variant query answers false. */
#define os_variant_has_internal_diagnostics(s) ((void)(s), false)
#define os_variant_allows_internal_security_policies(s) ((void)(s), false)
#define os_variant_has_internal_content(s) ((void)(s), false)
#endif
