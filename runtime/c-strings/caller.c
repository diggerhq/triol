// SPDX-License-Identifier: Apache-2.0
// Public test executable, compiled without builtins or SDK headers.
extern int strcmp(const char *, const char *);
extern __SIZE_TYPE__ strlen(const char *);
extern long strtol(const char *, char **, int);
extern unsigned long strtoul(const char *, char **, int);
extern char *strerror(int);
extern int *__error(void);
extern long c06_pid_seen(void);
extern int open(const char *, int, ...);
extern long read(int, void *, unsigned long);
extern int close(int);
extern void *__stderrp;
extern int fprintf(void *, const char *, ...);

#define CHECK(test) do { if (!(test)) return __LINE__; } while (0)
#define NUMBER(fn, input, expected, count, error) do { \
    const char *start = input; \
    char *end = 0; \
    *__error() = 42; \
    CHECK(fn(start, &end, 10) == (expected)); \
    CHECK(end == start + (count) && *__error() == (error)); \
} while (0)

int main(void) {
    if (c06_pid_seen() == 3) return 37;
#if defined(MISSING) || defined(DIRECTORY)
#ifdef MISSING
    CHECK(open("missing.txt", 0) == -1);
    int e = *__error();
    CHECK(e == 2);
    const char *operation = "open", *path = "missing.txt";
#else
    char byte;
    int fd = open(".", 0);
    CHECK(fd >= 0 && read(fd, &byte, 1) == -1);
    int e = *__error();
    CHECK(e == 21 && close(fd) == 0);
    const char *operation = "read", *path = ".";
#endif
    fprintf(__stderrp, "%s %s: errno %d: %s\n", operation, path, e, strerror(e));
    return 2;
#elif defined(BASE)
    return strtol("1", 0, 16);
#elif defined(ERROR)
    return strerror(9)[0];
#else
    CHECK(strcmp("\xff", "\x7f") > 0);
    CHECK(strcmp("", "") == 0 && strcmp("a", "ab") < 0);
    CHECK(strcmp("ab", "aa") > 0 && strcmp("ab", "ab") == 0);
    CHECK(strlen("") == 0 && strlen("a\xc3\xa9") == 3);
    static _Alignas(16384) char page[16384];
    page[16382] = 'z';
    CHECK(strlen(page + 16382) == 1 && strcmp(page + 16382, "z") == 0);
    NUMBER(strtol, " \t\n\v\f\r+42!", 42, 9, 42);
    NUMBER(strtol, " -x", 0, 0, 42);
    NUMBER(strtoul, "", 0UL, 0, 42);
    NUMBER(strtoul, "+", 0UL, 0, 42);
    NUMBER(strtoul, " -1x", ~0UL, 3, 42);
    NUMBER(strtol, "9223372036854775807", __LONG_MAX__, 19, 42);
    NUMBER(strtol, "-9223372036854775808", -__LONG_MAX__ - 1, 20, 42);
    NUMBER(strtol, "922337203685477580899!", __LONG_MAX__, 21, 34);
    NUMBER(strtol, "-9223372036854775809", -__LONG_MAX__ - 1, 20, 34);
    NUMBER(strtoul, "18446744073709551615", ~0UL, 20, 42);
    NUMBER(strtoul, "18446744073709551616x", ~0UL, 20, 34);
    NUMBER(strtoul, "-18446744073709551616", ~0UL, 21, 34);
    CHECK(strtol("-003", 0, 10) == -3 && strtoul("+4", 0, 10) == 4);
    return 0;
#endif
}
