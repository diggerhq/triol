/* Test-only deterministic clock in place of K04/libSystem. Apache-2.0. */
#include <stdint.h>
struct timespec { long tv_sec, tv_nsec; };
static uint64_t elapsed;
uint64_t clock_gettime_nsec_np(unsigned clock) {
  (void)clock;
  return 1000000000ull + __atomic_load_n(&elapsed, __ATOMIC_SEQ_CST);
}
uint64_t mach_absolute_time(void) {
  return __atomic_load_n(&elapsed, __ATOMIC_SEQ_CST) * 3 / 125;
}
uint64_t mach_continuous_time(void) { return mach_absolute_time(); }
int nanosleep(const struct timespec *delay, struct timespec *rem) {
  (void)rem;
  __atomic_add_fetch(&elapsed, delay->tv_sec * 1000000000ull + delay->tv_nsec, __ATOMIC_SEQ_CST);
  return 0;
}
