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

static int fonts(void) {
    if (!check_font("/sample/regular.ttf", 759720, 0x87d4959803c3bb53ul)) return 81;
    if (!check_font("/sample/bold.ttf", 708920, 0xd8267be923e01f6ful)) return 82;
    if (!check_font("/sample/mono.ttf", 343140, 0xc6d753295909c66dul)) return 83;
    if (!check_font("/sample/mono-bold.ttf", 334268, 0x6b254bb87fa3b019ul)) return 84;
    return 0;
}

#include "xrgb.h"
static unsigned pixels[600][800];

int cmain(int argc, char **argv, char **envp, char **apple) {
    long fd = call(5, (u64)"/tmp/frame", 0xa02, 0600);
    if (fd < 0 || call(10, (u64)"/tmp/frame", 0, 0)) return 85;
    for (unsigned y = 0; y < 600; ++y) {
        for (unsigned x = 0; x < 800; ++x)
            pixels[y][x] = ((x & 255) << 16) | ((y & 255) << 8) | ((x ^ y) & 255);
        if (call(4, fd, (u64)pixels[y], 3200) != 3200) return 86;
    }
    long extra = call(5, (u64)"/tmp/extra", 0xa02, 0600);
    if (extra < 0 || call(10, (u64)"/tmp/extra", 0, 0)) return 87;
    for (int i = 0; i < 248; ++i)
        if (call(4, extra, (u64)pixels, 512) != 512) return 88;
    if (call(4, extra, (u64)pixels, 1) != -28) return 89; // ENOSPC
    int status = fonts();
    if (status) return status;
    if (call(199, fd, 0, 0)) return 90;
    unsigned row[800];
    for (int y = 0; y < 600; ++y) {
        if (call(3, fd, (u64)row, sizeof row) != sizeof row) return 91;
        for (int x = 0; x < 800; ++x)
            if (row[x] != pixels[y][x]) return 92;
    }
    if (call(6, fd, 0, 0)) return 93;
    const long limit = 4096 * 512;
    if (call(199, extra, limit, 0) != limit || call(4, extra, (u64)pixels, 1) != -27)
        return 94; // EFBIG while space remains
    status = tirol_present_xrgb(pixels, sizeof pixels, 800, 600, 3200, 2);
    if (status) return status;
    status = fonts();
    if (status) return status;
    if (call(6, extra, 0, 0)) return 95;
    return startup_checks(argc, argv, envp, apple);
}
