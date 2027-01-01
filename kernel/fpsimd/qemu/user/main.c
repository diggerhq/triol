/* B08 user program: ordinary compiled C that uses scalar FP, SIMD vectors,
 * FPCR rounding and FPSR flags, with system calls (traps) between every step.
 * The syscall asm does not declare V registers clobbered, so the compiler keeps
 * live FP/SIMD values in them across each trap, as it does for any arm64 code
 * calling into the kernel. The kernel scribbles the whole FP/SIMD file on every
 * trap; only a correct save/restore keeps these results right.
 * Prints "FPQ U ..." lines via write(1) and returns 37 when every check passes.
 * Original, Apache-2.0. Built freestanding with -O2 -mstrict-align (MMU off). */
typedef unsigned long u64;
typedef unsigned int u32;
typedef float v4f __attribute__((vector_size(16)));
typedef int v4i __attribute__((vector_size(16)));
typedef double v2d __attribute__((vector_size(16)));

static long sys(long n, long a, long b, long c) {
  register long x0 __asm__("x0") = a;
  register long x1 __asm__("x1") = b;
  register long x2 __asm__("x2") = c;
  register long x16 __asm__("x16") = n;
  __asm__ volatile("svc #0x80" : "+r"(x0) : "r"(x1), "r"(x2), "r"(x16) : "memory", "cc");
  return x0;
}
static long getpid_(void) { return sys(20, 0, 0, 0); }

static char line[160];
static unsigned len;
static int ok = 1;

static void putc_(char c) {
  if (len < sizeof line) line[len++] = c;
}
static void puts_(const char *s) {
  while (*s) putc_(*s++);
}
static void puthex(u64 v) {
  puts_("0x");
  for (int i = 60; i >= 0; i -= 4) putc_("0123456789abcdef"[(v >> i) & 15]);
}
static void putdec(long v) {
  char t[24];
  int n = 0;
  if (v < 0) {
    putc_('-');
    v = -v;
  }
  do t[n++] = (char)('0' + v % 10); while ((v /= 10) && n < 24);
  while (n) putc_(t[--n]);
}
static void begin(const char *k) {
  len = 0;
  puts_("FPQ U ");
  puts_(k);
  putc_('=');
}
static void end(int good) {
  if (!good) {
    puts_(" BAD");
    ok = 0;
  }
  putc_('\n');
  sys(4, 1, (long)line, len); /* write(1, line, len): a trap */
}
static u64 bits(double d) {
  union { double d; u64 u; } x = {d};
  return x.u;
}
static u32 fbits(float f) {
  union { float f; u32 u; } x = {f};
  return x.u;
}
static u64 rd_fpcr(void) {
  u64 v;
  __asm__ volatile("mrs %0, fpcr" : "=r"(v)::"memory");
  return v;
}
static u64 rd_fpsr(void) {
  u64 v;
  __asm__ volatile("mrs %0, fpsr" : "=r"(v)::"memory");
  return v;
}
static void wr_fpcr(u64 v) { __asm__ volatile("msr fpcr, %0" ::"r"(v) : "memory"); }
static void wr_fpsr(u64 v) { __asm__ volatile("msr fpsr, %0" ::"r"(v) : "memory"); }

/* Reference versions: same arithmetic, no trap in between. */
__attribute__((noinline)) static double fp_plain(int n) {
  double s = 0.0;
  for (int i = 0; i <= n; i++) s += 1.5 * i - 0.25;
  return s / 2.0;
}
__attribute__((noinline)) static v4f simd_plain(int n) {
  v4f a = {1.0f * n, 2.0f, 3.0f, 4.0f}, b = {0.5f, 0.25f, 0.125f, 2.0f};
  for (int i = 0; i < 6; i++) a = a * b + a;
  return a;
}

/* Trap versions: a getpid() trap inside every iteration, accumulators live. */
__attribute__((noinline)) static double fp_traps(int n) {
  double s = 0.0;
  for (int i = 0; i <= n; i++) s += (1.5 * i - 0.25) * (double)getpid_();
  return s / 2.0;
}
__attribute__((noinline)) static v4f simd_traps(int n) {
  v4f a = {1.0f * n, 2.0f, 3.0f, 4.0f}, b = {0.5f, 0.25f, 0.125f, 2.0f};
  for (int i = 0; i < 6; i++) {
    v4f k = {(float)getpid_(), 1.0f, 1.0f, 1.0f};
    a = a * b * k + a;
  }
  return a;
}

static volatile double one = 1.0, three = 3.0, five = 5.0;

int main(void) {
  begin("start fpcr");
  puthex(rd_fpcr());
  puts_(" fpsr=");
  puthex(rd_fpsr());
  end(rd_fpcr() == 0 && rd_fpsr() == 0);

  long pid = getpid_();
  begin("getpid");
  putdec(pid);
  end(pid == 1);

  /* Scalar double: sum_{i=0..12}(1.5i - 0.25) / 2 = 56.875 exactly. */
  double d = fp_traps(12), r = fp_plain(12);
  begin("fp_scalar");
  puthex(bits(d));
  end(d == r && bits(d) == 0x404c700000000000ul);

  /* SIMD float lanes, then an integer vector and a double pair from them. */
  v4f a = simd_traps(3), p = simd_plain(3);
  v4i ai = (v4i){(int)a[0], (int)a[1], (int)a[2], (int)a[3]} ^ (v4i){3, 3, 3, 3};
  v2d ad = (v2d){a[0], a[3]} * (v2d){0.5, 0.25};
  int same = 1;
  for (int i = 0; i < 4; i++) same &= fbits(a[i]) == fbits(p[i]);
  begin("simd_f32");
  for (int i = 0; i < 4; i++) {
    puthex(fbits(a[i]));
    putc_(i < 3 ? ',' : ' ');
  }
  puts_("i32xor=");
  putdec(ai[0] + ai[1] + ai[2] + ai[3]);
  puts_(" f64=");
  puthex(bits(ad[0] + ad[1]));
  end(same);

  /* FPCR: round toward zero must survive a trap (the kernel zeroes FPCR). */
  wr_fpcr(3ul << 22);
  getpid_();
  /* Volatile stores pin each division between the FPCR writes (clang does not
   * model FPCR, so a register-only result could move past them). */
  volatile double q = one / five; /* RZ: ...9999, RN: ...999a */
  u64 fpcr = rd_fpcr();
  wr_fpcr(0);
  volatile double qn = one / five;
  begin("fpcr_rz");
  puthex(fpcr);
  puts_(" q=");
  puthex(bits(q));
  puts_(" rn=");
  puthex(bits(qn));
  end(fpcr == 3ul << 22 && bits(q) == 0x3fc9999999999999ul && bits(qn) == 0x3fc999999999999aul);

  /* FPSR: the inexact flag raised before a trap is still set after it. */
  wr_fpsr(0);
  volatile double t = one / three;
  (void)t;
  getpid_();
  u64 fpsr = rd_fpsr();
  begin("fpsr_ixc");
  puthex(fpsr);
  end(fpsr == 0x10);
  wr_fpsr(0);

  begin("status");
  putdec(ok ? 37 : 1);
  end(1);
  return ok ? 37 : 1;
}
