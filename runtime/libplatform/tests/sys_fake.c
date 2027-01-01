/* L06-1 host vectors: recording fake of src/sys.S (test configuration only).
 * Apache-2.0, original code. The ELF host build links this instead of sys.S, so the
 * vectors can switch the "current thread" (fake TPIDRRO_EL0), see every ulock and
 * sigprocmask call, and simulate another thread releasing a lock while we wait.
 * l06_1_trap is the same brk as the dylib's, so a trap vector ends in SIGTRAP. */
#include "../src/platform.h"
#include "fake.h"

struct fake fake;

u64 l06_1_tsd(void) { return fake.tsd; }

void l06_1_sigprocmask(int how, const u32 *set, u32 *old) {
  struct mask_call *c = &fake.mask[fake.nmask++ & 7];
  c->how = how;
  c->set = set;
  c->old = old;
  c->set_value = set ? *set : 0;
  if (old) *old = fake.current_mask;
  if (set && how == 3) fake.current_mask = *set;
}

int l06_1_ulock_wait(u32 op, void *addr, u64 value, u32 timeout) {
  fake.wait_op = op;
  fake.wait_addr = addr;
  fake.wait_value = value;
  fake.wait_word = *(volatile u32 *)addr;
  fake.wait_timeout = timeout;
  fake.nwait++;
  /* The simulated owner releases the lock while we sleep. */
  if (fake.release_on_wait) *(volatile u32 *)addr = 0;
  return 0;
}

int l06_1_ulock_wake(u32 op, void *addr, u64 wake_value) {
  fake.wake_op = op;
  fake.wake_addr = addr;
  fake.wake_value = wake_value;
  fake.nwake++;
  return 0;
}

void l06_1_yield(void) {
  fake.nyield++;
  if (fake.release_on_yield) *fake.release_on_yield = 0;
}

/* Prints the reason first so the check can tell one trap from another. */
void l06_1_trap(u32 why) {
  char msg[] = "TRAP 0\n";
  msg[5] = (char)('0' + why % 10);
  if (why >= 10) msg[5] = 'A' + (char)(why - 10);
  register long x8 __asm__("x8") = 64;
  register long x0 __asm__("x0") = 1;
  register long x1 __asm__("x1") = (long)msg;
  register long x2 __asm__("x2") = 7;
  __asm__ volatile("svc #0" : "+r"(x0) : "r"(x8), "r"(x1), "r"(x2) : "memory");
  __asm__ volatile("mov x0, %0\n brk #0x6101" ::"r"((u64)why) : "x0");
  __builtin_unreachable();
}

/* ---- libsystem_kernel imports -------------------------------------------------- */
#include "linux.h"
struct kfake kf;

int *__error(void) { return &kf.err; }

void *__mmap(void *addr, size_t len, int prot, int flags, int fd, long off) {
  kf.nmap++;
  kf.last_map_flags = flags;
  if (kf.fail_mmap || flags != MAP_PRIVATE_ANON || prot != PROT_RW || fd != -1) return MAP_FAILED;
  long r = lsys(L_MMAP, (long)addr, (long)len, L_PROT_RW, L_MAP_PRIVATE_ANON, -1, off);
  return r < 0 && r > -4096 ? MAP_FAILED : (void *)r;
}

int __munmap(void *addr, size_t len) {
  kf.nunmap++;
  return (int)lsys(L_MUNMAP, (long)addr, (long)len, 0, 0, 0, 0);
}

long __write_nocancel(int fd, const void *buf, size_t n) {
  kf.write_sizes[kf.nwrite++ & 15] = n;
  kf.out_fd = fd;
  for (size_t i = 0; i < n && kf.outlen < sizeof kf.out - 1; i++) kf.out[kf.outlen++] = ((const char *)buf)[i];
  kf.out[kf.outlen] = 0;
  return (long)n;
}

int __sigaction(int sig, void *nsa, void *osa) {
  kf.nsigaction++;
  kf.sig = sig;
  kf.nsa_null = !nsa;
  if (nsa) for (int i = 0; i < 3; i++) kf.nsa[i] = ((u64 *)nsa)[i];
  kf.osa = osa;
  return 0;
}

void _longjmp(void *env, int val);
int __sigreturn(void *uctx, int style, u64 token) {
  kf.nsigreturn++;
  kf.sr_uctx = uctx;
  kf.sr_style = style;
  kf.sr_token = token;
  if (kf.sr_jmp) _longjmp(kf.sr_jmp, 1);
  return 0; /* returning makes the trampoline trap */
}
