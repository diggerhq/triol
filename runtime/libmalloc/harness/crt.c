/* EL0 runtime for the L07 guest run. Original, Apache-2.0.
 *
 * Supplies what libmalloc imports, over the Darwin trap convention (svc #0x80, x16 =
 * number; Mach traps negative, BSD positive): mach_task_self_ from task_self_trap (-28),
 * mach_vm_allocate/deallocate through the kernelrpc traps (-10, -12) that K02 serves,
 * write (4), getpid (20), kill (37) and exit (1). Libsyscall takes the same kernelrpc
 * fast path for mach_vm_allocate; the MIG fallback (L04) is not needed here.
 * Not part of the library: this is test configuration. */
#include "malloc.h"
#include "tinyio.h"

static long trap(long n, long a0, long a1, long a2, long a3) {
    register long x0 __asm__("x0") = a0;
    register long x1 __asm__("x1") = a1;
    register long x2 __asm__("x2") = a2;
    register long x3 __asm__("x3") = a3;
    register long x16 __asm__("x16") = n;
    __asm__ volatile("svc #0x80" : "+r"(x0), "+r"(x1), "+r"(x2), "+r"(x3) : "r"(x16) : "memory", "cc");
    return x0;
}

unsigned mach_task_self_;
static int err_no;
static const char *progname = "l07";

int *__error(void) { return &err_no; }
kern_return_t mach_vm_allocate(unsigned task, uint64_t *addr, uint64_t size, int flags) {
    return (kern_return_t)trap(-10, task, (long)addr, (long)size, flags);
}
kern_return_t mach_vm_deallocate(unsigned task, uint64_t addr, uint64_t size) {
    return (kern_return_t)trap(-12, task, (long)addr, (long)size, 0);
}
long write(int fd, const void *buf, size_t n) { return trap(4, fd, (long)buf, (long)n, 0); }
int getpid(void) { return (int)trap(20, 0, 0, 0, 0); }
const char *getprogname(void) { return progname; }
__attribute__((noreturn)) void exit(int status) {
    trap(1, status, 0, 0, 0);
    for (;;) __asm__ volatile("brk #1");
}
__attribute__((noreturn)) void abort(void) {
    trap(37, getpid(), 6, 1, 0); /* kill(getpid(), SIGABRT, posix) */
    for (;;) __asm__ volatile("brk #1");
}

/* ---- minimal printf: %d %u %x %s %p %c %%, with l/z/ll length modifiers */
static char obuf[512];
static unsigned on;
static void flush(void) { if (on) write(1, obuf, on); on = 0; }
static void put(char c) { if (on == sizeof obuf) flush(); obuf[on++] = c; if (c == '\n') flush(); }
static void num(unsigned long long v, unsigned base, int neg) {
    char t[24]; int i = 0;
    if (neg) put('-');
    do { t[i++] = "0123456789abcdef"[v % base]; v /= base; } while (v);
    while (i) put(t[--i]);
}
int printf(const char *f, ...) {
    __builtin_va_list ap;
    __builtin_va_start(ap, f);
    for (; *f; f++) {
        if (*f != '%') { put(*f); continue; }
        int l = 0;
        while (*++f == 'l' || *f == 'z') l = 1;
        switch (*f) {
        case 'd': { long long v = l ? __builtin_va_arg(ap, long) : __builtin_va_arg(ap, int);
                    num(v < 0 ? -(unsigned long long)v : (unsigned long long)v, 10, v < 0); break; }
        case 'u': num(l ? __builtin_va_arg(ap, unsigned long) : __builtin_va_arg(ap, unsigned), 10, 0); break;
        case 'x': num(l ? __builtin_va_arg(ap, unsigned long) : __builtin_va_arg(ap, unsigned), 16, 0); break;
        case 'p': put('0'); put('x'); num((unsigned long)__builtin_va_arg(ap, void *), 16, 0); break;
        case 's': { const char *s = __builtin_va_arg(ap, const char *); if (!s) s = "(null)"; while (*s) put(*s++); break; }
        case 'c': put((char)__builtin_va_arg(ap, int)); break;
        default: put('%'); put(*f);
        }
    }
    __builtin_va_end(ap);
    flush();
    return 0;
}
void *memset(void *d, int c, size_t n) { volatile unsigned char *p = d; while (n--) *p++ = (unsigned char)c; return d; }
void *memcpy(void *d, const void *s, size_t n) { volatile unsigned char *p = d; const unsigned char *q = s; while (n--) *p++ = *q++; return d; }
int memcmp(const void *a, const void *b, size_t n) {
    const unsigned char *p = a, *q = b;
    for (; n; n--, p++, q++) if (*p != *q) return *p - *q;
    return 0;
}
int strcmp(const char *a, const char *b) { while (*a && *a == *b) { a++; b++; } return (unsigned char)*a - (unsigned char)*b; }

int zones_entry(void);
int wrongzone_entry(void);
int unsupported_entry(void);
int doublefree_entry(void);

/* Entry: x0 = test number (the launch), sp set by the kernel. */
__attribute__((noreturn)) void guest_main(long which) {
    mach_task_self_ = (unsigned)trap(-28, 0, 0, 0, 0);
    int r = 1;
    switch (which) {
    case 1: progname = "zones"; r = zones_entry(); break;
    case 2: progname = "wrongzone"; r = wrongzone_entry(); break;
    case 3: progname = "unsupported"; r = unsupported_entry(); break;
    case 4: progname = "doublefree"; r = doublefree_entry(); break;
    }
    exit(r);
}
