// SPDX-License-Identifier: Apache-2.0
// Darling libc gen/nanosleep.c handles errno, remaining time and the
// cancellation check before entry. C05 does not yet deliver cancellation.
#include <stdint.h>

struct ratio { uint32_t numer, denom; };
extern int mach_timebase_info_trap(struct ratio *);
extern uint64_t mach_absolute_time(void);
extern int mach_wait_until(uint64_t);

static int sleep_error(int kr) {
    switch (kr) {
    case 0: return 0;
    case 14: return 4;  // KERN_ABORTED -> EINTR
    case 4: return 22;  // KERN_INVALID_ARGUMENT -> EINVAL
    default: return 5;  // EIO
    }
}

static int sleep_deadline(uint64_t now, int64_t sec, int32_t ns,
                          struct ratio r, uint64_t *deadline) {
    if (sec < 0 || (uint32_t)ns >= 1000000000u || !r.numer || !r.denom)
        return 22;
    // K10 reduces 1e9 / CNTFRQ. Round the fractional second up so a
    // nonzero interval cannot disappear. Both products fit in 64 bits.
    uint64_t scale = 1000000000ull * r.denom;
    if (scale % r.numer) return 22;
    uint64_t hz = scale / r.numer;
    uint64_t fraction = ((uint64_t)ns * r.denom + r.numer - 1) / r.numer;
    if (fraction > UINT64_MAX - now ||
        (uint64_t)sec > (UINT64_MAX - now - fraction) / hz)
        return 22;
    *deadline = now + (uint64_t)sec * hz + fraction;
    return 0;
}

int __darling_nanosleep(int cancelable, int64_t sec, int32_t ns) {
    (void)cancelable;
    if (sec < 0 || (uint32_t)ns >= 1000000000u) return 22;
    if (!sec && !ns) return 0;
    struct ratio r;
    int kr = mach_timebase_info_trap(&r);
    if (kr) return sleep_error(kr);
    uint64_t deadline;
    int err = sleep_deadline(mach_absolute_time(), sec, ns, r, &deadline);
    if (err) return err;
    return sleep_error(mach_wait_until(deadline));
}
