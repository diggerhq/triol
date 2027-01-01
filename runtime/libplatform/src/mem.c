/* L06-1 libsystem_platform: memory and string primitives. Apache-2.0, original code.
 *
 * Written from the public C interfaces (ISO C, POSIX, Darwin's memset_pattern(3),
 * memmem(3), strlcpy(3) man pages). Every routine is plain C, built freestanding with
 * no builtins, so the compiler cannot turn a loop back into a call to itself. Each
 * public name and its _platform_ twin tail-call one hidden core routine.
 *
 * Word copies use an aliasing 8-byte type and only run when both pointers share the
 * same alignment mod 8, so every word access is aligned; heads and tails go byte by
 * byte. No routine reads outside [p, p + n) of any argument, or past a string's
 * terminating NUL, so a buffer that ends on the last byte of a mapped page is safe. */
#include "platform.h"

typedef u64 __attribute__((may_alias)) word;
#define WMASK 7ul

static inline int coaligned(const void *a, const void *b) {
  return (((uptr)a ^ (uptr)b) & WMASK) == 0;
}

/* Copy n bytes low to high. Safe when d does not lie inside (s, s + n). */
static void copy_up(u8 *d, const u8 *s, size_t n) {
  if (n >= 16 && coaligned(d, s)) {
    while ((uptr)d & WMASK) { *d++ = *s++; n--; }
    for (; n >= 8; n -= 8, d += 8, s += 8) *(word *)d = *(const word *)s;
  }
  while (n--) *d++ = *s++;
}

/* Copy n bytes high to low. Safe when s does not lie inside (d, d + n). */
static void copy_down(u8 *d, const u8 *s, size_t n) {
  d += n;
  s += n;
  if (n >= 16 && coaligned(d, s)) {
    while ((uptr)d & WMASK) { *--d = *--s; n--; }
    for (; n >= 8; n -= 8) { d -= 8; s -= 8; *(word *)d = *(const word *)s; }
  }
  while (n--) *--d = *--s;
}

HIDDEN __attribute__((noinline)) void *l06_1_move(void *dst, const void *src, size_t n) {
  u8 *d = dst;
  const u8 *s = src;
  if (d == s || n == 0) return dst;
#ifdef L06_1_MUTANT_MEMMOVE_FORWARD
  copy_up(d, s, n); /* negative control: ignores overlap */
#else
  /* Unsigned distance: d below s wraps to a huge value, so this is "d not in (s, s+n)". */
  if ((uptr)d - (uptr)s >= n) copy_up(d, s, n);
  else copy_down(d, s, n);
#endif
  return dst;
}

HIDDEN __attribute__((noinline)) void *l06_1_fill(void *dst, int c, size_t n) {
  u8 *d = dst;
  u8 b = (u8)c;
  if (n >= 16) {
    u64 w = 0x0101010101010101ul * b;
    while ((uptr)d & WMASK) { *d++ = b; n--; }
    for (; n >= 8; n -= 8, d += 8) *(word *)d = w;
  }
  while (n--) *d++ = b;
  return dst;
}

/* Fill len bytes with the plen-byte pattern repeated from its first byte; the last
 * copy is cut short when len is not a multiple of plen (memset_pattern(3)). */
static void pattern(void *dst, const void *pat, size_t plen, size_t len) {
  u8 *d = dst;
  const u8 *p = pat;
  size_t i = 0;
  for (; i < len && i < plen; i++) d[i] = p[i];
  /* Then copy forward from the start: d[i] = d[i - plen] keeps the period. */
  for (; i < len; i++) d[i] = d[i - plen];
}

static int compare(const void *a, const void *b, size_t n) {
  const u8 *p = a, *q = b;
  for (; n; n--, p++, q++)
    if (*p != *q) return (int)*p - (int)*q;
  return 0;
}

static void *find(const void *s, int c, size_t n) {
  const u8 *p = s;
  for (; n; n--, p++)
    if (*p == (u8)c) return (void *)p;
  return 0;
}

static void *copy_until(void *dst, const void *src, int c, size_t n) {
  u8 *d = dst;
  const u8 *s = src;
  for (; n; n--) {
    u8 b = *s++;
    *d++ = b;
    if (b == (u8)c) return d;
  }
  return 0;
}

static void *search(const void *big, size_t blen, const void *little, size_t llen) {
  const u8 *b = big, *l = little;
  if (llen == 0) return (void *)big;
  if (blen < llen) return 0;
  for (size_t i = 0; i <= blen - llen; i++)
    if (b[i] == l[0] && compare(b + i, l, llen) == 0) return (void *)(b + i);
  return 0;
}

/* ---- public memory names ---------------------------------------------------- */

