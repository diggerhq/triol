/* L06-1 host vectors. Apache-2.0, original code.
 *
 * The library sources compiled for aarch64 Linux (static, freestanding) and linked
 * with tests/sys_fake.c in place of the Darwin system-call layer; run under
 * qemu-aarch64. `host all` runs every value vector and prints one line each,
 * "PASS <name>" or "FAIL <name>: <detail>". `host trap <name>` runs one vector that
 * must end in the library's trap (brk, SIGTRAP); if it returns instead it prints
 * "NOTRAP <name>" and exits 1. tools/check.py compares both against vectors/host.txt. */
#include "../src/platform.h"
#include "fake.h"
#include "linux.h"

/* ---- the library under test ---------------------------------------------------- */
void *memmove(void *, const void *, size_t);
void *memcpy(void *, const void *, size_t);
void bcopy(const void *, void *, size_t);
void *memset(void *, int, size_t);
void bzero(void *, size_t);
void __bzero(void *, size_t);
int memcmp(const void *, const void *, size_t);
int bcmp(const void *, const void *, size_t);
void *memchr(const void *, int, size_t);
void *memccpy(void *, const void *, int, size_t);
void *memmem(const void *, size_t, const void *, size_t);
void memset_pattern4(void *, const void *, size_t);
void memset_pattern8(void *, const void *, size_t);
void memset_pattern16(void *, const void *, size_t);
void *_platform_memmove(void *, const void *, size_t);
void _platform_memset_pattern16(void *, const void *, size_t);
size_t _platform_strlen(const char *);
size_t _platform_strnlen(const char *, size_t);
char *_platform_strchr(const char *, int);
int _platform_strcmp(const char *, const char *);
int _platform_strncmp(const char *, const char *, size_t);
char *_platform_strcpy(char *, const char *);
char *_platform_strncpy(char *, const char *, size_t);
size_t _platform_strlcpy(char *, const char *, size_t);
size_t _platform_strlcat(char *, const char *, size_t);
char *_platform_strstr(const char *, const char *);
int _platform_memcmp(const void *, const void *, size_t);
void *_platform_memchr(const void *, int, size_t);
int ffs(int), ffsl(long), ffsll(long long), fls(int), flsl(long), flsll(long long);

typedef struct { u32 opaque; } lock_t;
void os_unfair_lock_lock(lock_t *);
void os_unfair_lock_lock_with_options(lock_t *, u32);
void os_unfair_lock_unlock(lock_t *);
_Bool os_unfair_lock_trylock(lock_t *);
void os_unfair_lock_assert_owner(const lock_t *);
void os_unfair_lock_assert_not_owner(const lock_t *);
void _os_once(long *, void *, void (*)(void *));
_Bool OSSpinLockTry(i32 *);
void OSSpinLockLock(i32 *);
void OSSpinLockUnlock(i32 *);
i32 OSAtomicAdd32(i32, volatile i32 *);
i32 OSAtomicIncrement32Barrier(volatile i32 *);
i32 OSAtomicDecrement32Barrier(volatile i32 *);
i64 OSAtomicIncrement64(volatile i64 *);
i64 OSAtomicDecrement64(volatile i64 *);
i64 OSAtomicAdd64Barrier(i64, volatile i64 *);
i32 OSAtomicOr32(u32, volatile u32 *);
i32 OSAtomicOr32Orig(u32, volatile u32 *);
i32 OSAtomicAnd32OrigBarrier(u32, volatile u32 *);
i32 OSAtomicXor32(u32, volatile u32 *);
_Bool OSAtomicCompareAndSwapInt(int, int, volatile int *);
_Bool OSAtomicCompareAndSwap64Barrier(i64, i64, volatile i64 *);
_Bool OSAtomicCompareAndSwapPtr(void *, void *, void *volatile *);
_Bool OSAtomicTestAndSet(u32, volatile void *);
_Bool OSAtomicTestAndClearBarrier(u32, volatile void *);
void OSMemoryBarrier(void);
typedef struct { void *opaque1; long opaque2; } __attribute__((aligned(16))) queue_t;
void OSAtomicEnqueue(queue_t *, void *, size_t);
void *OSAtomicDequeue(queue_t *, size_t);

int _setjmp(void *);
void _longjmp(void *, int);
int setjmp(void *);
void longjmp(void *, int);
int sigsetjmp(void *, int);
void siglongjmp(void *, int);
int jmp_probe(void *buf, u64 out[19], void *set, void (*jump)(void *, int), int val, int arg);

