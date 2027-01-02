// Raw PL011 input control, independent of the AppKit event bridge.
extern int getpid(void);
static int (*volatile pid)(void) = getpid;
static long call(long number, long fd, void *dst, long size) {
  register long x0 __asm__("x0") = fd;
  register void *x1 __asm__("x1") = dst;
  register long x2 __asm__("x2") = size;
  register long x16 __asm__("x16") = number;
  __asm__ volatile("svc #0x80\n\tcneg x0, x0, cs" : "+r"(x0), "+r"(x1)
                   : "r"(x2), "r"(x16) : "cc", "memory");
  return x0;
}
int main(void) {
  if (pid() <= 0) return 40;
  unsigned char buf[2] = {0, 0xff};
  if (call(3, 0, 0, 0)) return 41;
  long first = call(3, 0, (void *)1, 1);
  if (!first) return 42; // ordinary display stdin is empty
  if (first != -14) return 43;
  long n = call(3, 0, buf, 2);
  if (n == -35) return 44;
  if (n != 1 || buf[0] != 'q' || buf[1] != 0xff) return 45;
  if (call(396, 0, buf, 1) != 1 || buf[0] != 'Z') return 46;
  if (call(3, 0, buf, 1) != -35 || buf[0] != 'Z') return 47;
  if (call(6, 0, 0, 0) || call(3, 0, buf, 1) != -9) return 48;
  if (call(5, (long)"/tmp/reused", (void *)0xa02, 0600) != 0 ||
      call(3, 0, buf, 1) != 0) return 49;
  return 37;
}
