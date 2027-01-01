/*
 * Tirol C01 native probe. Original code, Apache-2.0.
 *
 * A tiny C command-line tool built with an ordinary compiler driver link and the
 * platform's normal startup: no custom entry point, no -nostdlib, no linker flags.
 * argv[1] selects a mode; each mode varies what is written, where, and the exit code.
 *
 *   (none)             write nothing, exit 0
 *   echo ARGS...       ARGS joined by one space, newline, to stdout (stdio), exit 0
 *   bytes ARGS...      per argument: index, byte length, code points, hex; exit 0
 *   long N             N bytes of a repeating 64-byte line to stdout, exit 0
 *   split              interleaved unbuffered writes to stdout and stderr, exit 3
 *   fail CODE MSG      MSG and newline to stderr, exit CODE (0..255)
 *   open PATH          read PATH, print size and checksum; on error print errno and
 *                      strerror text to stderr, exit 2
 *   badfd              write(2) on a closed descriptor, report errno, exit 4
 *   divide A B         unsigned 128-bit A / B and A % B (pulls in compiler runtime)
 *   abort              raise SIGABRT via abort(3)
 *   anything else      usage to stderr, exit 64
 */
#include <errno.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static const char LINE[] = "tirol-c01 0123456789 abcdefghijklmnopqrstuvwxyz ABCDEFGHIJKLM\n";

static int usage(void) {
    fputs("usage: probe [echo|bytes|long|split|fail|open|badfd|divide|abort] ...\n", stderr);
    return 64;
}

/* Parse a decimal unsigned value; returns 0 and sets *ok = 0 on any malformed input. */
static unsigned __int128 parse_u128(const char *s, int *ok) {
    unsigned __int128 v = 0;
    *ok = *s != '\0';
    for (; *s; s++) {
        if (*s < '0' || *s > '9') { *ok = 0; return 0; }
        unsigned __int128 next = v * 10 + (unsigned)(*s - '0');
        if (next / 10 != v) { *ok = 0; return 0; }
        v = next;
    }
    return v;
}

static void print_u128(unsigned __int128 v) {
    char b[48];
    int i = (int)sizeof b - 1;
    b[i] = '\0';
    do { b[--i] = (char)('0' + (int)(v % 10)); v /= 10; } while (v);
    fputs(b + i, stdout);
}

static int mode_echo(int argc, char **argv) {
    for (int i = 2; i < argc; i++) {
        if (i > 2) putchar(' ');
        fputs(argv[i], stdout);
    }
    putchar('\n');
    return 0;
}

static int mode_bytes(int argc, char **argv) {
    for (int i = 2; i < argc; i++) {
        const unsigned char *p = (const unsigned char *)argv[i];
        size_t len = strlen(argv[i]), cps = 0;
        for (size_t k = 0; k < len; k++)
            if ((p[k] & 0xc0) != 0x80) cps++;
        printf("arg %d len %zu cp %zu hex ", i - 2, len, cps);
        for (size_t k = 0; k < len; k++) printf("%02x", p[k]);
        putchar('\n');
    }
    return 0;
}

static int mode_long(int argc, char **argv) {
    if (argc != 3) return usage();
    char *end = NULL;
    errno = 0;
    unsigned long n = strtoul(argv[2], &end, 10);
    if (errno || *end || end == argv[2] || n > 4000000UL) {
        fprintf(stderr, "long: bad count '%s'\n", argv[2]);
        return 65;
    }
    size_t line = sizeof LINE - 1;
    for (unsigned long done = 0; done < n;) {
        size_t chunk = n - done < line ? (size_t)(n - done) : line;
        fwrite(LINE, 1, chunk, stdout);
        done += chunk;
    }
    return 0;
}

static void raw(int fd, const char *s) {
    size_t n = strlen(s);
    while (n) {
        ssize_t w = write(fd, s, n);
        if (w <= 0) _exit(120);
        s += w;
        n -= (size_t)w;
    }
}

static int mode_split(void) {
    raw(1, "out 1\n");
    raw(2, "err 1\n");
    raw(1, "out 2\n");
    raw(2, "err 2\n");
    return 3;
}

static int mode_fail(int argc, char **argv) {
    if (argc != 4) return usage();
    char *end = NULL;
    long code = strtol(argv[2], &end, 10);
    if (*end || end == argv[2] || code < 0 || code > 255) {
        fprintf(stderr, "fail: bad code '%s'\n", argv[2]);
        return 65;
    }
    fprintf(stderr, "%s\n", argv[3]);
    return (int)code;
}

static int mode_open(int argc, char **argv) {
    if (argc != 3) return usage();
    int fd = open(argv[2], O_RDONLY);
    if (fd < 0) {
        int e = errno;
        fprintf(stderr, "open %s: errno %d: %s\n", argv[2], e, strerror(e));
        return 2;
    }
    unsigned char buf[4096];
    unsigned long total = 0;
    uint32_t sum = 2166136261u; /* FNV-1a, 32-bit */
    for (;;) {
        ssize_t r = read(fd, buf, sizeof buf);
        if (r < 0) {
            int e = errno;
            fprintf(stderr, "read %s: errno %d: %s\n", argv[2], e, strerror(e));
            close(fd);
            return 2;
        }
        if (r == 0) break;
        for (ssize_t k = 0; k < r; k++) { sum ^= buf[k]; sum *= 16777619u; }
        total += (unsigned long)r;
    }
    close(fd);
    printf("size %lu fnv1a32 %08x\n", total, (unsigned)sum);
    return 0;
}

static int mode_badfd(void) {
    close(9);
    errno = 0;
    ssize_t w = write(9, "x", 1);
    int e = errno;
    printf("write %zd errno %d %s\n", w, e, e == EBADF ? "EBADF" : "other");
    return e == EBADF ? 4 : 5;
}

static int mode_divide(int argc, char **argv) {
    if (argc != 4) return usage();
    int ok_a, ok_b;
    unsigned __int128 a = parse_u128(argv[2], &ok_a), b = parse_u128(argv[3], &ok_b);
    if (!ok_a || !ok_b) { fputs("divide: bad operand\n", stderr); return 65; }
    if (b == 0) { fputs("divide: division by zero\n", stderr); return 66; }
    fputs("q ", stdout);
    print_u128(a / b);
    fputs(" r ", stdout);
    print_u128(a % b);
    putchar('\n');
    return 0;
}

int main(int argc, char **argv) {
    if (argc < 2) return 0;
    const char *m = argv[1];
    int rc;
    if (!strcmp(m, "echo")) rc = mode_echo(argc, argv);
    else if (!strcmp(m, "bytes")) rc = mode_bytes(argc, argv);
    else if (!strcmp(m, "long")) rc = mode_long(argc, argv);
    else if (!strcmp(m, "split")) rc = mode_split();
    else if (!strcmp(m, "fail")) rc = mode_fail(argc, argv);
    else if (!strcmp(m, "open")) rc = mode_open(argc, argv);
    else if (!strcmp(m, "badfd")) rc = mode_badfd();
    else if (!strcmp(m, "divide")) rc = mode_divide(argc, argv);
    else if (!strcmp(m, "abort")) { fflush(stdout); abort(); }
    else rc = usage();
    if (fflush(stdout) != 0) return 121;
    return rc;
}
