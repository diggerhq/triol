// SPDX-License-Identifier: Apache-2.0
// L06-1 C06 guest caller: linked against C04's provider with libplatform_core.a added
// (temporary build only). Compiled with -fno-builtin and no SDK headers, so every call
// below reaches the library. Returns the failing line, 0 on success; launch 3 of the
// C06 fixture returns 37 as in runtime/c-strings/caller.c.
typedef __SIZE_TYPE__ size_t;
extern void *memmove(void *, const void *, size_t);
extern void *memcpy(void *, const void *, size_t);
extern void *memset(void *, int, size_t);
extern void bzero(void *, size_t);
extern int memcmp(const void *, const void *, size_t);
extern void *memchr(const void *, int, size_t);
extern void *memmem(const void *, size_t, const void *, size_t);
extern void memset_pattern16(void *, const void *, size_t);
extern long c06_pid_seen(void);

#define CHECK(test) do { if (!(test)) return __LINE__; } while (0)

static unsigned char buf[96];

static void seq(void) {
    for (int i = 0; i < 96; i++) buf[i] = (unsigned char)i;
}

int main(void) {
    if (c06_pid_seen() == 3) return 37;
    seq();
    CHECK(memmove(buf + 5, buf + 2, 60) == buf + 5);  // dst above src: must copy backward
    for (int i = 0; i < 60; i++) CHECK(buf[5 + i] == i + 2);
    CHECK(buf[4] == 4 && buf[65] == 65);
    seq();
    CHECK(memmove(buf + 1, buf + 9, 70) == buf + 1);
    for (int i = 0; i < 70; i++) CHECK(buf[1 + i] == i + 9);
    CHECK(buf[0] == 0 && buf[71] == 71);
    seq();
    CHECK(memmove(buf + 3, buf + 3, 0) == buf + 3 && buf[3] == 3);
    memset(buf, 0xee, 96);
    memset_pattern16(buf + 3, "0123456789abcdef", 37);  // unaligned head, partial tail
    CHECK(buf[2] == 0xee && buf[40] == 0xee);
    for (int i = 0; i < 37; i++) CHECK(buf[3 + i] == "0123456789abcdef"[i % 16]);
    CHECK(memcmp(buf + 3, "0123456789abcdef0123456789abcdef01234", 37) == 0);
    CHECK(memchr(buf, 'f', 96) == buf + 18 && memmem(buf, 96, "ef01", 4) == buf + 17);
    bzero(buf + 10, 5);
    CHECK(buf[9] == '6' && buf[10] == 0 && buf[14] == 0 && buf[15] == 'c');
    unsigned char copy[16];
    CHECK(memcpy(copy, buf + 20, 16) == copy && memcmp(copy, buf + 20, 16) == 0);
    return 0;
}