typedef void *sstr;
sstr _simple_salloc(void);
int _simple_sappend(sstr, const char *);
int _simple_sprintf(sstr, const char *, ...);
char *_simple_string(sstr);
void _simple_sfree(sstr);
void _simple_dprintf(int, const char *, ...);
const char *_simple_getenv(const char *envp[], const char *);
void _simple_asl_log(int, const char *, const char *);
void _simple_asl_log_prog(int, const char *, const char *, const char *);
sstr _simple_asl_msg_new(void);
void _simple_asl_msg_set(sstr, const char *, const char *);
void _simple_asl_send(sstr);
int __platform_sigaction(int, const void *, void *);
void l06_1_sigtramp(void *, int, int, void *, void *, u64);
struct alloc_slot { long once; void *ptr; };
extern struct alloc_slot _os_alloc_once_table[];
void *_os_alloc_once(struct alloc_slot *, size_t, void (*)(void *));

/* ---- output ---------------------------------------------------------------------- */
static size_t len(const char *s) {
  size_t n = 0;
  while (s[n]) n++;
  return n;
}
static void out(const char *s) { lsys(L_WRITE, 1, (long)s, (long)len(s), 0, 0, 0); }
static void outn(u64 v) {
  char b[24];
  int i = 23;
  b[i] = 0;
  do b[--i] = (char)('0' + v % 10); while (v /= 10);
  out(b + i);
}
static int streq(const char *a, const char *b) {
  while (*a && *a == *b) a++, b++;
  return *a == *b;
}

static const char *fail; /* detail of the first failed check in a vector */
static int fail_line;
#define CHECK(c)                                                                    \
  do {                                                                              \
    if (!(c) && !fail) {                                                            \
      fail = #c;                                                                    \
      fail_line = __LINE__;                                                         \
    }                                                                               \
  } while (0)

/* Reference byte operations and a guarded buffer. */
static u8 A[512], B[512];
static void fill_seq(u8 *p, size_t n, u32 seed) {
  for (size_t i = 0; i < n; i++) p[i] = (u8)(seed * 131 + i * 7 + (i >> 3));
}
static int same(const u8 *a, const u8 *b, size_t n) {
  for (size_t i = 0; i < n; i++)
    if (a[i] != b[i]) return 0;
  return 1;
}
static void ref_move(u8 *d, const u8 *s, size_t n) {
  u8 t[512];
  for (size_t i = 0; i < n; i++) t[i] = s[i];
  for (size_t i = 0; i < n; i++) d[i] = t[i];
}

/* ---- mem* ------------------------------------------------------------------------ */
static void memmove_zero_len(void) {
  fill_seq(A, 64, 1);
  fill_seq(B, 64, 1);
  CHECK(memmove(A + 3, A + 9, 0) == A + 3);
  CHECK(memcpy(A + 5, A + 1, 0) == A + 5);
  CHECK(memmove(0, 0, 0) == 0);
  volatile size_t zero = 0; /* zero lengths on purpose */
  memset(A + 7, 0xaa, zero);
  bzero(A + 7, zero);
  memset_pattern16(A + 7, "0123456789abcdef", 0);
  CHECK(same(A, B, 64));
}

/* dst above src, overlapping: a forward byte copy smears the head over the tail. */
static void overlap(int dst_above) {
  for (size_t n = 0; n <= 80; n++)
    for (size_t shift = 1; shift <= 17; shift++)
      for (size_t off = 0; off < 8; off++) {
        fill_seq(A, 128, (u32)(n + shift));
        fill_seq(B, 128, (u32)(n + shift));
        u8 *s = A + 8 + off + (dst_above ? 0 : shift), *d = A + 8 + off + (dst_above ? shift : 0);
        ref_move(B + (d - A), B + (s - A), n);
        CHECK(memmove(d, s, n) == d);
        CHECK(same(A, B, 128));
      }
}
static void memmove_overlap_dst_above_src(void) { overlap(1); }
static void memmove_overlap_dst_below_src(void) { overlap(0); }

static void memcpy_overlap_is_memmove(void) {
  fill_seq(A, 128, 3);
  fill_seq(B, 128, 3);
  ref_move(B + 13, B + 4, 60);
  memcpy(A + 13, A + 4, 60);
  CHECK(same(A, B, 128));
  ref_move(B + 2, B + 40, 70);
  _platform_memmove(A + 2, A + 40, 70);
  CHECK(same(A, B, 128));
}

static void memcpy_unaligned_heads_tails(void) {
  for (size_t so = 0; so < 16; so++)
    for (size_t doff = 0; doff < 16; doff++)
      for (size_t n = 0; n <= 70; n++) {
        fill_seq(A, 160, (u32)(so + n));
        for (size_t i = 0; i < 160; i++) B[i] = 0xe5;
        memcpy(B + 32 + doff, A + so, n);
        CHECK(same(B + 32 + doff, A + so, n));
        for (size_t i = 0; i < 32 + doff; i++) CHECK(B[i] == 0xe5);
        for (size_t i = 32 + doff + n; i < 160; i++) CHECK(B[i] == 0xe5);
      }
}

static void bcopy_argument_order(void) {
  fill_seq(A, 32, 9);
  for (int i = 0; i < 32; i++) B[i] = 0;
  bcopy(A, B, 32); /* src first */
  CHECK(same(A, B, 32));
  fill_seq(A, 64, 10);
  fill_seq(B, 64, 10);
  ref_move(B + 1, B, 50);
  bcopy(A, A + 1, 50);
  CHECK(same(A, B, 64));
}

