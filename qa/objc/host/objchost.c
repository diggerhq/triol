/* R05 host harness (original, Apache-2.0).
 *
 * A static aarch64-linux program, run under qemu-aarch64, that loads an arm64
 * macOS libobjc.A.dylib and a test image (both Mach-O, chained fixups) into
 * one address space, binds them by name, runs libobjc's _objc_init and then
 * the test image's tobjc_run(name).
 *
 * It stands in for what a Darwin process would provide and Tirol does not yet
 * have merged (L02 dyld notifier, L06 locks, L07 malloc, L09 blocks, libc).
 * Each stand-in is listed in qa/objc/README.md under Stubs. It does not look
 * inside libobjc: it only uses the dylib's load commands, exports and imports.
 *
 * Two mechanical rewrites of libobjc's text, both forced by running at
 * Linux EL0 under qemu-user, are counted and reported on stderr:
 *   mrs Xt, TPIDRRO_EL0  ->  mrs Xt, TPIDR_EL0   (the TSD base; EL0 cannot
 *                                                 set TPIDRRO_EL0 on Linux)
 *   svc #0x80            ->  brk #0x80           (a Darwin BSD call; the
 *                                                 SIGTRAP handler decodes it)
 *
 * Outcomes on stdout, after whatever the test printed:
 *   T0 UNSUPPORTED 1 <what>   abort_with_payload from libobjc (what = payload),
 *                             an unknown BSD call (bsd_<n>), or a call into an
 *                             import nobody provides (host_<name>)
 *   T0 FAULT 1 <SIG>          SIGSEGV, SIGBUS, SIGILL or an abort
 * Exit status: the test's return value, 2 unsupported, 3 fault, 4 harness. */
#include <stdarg.h>
#include <stddef.h>
#include <stdint.h>

typedef uint64_t u64; typedef uint32_t u32; typedef uint16_t u16; typedef uint8_t u8;

/* ---------- Linux system calls ---------- */
static long sys6(long n, long a, long b, long c, long d, long e, long f) {
    register long x8 __asm__("x8") = n;
    register long x0 __asm__("x0") = a; register long x1 __asm__("x1") = b;
    register long x2 __asm__("x2") = c; register long x3 __asm__("x3") = d;
    register long x4 __asm__("x4") = e; register long x5 __asm__("x5") = f;
    __asm__ __volatile__("svc #0" : "+r"(x0) : "r"(x8), "r"(x1), "r"(x2), "r"(x3), "r"(x4), "r"(x5)
                         : "memory", "cc");
    return x0;
}
#define SYS_openat 56
#define SYS_close 57
#define SYS_lseek 62
#define SYS_read 63
#define SYS_write 64
#define SYS_exit_group 94
#define SYS_rt_sigaction 134
#define SYS_getpid 172
#define SYS_mmap 222
#define SYS_mprotect 226

static __attribute__((noreturn)) void hexit(int code) {
    for (;;) sys6(SYS_exit_group, code, 0, 0, 0, 0, 0);
}
static long lwrite(int fd, const void *p, size_t n) {
    const char *c = p; size_t done = 0;
    while (done < n) {
        long r = sys6(SYS_write, fd, (long)(c + done), n - done, 0, 0, 0);
        if (r <= 0) return -1;
        done += r;
    }
    return n;
}
#define PROT_RWX 7
#define MAP_PRIVATE 0x02
#define MAP_FIXED 0x10
#define MAP_ANON 0x20
#define MAP_NORESERVE 0x4000
#define MAP_FIXED_NOREPLACE 0x100000
static void *lmmap_fixed(u64 addr, u64 len) {
    long r = sys6(SYS_mmap, addr, len, PROT_RWX, MAP_PRIVATE | MAP_ANON | MAP_FIXED_NOREPLACE | MAP_NORESERVE, -1, 0);
    if (r != (long)addr) return 0;
    return (void *)r;
}

/* qemu-user notices writes to translated code; on hardware this would need
   dc cvau / ic ivau per line. */
static void icache_sync(char *a, char *b) { (void)a; (void)b; __asm__ __volatile__("dsb ish\n isb" ::: "memory"); }

