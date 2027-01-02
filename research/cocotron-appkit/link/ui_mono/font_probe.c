// SPDX-License-Identifier: Apache-2.0
#define cmain startup_checks
#include "prog.c"
#undef cmain

static long call(long number, u64 a, u64 b, u64 c) {
    register u64 x0 __asm__("x0") = a, x1 __asm__("x1") = b, x2 __asm__("x2") = c;
    register long nr __asm__("x16") = number;
    __asm__ volatile("svc #0x80\n cneg x0,x0,cs" : "+r"(x0), "+r"(x1)
                     : "r"(x2), "r"(nr) : "memory", "cc");
    return (long)x0;
}

static int check_font(const char *path, u64 expected, u64 fingerprint) {
    long fd = call(5, (u64)path, 0, 0);
    if (fd < 0) return 0;
    unsigned char buf[4096];
    u64 total = 0, hash = 14695981039346656037ul;
    for (;;) {
        long count = call(3, fd, (u64)buf, sizeof buf);
        if (!count) break;
        if (count < 0 || count > (long)sizeof buf || total + count > expected) return 0;
        for (long i = 0; i < count; ++i) hash = (hash ^ buf[i]) * 1099511628211ul;
        total += count;
    }
    return !call(6, fd, 0, 0) && total == expected && hash == fingerprint;
}

int cmain(int argc, char **argv, char **envp, char **apple) {
    if (!check_font("/sample/regular.ttf", 759720, 0x87d4959803c3bb53ul)) return 81;
    if (!check_font("/sample/bold.ttf", 708920, 0xd8267be923e01f6ful)) return 82;
    if (!check_font("/sample/mono.ttf", 343140, 0xc6d753295909c66dul)) return 83;
    if (!check_font("/sample/mono-bold.ttf", 334268, 0x6b254bb87fa3b019ul)) return 84;
    return startup_checks(argc, argv, envp, apple);
}