static void memset_edges(void) {
  for (size_t off = 0; off < 16; off++)
    for (size_t n = 0; n <= 70; n++) {
      for (size_t i = 0; i < 128; i++) A[i] = 0x5a;
      CHECK(memset(A + 16 + off, 0x1c3, n) == A + 16 + off); /* value is (unsigned char)c */
      for (size_t i = 0; i < 128; i++)
        CHECK(A[i] == ((i >= 16 + off && i < 16 + off + n) ? 0xc3 : 0x5a));
      for (size_t i = 0; i < 128; i++) A[i] = 0x5a;
      (n & 1 ? bzero : __bzero)(A + 16 + off, n);
      for (size_t i = 0; i < 128; i++)
        CHECK(A[i] == ((i >= 16 + off && i < 16 + off + n) ? 0 : 0x5a));
    }
}

static void pattern_check(void (*f)(void *, const void *, size_t), size_t period) {
  static const u8 pat[16] = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16};
  for (size_t off = 0; off < 16; off++)
    for (size_t n = 0; n <= 75; n++) {
      for (size_t i = 0; i < 128; i++) A[i] = 0xee;
      f(A + 16 + off, pat, n);
      for (size_t i = 0; i < 128; i++) {
        int in = i >= 16 + off && i < 16 + off + n;
        CHECK(A[i] == (in ? pat[(i - 16 - off) % period] : 0xee));
      }
    }
}
static void memset_pattern4_partial(void) { pattern_check(memset_pattern4, 4); }
static void memset_pattern8_partial(void) { pattern_check(memset_pattern8, 8); }
static void memset_pattern16_partial(void) {
  pattern_check(memset_pattern16, 16);
  pattern_check(_platform_memset_pattern16, 16);
}

static int sign(int v) { return (v > 0) - (v < 0); }
static void memcmp_sign_and_position(void) {
  CHECK(memcmp(A, B, 0) == 0);
  u8 x[40], y[40];
  for (int i = 0; i < 40; i++) x[i] = y[i] = (u8)i;
  CHECK(memcmp(x, y, 40) == 0);
  for (int p = 0; p < 40; p++) {
    y[p] = 0x80; /* above x[p]: unsigned compare */
    CHECK(sign(memcmp(x, y, 40)) == -1);
    CHECK(sign(memcmp(y, x, 40)) == 1);
    CHECK(sign(_platform_memcmp(y, x, 40)) == 1);
    CHECK(memcmp(x, y, (size_t)p) == 0);
    CHECK(bcmp(x, y, 40) != 0);
    CHECK(bcmp(x, y, (size_t)p) == 0);
    y[p] = (u8)p;
  }
}

static void memchr_memccpy_memmem(void) {
  const char *s = "abcAdefA\0xyz";
  CHECK(memchr(s, 'A', 12) == s + 3);
  CHECK(memchr(s, 0x141, 12) == s + 3); /* (unsigned char)c */
  CHECK(memchr(s, 'x', 8) == 0);
  CHECK(memchr(s, 'x', 12) == s + 9);
  CHECK(memchr(s, 'a', 0) == 0);
  CHECK(_platform_memchr(s, 0, 12) == s + 8);
  char d[16];
  for (int i = 0; i < 16; i++) d[i] = '.';
  CHECK(memccpy(d, s, 'A', 12) == d + 4);
  CHECK(d[3] == 'A' && d[4] == '.');
  CHECK(memccpy(d, s, 'q', 5) == 0);
  CHECK(d[4] == 'd');
  const char *h = "aaabaaabaab";
  CHECK(memmem(h, 11, "aab", 3) == h + 1);
  CHECK(memmem(h, 11, "baab", 4) == h + 7);
  CHECK(memmem(h, 11, "", 0) == h);
  CHECK(memmem(h, 2, "aaa", 3) == 0);
  CHECK(memmem(h, 11, "abc", 3) == 0);
  CHECK(memmem(h + 8, 3, "aab", 3) == h + 8);
}

/* Reads must stop at the end of the data: the next page is PROT_NONE. */
static void page_end_no_overread(void) {
  long p = lsys(L_MMAP, 0, 8192, L_PROT_RW, L_MAP_PRIVATE_ANON, -1, 0);
  CHECK(p > 0 || p < -4096);
  CHECK(lsys(L_MPROTECT, p + 4096, 4096, L_PROT_NONE, 0, 0, 0) == 0);
  if (fail) return;
  char *end = (char *)p + 4096;
  for (int k = 1; k <= 24; k++) {
    char *s = end - k;
    for (int i = 0; i < k - 1; i++) s[i] = 'q';
    s[k - 1] = 0;
    CHECK(_platform_strlen(s) == (size_t)k - 1);
    CHECK(_platform_strnlen(s, 100) == (size_t)k - 1);
    CHECK(_platform_strchr(s, 'z') == 0);
    CHECK(_platform_strchr(s, 0) == s + k - 1);
    CHECK(memchr(s, 'z', (size_t)k) == 0);
    CHECK(memcmp(s, s, (size_t)k) == 0);
    CHECK(_platform_strcmp(s, s) == 0);
    CHECK(memmem(s, (size_t)k, "zz", 2) == 0);
    memmove(end - k, end - k, (size_t)k);
    memset_pattern16(end - k, "0123456789abcdef", (size_t)k);
  }
  lsys(L_MUNMAP, p, 8192, 0, 0, 0, 0);
}