/* ---------- libc: memory and strings (exported to the images too) ---------- */
void *memcpy(void *d, const void *s, size_t n) { u8 *a = d; const u8 *b = s; while (n--) *a++ = *b++; return d; }
void *memmove(void *d, const void *s, size_t n) {
    u8 *a = d; const u8 *b = s;
    if (a < b) while (n--) *a++ = *b++; else { a += n; b += n; while (n--) *--a = *--b; }
    return d;
}
void *memset(void *d, int c, size_t n) { u8 *a = d; while (n--) *a++ = (u8)c; return d; }
void bzero(void *d, size_t n) { memset(d, 0, n); }
int memcmp(const void *x, const void *y, size_t n) {
    const u8 *a = x, *b = y;
    for (; n; n--, a++, b++) if (*a != *b) return *a - *b;
    return 0;
}
size_t strlen(const char *s) { size_t n = 0; while (s[n]) n++; return n; }
int strcmp(const char *a, const char *b) {
    while (*a && *a == *b) { a++; b++; }
    return (u8)*a - (u8)*b;
}
int strncmp(const char *a, const char *b, size_t n) {
    for (; n; n--, a++, b++) { if (*a != *b) return (u8)*a - (u8)*b; if (!*a) return 0; }
    return 0;
}
static int lower(int c) { return c >= 'A' && c <= 'Z' ? c + 32 : c; }
int strcasecmp(const char *a, const char *b) {
    while (*a && lower(*a) == lower(*b)) { a++; b++; }
    return lower((u8)*a) - lower((u8)*b);
}
char *strchr(const char *s, int c) {
    for (;; s++) { if (*s == (char)c) return (char *)s; if (!*s) return 0; }
}
size_t strcspn(const char *s, const char *r) {
    size_t n = 0;
    for (; s[n]; n++) for (const char *p = r; *p; p++) if (s[n] == *p) return n;
    return n;
}
char *strstr(const char *h, const char *n) {
    size_t l = strlen(n);
    for (; *h; h++) if (!strncmp(h, n, l)) return (char *)h;
    return l ? 0 : (char *)h;
}
char *strcat(char *d, const char *s) { char *r = d; d += strlen(d); while ((*d++ = *s++)) continue; return r; }
char *strncpy(char *d, const char *s, size_t n) {
    size_t i = 0;
    for (; i < n && s[i]; i++) d[i] = s[i];
    for (; i < n; i++) d[i] = 0;
    return d;
}
size_t strlcpy(char *d, const char *s, size_t n) {
    size_t l = strlen(s);
    if (n) { size_t c = l < n - 1 ? l : n - 1; memcpy(d, s, c); d[c] = 0; }
    return l;
}
static unsigned long long strtoull_any(const char *s, char **end, int base, int *neg) {
    while (*s == ' ' || *s == '\t' || *s == '\n') s++;
    *neg = 0;
    if (*s == '-' || *s == '+') *neg = *s++ == '-';
    if ((base == 0 || base == 16) && s[0] == '0' && (s[1] == 'x' || s[1] == 'X')) { s += 2; base = 16; }
    else if (base == 0 && s[0] == '0') base = 8;
    else if (base == 0) base = 10;
    unsigned long long v = 0;
    for (;; s++) {
        int d = *s >= '0' && *s <= '9' ? *s - '0' : lower(*s) >= 'a' && lower(*s) <= 'z' ? lower(*s) - 'a' + 10 : 99;
        if (d >= base) break;
        v = v * base + d;
    }
    if (end) *end = (char *)s;
    return v;
}
unsigned long long strtoull(const char *s, char **e, int b) { int n; unsigned long long v = strtoull_any(s, e, b, &n); return n ? -v : v; }
unsigned long strtoul(const char *s, char **e, int b) { return strtoull(s, e, b); }
long strtol(const char *s, char **e, int b) { int n; unsigned long long v = strtoull_any(s, e, b, &n); return n ? -(long)v : (long)v; }

/* ---------- L07 stand-in: malloc (single thread, below the isa limit) ---------- */
#define HEAP_BASE 0x200000000ull
#define HEAP_SIZE 0x40000000ull      /* 1 GiB reserved, touched lazily */
#define VM_BASE   0x300000000ull     /* vm_allocate / vm_remap pages */
#define VM_SIZE   0x10000000ull
#define STUB_BASE 0x3f0000000ull     /* unresolved-import stubs */
#define MAGIC 0x52303548u            /* "R05H" */
static u64 heap_top = HEAP_BASE, vm_top = VM_BASE;
struct hdr { u64 size; u32 magic; u32 cls; };
#define NCLS 64
static struct hdr *freelist[NCLS];   /* sizes 16..1024 step 16 */
static int size_class(u64 n) { return n <= 1024 ? (int)((n + 15) / 16) : -1; }

static void *halloc(u64 n, u64 align) {
    if (n == 0) n = 1;
    n = (n + 15) & ~15ull;
    int c = size_class(n);
    if (align <= 16 && c >= 0 && c < NCLS && freelist[c]) {
        struct hdr *h = freelist[c]; freelist[c] = *(struct hdr **)(h + 1);
        h->magic = MAGIC;
        return memset(h + 1, 0, h->size);
    }
    if (align < 16) align = 16;
    u64 p = (heap_top + sizeof(struct hdr) + align - 1) & ~(align - 1);
    if (p + n > HEAP_BASE + HEAP_SIZE) return 0;
    heap_top = p + n;
    struct hdr *h = (struct hdr *)p - 1;
    h->size = n; h->magic = MAGIC; h->cls = c >= 0 && c < NCLS && align == 16 ? (u32)c : 0xffffffffu;
    return (void *)p;
}
static struct hdr *hdr_of(const void *p) {
    u64 a = (u64)p;
    if (a < HEAP_BASE + sizeof(struct hdr) || a >= heap_top || (a & 15)) return 0;
    struct hdr *h = (struct hdr *)a - 1;
    return h->magic == MAGIC ? h : 0;
}
void *malloc(size_t n) { return halloc(n, 16); }
void *calloc(size_t a, size_t b) { return halloc(a * b, 16); }   /* memory is always zeroed */
size_t malloc_size(const void *p) { struct hdr *h = hdr_of(p); return h ? h->size : 0; }
static __attribute__((noreturn)) void fault(const char *what, const char *detail);
void free(void *p) {
    if (!p) return;
    struct hdr *h = hdr_of(p);
    if (!h) fault("FREE", "free of a pointer malloc did not return");
    h->magic = 0x46524545u;  /* "FREE": a second free faults */
    if (h->cls != 0xffffffffu) { *(struct hdr **)(h + 1) = freelist[h->cls]; freelist[h->cls] = h; }
}
void *realloc(void *p, size_t n) {
    if (!p) return malloc(n);
    u64 old = malloc_size(p);
    void *q = malloc(n);
    if (q) { memcpy(q, p, old < n ? old : n); free(p); }
    return q;
}
void *reallocf(void *p, size_t n) { void *q = realloc(p, n); if (!q) free(p); return q; }
int posix_memalign(void **out, size_t align, size_t n) { *out = halloc(n, align); return *out ? 0 : 12; }
static u64 the_zone[8];
void *malloc_default_zone(void) { return the_zone; }
void *malloc_zone_malloc_with_options(void *z, size_t align, size_t n, u64 opts) {
    (void)z; (void)opts; return halloc(n, align);
}
void op_delete_sized(void *p, size_t n) { (void)n; free(p); }

