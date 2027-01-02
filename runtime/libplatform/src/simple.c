/* L06-1 libsystem_platform: the _simple_* string and stdio helpers libsystem_c uses
 * where it cannot call malloc or stdio (abort messages, error reports, environment
 * lookups). Apache-2.0, original code, written from the function signatures in
 * libplatform's private _simple.h (interface facts only; no code taken).
 *
 * A _SIMPLE_STRING is a growable buffer in anonymous mmap memory. Formatting covers
 * flags '-' '0' '+' ' ' '#', width and precision (numbers or '*'), length hh h l ll
 * q z j t, and conversions d i u o x X p s c %. Floating point is not supported: %f
 * and friends print the conversion text itself ("%f") rather than a number. */
#include "platform.h"

typedef __builtin_va_list va_list;
#define va_start __builtin_va_start
#define va_end __builtin_va_end
#define va_arg __builtin_va_arg
#define va_copy __builtin_va_copy

struct sbuf {
  char *buf; /* start of the text */
  char *cur; /* next byte to write (always a NUL there) */
  char *end; /* last usable byte: room for the NUL */
  size_t map; /* size of the data area's mapping (first: PAGE, counted whole) */
  int fd;    /* >= 0: an unmapped sink that flushes to fd (dprintf) */
  char local[256];
};

#define PAGE 16384
#define HDR ((sizeof(struct sbuf) + 15) & ~(size_t)15)

static size_t slen(const char *s) {
  size_t n = 0;
  while (s[n]) n++;
  return n;
}

static void flush(struct sbuf *b) {
  const char *p = b->buf;
  size_t n = (size_t)(b->cur - b->buf);
  while (n) {
    long w = __write_nocancel(b->fd, p, n);
    if (w <= 0) break; /* errors are dropped: the callers are already failing */
    p += w;
    n -= (size_t)w;
  }
  b->cur = b->buf;
  *b->cur = 0;
}

/* Make room for one more byte; 0 when the buffer can't grow. The header never moves
 * (the handle stays valid); data starts right after it in the first mapping and, on
 * growth, moves to a mapping of its own twice the size. */
static int room(struct sbuf *b) {
  if (b->cur < b->end) return 1;
  if (b->fd >= 0) {
    flush(b);
    return 1;
  }
  size_t used = (size_t)(b->cur - b->buf);
  size_t map = b->map * 2;
  char *mem = __mmap(0, map, PROT_RW, MAP_PRIVATE_ANON, -1, 0);
  if (mem == MAP_FAILED || !mem) return 0; /* output is truncated, never corrupted */
  for (size_t i = 0; i < used; i++) mem[i] = b->buf[i];
  if (b->buf != (char *)b + HDR) __munmap(b->buf, b->map);
  b->buf = mem;
  b->cur = mem + used;
  b->end = mem + map - 1;
  b->map = map;
  *b->cur = 0;
  return 1;
}

static void put(struct sbuf *b, char c) {
  if (!room(b)) return;
  *b->cur++ = c;
  *b->cur = 0;
}

static void puts_n(struct sbuf *b, const char *s, size_t n) {
  for (size_t i = 0; i < n; i++) put(b, s[i]);
}

static void pad(struct sbuf *b, char c, long n) {
  while (n-- > 0) put(b, c);
}

static void format(struct sbuf *b, const char *fmt, va_list ap) {
  for (const char *p = fmt; *p; p++) {
    if (*p != '%') {
      put(b, *p);
      continue;
    }
    const char *start = p++;
    int left = 0, zero = 0, plus = 0, space = 0, alt = 0;
    for (;; p++) {
      if (*p == '-') left = 1;
      else if (*p == '0') zero = 1;
      else if (*p == '+') plus = 1;
      else if (*p == ' ') space = 1;
      else if (*p == '#') alt = 1;
      else break;
    }
    long width = 0, prec = -1;
    if (*p == '*') {
      width = va_arg(ap, int);
      if (width < 0) {
        left = 1;
        width = -width;
      }
      p++;
    } else {
      while (*p >= '0' && *p <= '9') width = width * 10 + (*p++ - '0');
    }
    if (*p == '.') {
      p++;
      prec = 0;
      if (*p == '*') {
        prec = va_arg(ap, int);
        if (prec < 0) prec = -1;
        p++;
      } else {
        while (*p >= '0' && *p <= '9') prec = prec * 10 + (*p++ - '0');
      }
    }
    int len = 0; /* 0 int, 1 long, 2 long long, -1 short, -2 char, 3 size/intmax/ptrdiff */
    for (;; p++) {
      if (*p == 'h') len = len == -1 ? -2 : -1;
      else if (*p == 'l') len = len == 1 ? 2 : 1;
      else if (*p == 'q' || *p == 'z' || *p == 'j' || *p == 't') len = 3;
      else break;
    }
    char c = *p;
    if (!c) {
      puts_n(b, start, (size_t)(p - start));
      return;
    }
    char num[72];
    char *digits = num + sizeof num;
    const char *prefix = "";
    u64 v = 0;
    int base = 10, neg = 0, upper = 0;
    switch (c) {
    case '%':
      put(b, '%');
      continue;
    case 'c': {
      char ch = (char)va_arg(ap, int);
      if (!left) pad(b, ' ', width - 1);
      put(b, ch);
      if (left) pad(b, ' ', width - 1);
      continue;
    }
    case 's': {
      const char *s = va_arg(ap, const char *);
      if (!s) s = "(null)";
      size_t n = 0;
      while (s[n] && (prec < 0 || (long)n < prec)) n++;
      if (!left) pad(b, ' ', width - (long)n);
      puts_n(b, s, n);
      if (left) pad(b, ' ', width - (long)n);
      continue;
    }
    case 'd':
    case 'i': {
      i64 s;
      if (len == 0) s = va_arg(ap, int);
      else if (len == -1) s = (short)va_arg(ap, int);
      else if (len == -2) s = (signed char)va_arg(ap, int);
      else s = va_arg(ap, long);
      neg = s < 0;
      v = neg ? (u64)0 - (u64)s : (u64)s;
      prefix = neg ? "-" : plus ? "+" : space ? " " : "";
      break;
    }
    case 'p':
      v = (u64)(uptr)va_arg(ap, void *);
      base = 16;
      prefix = "0x";
      break;
    case 'u':
    case 'o':
    case 'x':
    case 'X':
      if (len == 0) v = va_arg(ap, unsigned int);
      else if (len == -1) v = (unsigned short)va_arg(ap, unsigned int);
      else if (len == -2) v = (unsigned char)va_arg(ap, unsigned int);
      else v = va_arg(ap, unsigned long);
      base = c == 'u' ? 10 : c == 'o' ? 8 : 16;
      upper = c == 'X';
      if (alt && v && base == 16) prefix = upper ? "0X" : "0x";
      if (alt && base == 8) prefix = "0";
      break;
    default:
      /* Unsupported conversion (floating point, %n, wide): echo it literally. */
      puts_n(b, start, (size_t)(p - start + 1));
      continue;
    }
    const char *dig = upper ? "0123456789ABCDEF" : "0123456789abcdef";
    do {
      *--digits = dig[v % (unsigned)base];
      v /= (unsigned)base;
    } while (v);
    long nd = (long)(num + sizeof num - digits);
    if (prec == 0 && nd == 1 && *digits == '0' && c != 'p') nd = 0;
    if (base == 8 && *prefix && *digits == '0') prefix = "";
    long zeros = prec > nd ? prec - nd : 0;
    long np = (long)slen(prefix);
    long total = np + zeros + nd;
    if (zero && !left && prec < 0 && width > total) {
      zeros += width - total;
      total = width;
    }
    if (!left) pad(b, ' ', width - total);
    puts_n(b, prefix, (size_t)np);
    pad(b, '0', zeros);
    puts_n(b, digits, (size_t)nd);
    if (left) pad(b, ' ', width - total);
  }
}

