/* Tirol R01 (original): minimal Darwin sysroot shim for building objc4; declarations follow the public macOS ABI. */
#ifndef _TIROL_OS_OVERFLOW_H
#define _TIROL_OS_OVERFLOW_H
#define os_add_overflow(a, b, r) __builtin_add_overflow((a), (b), (r))
#define os_sub_overflow(a, b, r) __builtin_sub_overflow((a), (b), (r))
#define os_mul_overflow(a, b, r) __builtin_mul_overflow((a), (b), (r))
#endif
