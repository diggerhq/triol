// Original arm64 public-wrapper probe. Poison the unused register with a
// valid but unrelated delay, just as an ordinary two-argument caller may.
typedef unsigned long word;
typedef struct { unsigned seconds, nanos; } interval;
extern int timed(unsigned, interval);
__asm__(".text\n.p2align 2\n_timed:\nmov w2, #13\nb _semaphore_timedwait\n");

static word trap(long n, word a, word b, word c, word d, word e) {
  register word x0 __asm__("x0") = a, x1 __asm__("x1") = b;
  register word x2 __asm__("x2") = c, x3 __asm__("x3") = d, x4 __asm__("x4") = e;
  register word x5 __asm__("x5") = 0, x6 __asm__("x6") = 0;
  register long nr __asm__("x16") = n;
  __asm__ volatile("svc #0x80" : "+r"(x0), "+r"(x1)
                   : "r"(x2), "r"(x3), "r"(x4), "r"(x5), "r"(x6), "r"(nr) : "memory", "cc");
  return x0;
}

static word ticks(void) {
  word value;
  __asm__ volatile("isb\n\tmrs %0, cntvct_el0" : "=r"(value) :: "memory");
  return value;
}

int main(void) {
  unsigned task = trap(-28,0,0,0,0,0), reply = trap(-26,0,0,0,0,0);
  unsigned msg[14] = {0x1513,40,task,reply,0,3418,0,1,0,1};
  if (trap(-31,(word)msg,3,40,56,reply) || msg[5] != 3518 || !msg[7]) return 10;
  unsigned port = msg[7];
  if (timed(port, (interval){0,1000000000}) != 18) return 11;
  if (timed(port, (interval){0,0}) || timed(port, (interval){0,0}) != 49) return 12;
  if (timed(port, (interval){2,0}) != 46) return 13;
  word hz;
  __asm__ volatile("mrs %0, cntfrq_el0" : "=r"(hz));
  word start = ticks();
  if (timed(port, (interval){0,5000000}) != 49) return 14;
  if (!hz || ticks() - start < (hz + 199) / 200) return 15;
  return 37;
}
