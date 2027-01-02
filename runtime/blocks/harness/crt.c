/* EL0 runtime for the L09 guest run. Original, Apache-2.0. Test configuration, not part
 * of the library.
 *
 * Stands in for libsystem_malloc and libsystem_c: a checking allocator (every block has a
 * header with a magic word; free poisons the payload with 0xdd and never reuses it, so a
 * use after free or a double free is visible), write (4), getpid (20), kill (37), exit (1)
 * over the Darwin trap convention (svc #0x80, x16 = number). */
#include "tinyio.h"

static long trap(long n, long a0, long a1, long a2) {
    register long x0 __asm__("x0") = a0;
    register long x1 __asm__("x1") = a1;
    register long x2 __asm__("x2") = a2;
    register long x16 __asm__("x16") = n;
    __asm__ volatile("svc #0x80" : "+r"(x0), "+r"(x1), "+r"(x2) : "r"(x16) : "memory", "cc");
    return x0;
}

long write(int fd, const void *buf, size_t n) { return trap(4, fd, (long)buf, (long)n); }
int getpid(void) { return (int)trap(20, 0, 0, 0); }
__attribute__((noreturn)) void exit(int status) {
    trap(1, status, 0, 0);
    for (;;) __asm__ volatile("brk #1");
}
__attribute__((noreturn)) void abort(void) {
    trap(37, getpid(), 6, 0); /* kill(getpid(), SIGABRT) */
    for (;;) __asm__ volatile("brk #1");
}

/* ---- checking allocator: 96 KiB arena, 16-byte aligned, no reuse */
#define ARENA (96 * 1024)
#define LIVE 0x4c09a11cUL
#define DEAD 0x4c09dea0UL
struct hdr { unsigned long magic, size; };
static unsigned char arena[ARENA] __attribute__((aligned(16)));
static unsigned long used;
static long live;

static void die(const char *what, void *p) {
    printf("harness: %s %p\n", what, p);
    abort();
}
void *malloc(size_t n) {
    unsigned long need = sizeof(struct hdr) + ((n + 15) & ~15UL);
    if (used + need > ARENA)
        return 0;
    struct hdr *h = (struct hdr *)(arena + used);
    used += need;
    h->magic = LIVE;
    h->size = n;
    live++;
    return h + 1;
}
void free(void *p) {
    if (!p)
        return;
    struct hdr *h = (struct hdr *)p - 1;
    if ((unsigned char *)h < arena || (unsigned char *)h >= arena + used)
        die("free of a pointer not from malloc", p);
    if (h->magic == DEAD)
        die("double free", p);
    if (h->magic != LIVE)
        die("free of a corrupt block", p);
    h->magic = DEAD;
    memset(p, 0xdd, h->size);
    live--;
}
long harness_live_allocations(void) { return live; }

/* ---- minimal printf: %d %u %x %s %p %c %%, with l/z length modifiers */
static char obuf[256];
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
int strcmp(const char *a, const char *b) { while (*a && *a == *b) { a++; b++; } return (unsigned char)*a - (unsigned char)*b; }

int blocks_entry(void);
int objects_entry(void);
int unsupported_entry(void);

/* Entry: x0 = test number (the launch), sp set by the kernel. */
__attribute__((noreturn)) void guest_main(long which) {
    int r = 1;
    switch (which) {
    case 1: r = blocks_entry(); break;
    case 2: r = objects_entry(); break;
    case 3: r = unsupported_entry(); break;
    }
    exit(r);
}
