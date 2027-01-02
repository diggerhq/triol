#pragma once
#include <CommonCrypto/CommonCrypto.h>
#include <CommonCrypto/CommonRandom.h>
#include <openssl/mem.h>
#ifndef OPENSSL_IS_BORINGSSL
#error S01 requires BoringSSL
#endif

static inline _Noreturn void unsupported(void) {
#if defined(__aarch64__) && defined(__APPLE__)
    __asm__ volatile("svc #0x1051\n brk #0x51" ::: "memory");
#endif
    __builtin_trap();
}
