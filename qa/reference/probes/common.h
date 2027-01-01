/* Original Tirol A09 probe helpers. Unbuffered writes only, so output order is exact. */
#ifndef TIROL_PROBE_COMMON_H
#define TIROL_PROBE_COMMON_H
#include <errno.h>
#include <string.h>
#include <unistd.h>

static inline void out(int fd, const char *s) {
    size_t n = strlen(s);
    while (n > 0) {
        ssize_t w = write(fd, s, n);
        if (w <= 0) _exit(120);
        s += w;
        n -= (size_t)w;
    }
}

static inline void out_num(int fd, long v) {
    char b[24];
    int i = (int)sizeof b;
    int neg = v < 0;
    unsigned long u = neg ? (unsigned long)(-(v + 1)) + 1 : (unsigned long)v;
    b[--i] = 0;
    do { b[--i] = (char)('0' + u % 10); u /= 10; } while (u);
    if (neg) b[--i] = '-';
    out(fd, b + i);
}

/* PIDs are always printed as "[pid N]" so the harness can normalize them by relationship. */
static inline void out_pid(int fd, long pid) { out(fd, "[pid "); out_num(fd, pid); out(fd, "]"); }

static inline const char *errname(int e) {
    switch (e) {
    case EBADF: return "EBADF";
    case ENOENT: return "ENOENT";
    case EFAULT: return "EFAULT";
    case EINVAL: return "EINVAL";
    case EEXIST: return "EEXIST";
    case ENOTDIR: return "ENOTDIR";
    case EISDIR: return "EISDIR";
    case ECHILD: return "ECHILD";
    default: return "E?";
    }
}

/* One line per error: "<label> -1 <NAME> <number>". The number is the real observation. */
static inline void out_err(const char *label, long r, int e) {
    out(1, label); out(1, " "); out_num(1, r);
    if (r < 0) { out(1, " "); out(1, errname(e)); out(1, " "); out_num(1, e); }
    out(1, "\n");
}
#endif
