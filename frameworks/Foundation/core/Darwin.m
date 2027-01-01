// SPDX-License-Identifier: Apache-2.0
#import "Private.h"
NSString *const NSLocalizedDescriptionKey = @"NSLocalizedDescription";

// R01's trap is hidden in libobjc. Use the same BSD 521 payload convention.
// The kernel owns the serial record. Never turn an unexpected return into success.
_Noreturn void tirol_foundation_unsupported(const char *reason) {
    register NSUInteger call __asm__("x16") = 521;
    register NSUInteger domain __asm__("x0") = 11;
    register NSUInteger code __asm__("x1") = 0x7f;
    register const char *payload __asm__("x2") = reason;
    register NSUInteger size __asm__("x3") = strlen(reason);
    register const char *label __asm__("x4") = "objc";
    register NSUInteger flags __asm__("x5") = 0;
    __asm__ volatile("svc #0x80" : "+r"(domain) :
        "r"(call), "r"(code), "r"(payload), "r"(size), "r"(label), "r"(flags)
        : "cc", "memory");
    __builtin_trap();
}