typedef struct sbuf *_SIMPLE_STRING;

EXPORT _SIMPLE_STRING _simple_salloc(void) {
  char *mem = __mmap(0, PAGE, PROT_RW, MAP_PRIVATE_ANON, -1, 0);
  if (mem == MAP_FAILED || !mem) return 0;
  struct sbuf *b = (struct sbuf *)mem;
  b->buf = mem + HDR;
  b->cur = b->buf;
  b->end = mem + PAGE - 1;
  b->map = PAGE; /* growth doubles from here: the first data mapping is 2 pages */
  b->fd = -1;
  *b->cur = 0;
  return b;
}

EXPORT int _simple_sappend(_SIMPLE_STRING b, const char *s) {
  size_t n = slen(s);
  puts_n(b, s, n);
  return 0;
}

EXPORT int _simple_vsprintf(_SIMPLE_STRING b, const char *fmt, va_list ap) {
  format(b, fmt, ap);
  return 0;
}

EXPORT int _simple_sprintf(_SIMPLE_STRING b, const char *fmt, ...) {
  va_list ap;
  va_start(ap, fmt);
  format(b, fmt, ap);
  va_end(ap);
  return 0;
}

EXPORT char *_simple_string(_SIMPLE_STRING b) { return b->buf; }

EXPORT void _simple_sfree(_SIMPLE_STRING b) {
  if (!b) return;
  if (b->buf != (char *)b + HDR) __munmap(b->buf, b->map);
  __munmap(b, PAGE);
}

EXPORT void _simple_vdprintf(int fd, const char *fmt, va_list ap) {
  struct sbuf b;
  b.buf = b.local;
  b.cur = b.local;
  b.end = b.local + sizeof b.local - 1;
  b.map = 0;
  b.fd = fd;
  b.local[0] = 0;
  format(&b, fmt, ap);
  flush(&b);
}

EXPORT void _simple_dprintf(int fd, const char *fmt, ...) {
  va_list ap;
  va_start(ap, fmt);
  _simple_vdprintf(fd, fmt, ap);
  va_end(ap);
}

/* envp is a NULL-terminated "NAME=value" array (the apple/env vector, not environ). */
EXPORT const char *_simple_getenv(const char *envp[], const char *var) {
  if (!envp || !var) return 0;
  size_t n = slen(var);
  for (; *envp; envp++) {
    const char *e = *envp;
    size_t i = 0;
    while (i < n && e[i] == var[i]) i++;
    if (i == n && e[n] == '=') return e + n + 1;
  }
  return 0;
}

/* ---- ASL: stub ------------------------------------------------------------------ */
/* Tirol has no syslog/ASL transport. The message API builds and frees a real
 * _SIMPLE_STRING so callers' memory behaviour is unchanged, but nothing is delivered:
 * _simple_asl_log and _simple_asl_send drop the message. Listed under ## Stubs. */

EXPORT _SIMPLE_STRING _simple_asl_msg_new(void) { return _simple_salloc(); }

EXPORT void _simple_asl_msg_set(_SIMPLE_STRING b, const char *key, const char *val) {
  if (!b || !key) return;
  _simple_sprintf(b, " [%s %s]", key, val ? val : "");
}

EXPORT void _simple_asl_send(_SIMPLE_STRING b) { _simple_sfree(b); }

EXPORT void _simple_asl_log_prog(int level, const char *facility, const char *message,
                                 const char *progname) {
  (void)level, (void)facility, (void)message, (void)progname;
}

EXPORT void _simple_asl_log(int level, const char *facility, const char *message) {
  (void)level, (void)facility, (void)message;
}
