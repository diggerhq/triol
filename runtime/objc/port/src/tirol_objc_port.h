/* Tirol R01 port (original code, Apache-2.0): shared helpers for the libobjc
   port sources. Not part of objc4. */
#ifndef TIROL_OBJC_PORT_H
#define TIROL_OBJC_PORT_H
#include <stdint.h>
#include <stddef.h>

/* XNU abort_with_payload (BSD 521), as L02 uses it. OS_REASON_OBJC is XNU's
   namespace 11; code 0x7f is Tirol's "unsupported" code (L02 uses the same
   code in the dyld namespace). The payload is "objc_<what>", which the guest
   driver reports as `T0 UNSUPPORTED <launch> objc_<what>`. */
#define TIROL_OS_REASON_OBJC 11
#define TIROL_UNSUPPORTED_CODE 0x7f

__attribute__((noreturn, visibility("hidden")))
void tirol_objc_unsupported(const char *what);

/* Thread port of the calling thread (L06 TSD slot 3). tests/port builds
   these sources for aarch64-linux, where TPIDRRO_EL0 cannot be set, and
   supplies the port itself. */
#ifdef TIROL_PORT_TEST
uint32_t tirol_self_port(void);
#else
static inline uint32_t tirol_self_port(void) {
    uintptr_t v;
    __asm__ __volatile__("mrs %0, TPIDRRO_EL0" : "=r"(v));
    return (uint32_t)(uintptr_t)((void **)(v & ~(uintptr_t)7))[3];
}
#endif
#endif