/* ---------- printf family (Darwin varargs: 8-byte stack slots) ---------- */
struct out { char *buf; size_t cap, len; int fd; };
static void put(struct out *o, char c) {
    if (o->fd >= 0) { lwrite(o->fd, &c, 1); o->len++; return; }
    if (o->len + 1 < o->cap) o->buf[o->len] = c;
    o->len++;
}
static void puts_n(struct out *o, const char *s, long n) { for (long i = 0; i < n; i++) put(o, s[i]); }
static void vformat(struct out *o, const char *f, const u8 *ap) {
#define NEXT() (ap += 8, *(const u64 *)(ap - 8))
    for (; *f; f++) {
        if (*f != '%') { put(o, *f); continue; }
        f++;
        int left = 0, zero = 0, plus = 0, alt = 0, width = 0, prec = -1, lng = 0;
        for (;; f++) {
            if (*f == '-') left = 1; else if (*f == '0') zero = 1; else if (*f == '+') plus = 1;
            else if (*f == '#') alt = 1; else if (*f == ' ') ; else break;
        }
        if (*f == '*') { width = (int)NEXT(); f++; } else while (*f >= '0' && *f <= '9') width = width * 10 + *f++ - '0';
        if (*f == '.') { f++; prec = 0; if (*f == '*') { prec = (int)NEXT(); f++; } else while (*f >= '0' && *f <= '9') prec = prec * 10 + *f++ - '0'; }
        for (;; f++) {
            if (*f == 'l' || *f == 'q' || *f == 'z' || *f == 'j' || *f == 't') lng = 8;
            else if (*f == 'h') { if (!lng) lng = 2; else lng = 1; }
            else break;
        }
        char tmp[72]; char *s = tmp; long n = 0; char conv = *f;
        if (conv == '%') { put(o, '%'); continue; }
        if (conv == 's') {
            s = (char *)NEXT(); if (!s) s = "(null)";
            n = strlen(s); if (prec >= 0 && prec < n) n = prec;
        } else if (conv == 'c') {
            tmp[0] = (char)NEXT(); n = 1;
        } else if (conv == 'd' || conv == 'i' || conv == 'u' || conv == 'x' || conv == 'X' || conv == 'o' || conv == 'p') {
            u64 v = NEXT(); int neg = 0, base = 10;
            if (conv == 'p') { lng = 8; alt = 1; conv = 'x'; }
            if (lng == 0) v = conv == 'd' || conv == 'i' ? (u64)(long)(int)v : (u32)v;
            if (lng == 2) v = conv == 'd' || conv == 'i' ? (u64)(long)(short)v : (u16)v;
            if (lng == 1) v = conv == 'd' || conv == 'i' ? (u64)(long)(signed char)v : (u8)v;
            if ((conv == 'd' || conv == 'i') && (long)v < 0) { neg = 1; v = -v; }
            if (conv == 'x' || conv == 'X') base = 16; if (conv == 'o') base = 8;
            char d[24]; int k = 0;
            do { int r = v % base; d[k++] = r < 10 ? '0' + r : (conv == 'X' ? 'A' : 'a') + r - 10; v /= base; } while (v);
            while (prec >= 0 && k < prec) d[k++] = '0';
            if (neg) tmp[n++] = '-'; else if (plus && (conv == 'd' || conv == 'i')) tmp[n++] = '+';
            if (alt && base == 16) { tmp[n++] = '0'; tmp[n++] = 'x'; }
            if (zero && !left && prec < 0) while (n + k < width) d[k++] = '0';
            while (k) tmp[n++] = d[--k];
        } else if (conv == 'f' || conv == 'g' || conv == 'e') {
            NEXT(); tmp[0] = '?'; n = 1;
        } else { put(o, '%'); put(o, conv); continue; }
        if (!left) for (long i = n; i < width; i++) put(o, ' ');
        puts_n(o, s, n);
        if (left) for (long i = n; i < width; i++) put(o, ' ');
    }
#undef NEXT
}
int h_vprintf(const char *f, const u8 *ap) { struct out o = {0, 0, 0, 1}; vformat(&o, f, ap); return (int)o.len; }
int h_vsnprintf(char *b, size_t n, const char *f, const u8 *ap) {
    struct out o = {b, n, 0, -1}; vformat(&o, f, ap);
    if (n) b[o.len < n ? o.len : n - 1] = 0;
    return (int)o.len;
}
int h_vasprintf(char **ret, const char *f, const u8 *ap) {
    struct out o = {0, 0, 0, -1}; vformat(&o, f, ap);
    char *b = malloc(o.len + 1); if (!b) { *ret = 0; return -1; }
    h_vsnprintf(b, o.len + 1, f, ap); *ret = b; return (int)o.len;
}
int d_printf(const char *, ...); int d_snprintf(char *, size_t, const char *, ...);
int d_asprintf(char **, const char *, ...); void d_verbose_abort(const char *, ...);
int puts(const char *s) { lwrite(1, s, strlen(s)); lwrite(1, "\n", 1); return 1; }
int putchar(int c) { char ch = (char)c; lwrite(1, &ch, 1); return (u8)c; }
/* Harness-internal printing (Linux ABI, so through a packed slot array). */
static void hprint(int fd, const char *f, u64 a, u64 b, u64 c, u64 d) {
    u64 slots[4] = {a, b, c, d}; struct out o = {0, 0, 0, fd}; vformat(&o, f, (const u8 *)slots);
}
static __attribute__((noreturn)) void fault(const char *what, const char *detail) {
    hprint(2, "r05host: %s\n", (u64)detail, 0, 0, 0);
    hprint(1, "T0 FAULT 1 %s\n", (u64)what, 0, 0, 0);
    hexit(3);
}
void h_verbose_abort(const char *f, const u8 *ap) {
    struct out o = {0, 0, 0, 2}; vformat(&o, f, ap); fault("ABORT", "libc++ verbose abort");
}

