/* R02 guest start code and the few libc calls the tests make. Apache-2.0, original
 * code. Stands in for dyld + libSystem (no Tirol dyld or libc yet); not part of a Mac
 * program. The header tells the guest (qemu/src/main.rs) where to enter and which
 * writable range to restore between seeds. gen.h comes from tools/run.py. */
#include <stdarg.h>
#include "gen.h"
#include "stubs.h"

extern int main(void);
extern void stub_pthread_init(void);
extern char __data_start[], __data_file[], __data_total[];
void _start(void);

struct header {
  u64 magic, entry, seeds, nranges;
  u64 ranges[4][3];
};

__attribute__((section(".r02hdr"), used)) const struct header r02_header = {
    0x31474f5250323052ul, /* "R02PROG1" little-endian */
    (u64)_start,
    SEEDS,
    1,
    {{(u64)__data_start, (u64)__data_file, (u64)__data_total}},
};

u64 stub_svc(i64 nr, u64 a0, u64 a1, u64 a2, u64 a3, u64 a4, u64 a5, int *err) {
  register u64 x0 __asm__("x0") = a0;
  register u64 x1 __asm__("x1") = a1;
  register u64 x2 __asm__("x2") = a2;
  register u64 x3 __asm__("x3") = a3;
  register u64 x4 __asm__("x4") = a4;
  register u64 x5 __asm__("x5") = a5;
  register i64 x16 __asm__("x16") = nr;
  u64 nzcv;
  __asm__ volatile("svc #0x80\n\tmrs %[f], nzcv"
                   : "+r"(x0), "+r"(x1), "+r"(x2), "+r"(x3), "+r"(x4), "+r"(x5), [f] "=r"(nzcv)
                   : "r"(x16)
                   : "memory", "cc");
  if (err) *err = ((nzcv >> 29) & 1) ? (int)x0 : 0;
  return x0;
}

void stub_unsupported(u64 id) {
  register u64 x16 __asm__("x16") = id;
  for (;;) __asm__ volatile("brk #0x5209" : : "r"(x16) : "memory");
}

/* ulock mutex, as libsystem_platform's os_unfair_lock would be used by malloc. */
void stub_lock(u32 *l) {
  u32 z = 0;
  if (__atomic_compare_exchange_n(l, &z, 1, 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST)) return;
  while (__atomic_exchange_n(l, 2, __ATOMIC_SEQ_CST) != 0)
    stub_svc(515, 1 | 0x01000000, (u64)l, 2, 0, 0, 0, 0);
}

void stub_unlock(u32 *l) {
  if (__atomic_exchange_n(l, 0, __ATOMIC_SEQ_CST) == 2)
    stub_svc(516, 1 | 0x01000000, (u64)l, 0, 0, 0, 0, 0);
}

long write(int fd, const void *buf, unsigned long n) { return (long)stub_svc(4, (u64)fd, (u64)buf, n, 0, 0, 0, 0); }

void exit(int code) {
  for (;;) stub_svc(1, (u64)code, 0, 0, 0, 0, 0, 0);
}

void abort(void) { exit(134); }

/* The guest switches threads only at a call, so tests yield inside the windows whose
 * overlap they check. Mach trap swtch_pri (-59), as a Darwin thread yield would use. */
int sched_yield(void) {
  stub_svc(-59, 0, 0, 0, 0, 0, 0, 0);
  return 0;
}

void *memset(void *d, int c, unsigned long n) {
  volatile unsigned char *p = d;
  while (n--) *p++ = (unsigned char)c;
  return d;
}

void bzero(void *d, unsigned long n) { memset(d, 0, n); }

void *memcpy(void *d, const void *s, unsigned long n) {
  volatile unsigned char *p = d;
  const unsigned char *q = s;
  while (n--) *p++ = *q++;
  return d;
}

/* printf: one write per call, so lines from different threads never interleave.
 * Supports %d %i %u %x %s %c %p %% with l, ll and z modifiers. */
static void put(char *b, unsigned *n, char c) {
  if (*n < 255) b[(*n)++] = c;
}

static void num(char *b, unsigned *n, unsigned long long v, int base, int neg) {
  char t[24];
  int i = 0;
  if (neg) put(b, n, '-');
  do {
    t[i++] = "0123456789abcdef"[v % base];
    v /= base;
  } while (v);
  while (i) put(b, n, t[--i]);
}

int printf(const char *fmt, ...) {
  char b[256];
  unsigned n = 0;
  va_list ap;
  va_start(ap, fmt);
  for (const char *f = fmt; *f; f++) {
    if (*f != '%') {
      put(b, &n, *f);
      continue;
    }
    int lng = 0;
    f++;
    while (*f == 'l' || *f == 'z') {
      lng++;
      f++;
    }
    switch (*f) {
    case 'd':
    case 'i': {
      long long v = lng ? va_arg(ap, long long) : va_arg(ap, int);
      num(b, &n, v < 0 ? -(unsigned long long)v : (unsigned long long)v, 10, v < 0);
      break;
    }
    case 'u': num(b, &n, lng ? va_arg(ap, unsigned long long) : va_arg(ap, unsigned), 10, 0); break;
    case 'x': num(b, &n, lng ? va_arg(ap, unsigned long long) : va_arg(ap, unsigned), 16, 0); break;
    case 'p':
      put(b, &n, '0');
      put(b, &n, 'x');
      num(b, &n, (unsigned long long)va_arg(ap, void *), 16, 0);
      break;
    case 's': {
      const char *s = va_arg(ap, const char *);
      if (!s) s = "(null)";
      while (*s) put(b, &n, *s++);
      break;
    }
    case 'c': put(b, &n, (char)va_arg(ap, int)); break;
    case '%': put(b, &n, '%'); break;
    default: stub_unsupported(1);
    }
  }
  va_end(ap);
  write(1, b, n);
  return (int)n;
}

__attribute__((naked, section(".text.start"))) void _start(void) {
  __asm__("bl stub_pthread_init\n\t"
          "bl main\n\t"
          "bl exit\n\t");
}