EXPORT void *memmove(void *d, const void *s, size_t n) { return l06_1_move(d, s, n); }
/* Darwin's memcpy tolerates overlap; so does this one. */
EXPORT void *memcpy(void *d, const void *s, size_t n) { return l06_1_move(d, s, n); }
EXPORT void bcopy(const void *s, void *d, size_t n) { l06_1_move(d, s, n); }
EXPORT void *memset(void *d, int c, size_t n) { return l06_1_fill(d, c, n); }
EXPORT void bzero(void *d, size_t n) { l06_1_fill(d, 0, n); }
EXPORT void __bzero(void *d, size_t n) { l06_1_fill(d, 0, n); }
EXPORT int memcmp(const void *a, const void *b, size_t n) { return compare(a, b, n); }
EXPORT int bcmp(const void *a, const void *b, size_t n) { return compare(a, b, n) != 0; }
EXPORT void *memchr(const void *s, int c, size_t n) { return find(s, c, n); }
EXPORT void *memccpy(void *d, const void *s, int c, size_t n) { return copy_until(d, s, c, n); }
EXPORT void *memmem(const void *b, size_t bl, const void *l, size_t ll) { return search(b, bl, l, ll); }
EXPORT void memset_pattern4(void *d, const void *p, size_t n) { pattern(d, p, 4, n); }
EXPORT void memset_pattern8(void *d, const void *p, size_t n) { pattern(d, p, 8, n); }
EXPORT void memset_pattern16(void *d, const void *p, size_t n) { pattern(d, p, 16, n); }

/* ---- _platform_ names (what libsystem_c calls) -------------------------------- */

EXPORT void *_platform_memmove(void *d, const void *s, size_t n) { return l06_1_move(d, s, n); }
EXPORT void *_platform_memset(void *d, int c, size_t n) { return l06_1_fill(d, c, n); }
EXPORT void _platform_bzero(void *d, size_t n) { l06_1_fill(d, 0, n); }
EXPORT int _platform_memcmp(const void *a, const void *b, size_t n) { return compare(a, b, n); }
EXPORT void *_platform_memchr(const void *s, int c, size_t n) { return find(s, c, n); }
EXPORT void *_platform_memccpy(void *d, const void *s, int c, size_t n) { return copy_until(d, s, c, n); }
EXPORT void _platform_memset_pattern4(void *d, const void *p, size_t n) { pattern(d, p, 4, n); }
EXPORT void _platform_memset_pattern8(void *d, const void *p, size_t n) { pattern(d, p, 8, n); }
EXPORT void _platform_memset_pattern16(void *d, const void *p, size_t n) { pattern(d, p, 16, n); }

static size_t length(const char *s) {
  const char *p = s;
  while (*p) p++;
  return (size_t)(p - s);
}

static size_t length_max(const char *s, size_t max) {
  size_t n = 0;
  while (n < max && s[n]) n++;
  return n;
}

EXPORT size_t _platform_strlen(const char *s) { return length(s); }
EXPORT size_t _platform_strnlen(const char *s, size_t max) { return length_max(s, max); }

EXPORT char *_platform_strchr(const char *s, int c) {
  for (;; s++) {
    if (*s == (char)c) return (char *)s;
    if (!*s) return 0;
  }
}

EXPORT int _platform_strcmp(const char *a, const char *b) {
  const u8 *p = (const u8 *)a, *q = (const u8 *)b;
  while (*p && *p == *q) p++, q++;
  return (int)*p - (int)*q;
}

EXPORT int _platform_strncmp(const char *a, const char *b, size_t n) {
  const u8 *p = (const u8 *)a, *q = (const u8 *)b;
  for (; n; n--, p++, q++)
    if (*p != *q || !*p) return (int)*p - (int)*q;
  return 0;
}

EXPORT char *_platform_strcpy(char *d, const char *s) {
  char *r = d;
  while ((*d++ = *s++)) {}
  return r;
}

EXPORT char *_platform_strncpy(char *d, const char *s, size_t n) {
  size_t i = 0;
  for (; i < n && s[i]; i++) d[i] = s[i];
  for (; i < n; i++) d[i] = 0;
  return d;
}

EXPORT size_t _platform_strlcpy(char *d, const char *s, size_t size) {
  size_t n = length(s);
  if (size) {
    size_t k = n < size - 1 ? n : size - 1;
    l06_1_move(d, s, k);
    d[k] = 0;
  }
  return n;
}

EXPORT size_t _platform_strlcat(char *d, const char *s, size_t size) {
  size_t have = length_max(d, size);
  if (have == size) return size + length(s);
  return have + _platform_strlcpy(d + have, s, size - have);
}

EXPORT char *_platform_strstr(const char *big, const char *little) {
  return search(big, length(big), little, length(little));
}

/* ---- ffs / fls ---------------------------------------------------------------- */
/* 1-based index of the lowest (ffs) or highest (fls) set bit; 0 for 0. */

EXPORT int ffs(int x) { return x ? __builtin_ctz((u32)x) + 1 : 0; }
EXPORT int ffsl(long x) { return x ? __builtin_ctzl((u64)x) + 1 : 0; }
EXPORT int ffsll(long long x) { return x ? __builtin_ctzll((unsigned long long)x) + 1 : 0; }
EXPORT int fls(int x) { return x ? 32 - __builtin_clz((u32)x) : 0; }
EXPORT int flsl(long x) { return x ? 64 - __builtin_clzl((u64)x) : 0; }
EXPORT int flsll(long long x) { return x ? 64 - __builtin_clzll((unsigned long long)x) : 0; }