/* ---------- libc: process, files, misc ---------- */
static int the_errno;
int *__error(void) { return &the_errno; }
static char *empty_env[1];
static char **environ_ptr = empty_env;
char ***NSGetEnviron(void) { return &environ_ptr; }
static const char *progname = "r05test";
u64 stack_chk_guard = 0x5230354775617264ull;
void stack_chk_fail(void) { fault("STACK_CHK", "stack protector tripped"); }
static u64 fake_stderr[32];
static void *stderrp = fake_stderr;
int fileno(void *f) { return f == fake_stderr ? 2 : -1; }
void abort_with_reason(u32 ns, u64 code, const char *reason, u64 flags) {
    (void)ns; (void)code; (void)flags;
    hprint(2, "r05host: abort_with_reason: %s\n", (u64)reason, 0, 0, 0);
    hprint(1, "T0 FAULT 1 ABORT\n", 0, 0, 0, 0);
    hexit(3);
}
void d_exit(int c) { hexit(c); }
static u64 rng = 0x9e3779b97f4a7c15ull;
static u64 xs(void) { rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17; return rng; }
void arc4random_buf(void *p, size_t n) { u8 *b = p; while (n--) *b++ = (u8)xs(); }
u32 arc4random_uniform(u32 n) { return n ? (u32)(xs() % n) : 0; }
int backtrace(void **a, int n) { (void)a; (void)n; return 0; }
char **backtrace_symbols(void *const *a, int n) { (void)a; (void)n; return 0; }
void backtrace_symbols_fd(void *const *a, int n, int fd) { (void)a; (void)n; (void)fd; }
int d_close(int fd) { (void)fd; return 0; }
int d_fail(void) { the_errno = 2; return -1; }   /* open, fstat, lstat, pread, ftruncate */
int d_fsync(int fd) { (void)fd; return 0; }
char *getenv(const char *n) { (void)n; return 0; }
u32 geteuid(void) { return 501; }
int getpid(void) { return 4242; }
int issetugid(void) { return 0; }
int nanosleep(const void *a, void *b) { (void)a; (void)b; return 0; }
char *strdup(const char *s) { size_t n = strlen(s) + 1; char *d = malloc(n); return d ? memcpy(d, s, n) : 0; }
char *strerror(int e) { (void)e; return "error"; }
long d_write(int fd, const void *p, size_t n) { return lwrite(fd == 2 ? 2 : fd, p, n); }

/* ---------- L06 stand-in: locks and pthread (one thread) ---------- */
static u64 tsd[256] __attribute__((aligned(16)));
#define THREAD_PORT 0x103
void os_unfair_lock_lock(u32 *l) {
    if (*l) fault("DEADLOCK", "os_unfair_lock_lock on a held lock (single thread)");
    *l = THREAD_PORT;
}
int os_unfair_lock_trylock(u32 *l) { if (*l) return 0; *l = THREAD_PORT; return 1; }
void os_unfair_lock_unlock(u32 *l) {
    if (*l != THREAD_PORT) fault("LOCK", "os_unfair_lock_unlock of a lock not held");
    *l = 0;
}
int pthread_key_init_np(int key, void (*dtor)(void *)) { (void)key; (void)dtor; return 0; }
int pthread_is_threaded_np(void) { return 0; }
int pthread_getname_np(void *t, char *b, size_t n) { (void)t; if (n) b[0] = 0; return 0; }
int pthread_setname_np(const char *n) { (void)n; return 0; }

/* ---------- K mach stand-in ---------- */
u32 mach_task_self_ = 0x203;
const char *mach_error_string(int e) { (void)e; return "mach error"; }
static u64 vm_take(u64 size, u64 mask) {
    u64 a = (vm_top + mask) & ~mask;
    a = (a + 0x3fff) & ~0x3fffull;
    size = (size + 0x3fff) & ~0x3fffull;
    if (a + size > VM_BASE + VM_SIZE || !lmmap_fixed(a, size)) return 0;
    vm_top = a + size;
    return a;
}
int vm_allocate(u32 task, u64 *addr, u64 size, int flags) {
    (void)task;
    if (!(flags & 1)) return 3;                 /* only VM_FLAGS_ANYWHERE */
    u64 a = vm_take(size, 0); if (!a) return 3;
    *addr = a; return 0;
}
/* Copy semantics: the new range holds a copy of the source, read-write-execute. */
int vm_remap(u32 tt, u64 *addr, u64 size, u64 mask, int flags, u32 st, u64 src, int copy,
             int *cur, int *max, int inherit) {
    (void)tt; (void)st; (void)copy; (void)inherit;
    if (!(flags & 1)) return 3;
    u64 a = vm_take(size, mask); if (!a) return 3;
    memcpy((void *)a, (void *)src, size);
    icache_sync((char *)a, (char *)a + size);
    *addr = a; *cur = 7; *max = 7; return 0;
}
int task_restartable_ranges_register(u32 t, void *r, int n) { (void)t; (void)r; (void)n; return 0; }
int task_restartable_ranges_synchronize(u32 t) { (void)t; return 0; }

/* ---------- libc++abi: what _objc_init needs before any exception ---------- */
static void *terminate_handler;
void *set_terminate(void *h) { void *o = terminate_handler; terminate_handler = h; return o; }

/* ---------- L09 stand-in: blocks (public Block ABI, no __block byref) ---------- */
struct bdesc { u64 reserved, size; void (*copy)(void *, const void *); void (*dispose)(const void *); };
struct block { void *isa; int flags; int reserved; void *invoke; struct bdesc *desc; };
#define B_REFMASK 0xfffe
#define B_NEEDS_FREE (1 << 24)
#define B_COPY_DISPOSE (1 << 25)
#define B_GLOBAL (1 << 28)
void *NSConcreteGlobalBlock[32], *NSConcreteStackBlock[32], *NSConcreteMallocBlock[32];
static void *(*objc_retain_fn)(void *);
static void (*objc_release_fn)(void *);
void *Block_copy(const void *arg) {
    struct block *b = (struct block *)arg;
    if (!b) return 0;
    if (b->flags & B_GLOBAL) return b;
    if (b->flags & B_NEEDS_FREE) { b->flags += 2; return b; }
    struct block *n = malloc(b->desc->size);
    memcpy(n, b, b->desc->size);
    n->isa = NSConcreteMallocBlock;
    n->flags = (b->flags & ~B_REFMASK) | B_NEEDS_FREE | 2;
    if (b->flags & B_COPY_DISPOSE) b->desc->copy(n, b);
    return n;
}
void Block_release(const void *arg) {
    struct block *b = (struct block *)arg;
    if (!b || !(b->flags & B_NEEDS_FREE)) return;
    b->flags -= 2;
    if (b->flags & B_REFMASK) return;
    if (b->flags & B_COPY_DISPOSE) b->desc->dispose(b);
    free(b);
}
void Block_object_assign(void *dst, const void *obj, int flags) {
    switch (flags & 0xff) {
    case 3: *(void **)dst = objc_retain_fn ? objc_retain_fn((void *)obj) : (void *)obj; return;
    case 7: *(void **)dst = Block_copy(obj); return;
    case 128 | 3: case 128 | 7: *(const void **)dst = obj; return;   /* __weak / __unretained */
    }
    fault("BLOCK", "Block_object_assign: __block byref not in the stand-in");
}
void Block_object_dispose(const void *obj, int flags) {
    switch (flags & 0xff) {
    case 3: if (objc_release_fn) objc_release_fn((void *)obj); return;
    case 7: Block_release(obj); return;
    case 128 | 3: case 128 | 7: return;
    }
    fault("BLOCK", "Block_object_dispose: __block byref not in the stand-in");
}