static void platform_strings(void) {
  char b[32];
  CHECK(_platform_strlen("") == 0 && _platform_strlen("hello") == 5);
  CHECK(_platform_strnlen("hello", 3) == 3 && _platform_strnlen("hi", 9) == 2);
  const char *t = "abcb";
  CHECK(_platform_strchr(t, 'b') == t + 1 && _platform_strchr(t, 0x162) == t + 1);
  CHECK(sign(_platform_strcmp("abc", "abd")) == -1 && _platform_strcmp("abc", "abc") == 0);
  CHECK(sign(_platform_strcmp("a\x80", "a\x01")) == 1); /* unsigned */
  CHECK(sign(_platform_strcmp("ab", "abc")) == -1);
  CHECK(_platform_strncmp("abcx", "abcy", 3) == 0 && sign(_platform_strncmp("abcx", "abcy", 4)) == -1);
  CHECK(_platform_strncmp("a", "b", 0) == 0);
  CHECK(_platform_strcpy(b, "copy") == b && streq(b, "copy"));
  for (int i = 0; i < 32; i++) b[i] = 'x';
  CHECK(_platform_strncpy(b, "ab", 6) == b && b[0] == 'a' && b[2] == 0 && b[5] == 0 && b[6] == 'x');
  CHECK(_platform_strncpy(b, "abcdefgh", 3) == b && b[2] == 'c' && b[3] == 0); /* b[3] from before */
  CHECK(_platform_strlcpy(b, "truncate me", 5) == 11 && streq(b, "trun"));
  CHECK(_platform_strlcpy(b, "x", 0) == 1 && b[0] == 't');
  _platform_strlcpy(b, "ab", 32);
  CHECK(_platform_strlcat(b, "cdef", 5) == 6 && streq(b, "abcd"));
  CHECK(_platform_strlcat(b, "zz", 3) == 5 && streq(b, "abcd")); /* size + strlen(src) */
  const char *h = "the cat sat";
  CHECK(_platform_strstr(h, "sat") == h + 8 && _platform_strstr(h, "") == h);
  CHECK(_platform_strstr(h, "dog") == 0 && _platform_strstr("ab", "abc") == 0);
}

static void ffs_fls(void) {
  CHECK(ffs(0) == 0 && ffs(1) == 1 && ffs(0x80) == 8 && ffs((int)0x80000000u) == 32);
  CHECK(ffsl(1l << 40) == 41 && ffsll(0) == 0 && ffsll(-1) == 1);
  CHECK(fls(0) == 0 && fls(1) == 1 && fls(0x90) == 8 && fls(-1) == 32);
  CHECK(flsl(1l << 63) == 64 && flsl(3) == 2 && flsll(1ll << 33) == 34);
}

/* ---- os_unfair_lock ----------------------------------------------------------- */
static u64 tsd_a[8], tsd_b[8];
static void thread_a(void) { fake.tsd = (u64)tsd_a; }
static void thread_b(void) { fake.tsd = (u64)tsd_b; }
static void threads(void) {
  tsd_a[3] = 0x1003;
  tsd_b[3] = 0x2003;
  thread_a();
}

static void unfair_lock_owner_is_thread_port(void) {
  threads();
  lock_t l = {0};
  os_unfair_lock_lock(&l);
  CHECK(l.opaque == 0x1003);
  os_unfair_lock_assert_owner(&l);
  CHECK(!os_unfair_lock_trylock(&l));
  thread_b();
  os_unfair_lock_assert_not_owner(&l);
  CHECK(!os_unfair_lock_trylock(&l));
  thread_a();
  u32 wakes = fake.nwake;
  os_unfair_lock_unlock(&l);
  CHECK(l.opaque == 0 && fake.nwake == wakes); /* no waiters: no wake */
  CHECK(os_unfair_lock_trylock(&l) && l.opaque == 0x1003);
  os_unfair_lock_unlock(&l);
  os_unfair_lock_lock_with_options(&l, 0x10000);
  CHECK(l.opaque == 0x1003);
  os_unfair_lock_unlock(&l);
}

