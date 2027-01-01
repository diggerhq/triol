/* Tirol R01 port (original code, Apache-2.0): the libobjc unsupported trap and
   the entry points Tirol has no provider for. Each ends in
   tirol_objc_unsupported("objc_<what>"); `what` is [0-9a-z_]{1,32}
   (docs/contracts.md, T0 UNSUPPORTED). */
#include "tirol_objc_port.h"

static size_t slen(const char *s) { size_t n = 0; while (s[n]) n++; return n; }

void tirol_objc_unsupported(const char *what) {
    register uintptr_t x16 __asm__("x16") = 521;   /* abort_with_payload */
    register uintptr_t x0 __asm__("x0") = TIROL_OS_REASON_OBJC;
    register uintptr_t x1 __asm__("x1") = TIROL_UNSUPPORTED_CODE;
    register uintptr_t x2 __asm__("x2") = (uintptr_t)what;
    register uintptr_t x3 __asm__("x3") = slen(what);
    register uintptr_t x4 __asm__("x4") = (uintptr_t)"objc";
    register uintptr_t x5 __asm__("x5") = 0;
    __asm__ __volatile__("svc #0x80"
                         : "+r"(x0), "+r"(x1)
                         : "r"(x16), "r"(x2), "r"(x3), "r"(x4), "r"(x5)
                         : "memory", "cc");
    for (;;) __builtin_trap();
}
