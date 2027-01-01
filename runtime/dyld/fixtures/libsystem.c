/* L02 fixtures: a test libSystem (not Apple's). Original code, Apache-2.0.
 * Raw BSD calls (svc #0x80, x16 = number, carry = error), a few print helpers and, linked
 * in from runtime/tlv/guest, L01's TLV runtime. /usr/lib/system/libdyld.dylib is
 * re-exported (build.sh), as on macOS; the guest dyld serves that install name itself. */
#include "t.h"

static long sys3(long nr, long a, long b, long c) {
  register long x0 __asm__("x0") = a;
  register long x1 __asm__("x1") = b;
  register long x2 __asm__("x2") = c;
  register long x16 __asm__("x16") = nr;
  __asm__ volatile("svc #0x80" : "+r"(x0), "+r"(x1) : "r"(x2), "r"(x16) : "memory", "cc");
  return x0;
}

void exit(int status) {
  for (;;) sys3(1, status, 0, 0);
}
void _exit(int status) __attribute__((noreturn));
void _exit(int status) {
  for (;;) sys3(1, status, 0, 0);
}
long write(int fd, const void *b, unsigned long n) { return sys3(4, fd, (long)b, (long)n); }
int getpid(void) { return (int)sys3(20, 0, 0, 0); }
t_u64 t_frames(void) { return (t_u64)sys3(0x7f01, 0, 0, 0); }

void *memset(void *d, int c, unsigned long n) {
  volatile unsigned char *p = d;
  for (unsigned long i = 0; i < n; i++) p[i] = (unsigned char)c;
  return d;
}
void *memcpy(void *d, const void *s, unsigned long n) {
  volatile unsigned char *p = d;
  const unsigned char *q = s;
  for (unsigned long i = 0; i < n; i++) p[i] = q[i];
  return d;
}
void bzero(void *d, unsigned long n) { memset(d, 0, n); }

static unsigned long slen(const char *s) {
  unsigned long n = 0;
  while (s[n]) n++;
  return n;
}
void t_puts(const char *s) { write(1, s, slen(s)); }
void t_nl(void) { write(1, "\n", 1); }
void t_line(const char *a, const char *b) {
  t_puts(a);
  if (b) {
    t_puts(" ");
    t_puts(b);
  }
  t_nl();
}
void t_hex(t_u64 v) {
  char b[19];
  int i = 18;
  b[i] = 0;
  do {
    b[--i] = "0123456789abcdef"[v & 15];
    v >>= 4;
  } while (v);
  b[--i] = 'x';
  b[--i] = '0';
  t_puts(b + i);
}
void t_dec(long v) {
  char b[22];
  int i = 21, neg = v < 0;
  unsigned long u = neg ? -(unsigned long)v : (unsigned long)v;
  b[i] = 0;
  do {
    b[--i] = (char)('0' + u % 10);
    u /= 10;
  } while (u);
  if (neg) b[--i] = '-';
  t_puts(b + i);
}
int t_streq(const char *a, const char *b) {
  while (*a && *a == *b) a++, b++;
  return *a == *b;
}