/* ---------- Mach-O images ---------- */
struct image {
    const char *path;          /* the install path dyld would report */
    u8 *file; u64 file_size;
    u64 load;                  /* address of the mach header */
    u64 text_vmaddr, size;
    const u8 *trie; u32 trie_size;
    u32 fixups_off, fixups_size;
    u32 nsegs; u64 seg_vmaddr[16], seg_vmsize[16];
};
static struct image imgs[2];
static int nimgs;

static u64 uleb(const u8 **p, const u8 *end) {
    u64 v = 0; int s = 0;
    while (*p < end) { u8 b = *(*p)++; v |= (u64)(b & 0x7f) << s; s += 7; if (!(b & 0x80)) break; }
    return v;
}
/* Export trie lookup; returns the image offset or -1. */
static long trie_find(const struct image *im, const char *name) {
    if (!im->trie) return -1;
    const u8 *start = im->trie, *end = im->trie + im->trie_size, *p = start;
    for (;;) {
        u64 term = uleb(&p, end);
        if (!*name) {
            if (!term) return -1;
            u64 flags = uleb(&p, end);
            if (flags & 0x08) return -1;               /* re-export */
            u64 off = uleb(&p, end);
            if (flags & 0x10) (void)uleb(&p, end);     /* stub-and-resolver: keep the stub */
            return (long)off;
        }
        p += term;
        if (p >= end) return -1;
        u8 kids = *p++;
        const u8 *next = 0;
        for (u8 k = 0; k < kids; k++) {
            const char *e = (const char *)p; size_t l = strlen(e);
            p += l + 1;
            u64 child = uleb(&p, end);
            if (!next && !strncmp(name, e, l)) { name += l; next = start + child; }
        }
        if (!next) return -1;
        p = next;
    }
}
static u64 image_export(const struct image *im, const char *name) {
    long off = trie_find(im, name);
    return off < 0 ? 0 : im->load + (u64)off;
}

static u8 *read_file(const char *path, u64 *size) {
    long fd = sys6(SYS_openat, -100, (long)path, 0, 0, 0, 0);
    if (fd < 0) return 0;
    long n = sys6(SYS_lseek, fd, 0, 2, 0, 0, 0);
    sys6(SYS_lseek, fd, 0, 0, 0, 0, 0);
    long r = sys6(SYS_mmap, 0, n + 1, 3, MAP_PRIVATE | MAP_ANON, -1, 0);
    if (n <= 0 || (r < 0 && r > -4096)) return 0;
    u8 *b = (u8 *)r; long got = 0;
    while (got < n) { long k = sys6(SYS_read, fd, (long)(b + got), n - got, 0, 0, 0); if (k <= 0) return 0; got += k; }
    sys6(SYS_close, fd, 0, 0, 0, 0, 0);
    *size = n;
    return b;
}
static __attribute__((noreturn)) void die(const char *m, const char *a) {
    hprint(2, "r05host: %s %s\n", (u64)m, (u64)(a ? a : ""), 0, 0);
    hexit(4);
}
#define RD32(p) (*(const u32 *)(p))
#define RD64(p) (*(const u64 *)(p))

static void load_image(struct image *im, const char *file, const char *install, u64 at) {
    im->file = read_file(file, &im->file_size);
    if (!im->file) die("cannot read", file);
    const u8 *h = im->file;
    if (RD32(h) != 0xfeedfacf || RD32(h + 4) != 0x0100000c) die("not an arm64 Mach-O", file);
    if ((RD32(h + 8) & 0xff) != 0) die("cpusubtype is not arm64 (arm64e?)", file);
    u32 ncmds = RD32(h + 16); const u8 *c = h + 32;
    u64 lo = ~0ull, hi = 0;
    for (u32 i = 0; i < ncmds; i++, c += RD32(c + 4)) {
        u32 cmd = RD32(c);
        if (cmd == 0x19) {
            u64 va = RD64(c + 24), vs = RD64(c + 32);
            if (!strcmp((const char *)c + 8, "__PAGEZERO")) continue;
            if (im->nsegs < 16) { im->seg_vmaddr[im->nsegs] = va; im->seg_vmsize[im->nsegs] = vs; im->nsegs++; }
            if (va < lo) lo = va;
            if (va + vs > hi) hi = va + vs;
            if (!strcmp((const char *)c + 8, "__TEXT")) im->text_vmaddr = va;
        } else if (cmd == 0x80000033) {
            im->trie = h + RD32(c + 8); im->trie_size = RD32(c + 12);
        } else if (cmd == 0x80000034) {
            im->fixups_off = RD32(c + 8); im->fixups_size = RD32(c + 12);
        } else if (cmd == 0x22 || cmd == 0x80000022) {
            die("LC_DYLD_INFO binds are not supported; link with chained fixups:", file);
        }
    }
    im->size = (hi - lo + 0x3fff) & ~0x3fffull;
    im->load = at;
    im->path = install;
    if (!lmmap_fixed(at, im->size)) die("cannot map image at fixed address", file);
    c = h + 32;
    for (u32 i = 0; i < ncmds; i++, c += RD32(c + 4)) {
        if (RD32(c) != 0x19 || !strcmp((const char *)c + 8, "__PAGEZERO")) continue;
        u64 va = RD64(c + 24), fo = RD64(c + 40), fs = RD64(c + 48);
        if (fo + fs > im->file_size) die("segment outside file", file);
        memcpy((void *)(at + va - im->text_vmaddr), h + fo, fs);
    }
}

