// Original freestanding client of the public C01 output surface.
typedef unsigned long size_t;
typedef struct opaque FILE;
extern FILE *__stdoutp, *__stderrp;
extern int fputs(const char *, FILE *), putchar(int), fflush(FILE *);
extern size_t fwrite(const void *, size_t, size_t, FILE *);
extern int printf(const char *, ...), fprintf(FILE *, const char *, ...);
extern int *__error(void);
extern unsigned long initial_guard(void), __stack_chk_guard;
#define CHECK(x) do { if (!(x)) return 120; } while (0)

int main(int argc, char **argv) {
    CHECK(argc >= 2 && initial_guard() && initial_guard() == __stack_chk_guard);
    FILE *out = __stdoutp, *err = __stderrp;
    CHECK(out && err && out != err);
    int *error = __error();
    *error = 42;
    switch (argv[1][0]) {
    case 'e':
        for (int i = 2; i < argc; ++i) {
            if (i > 2) CHECK(putchar(' ') == ' ');
            CHECK(fputs(argv[i], out) >= 0);
        }
        CHECK(putchar('\n') == '\n');
        break;
    case 'b':
        for (int i = 2; i < argc; ++i) {
            const unsigned char *p = (const unsigned char *)argv[i];
            size_t n = 0, cp = 0;
            while (p[n]) cp += (p[n++] & 192) != 128;
            CHECK(printf("arg %d len %zu cp %zu hex ", i - 2, n, cp) > 0);
            for (size_t j = 0; j < n; ++j) CHECK(printf("%02x", (unsigned)p[j]) == 2);
            CHECK(putchar('\n') == '\n');
        }
        break;
    case 'f':
        CHECK(argc == 4 && fprintf(err, "%s\n", argv[3]) == 5);
        break;
    case 'l': {
        static const char line[] = "tirol-c01 0123456789 abcdefghijklmnopqrstuvwxyz ABCDEFGHIJKLM\n";
        size_t left = 0;
        CHECK(argc == 3);
        for (char *p = argv[2]; *p; ++p) left = left * 10 + (*p - '0');
        while (left) {
            size_t n = left < sizeof line - 1 ? left : sizeof line - 1;
            CHECK(fwrite(line, 1, n, out) == n);
            left -= n;
        }
        break;
    }
    case 'm':
        CHECK(printf("%zd %d %lu %08x", -1L, -2, 123UL, 15U) == 18);
        CHECK(fprintf(err, "%s:%d", "oops", 9) == 6);
        CHECK(fwrite("a\0bcde", 2, 3, out) == 3);
        CHECK(putchar(511) == 255);
        break;
    case 'p':
        CHECK(fwrite("abcdef", 2, 3, out) == 1 && *error == 9);
        CHECK(fputs("x", err) == -1 && putchar('x') == -1);
        CHECK(printf("%d", 5) == -1 && fprintf(err, "x") == -1 && *error == 9);
        return 0;
    case 'z':
        CHECK(fwrite("", 0, 1, out) == 0 && *error == 42);
        CHECK(fwrite("", 2, ~0UL, out) == 0 && *error == 84);
        CHECK(fputs("x", out) == -1 && *error == 5);
        return 0;
    case 'u': return printf("%f", 1.0);
    case 'i': return fflush((FILE *)&argc);
    default: return 119;
    }
    CHECK(!fflush(out) && !fflush(err) && !fflush(0) && *error == 42);
    return 0;
}