static void unfair_lock_without_tsd_uses_initial_owner(void) {
  fake.tsd = 0;
  lock_t l = {0};
  os_unfair_lock_lock(&l);
  CHECK(l.opaque == 0xfffffff1u);
  os_unfair_lock_unlock(&l);
  CHECK(l.opaque == 0);
  tsd_a[3] = 0;
  fake.tsd = (u64)tsd_a;
  os_unfair_lock_lock(&l);
  CHECK(l.opaque == 0xfffffff1u);
  os_unfair_lock_unlock(&l);
}

static void unfair_lock_contended_waits_then_wakes(void) {
  threads();
  lock_t l = {0x2003}; /* held by B */
  fake.release_on_wait = 1;
  u32 waits = fake.nwait;
  os_unfair_lock_lock(&l);
  fake.release_on_wait = 0;
  CHECK(fake.nwait == waits + 1);
  CHECK(fake.wait_op == (UL_UNFAIR_LOCK | ULF_NO_ERRNO) && fake.wait_addr == &l.opaque);
  CHECK(fake.wait_value == 0x2002 && fake.wait_word == 0x2002); /* waiter bit cleared */
  CHECK(l.opaque == 0x1002); /* taken with the waiters mark kept */
  u32 wakes = fake.nwake;
  os_unfair_lock_unlock(&l);
  CHECK(l.opaque == 0 && fake.nwake == wakes + 1 && fake.wake_addr == &l.opaque);
  CHECK(fake.wake_op == (UL_UNFAIR_LOCK | ULF_NO_ERRNO));
}

/* ---- os_once, spin locks, OSAtomic ----------------------------------------------- */
static int once_calls;
static void once_fn(void *c) { once_calls += *(int *)c; }
static void once_runs_once(void) {
  threads();
  long pred = 0;
  int one = 1;
  _os_once(&pred, &one, once_fn);
  _os_once(&pred, &one, once_fn);
  CHECK(once_calls == 1 && pred == ~0l);
}

static void spinlock_yields_until_free(void) {
  i32 l = 0;
  CHECK(OSSpinLockTry(&l) && l != 0 && !OSSpinLockTry(&l));
  u32 y = fake.nyield;
  fake.release_on_yield = &l;
  OSSpinLockLock(&l);
  fake.release_on_yield = 0;
  CHECK(fake.nyield == y + 1 && l != 0);
  OSSpinLockUnlock(&l);
  CHECK(l == 0);
}

static void osatomic_values(void) {
  volatile i32 a = 5;
  CHECK(OSAtomicAdd32(10, &a) == 15 && a == 15);
  CHECK(OSAtomicIncrement32Barrier(&a) == 16 && OSAtomicDecrement32Barrier(&a) == 15);
  volatile i64 b = 1l << 40;
  CHECK(OSAtomicIncrement64(&b) == (1l << 40) + 1 && OSAtomicDecrement64(&b) == 1l << 40);
  CHECK(OSAtomicAdd64Barrier(-(1l << 40), &b) == 0);
  volatile u32 m = 0xf0;
  CHECK(OSAtomicOr32(0x0f, &m) == 0xff);
  CHECK(OSAtomicOr32Orig(0x100, &m) == 0xff && m == 0x1ff);
  CHECK(OSAtomicAnd32OrigBarrier(0x0f, &m) == 0x1ff && m == 0x0f);
  CHECK(OSAtomicXor32(0x05, &m) == 0x0a);
  volatile int c = 7;
  CHECK(!OSAtomicCompareAndSwapInt(6, 9, &c) && c == 7);
  CHECK(OSAtomicCompareAndSwapInt(7, 9, &c) && c == 9);
  volatile i64 d = -1;
  CHECK(OSAtomicCompareAndSwap64Barrier(-1, 1l << 50, &d) && d == 1l << 50);
  void *volatile p = 0;
  CHECK(OSAtomicCompareAndSwapPtr(0, (void *)&c, &p) && p == (void *)&c);
  volatile u8 bits[2] = {0, 0};
  CHECK(!OSAtomicTestAndSet(0, bits) && bits[0] == 0x80); /* bit 0 is the MSB of byte 0 */
  CHECK(OSAtomicTestAndSet(0, bits));
  CHECK(!OSAtomicTestAndSet(15, bits) && bits[1] == 0x01);
  CHECK(OSAtomicTestAndClearBarrier(0, bits) && bits[0] == 0);
  OSMemoryBarrier();
}

static void osqueue_lifo(void) {
  queue_t q = {0, 0};
  struct el { long v; void *link; } e[3] = {{1, 0}, {2, 0}, {3, 0}};
  for (int i = 0; i < 3; i++) OSAtomicEnqueue(&q, &e[i], 8);
  CHECK(q.opaque1 == &e[2] && q.opaque2 == 3);
  CHECK(OSAtomicDequeue(&q, 8) == &e[2]);
  CHECK(OSAtomicDequeue(&q, 8) == &e[1]);
  CHECK(OSAtomicDequeue(&q, 8) == &e[0]);
  CHECK(OSAtomicDequeue(&q, 8) == 0 && q.opaque1 == 0 && q.opaque2 == 6);
}