/* The two text rewrites described at the top; only in S_ATTR_PURE_INSTRUCTIONS sections. */
static void patch_text(struct image *im) {
    const u8 *h = im->file; u32 ncmds = RD32(h + 16); const u8 *c = h + 32;
    u64 tsd = 0, svc = 0;
    for (u32 i = 0; i < ncmds; i++, c += RD32(c + 4)) {
        if (RD32(c) != 0x19) continue;
        u32 nsect = RD32(c + 64); const u8 *s = c + 72;
        for (u32 k = 0; k < nsect; k++, s += 80) {
            if (!(RD32(s + 64) & 0x80000000u)) continue;
            u32 *w = (u32 *)(im->load + RD64(s + 32) - im->text_vmaddr);
            for (u64 j = 0; j < RD64(s + 40) / 4; j++) {
                if ((w[j] & ~31u) == 0xd53bd060u) { w[j] = 0xd53bd040u | (w[j] & 31); tsd++; }
                else if (w[j] == 0xd4001001u) { w[j] = 0xd4201000u; svc++; }
            }
        }
    }
    icache_sync((char *)im->load, (char *)im->load + im->size);
    hprint(2, "r05host: %s: rewrote %u TPIDRRO_EL0 reads, %u svc #0x80\n", (u64)im->path, tsd, svc, 0);
}

/* ---------- symbol table for the stand-ins ---------- */
struct sym { const char *name; void *addr; };
extern char unresolved_tmpl[];
static const struct sym host_syms[] = {
    {"_memcpy", memcpy}, {"_memmove", memmove}, {"_memset", memset}, {"_bzero", bzero}, {"_memcmp", memcmp},
    {"_strlen", strlen}, {"_strcmp", strcmp}, {"_strncmp", strncmp}, {"_strcasecmp", strcasecmp},
    {"_strchr", strchr}, {"_strcspn", strcspn}, {"_strstr", strstr}, {"_strcat", strcat},
    {"_strncpy", strncpy}, {"_strlcpy", strlcpy}, {"_strdup", strdup}, {"_strerror", strerror},
    {"_strtol", strtol}, {"_strtoul", strtoul}, {"_strtoull", strtoull},
    {"_malloc", malloc}, {"_calloc", calloc}, {"_free", free}, {"_realloc", realloc}, {"_reallocf", reallocf},
    {"_malloc_size", malloc_size}, {"_posix_memalign", posix_memalign},
    {"_malloc_default_zone", malloc_default_zone}, {"_malloc_zone_malloc_with_options", malloc_zone_malloc_with_options},
    {"__ZdlPvm", op_delete_sized},
    {"_printf", d_printf}, {"_snprintf", d_snprintf}, {"_asprintf", d_asprintf}, {"_vasprintf", h_vasprintf},
    {"_putchar", putchar}, {"_puts", puts}, {"__ZNSt3__122__libcpp_verbose_abortEPKcz", d_verbose_abort},
    {"___error", __error}, {"__NSGetEnviron", NSGetEnviron}, {"___progname", &progname},
    {"___stack_chk_guard", &stack_chk_guard}, {"___stack_chk_fail", stack_chk_fail},
    {"___stderrp", &stderrp}, {"_fileno", fileno}, {"_abort_with_reason", abort_with_reason},
    {"__Exit", d_exit}, {"_arc4random_buf", arc4random_buf}, {"_arc4random_uniform", arc4random_uniform},
    {"_backtrace", backtrace}, {"_backtrace_symbols", backtrace_symbols}, {"_backtrace_symbols_fd", backtrace_symbols_fd},
    {"_close", d_close}, {"_open", d_fail}, {"_fstat", d_fail}, {"_lstat", d_fail}, {"_pread", d_fail},
    {"_ftruncate", d_fail}, {"_fsync", d_fsync}, {"_getenv", getenv}, {"_geteuid", geteuid},
    {"_getpid", getpid}, {"_issetugid", issetugid}, {"_nanosleep", nanosleep}, {"_write", d_write},
    {"_os_unfair_lock_lock", os_unfair_lock_lock}, {"_os_unfair_lock_trylock", os_unfair_lock_trylock},
    {"_os_unfair_lock_unlock", os_unfair_lock_unlock}, {"_pthread_key_init_np", pthread_key_init_np},
    {"_pthread_is_threaded_np", pthread_is_threaded_np}, {"_pthread_getname_np", pthread_getname_np},
    {"_pthread_setname_np", pthread_setname_np},
    {"_mach_task_self_", &mach_task_self_}, {"_mach_error_string", mach_error_string},
    {"_vm_allocate", vm_allocate}, {"_vm_remap", vm_remap},
    {"_task_restartable_ranges_register", task_restartable_ranges_register},
    {"_task_restartable_ranges_synchronize", task_restartable_ranges_synchronize},
    {"__ZSt13set_terminatePFvvE", set_terminate},
    {"__Block_copy", Block_copy}, {"__Block_release", Block_release},
    {"__Block_object_assign", Block_object_assign}, {"__Block_object_dispose", Block_object_dispose},
    {"__NSConcreteGlobalBlock", NSConcreteGlobalBlock}, {"__NSConcreteStackBlock", NSConcreteStackBlock},
    {"__NSConcreteMallocBlock", NSConcreteMallocBlock},
    {0, 0},
};
/* dyld stand-ins are added below (they need the image table). */
static void *dyld_sym(const char *n);

