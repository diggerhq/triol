/* Tirol R01 (original): minimal Darwin sysroot shim for building objc4; declarations follow the public macOS ABI. */
#ifndef _TIROL_OS_FEATURE_PRIVATE_H
#define _TIROL_OS_FEATURE_PRIVATE_H
/* Tirol has no feature-flag store: each flag takes its compiled-in default. */
#define os_feature_enabled_simple(domain, feature, dflt) (dflt)
#endif
