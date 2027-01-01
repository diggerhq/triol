// Original public test caller. No SDK or host libc.
extern int open(const char *, int, ...);
extern int __open(const char *, int, int);
extern long read(int, void *, unsigned long);
extern int close(int);
extern long write(int, const void *, unsigned long);
extern int *__error(void);
extern int printf(const char *, ...);
extern void *__stderrp;
extern int fprintf(void *, const char *, ...);
extern long c06_pid_seen(void);
extern void abort(void);
#define errno (*__error())
#define CHECK(expr) do { if (!(expr)) return __LINE__; } while (0)

int main(void) {
    unsigned char buf[4096];
    if (c06_pid_seen() == 3) {
        CHECK(open("data.bin", 0) == 3);
        return 37;
    }
#if defined(STDIN_READER)
    CHECK(read(0, (void *)1, 0) == 0);
    CHECK(read(0, (void *)1, 3) == -1 && errno == 14);
    CHECK(read(0, buf, 3) == 3);
    CHECK(read(0, buf + 3, sizeof buf - 3) == 5);
    CHECK(read(0, buf, 1) == 0 && read(0, buf, 1) == 0);
    CHECK(write(1, buf, 8) == 8);
    CHECK(close(0) == 0);
    CHECK(read(0, buf, 1) == -1 && errno == 9);
    CHECK(open("data.bin", 0) == 0);
    CHECK(read(0, buf, 2) == 2 && buf[0] == 0 && buf[1] == 1);
    return 0;
#elif defined(STDIN_IGNORE)
    return write(1, "\n", 1) == 1 ? 0 : 1;
#elif defined(BADFD)
    CHECK(close(9) == -1);
    errno = 0;
    long w = write(9, "x", 1);
    int e = errno;
    printf("write %zd errno %d %s\n", w, e, e == 9 ? "EBADF" : "other");
    return e == 9 ? 4 : 5;
#elif defined(MISSING)
    CHECK(open("missing.txt", 0) == -1);
    fprintf(__stderrp, "open missing.txt: errno %d:", errno);
    return 2;
#elif defined(DIRECTORY)
    int fd = open(".", 0);
    CHECK(fd == 3 && read(fd, buf, sizeof buf) == -1);
    fprintf(__stderrp, "read .: errno %d:", errno);
    CHECK(close(fd) == 0);
    return 2;
#else
    errno = 42;
    int fd = open("data.bin", 0);
    CHECK(fd == 3 && errno == 42);
#ifdef SIGNAL
    abort();
#elif defined(FAULT)
    __builtin_trap();
#endif
    CHECK(read(fd, (void *)1, 1) == -1 && errno == 14);
    CHECK(read(fd, (void *)"readonly", 1) == -1 && errno == 14);
    CHECK(read(fd, (void *)1, 0) == 0);
    unsigned hash = 2166136261u;
    unsigned long total = 0;
    for (int part = 0; part < 2; part++) {
        long n = read(fd, buf, part ? sizeof buf : 17);
        CHECK(n == (part ? 751 : 17));
        for (long i = 0; i < n; i++) hash = (hash ^ buf[i]) * 16777619u;
#ifdef EXACT
        CHECK(write(1, buf, n) == n);
#endif
        total += n;
    }
    CHECK(read(fd, buf, sizeof buf) == 0);
    CHECK(close(fd) == 0);
    CHECK(read(fd, buf, 1) == -1 && errno == 9);
    CHECK(close(fd) == -1 && errno == 9);
    CHECK(write(fd, "x", 1) == -1 && errno == 9);
    CHECK(open((const char *)1, 0) == -1 && errno == 14);
    CHECK(__open("./data.bin", 0, 0) == fd);
    CHECK(write(fd, "x", 1) == -1 && errno == 9);
    CHECK(close(2) == 0 && open("data.bin", 0) == 2);
    CHECK(write(2, "x", 1) == -1 && errno == 9);
#ifndef EXACT
    printf("size %lu fnv1a32 %08x\n", total, hash);
#endif
    return 0; // intentionally leave files open for teardown
#endif
}
