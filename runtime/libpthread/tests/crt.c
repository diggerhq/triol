/* L06 guest start code for the EL0 test programs. Apache-2.0, original code.
 * Not part of a Mac program: it stands in for dyld + libSystem_initializer, which call
 * __pthread_init before main, and for the two libc calls the tests use (write, exit).
 * The header tells the guest kernel (qemu/src/main.rs) where to enter and which
 * writable ranges to restore between seeds. gen.h comes from tools/run.py. */
#include "gen.h"

typedef unsigned long u64;

extern int main(void);
extern void __pthread_init(void);
extern char __data_start[], __data_file[], __data_total[];
void _start(void);

struct header {
  u64 magic, entry, seeds, nranges;
  u64 ranges[6][3];
};

__attribute__((section(".l06hdr"), used)) const struct header l06_header = {
    0x31474f525036304cul, /* "L06PROG1" little-endian */
    (u64)_start,
    SEEDS,
    1 + LIB_NRANGES,
    {{(u64)__data_start, (u64)__data_file, (u64)__data_total}, LIB_RANGES},
};

static u64 svc(long nr, u64 a0, u64 a1, u64 a2) {
  register u64 x0 __asm__("x0") = a0;
  register u64 x1 __asm__("x1") = a1;
  register u64 x2 __asm__("x2") = a2;
  register long x16 __asm__("x16") = nr;
  __asm__ volatile("svc #0x80" : "+r"(x0), "+r"(x1), "+r"(x2) : "r"(x16) : "memory", "cc");
  return x0;
}

long write(int fd, const void *buf, unsigned long n) { return (long)svc(4, (u64)fd, (u64)buf, n); }

void exit(int code) {
  for (;;) svc(1, (u64)code, 0, 0);
}

void *memset(void *d, int c, unsigned long n) {
  volatile unsigned char *p = d;
  while (n--) *p++ = (unsigned char)c;
  return d;
}

__attribute__((naked, section(".text.start"))) void _start(void) {
  __asm__("bl __pthread_init\n\t"
          "bl main\n\t"
          "bl exit\n\t");
}
