/* Tirol R01 (original): minimal Darwin sysroot shim for building objc4; declarations follow the public macOS ABI. */
#ifndef _TIROL_OS_REASON_PRIVATE_H
#define _TIROL_OS_REASON_PRIVATE_H
#include <stdint.h>
#include <_tirol_cdefs.h>
__BEGIN_DECLS
#define OS_REASON_LIBSYSTEM 18
#define OS_REASON_OBJC 24
#define OS_REASON_LIBSYSTEM_CODE_FAULT 0x1
#define OS_REASON_FLAG_NO_CRASH_REPORT 0x1
#define OS_REASON_FLAG_GENERATE_CRASH_REPORT 0x10
#define OS_REASON_FLAG_CONSISTENT_FAILURE 0x40
#define OS_REASON_FLAG_ONE_TIME_FAILURE 0x80
void abort_with_reason(uint32_t, uint64_t, const char *, uint64_t) __dead2;
void abort_with_payload(uint32_t, uint64_t, void *, uint32_t, const char *, uint64_t) __dead2;
__END_DECLS
#endif
#ifndef _TIROL_OS_FAULT
#define _TIROL_OS_FAULT
__BEGIN_DECLS
int os_fault_with_payload(uint32_t, uint64_t, void *, uint32_t, const char *, uint64_t);
__END_DECLS
#endif