static u64 stub_top = STUB_BASE;
static u64 unresolved_stub(const char *name) {
    if (stub_top == STUB_BASE && !lmmap_fixed(STUB_BASE, 0x40000)) die("stub page", 0);
    if (stub_top + 16 > STUB_BASE + 0x40000) die("too many unresolved imports", 0);
    u64 a = stub_top; stub_top += 16;
    memcpy((void *)a, unresolved_tmpl, 16);
    *(const char **)(a + 8) = name;
    icache_sync((char *)a, (char *)a + 16);
    return a;
}
static u64 resolve(const char *name, int weak, int *missing) {
    for (int i = 0; i < nimgs; i++) { u64 a = image_export(&imgs[i], name); if (a) return a; }
    for (const struct sym *s = host_syms; s->name; s++) if (!strcmp(s->name, name)) return (u64)s->addr;
    void *d = dyld_sym(name); if (d) return (u64)d;
    if (weak) return 0;
    (*missing)++;
    return unresolved_stub(name);
}

static void apply_fixups(struct image *im) {
    if (!im->fixups_off) die("no LC_DYLD_CHAINED_FIXUPS", im->path);
    const u8 *f = im->file + im->fixups_off;
    u32 starts = RD32(f + 4), imports = RD32(f + 8), symbols = RD32(f + 12);
    u32 nimp = RD32(f + 16), ifmt = RD32(f + 20);
    if (RD32(f + 24) != 0) die("compressed symbol names", im->path);
    if (ifmt < 1 || ifmt > 3) die("chained import format", im->path);
    u64 *targets = malloc(8 * (nimp + 1));
    int missing = 0;
    for (u32 i = 0; i < nimp; i++) {
        u32 w = RD32(f + imports + i * (ifmt == 1 ? 4 : ifmt == 2 ? 8 : 16));
        u64 addend = 0; u32 nameoff, weak;
        if (ifmt == 3) {
            u64 w64 = RD64(f + imports + i * 16);
            weak = (w64 >> 8) & 1; nameoff = (u32)(w64 >> 32); addend = RD64(f + imports + i * 16 + 8);
        } else {
            weak = (w >> 8) & 1; nameoff = w >> 9;
            if (ifmt == 2) addend = (u64)(long)(int)RD32(f + imports + i * 8 + 4);
        }
        const char *name = (const char *)f + symbols + nameoff;
        targets[i] = resolve(name, weak, &missing);
        if (targets[i]) targets[i] += addend;
    }
    const u8 *si = f + starts; u32 nseg = RD32(si);
    u64 slide = im->load - im->text_vmaddr;
    for (u32 s = 0; s < nseg; s++) {
        u32 off = RD32(si + 4 + 4 * s);
        if (!off) continue;
        const u8 *ss = si + off;
        u16 psize = *(const u16 *)(ss + 4), pfmt = *(const u16 *)(ss + 6);
        u64 segoff = RD64(ss + 8); u16 npages = *(const u16 *)(ss + 20);
        if (pfmt != 2 && pfmt != 6) die("chained pointer format (need 2 or 6)", im->path);
        for (u16 p = 0; p < npages; p++) {
            u16 ps = *(const u16 *)(ss + 22 + 2 * p);
            if (ps == 0xffff) continue;
            u64 *loc = (u64 *)(im->load + segoff + (u64)p * psize + ps);
            for (;;) {
                u64 v = *loc, next = (v >> 51) & 0xfff;
                if (v >> 63) {
                    u32 ord = v & 0xffffff; u64 add = (v >> 24) & 0xff;
                    if (ord >= nimp) die("bind ordinal out of range", im->path);
                    *loc = targets[ord] ? targets[ord] + add : 0;
                } else {
                    u64 target = v & 0xfffffffffull, high8 = (v >> 36) & 0xff;
                    *loc = (pfmt == 2 ? target + slide : im->load + target) | (high8 << 56);
                }
                if (!next) break;
                loc += next * 4 / 8;
            }
        }
    }
    free(targets);
    if (missing) hprint(2, "r05host: %s: %u imports bound to UNSUPPORTED stubs\n", (u64)im->path, missing, 0, 0);
}

/* ---------- L02 stand-in: dyld ---------- */
typedef void (*mapped_fn)(unsigned, const char *const *, const void *const *);
typedef void (*init_fn)(const char *, const void *);
static const void *prog_header(void) { return (const void *)imgs[nimgs - 1].load; }
/* As dyld does: at registration, report every mapped image and run the init
   notifier for images already initialised (libobjc itself); the test image's
   init notifier runs later, when its initialisers would (see hmain). libobjc
   attaches categories on the first init notification after registration. */
static init_fn saved_init;
static void notify_register(mapped_fn m, init_fn i, void *unmapped) {
    (void)unmapped;
    const char *paths[2]; const void *mhs[2];
    for (int k = 0; k < nimgs; k++) { paths[k] = imgs[k].path; mhs[k] = (const void *)imgs[k].load; }
    m((unsigned)nimgs, paths, mhs);
    i(imgs[0].path, (const void *)imgs[0].load);
    saved_init = i;
}
static const struct image *image_of(const void *addr) {
    for (int k = 0; k < nimgs; k++)
        if ((u64)addr >= imgs[k].load && (u64)addr < imgs[k].load + imgs[k].size) return &imgs[k];
    return 0;
}
struct dl_info { const char *fname; void *fbase; const char *sname; void *saddr; };
static int d_dladdr(const void *a, struct dl_info *o) {
    const struct image *im = image_of(a);
    if (!im) return 0;
    o->fname = im->path; o->fbase = (void *)im->load; o->sname = 0; o->saddr = 0;
    return 1;
}
static const void *hdr_containing(const void *a) { const struct image *im = image_of(a); return im ? (void *)im->load : 0; }
static const char *path_containing(const void *a) { const struct image *im = image_of(a); return im ? im->path : 0; }
static void *d_dlopen(const char *p, int m) { (void)p; (void)m; return 0; }
static void *d_dlsym(void *h, const char *n) { (void)h; (void)n; return 0; }
static const char *d_dlerror(void) { return "r05host: no dlopen"; }
static void *dyld_sym(const char *n) {
    static const struct sym t[] = {
        {"__dyld_objc_notify_register", notify_register}, {"__dyld_get_prog_image_header", prog_header},
        {"_dladdr", d_dladdr}, {"_dlopen", d_dlopen}, {"_dlsym", d_dlsym}, {"_dlerror", d_dlerror},
        {"_dyld_image_header_containing_address", hdr_containing},
        {"_dyld_image_path_containing_address", path_containing}, {0, 0}};
    for (const struct sym *s = t; s->name; s++) if (!strcmp(s->name, n)) return s->addr;
    return 0;
}

