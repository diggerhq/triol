// Original C04-3 output subset, Apache-2.0. Single-threaded, unbuffered.
typedef __SIZE_TYPE__ size_t;
typedef struct { int fd; } FILE;
extern long write(int, const void *, size_t);
extern int *__error(void);

static FILE out = {1}, err = {2};
FILE *__stdoutp = &out;
FILE *__stderrp = &err;

static _Noreturn void unsupported(void) {
    // Project unsupported trap, C04-3 identifier in the SVC immediate.
    __asm__ volatile("svc #0xc043\n brk #0x4c05" ::: "x16", "memory");
    __builtin_unreachable();
}

static int descriptor(FILE *s) {
    if (s != &out && s != &err) unsupported();
    return s->fd;
}

static size_t length(const char *s) {
    size_t n = 0;
    while (s[n]) ++n;
    return n;
}

static size_t emit(FILE *s, const char *p, size_t n) {
    int fd = descriptor(s);
    size_t done = 0;
    while (done < n) {
        size_t chunk = n - done;
        if (chunk > 4096) chunk = 4096;
        long w = write(fd, p + done, chunk);
        if (w < 0) break; // C04 already set errno.
        if (!w || (size_t)w > chunk) {
            *__error() = 5; // EIO
            break;
        }
        done += (size_t)w;
    }
    return done;
}

size_t fwrite(const void *p, size_t size, size_t count, FILE *s) {
    if (!size || !count) return 0;
    if (count > __SIZE_MAX__ / size) {
        *__error() = 84; // Darwin EOVERFLOW
        return 0;
    }
    return emit(s, p, size * count) / size;
}

int fputs(const char *p, FILE *s) {
    size_t n = length(p);
    return emit(s, p, n) == n ? 0 : -1;
}

int putchar(int c) {
    unsigned char b = (unsigned char)c;
    return emit(__stdoutp, (const char *)&b, 1) ? b : -1;
}

int fflush(FILE *s) {
    if (s) descriptor(s);
    return 0; // Every completed call has already drained its data.
}

static int format(FILE *s, const char *fmt, __builtin_va_list ap) {
    descriptor(s);
    int total = 0;
    while (*fmt) {
        char digits[21];
        const char *p = fmt;
        size_t n;
        if (*fmt != '%') {
            while (*fmt && *fmt != '%') ++fmt;
            n = (size_t)(fmt - p);
        } else if (*++fmt == 's') {
            ++fmt;
            p = __builtin_va_arg(ap, const char *);
            n = length(p);
        } else {
            unsigned base = 10, width = 1;
            unsigned long value;
            int negative = 0;
            if (*fmt == 'd' || (*fmt == 'z' && fmt[1] == 'd')) {
                long v = *fmt == 'd' ? __builtin_va_arg(ap, int) : __builtin_va_arg(ap, long);
                fmt += *fmt == 'd' ? 1 : 2;
                negative = v < 0;
                value = negative ? 0UL - (unsigned long)v : (unsigned long)v;
            } else if ((*fmt == 'z' || *fmt == 'l') && fmt[1] == 'u') {
                value = __builtin_va_arg(ap, unsigned long);
                fmt += 2;
            } else if (*fmt == '0' && (fmt[1] == '2' || fmt[1] == '8') && fmt[2] == 'x') {
                width = fmt[1] - '0';
                base = 16;
                value = __builtin_va_arg(ap, unsigned);
                fmt += 3;
            } else {
                unsupported();
            }
            n = 0;
            do {
                digits[sizeof digits - ++n] = "0123456789abcdef"[value % base];
                value /= base;
            } while (value || n < width);
            if (negative) digits[sizeof digits - ++n] = '-';
            p = digits + sizeof digits - n;
        }
        if (n > (size_t)(__INT_MAX__ - total)) {
            *__error() = 84;
            return -1;
        }
        if (emit(s, p, n) != n) return -1;
        total += (int)n;
    }
    return total;
}

int fprintf(FILE *s, const char *fmt, ...) {
    __builtin_va_list ap;
    __builtin_va_start(ap, fmt);
    int rc = format(s, fmt, ap);
    __builtin_va_end(ap);
    return rc;
}

int printf(const char *fmt, ...) {
    __builtin_va_list ap;
    __builtin_va_start(ap, fmt);
    int rc = format(__stdoutp, fmt, ap);
    __builtin_va_end(ap);
    return rc;
}