/* ---- setjmp ---------------------------------------------------------------------- */
static u64 jbuf[25];
/* set is _setjmp, setjmp (extra arg ignored) or sigsetjmp (arg = savemask); the probe calls it
 * directly so the frame longjmp returns to is still live. */
static void probe_check(void *set, int arg, void (*jump)(void *, int), int val, int want) {
  u64 o[19];
  for (int i = 0; i < 19; i++) o[i] = 0;
  CHECK(jmp_probe(jbuf, o, set, jump, val, arg) == 0);
  CHECK((int)o[0] == want);
  for (int i = 0; i < 10; i++) CHECK(o[1 + i] == 0xa019000000001919ul + (u64)i);
  for (int i = 0; i < 8; i++) CHECK(o[11 + i] == 0xa019000000001a19ul + (u64)i);
}

static void setjmp_restores_callee_saved(void) {
  probe_check(_setjmp, 0, _longjmp, 42, 42);
  probe_check(setjmp, 0, longjmp, -3, -3);
  probe_check(sigsetjmp, 1, siglongjmp, 7, 7);
  probe_check(sigsetjmp, 0, siglongjmp, 8, 8);
}

static void longjmp_zero_returns_one(void) {
  probe_check(_setjmp, 0, _longjmp, 0, 1);
  probe_check(setjmp, 0, longjmp, 0, 1);
}

static void setjmp_mask_saved_and_restored(void) {
  fake.current_mask = 0x55;
  u32 n = fake.nmask;
  u64 o[19];
  /* setjmp: SIG_BLOCK with no set reads the mask; longjmp sets it back. The probe's
   * clobber path does not touch the mask, so change it from here first. */
  fake.current_mask = 0x55;
  jmp_probe(jbuf, o, setjmp, longjmp, 5, 0);
  CHECK(fake.nmask == n + 2);
  struct mask_call *s = &fake.mask[n & 7], *r = &fake.mask[(n + 1) & 7];
  CHECK(s->how == 1 && s->set == 0 && s->old == (u32 *)((u8 *)jbuf + 176));
  CHECK(r->how == 3 && r->set == (const u32 *)((u8 *)jbuf + 176) && r->old == 0);
  CHECK(r->set_value == 0x55);
  n = fake.nmask;
  jmp_probe(jbuf, o, _setjmp, _longjmp, 5, 0);
  jmp_probe(jbuf, o, sigsetjmp, siglongjmp, 5, 0);
  jmp_probe(jbuf, o, _setjmp, longjmp, 5, 0); /* flag clear: longjmp skips the mask */
  CHECK(fake.nmask == n);
  jmp_probe(jbuf, o, sigsetjmp, siglongjmp, 5, 1);
  CHECK(fake.nmask == n + 2);
}

/* ---- _simple ---------------------------------------------------------------------- */
static void simple_format(void) {
  sstr s = _simple_salloc();
  CHECK(s != 0);
  if (!s) return;
  _simple_sprintf(s, "[%d|%i|%u|%x|%X|%o|%c|%s|%%]", -42, 7, 3000000000u, 0xbeef, 0xbeef, 8, 'z', "str");
  _simple_sprintf(s, "[%5d|%-5d|%05d|%+d|% d|%.3d|%ld|%lld|%zu|%hhd|%hd]", 42, 42, -42, 5, 5, 7,
                  -9000000000l, 1ll << 40, (size_t)99, 300, 70000);
  _simple_sprintf(s, "[%*s|%-*s|%.2s|%s|%#x|%#o|%p|%lx|%.0d|%f]", 4, "ab", 4, "ab", "abcdef",
                  (char *)0, 255, 8, (void *)0x1234, 0xffffffffffffffffl, 0);
  _simple_sappend(s, "!");
  const char *want =
      "[-42|7|3000000000|beef|BEEF|10|z|str|%]"
      "[   42|42   |-0042|+5| 5|007|-9000000000|1099511627776|99|44|4464]"
      "[  ab|ab  |ab|(null)|0xff|010|0x1234|ffffffffffffffff||%f]!";
  CHECK(streq(_simple_string(s), want));
  if (!streq(_simple_string(s), want)) {
    out("# got: ");
    out(_simple_string(s));
    out("\n");
  }
  _simple_sfree(s);
}

static void simple_grows(void) {
  u32 maps = kf.nmap, unmaps = kf.nunmap;
  sstr s = _simple_salloc();
  for (int i = 0; i < 5000; i++) _simple_sappend(s, "0123456789");
  _simple_sprintf(s, "%s", "end");
  const char *t = _simple_string(s);
  CHECK(len(t) == 50003);
  CHECK(t[0] == '0' && t[49999] == '9' && streq(t + 50000, "end"));
  _simple_sfree(s);
  CHECK(kf.nmap - maps == kf.nunmap - unmaps); /* everything mapped is unmapped */
  CHECK(kf.nmap - maps >= 3);
  kf.fail_mmap = 1;
  CHECK(_simple_salloc() == 0);
  kf.fail_mmap = 0;
}

