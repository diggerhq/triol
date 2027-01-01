// SPDX-License-Identifier: Apache-2.0
// Unbuffered test streams. C04 supplies the Darwin write and exit traps.
#include <stdarg.h>
typedef __SIZE_TYPE__ Size;
extern long write(int, const void *, Size);
extern _Noreturn void exit(int);

static char out, err;
void *__stdoutp = &out;
void *__stderrp = &err;

static int descriptor(void *stream) {
    return stream == &out ? 1 : stream == &err ? 2 : -1;
}

static Size emit(int fd, const char *p, Size len) {
    Size done = 0;
    while (done < len) {
        long n = write(fd, p + done, len - done);
        if (n <= 0) break;
        done += n;
    }
    return done;
}

Size fwrite(const void *p, Size size, Size count, void *stream) {
    int fd = descriptor(stream);
    if (fd < 0 || !size || count > (Size)-1 / size) return 0;
    return emit(fd, p, size * count) / size;
}

int fflush(void *stream) {
    return !stream || descriptor(stream) >= 0 ? 0 : -1;
}

static Size length(const char *s) {
    Size n = 0;
    while (s[n]) ++n;
    return n;
}

int fputs(const char *s, void *stream) {
    int fd = descriptor(stream);
    Size n = length(s);
    return fd >= 0 && emit(fd, s, n) == n ? 0 : -1;
}

int putchar(int c) {
    unsigned char byte = c;
    return fwrite(&byte, 1, 1, __stdoutp) ? byte : -1;
}

static int format(int fd, const char *fmt, va_list args) {
    if (fd < 0) return -1;
    int total = 0;
    while (*fmt) {
        const char *p = fmt;
        Size n;
        char buf[11]; // signed 32-bit minimum including the sign
        if (*fmt != '%') {
            while (*fmt && *fmt != '%') ++fmt;
            n = fmt - p;
        } else {
            char spec = *++fmt;
            if (spec == 's') {
                p = va_arg(args, const char *);
                n = length(p);
            } else if (spec == '%' || spec == 'c') {
                buf[0] = spec == '%' ? '%' : va_arg(args, int);
                p = buf;
                n = 1;
            } else if (spec == 'd' || spec == 'u' || spec == 'x') {
                unsigned base = spec == 'x' ? 16 : 10;
                int negative = 0;
                unsigned value;
                if (spec == 'd') {
                    int d = va_arg(args, int);
                    negative = d < 0;
                    value = negative ? 0u - (unsigned)d : (unsigned)d;
                } else {
                    value = va_arg(args, unsigned);
                }
                n = 0;
                do {
                    buf[sizeof buf - ++n] = "0123456789abcdef"[value % base];
                    value /= base;
                } while (value);
                if (negative) buf[sizeof buf - ++n] = '-';
                p = buf + sizeof buf - n;
            } else {
                return -1;
            }
            ++fmt;
        }
        if (n > (Size)(__INT_MAX__ - total) || emit(fd, p, n) != n) return -1;
        total += (int)n;
    }
    return total;
}

int fprintf(void *stream, const char *fmt, ...) {
    va_list args;
    va_start(args, fmt);
    int n = format(descriptor(stream), fmt, args);
    va_end(args);
    return n;
}

int printf(const char *fmt, ...) {
    va_list args;
    va_start(args, fmt);
    int n = format(1, fmt, args);
    va_end(args);
    return n;
}

_Noreturn void abort(void) {
    fputs("T0 STANDIN abort\n", __stderrp);
    exit(86);
}