/* ---------- traps ---------- */
struct ksigaction { void *handler; u64 flags; void *restorer; u64 mask; };
struct sigctx { u64 fault_address; u64 regs[31]; u64 sp, pc, pstate; };
struct ucontext { u64 flags; void *link; u64 ss[3]; u64 sigmask; u8 pad[120]; struct sigctx mc __attribute__((aligned(16))); };
static void print_what(const char *prefix, const char *s, u64 n) {
    char w[33]; u64 k = 0;
    while (*prefix && k < 32) w[k++] = *prefix++;
    for (u64 i = 0; i < n && s[i] && k < 32; i++) {
        char c = lower(s[i]);
        w[k++] = (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') ? c : '_';
    }
    w[k] = 0;
    hprint(1, "T0 UNSUPPORTED 1 %s\n", (u64)w, 0, 0, 0);
}
static void where(u64 pc) {
    const struct image *im = image_of((void *)pc);
    if (im) hprint(2, "r05host: pc %s+0x%lx\n", (u64)im->path, pc - im->load, 0, 0);
    else hprint(2, "r05host: pc 0x%lx\n", pc, 0, 0, 0);
}
static void on_signal(int sig, void *info, struct ucontext *uc) {
    (void)info;
    struct sigctx *m = &uc->mc;
    u32 insn = *(const u32 *)m->pc;
    if (sig == 5 && insn == 0xd4201000u) {            /* rewritten svc #0x80 */
        if (m->regs[16] == 521) {                     /* abort_with_payload(ns, code, payload, len, reason, flags) */
            hprint(2, "r05host: abort_with_payload ns %lu code 0x%lx\n", m->regs[0], m->regs[1], 0, 0);
            where(m->pc);
            print_what("", (const char *)m->regs[2], m->regs[3]);
        } else {
            char b[24]; u64 v = m->regs[16]; int k = 0; char d[20]; int j = 0;
            do { d[j++] = '0' + v % 10; v /= 10; } while (v);
            b[k++] = 'b'; b[k++] = 's'; b[k++] = 'd'; b[k++] = '_'; while (j) b[k++] = d[--j]; b[k] = 0;
            where(m->pc);
            hprint(1, "T0 UNSUPPORTED 1 %s\n", (u64)b, 0, 0, 0);
        }
        hexit(2);
    }
    if (sig == 5 && insn == 0xd4201020u) {            /* brk #0x81: unresolved import */
        const char *n = (const char *)m->regs[9];
        hprint(2, "r05host: call to unprovided import %s from lr ", (u64)n, 0, 0, 0);
        where(m->regs[30]);
        if (*n == '_') n++;
        print_what("host_", n, 32);
        hexit(2);
    }
    const char *names[] = {[4] = "SIGILL", [5] = "SIGTRAP", [7] = "SIGBUS", [8] = "SIGFPE", [11] = "SIGSEGV"};
    hprint(2, "r05host: signal %u addr 0x%lx lr 0x%lx\n", sig, m->fault_address, m->regs[30], 0);
    where(m->pc);
    hprint(1, "T0 FAULT 1 %s\n", (u64)(sig < 12 && names[sig] ? names[sig] : "SIGNAL"), 0, 0, 0);
    hexit(3);
}

/* ---------- main ---------- */
#define LIBOBJC_AT 0x100000000ull
#define TEST_AT    0x140000000ull
int hmain(u64 *sp) {
    int argc = (int)sp[0]; char **argv = (char **)(sp + 1);
    if (argc != 4) die("usage: objchost LIBOBJC TEST_IMAGE TEST_NAME", 0);
    static u8 altstack[65536] __attribute__((aligned(16)));
    u64 ss[3] = {(u64)altstack, 0, sizeof altstack};
    sys6(132, (long)ss, 0, 0, 0, 0, 0);                   /* sigaltstack */
    int sigs[] = {4, 5, 7, 8, 11};
    for (int i = 0; i < 5; i++) {
        struct ksigaction sa = {(void *)on_signal, 4 | 0x08000000 /* SA_SIGINFO|SA_ONSTACK */, 0, 0};
        sys6(SYS_rt_sigaction, sigs[i], (long)&sa, 0, 8, 0, 0);
    }
    if (!lmmap_fixed(HEAP_BASE, HEAP_SIZE)) die("cannot reserve heap", 0);
    tsd[3] = THREAD_PORT;
    __asm__ __volatile__("msr tpidr_el0, %0" :: "r"(tsd));
    load_image(&imgs[0], argv[1], "/usr/lib/libobjc.A.dylib", LIBOBJC_AT); nimgs = 1;
    load_image(&imgs[1], argv[2], "/tirol/r05/objc-tests", TEST_AT); nimgs = 2;
    patch_text(&imgs[0]);
    apply_fixups(&imgs[0]);
    apply_fixups(&imgs[1]);
    objc_retain_fn = (void *)image_export(&imgs[0], "_objc_retain");
    objc_release_fn = (void *)image_export(&imgs[0], "_objc_release");
    void (*objc_init)(void) = (void *)image_export(&imgs[0], "__objc_init");
    int (*run)(const char *) = (void *)image_export(&imgs[1], "_tobjc_run");
    if (!objc_init) die("libobjc exports no _objc_init", 0);
    if (!run) die("test image exports no tobjc_run", 0);
    objc_init();
    if (!saved_init) die("libobjc did not register with dyld", 0);
    saved_init(imgs[1].path, (const void *)imgs[1].load);
    return run(argv[3]);
}
