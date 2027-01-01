/* L06-1 host vectors: raw aarch64 Linux system calls (the vectors run as static ELF
 * programs under qemu-aarch64; no libc). Apache-2.0, original code. */
#ifndef L06_1_LINUX_H
#define L06_1_LINUX_H
static inline long lsys(long n, long a, long b, long c, long d, long e, long f) {
  register long x8 __asm__("x8") = n;
  register long x0 __asm__("x0") = a;
  register long x1 __asm__("x1") = b;
  register long x2 __asm__("x2") = c;
  register long x3 __asm__("x3") = d;
  register long x4 __asm__("x4") = e;
  register long x5 __asm__("x5") = f;
  __asm__ volatile("svc #0" : "+r"(x0) : "r"(x8), "r"(x1), "r"(x2), "r"(x3), "r"(x4), "r"(x5)
                   : "memory");
  return x0;
}
#define L_WRITE 64
#define L_EXIT_GROUP 94
#define L_MUNMAP 215
#define L_MMAP 222
#define L_MPROTECT 226
#define L_PROT_NONE 0
#define L_PROT_RW 3
#define L_MAP_PRIVATE_ANON 0x22
#endif
