// SPDX-License-Identifier: Apache-2.0
// Original Darwin arm64 C-locale subset. Callers supply valid C strings.
extern int *__error(void);
_Static_assert(sizeof(long) == 8 && __CHAR_BIT__ == 8, "requires LP64 bytes");

static _Noreturn void unsupported(void) {
    __asm__ volatile("svc #0x1051\n brk #0x4c05" ::: "x16", "memory");
    __builtin_unreachable();
}

int strcmp(const char *a, const char *b) {
    const unsigned char *p = (const unsigned char *)a;
    const unsigned char *q = (const unsigned char *)b;
    while (*p && *p == *q) {
        ++p;
        ++q;
    }
    return *p - *q;
}

__SIZE_TYPE__ strlen(const char *s) {
    __SIZE_TYPE__ n = 0;
    while (s[n]) ++n;
    return n;
}

static unsigned long decimal(const char *s, char **end, int base, int signable) {
    if (base != 10) unsupported();
    const char *p = s;
    while (*p == ' ' || (*p >= '\t' && *p <= '\r')) ++p;
    int negative = *p == '-';
    if (negative || *p == '+') ++p;
    const char *first = p;
    unsigned long limit = signable ? (unsigned long)__LONG_MAX__ + negative : ~0UL;
    unsigned long value = 0;
    int overflow = 0;
    while (*p >= '0' && *p <= '9') {
        unsigned digit = *p++ - '0';
        // Keep consuming digits after saturation for the caller's end pointer.
        if (value > (limit - digit) / 10)
            overflow = 1;
        else
            value = value * 10 + digit;
    }
    if (end) *end = (char *)(p == first ? s : p);
    if (overflow) {
        *__error() = 34; // Darwin ERANGE
        return signable && negative ? -limit : limit;
    }
    return negative ? -value : value;
}

long strtol(const char *s, char **end, int base) {
    // Darwin arm64 preserves the two's-complement bits, including LONG_MIN.
    return (long)decimal(s, end, base, 1);
}

unsigned long strtoul(const char *s, char **end, int base) {
    return decimal(s, end, base, 0);
}

char *strerror(int e) {
    switch (e) {
    case 2: return "No such file or directory";
    case 21: return "Is a directory";
    default: unsupported();
    }
}
