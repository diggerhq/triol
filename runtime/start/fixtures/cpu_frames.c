/* Run the usual C05 startup checks after reading both guest RAM interfaces. */
#define cmain startup_checks
#include "prog.c"
#undef cmain

int cmain(int argc, char **argv, char **envp, char **apple) {
  int mib[2] = {6, 24}; /* CTL_HW, HW_MEMSIZE */
  u64 bytes = 0, size = sizeof bytes;
  register u64 x0 __asm__("x0") = (u64)mib, x1 __asm__("x1") = 2;
  register u64 x2 __asm__("x2") = (u64)&bytes, x3 __asm__("x3") = (u64)&size;
  register u64 x4 __asm__("x4") = 0, x5 __asm__("x5") = 0;
  register long nr __asm__("x16") = 202;
  __asm__ volatile("svc #0x80" : "+r"(x0), "+r"(x1)
                   : "r"(x2), "r"(x3), "r"(x4), "r"(x5), "r"(nr) : "memory", "cc");
  if (x0 || size != sizeof bytes || bytes != (672ul << 20)) return 191;
  if (*(volatile const u64 *)(0xfffffc000ul + 0x38) != bytes) return 192;
  return startup_checks(argc, argv, envp, apple);
}