static void simple_dprintf_writes_fd(void) {
  kf.outlen = 0;
  kf.nwrite = 0;
  _simple_dprintf(2, "abort: %s at %d\n", "reason", 12);
  CHECK(kf.out_fd == 2 && streq(kf.out, "abort: reason at 12\n") && kf.nwrite == 1);
  kf.outlen = 0;
  kf.nwrite = 0;
  char big[601];
  for (int i = 0; i < 600; i++) big[i] = (char)('a' + i % 26);
  big[600] = 0;
  _simple_dprintf(1, "%s", big);
  CHECK(kf.outlen == 600 && streq(kf.out, big) && kf.nwrite >= 3);
}

static void simple_getenv_exact_names(void) {
  const char *env[] = {"MallocX=1", "MALLOC=2", "PATH=/bin", "EMPTY=", 0};
  CHECK(streq(_simple_getenv(env, "MALLOC"), "2"));
  CHECK(streq(_simple_getenv(env, "PATH"), "/bin"));
  CHECK(streq(_simple_getenv(env, "EMPTY"), ""));
  CHECK(_simple_getenv(env, "PAT") == 0 && _simple_getenv(env, "Malloc") == 0);
  CHECK(_simple_getenv(0, "PATH") == 0);
}

static void asl_stub_drops_messages(void) {
  kf.nwrite = 0;
  _simple_asl_log(3, "com.example", "message");
  _simple_asl_log_prog(3, "com.example", "message", "prog");
  sstr m = _simple_asl_msg_new();
  CHECK(m != 0);
  _simple_asl_msg_set(m, "Level", "3");
  _simple_asl_send(m);
  CHECK(kf.nwrite == 0);
}

/* ---- sigaction and the trampoline -------------------------------------------------- */
static void handler(int s) { (void)s; }
static void platform_sigaction_passes_trampoline(void) {
  struct { void *h; u32 mask; int flags; } sa = {(void *)handler, 0x1234, 0x42}, old;
  kf.err = 0;
  CHECK(__platform_sigaction(11, &sa, &old) == 0);
  CHECK(kf.sig == 11 && !kf.nsa_null && kf.osa == &old);
  CHECK(kf.nsa[0] == (u64)handler && kf.nsa[1] == (u64)l06_1_sigtramp);
  CHECK(kf.nsa[2] == (0x1234ul | 0x42ul << 32));
  CHECK(__platform_sigaction(2, 0, &old) == 0 && kf.nsa_null);
  CHECK(__platform_sigaction(9, 0, &old) == 0); /* reading SIGKILL is allowed */
  u32 n = kf.nsigaction;
  int bad[] = {0, -1, 32, 9, 17};
  for (int i = 0; i < 5; i++) {
    kf.err = 0;
    CHECK(__platform_sigaction(bad[i], &sa, 0) == -1 && kf.err == 22);
  }
  CHECK(kf.nsigaction == n);
}

static int tr_sig;
static void *tr_info, *tr_uctx;
static void catcher(int s, void *info, void *uctx) {
  tr_sig = s;
  tr_info = info;
  tr_uctx = uctx;
}
static void sigtramp_calls_handler_then_sigreturn(void) {
  static u64 jb[25];
  static int info, uctx;
  kf.sr_jmp = jb;
  if (_setjmp(jb) == 0) l06_1_sigtramp((void *)catcher, 30, 11, &info, &uctx, 0xabcdef);
  kf.sr_jmp = 0;
  CHECK(tr_sig == 11 && tr_info == &info && tr_uctx == &uctx);
  CHECK(kf.nsigreturn == 1 && kf.sr_uctx == &uctx && kf.sr_style == 30 && kf.sr_token == 0xabcdef);
}

/* ---- _os_alloc_once ------------------------------------------------------------------ */
static int init_calls;
static void init_region(void *p) {
  init_calls++;
  CHECK(((u8 *)p)[0] == 0 && ((u8 *)p)[99] == 0); /* zero-filled before init */
  ((u8 *)p)[0] = 0x42;
}
static void alloc_once_zeroed_once(void) {
  threads();
  struct alloc_slot *slot = &_os_alloc_once_table[17];
  CHECK(slot->once == 0 && slot->ptr == 0);
  u8 *p = _os_alloc_once(slot, 100, init_region);
  CHECK(p != 0 && p[0] == 0x42 && init_calls == 1);
  CHECK(slot->once == ~0l && slot->ptr == p);
  CHECK(_os_alloc_once(slot, 100, init_region) == p && init_calls == 1);
  u8 *q = _os_alloc_once(&_os_alloc_once_table[18], 0, 0);
  CHECK(q != 0 && q != p);
}

/* ---- trap vectors: each must not return ------------------------------------------- */
static void unfair_unlock_non_owner_traps(void) {
  threads();
  lock_t l = {0};
  os_unfair_lock_lock(&l);
  thread_b();
  os_unfair_lock_unlock(&l);
}
static void unfair_unlock_unlocked_traps(void) {
  threads();
  lock_t l = {0};
  os_unfair_lock_unlock(&l);
}
static void unfair_recursive_lock_traps(void) {
  threads();
  lock_t l = {0};
  os_unfair_lock_lock(&l);
  os_unfair_lock_lock(&l);
}
static void unfair_assert_owner_traps(void) {
  threads();
  lock_t l = {0x2003};
  os_unfair_lock_assert_owner(&l);
}
static void unfair_assert_not_owner_traps(void) {
  threads();
  lock_t l = {0};
  os_unfair_lock_lock(&l);
  os_unfair_lock_assert_not_owner(&l);
}
static void owner_even_port_traps(void) {
  tsd_a[3] = 0x1002;
  fake.tsd = (u64)tsd_a;
  lock_t l = {0};
  os_unfair_lock_lock(&l);
}
static long rec_pred;
static void recurse(void *c) { _os_once(&rec_pred, c, recurse); }
static void once_recursive_traps(void) {
  threads();
  _os_once(&rec_pred, 0, recurse);
}
static void sigtramp_sigreturn_returning_traps(void) {
  static int info, uctx;
  l06_1_sigtramp((void *)catcher, 30, 11, &info, &uctx, 1);
}
static void alloc_once_no_memory_traps(void) {
  threads();
  kf.fail_mmap = 1;
  _os_alloc_once(&_os_alloc_once_table[5], 64, 0);
}

/* ---- tables and entry -------------------------------------------------------------- */
struct vec {
  const char *name;
  void (*fn)(void);
};
#define V(f) {#f, f}
static const struct vec values[] = {
    V(memmove_zero_len),
    V(memmove_overlap_dst_above_src),
    V(memmove_overlap_dst_below_src),
    V(memcpy_overlap_is_memmove),
    V(memcpy_unaligned_heads_tails),
    V(bcopy_argument_order),
    V(memset_edges),
    V(memset_pattern4_partial),
    V(memset_pattern8_partial),
    V(memset_pattern16_partial),
    V(memcmp_sign_and_position),
    V(memchr_memccpy_memmem),
    V(page_end_no_overread),
    V(platform_strings),
    V(ffs_fls),
    V(unfair_lock_owner_is_thread_port),
    V(unfair_lock_without_tsd_uses_initial_owner),
    V(unfair_lock_contended_waits_then_wakes),
    V(once_runs_once),
    V(spinlock_yields_until_free),
    V(osatomic_values),
    V(osqueue_lifo),
    V(setjmp_restores_callee_saved),
    V(longjmp_zero_returns_one),
    V(setjmp_mask_saved_and_restored),
    V(simple_format),
    V(simple_grows),
    V(simple_dprintf_writes_fd),
    V(simple_getenv_exact_names),
    V(asl_stub_drops_messages),
    V(platform_sigaction_passes_trampoline),
    V(sigtramp_calls_handler_then_sigreturn),
    V(alloc_once_zeroed_once),
};
static const struct vec traps[] = {
    V(unfair_unlock_non_owner_traps),
    V(unfair_unlock_unlocked_traps),
    V(unfair_recursive_lock_traps),
    V(unfair_assert_owner_traps),
    V(unfair_assert_not_owner_traps),
    V(owner_even_port_traps),
    V(once_recursive_traps),
    V(sigtramp_sigreturn_returning_traps),
    V(alloc_once_no_memory_traps),
};
#define COUNT(a) (sizeof(a) / sizeof(a[0]))

static void __attribute__((noreturn)) quit(int code) {
  lsys(L_EXIT_GROUP, code, 0, 0, 0, 0, 0);
  __builtin_unreachable();
}

void __attribute__((noreturn)) cstart(long *sp) {
  long argc = sp[0];
  char **argv = (char **)(sp + 1);
  if (argc == 2 && streq(argv[1], "all")) {
    int bad = 0;
    for (size_t i = 0; i < COUNT(values); i++) {
      fail = 0;
      values[i].fn();
      out(fail ? "FAIL " : "PASS ");
      out(values[i].name);
      if (fail) {
        out(": line ");
        outn((u64)fail_line);
        out(" ");
        out(fail);
        bad = 1;
      }
      out("\n");
    }
    quit(bad);
  }
  if (argc == 2 && streq(argv[1], "list-traps")) {
    for (size_t i = 0; i < COUNT(traps); i++) {
      out(traps[i].name);
      out("\n");
    }
    quit(0);
  }
  if (argc == 3 && streq(argv[1], "trap")) {
    for (size_t i = 0; i < COUNT(traps); i++)
      if (streq(argv[2], traps[i].name)) {
        traps[i].fn();
        out("NOTRAP ");
        out(traps[i].name);
        out("\n");
        quit(1);
      }
  }
  out("usage: host all | list-traps | trap <name>\n");
  quit(2);
}
